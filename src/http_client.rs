use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::gc::GcHeap;
use crate::json;
use crate::object::{Obj, Value};

pub fn call_web(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    let http_method = match method {
        "get" => "GET",
        "post" => "POST",
        "put" => "PUT",
        "delete" => "DELETE",
        _ => return Err(format!("Unknown web method '{}'.", method)),
    };

    if args.is_empty() {
        return Err(format!("web.{}(url, ...) needs a URL.", method));
    }
    let url = args[0].display(heap);

    let (body_opt, opts_val) = if http_method == "POST" || http_method == "PUT" {
        (args.get(1).copied(), args.get(2).copied())
    } else {
        (None, args.get(1).copied())
    };

    let mut headers: Vec<(String, String)> = Vec::new();
    let mut timeout_ms: u64 = 5000;
    let mut retries: u32 = 0;
    let mut backoff_ms: u64 = 200;
    let mut block_private_ips = false;

    if let Some(Value::Obj(id)) = opts_val {
        if let Some(Obj::Record(m)) = heap.get(id) {
            if let Some(Value::Int(t)) = m.get("timeoutMs") {
                timeout_ms = (*t).max(100) as u64;
            }
            if let Some(Value::Int(r)) = m.get("retries") {
                retries = (*r).max(0) as u32;
            }
            if let Some(Value::Int(b)) = m.get("backoffMs") {
                backoff_ms = (*b).max(10) as u64;
            }
            if let Some(Value::Bool(bp)) = m.get("blockPrivateIps") {
                block_private_ips = *bp;
            }
            if let Some(Value::Obj(hid)) = m.get("headers") {
                if let Some(Obj::Record(hm)) = heap.get(*hid) {
                    for (k, v) in hm {
                        headers.push((k.clone(), v.display(heap)));
                    }
                }
            }
        }
    }

    if block_private_ips && !crate::auth::is_safe_url(&url) {
        return Err(format!(
            "HTTP request to '{}' blocked by SSRF protection (private or local IP).",
            url
        ));
    }

    if let Some(tid) = crate::log::get_trace_id() {
        if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("x-trace-id")) {
            headers.push(("X-Trace-Id".to_string(), tid.clone()));
        }
        if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("traceparent")) {
            headers.push((
                "traceparent".to_string(),
                format!("00-{}-0000000000000001-01", tid),
            ));
        }
    }

    let body_str = match body_opt {
        Some(Value::Null) | None => None,
        Some(Value::Obj(id)) if matches!(heap.get(id), Some(Obj::String(_))) => {
            Some(body_opt.unwrap().display(heap))
        }
        Some(v) => {
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
            Some(json::to_json(heap, &v))
        }
    };

    let started = Instant::now();
    let mut attempts = 0u32;
    let mut last_err = String::new();

    while attempts <= retries {
        attempts += 1;
        match execute_once(http_method, &url, &headers, body_str.as_deref(), timeout_ms) {
            Ok((status, resp_headers, resp_body)) if status < 500 || attempts > retries => {
                let mut rec = HashMap::new();
                rec.insert("status".to_string(), Value::Int(status as i64));
                let mut hmap = HashMap::new();
                for (k, v) in resp_headers {
                    hmap.insert(k, heap.alloc_string(v));
                }
                rec.insert("headers".to_string(), heap.alloc_record(hmap));
                rec.insert("body".to_string(), heap.alloc_string(resp_body.clone()));
                let parsed_json = json::parse_json(heap, &resp_body).unwrap_or(Value::Null);
                rec.insert("json".to_string(), parsed_json);
                rec.insert("attempts".to_string(), Value::Int(attempts as i64));
                rec.insert(
                    "durationMs".to_string(),
                    Value::Int(started.elapsed().as_millis() as i64),
                );
                return Ok(heap.alloc_record(rec));
            }
            Ok((status, _, _)) => {
                last_err = format!("Server returned HTTP {}", status);
            }
            Err(e) => {
                last_err = e;
            }
        }
        if attempts <= retries {
            let delay = backoff_ms.saturating_mul(1u64 << (attempts - 1).min(5));
            std::thread::sleep(Duration::from_millis(delay));
        }
    }

    Err(format!(
        "web.{}('{}') failed after {} attempt(s): {}",
        method, url, attempts, last_err
    ))
}

fn execute_once(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_ms: u64,
) -> Result<(u16, HashMap<String, String>, String), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "Only http:// URLs are supported by built-in web client.".to_string())?;
    let (host_port, path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{}", p)),
        None => (rest, "/".to_string()),
    };
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{}:80", host_port)
    };

    let mut stream = TcpStream::connect(&addr)
        .map_err(|e| format!("Could not connect to {}: {}", addr, e))?;
    let dur = Duration::from_millis(timeout_ms);
    let _ = stream.set_read_timeout(Some(dur));
    let _ = stream.set_write_timeout(Some(dur));

    let mut req = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
        method, path, host_port
    );
    for (k, v) in headers {
        req.push_str(&format!("{}: {}\r\n", k, v));
    }
    if let Some(b) = body {
        req.push_str(&format!("Content-Length: {}\r\n\r\n{}", b.len(), b));
    } else {
        req.push_str("\r\n");
    }

    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Failed sending HTTP request: {}", e))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("Failed reading HTTP response: {}", e))?;

    let raw_str = String::from_utf8_lossy(&raw);
    let (head, resp_body) = raw_str.split_once("\r\n\r\n").unwrap_or((&raw_str, ""));
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(200);
    let mut resp_headers = HashMap::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            resp_headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    Ok((status, resp_headers, resp_body.to_string()))
}
