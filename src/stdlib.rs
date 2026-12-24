use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::gc::GcHeap;
use crate::object::{Obj, Value};

pub fn call_fs(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "read" => {
            if args.len() != 1 {
                return Err("fs.read(path) expects 1 input.".to_string());
            }
            let p = args[0].display(heap);
            let content =
                fs::read_to_string(&p).map_err(|e| format!("Could not read '{}': {}", p, e))?;
            Ok(heap.alloc_string(content))
        }
        "write" => {
            if args.len() != 2 {
                return Err("fs.write(path, text) expects 2 inputs.".to_string());
            }
            let p = args[0].display(heap);
            let data = args[1].display(heap);
            fs::write(&p, data).map_err(|e| format!("Could not write '{}': {}", p, e))?;
            Ok(Value::Bool(true))
        }
        "exists" => {
            if args.len() != 1 {
                return Err("fs.exists(path) expects 1 input.".to_string());
            }
            let p = args[0].display(heap);
            Ok(Value::Bool(Path::new(&p).exists()))
        }
        "remove" => {
            if args.len() != 1 {
                return Err("fs.remove(path) expects 1 input.".to_string());
            }
            let p = args[0].display(heap);
            fs::remove_file(&p).map_err(|e| format!("Could not remove '{}': {}", p, e))?;
            Ok(Value::Bool(true))
        }
        "mkdir" => {
            if args.len() != 1 {
                return Err("fs.mkdir(path) expects 1 input.".to_string());
            }
            let p = args[0].display(heap);
            fs::create_dir_all(&p)
                .map_err(|e| format!("Could not create folder '{}': {}", p, e))?;
            Ok(Value::Bool(true))
        }
        _ => Err(format!("Unknown fs method '{}'.", method)),
    }
}

pub fn call_time(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "nowMs" => {
            let ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            Ok(Value::Int(ms))
        }
        "nowSec" => {
            let sec = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            Ok(Value::Int(sec))
        }
        "iso" => {
            let sec = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Ok(heap.alloc_string(format!("{}Z", sec)))
        }
        "sleep" => {
            if args.len() != 1 {
                return Err("time.sleep(ms) expects 1 input.".to_string());
            }
            let ms = match args[0] {
                Value::Int(i) if i >= 0 => i as u64,
                _ => return Err("time.sleep(ms) expects a non-negative whole number.".to_string()),
            };
            std::thread::sleep(Duration::from_millis(ms));
            Ok(Value::Null)
        }
        "now" => {
            let dt = current_datetime(crate::object::DateTimeKind::Time, 0, "");
            let id = heap.alloc(Obj::DateTimeVal(dt));
            Ok(Value::Obj(id))
        }
        "parse" => {
            let raw = args.first().map(|v| v.display(heap)).unwrap_or_default();
            let dt = parse_datetime_with_kind(crate::object::DateTimeKind::Time, &raw)?;
            let id = heap.alloc(Obj::DateTimeVal(dt));
            Ok(Value::Obj(id))
        }
        "of" => {
            if args.len() < 2 {
                return Err("time.of(hour, minute, [second]) expects 2 or 3 numbers.".to_string());
            }
            let h = as_i32(args[0])?.clamp(0, 23) as u8;
            let m = as_i32(args[1])?.clamp(0, 59) as u8;
            let s = args.get(2).map(|v| as_i32(*v)).transpose()?.unwrap_or(0).clamp(0, 59) as u8;
            let dt = crate::object::DateTimeVal {
                kind: crate::object::DateTimeKind::Time,
                year: 1970,
                month: 1,
                day: 1,
                hour: h,
                minute: m,
                second: s,
                offset_secs: 0,
                zone_name: String::new(),
            };
            let id = heap.alloc(Obj::DateTimeVal(dt));
            Ok(Value::Obj(id))
        }
        _ => Err(format!("Unknown time method '{}'.", method)),
    }
}

pub fn call_math(heap: &GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    let as_f64 = |v: Value| -> Result<f64, String> {
        match v {
            Value::Int(i) => Ok(i as f64),
            Value::Float(f) => Ok(f),
            _ => Err("math functions require number or decimal inputs.".to_string()),
        }
    };
    match method {
        "abs" => {
            if args.len() != 1 {
                return Err("math.abs(x) expects 1 input.".to_string());
            }
            match args[0] {
                Value::Int(i) => Ok(Value::Int(i.abs())),
                Value::Float(f) => Ok(Value::Float(f.abs())),
                _ => Err("math.abs(x) expects a number.".to_string()),
            }
        }
        "floor" => Ok(Value::Int(as_f64(*args.first().ok_or("Expected 1 input.")?)?.floor() as i64)),
        "ceil" => Ok(Value::Int(as_f64(*args.first().ok_or("Expected 1 input.")?)?.ceil() as i64)),
        "round" => Ok(Value::Int(as_f64(*args.first().ok_or("Expected 1 input.")?)?.round() as i64)),
        "sqrt" => Ok(Value::Float(as_f64(*args.first().ok_or("Expected 1 input.")?)?.sqrt())),
        "min" => {
            if args.len() != 2 {
                return Err("math.min(a, b) expects 2 inputs.".to_string());
            }
            Ok(Value::Float(as_f64(args[0])?.min(as_f64(args[1])?)))
        }
        "max" => {
            if args.len() != 2 {
                return Err("math.max(a, b) expects 2 inputs.".to_string());
            }
            Ok(Value::Float(as_f64(args[0])?.max(as_f64(args[1])?)))
        }
        "clamp" => {
            if args.len() != 3 {
                return Err("math.clamp(x, min, max) expects 3 inputs.".to_string());
            }
            let x = as_f64(args[0])?;
            let lo = as_f64(args[1])?;
            let hi = as_f64(args[2])?;
            Ok(Value::Float(x.max(lo).min(hi)))
        }
        "pow" => {
            if args.len() != 2 {
                return Err("math.pow(base, exp) expects 2 inputs.".to_string());
            }
            Ok(Value::Float(as_f64(args[0])?.powf(as_f64(args[1])?)))
        }
        "random" => {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(123456);
            Ok(Value::Float((nanos % 1_000_000) as f64 / 1_000_000.0))
        }
        "randomInt" => {
            if args.len() != 2 {
                return Err("math.randomInt(min, max) expects 2 whole numbers.".to_string());
            }
            let lo = match args[0] {
                Value::Int(i) => i,
                _ => return Err("math.randomInt min must be a whole number.".to_string()),
            };
            let hi = match args[1] {
                Value::Int(i) => i,
                _ => return Err("math.randomInt max must be a whole number.".to_string()),
            };
            if hi < lo {
                return Err("math.randomInt max must be >= min.".to_string());
            }
            let span = (hi - lo + 1) as u64;
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(42);
            Ok(Value::Int(lo + (nanos % span) as i64))
        }
        "sum" | "avg" => {
            let items = match args.first() {
                Some(Value::Obj(id)) => match heap.get(*id) {
                    Some(Obj::List(l)) => l,
                    _ => return Err(format!("math.{}(list) expects a list of numbers.", method)),
                },
                _ => return Err(format!("math.{}(list) expects a list of numbers.", method)),
            };
            if items.is_empty() {
                return Ok(Value::Float(0.0));
            }
            let mut total = 0.0f64;
            for it in items {
                total += as_f64(*it)?;
            }
            if method == "avg" {
                Ok(Value::Float(total / (items.len() as f64)))
            } else {
                Ok(Value::Float(total))
            }
        }
        _ => Err(format!("Unknown math method '{}'.", method)),
    }
}

pub fn call_strings(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "trim" => Ok(heap.alloc_string(args[0].display(heap).trim().to_string())),
        "toLower" => Ok(heap.alloc_string(args[0].display(heap).to_lowercase())),
        "toUpper" => Ok(heap.alloc_string(args[0].display(heap).to_uppercase())),
        "contains" => Ok(Value::Bool(
            args[0].display(heap).contains(&args[1].display(heap)),
        )),
        "startsWith" => Ok(Value::Bool(
            args[0].display(heap).starts_with(&args[1].display(heap)),
        )),
        "endsWith" => Ok(Value::Bool(
            args[0].display(heap).ends_with(&args[1].display(heap)),
        )),
        "replace" => Ok(heap.alloc_string(
            args[0]
                .display(heap)
                .replace(&args[1].display(heap), &args[2].display(heap)),
        )),
        "split" => {
            let s = args[0].display(heap);
            let sep = args[1].display(heap);
            let parts: Vec<Value> = s.split(&sep).map(|p| heap.alloc_string(p)).collect();
            Ok(heap.alloc_list(parts))
        }
        "join" => {
            let sep = args[1].display(heap);
            match args[0] {
                Value::Obj(id) => match heap.get(id) {
                    Some(Obj::List(items)) => {
                        let strs: Vec<String> = items.iter().map(|v| v.display(heap)).collect();
                        Ok(heap.alloc_string(strs.join(&sep)))
                    }
                    _ => Err("strings.join(list, sep) expects a list.".to_string()),
                },
                _ => Err("strings.join(list, sep) expects a list.".to_string()),
            }
        }
        _ => Err(format!("Unknown strings method '{}'.", method)),
    }
}

pub fn call_pattern(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "test" => {
            if args.len() != 2 {
                return Err("pattern.test(regexText, input) expects 2 inputs.".to_string());
            }
            let pat = args[0].display(heap);
            let input = args[1].display(heap);
            let re = regex::Regex::new(&pat)
                .map_err(|e| format!("Invalid regex pattern '{}': {}", pat, e))?;
            Ok(Value::Bool(re.is_match(&input)))
        }
        "find" => {
            if args.len() != 2 {
                return Err("pattern.find(regexText, input) expects 2 inputs.".to_string());
            }
            let pat = args[0].display(heap);
            let input = args[1].display(heap);
            let re = regex::Regex::new(&pat)
                .map_err(|e| format!("Invalid regex pattern '{}': {}", pat, e))?;
            match re.find(&input) {
                Some(m) => Ok(heap.alloc_string(m.as_str())),
                None => Ok(Value::Null),
            }
        }
        "findAll" => {
            if args.len() != 2 {
                return Err("pattern.findAll(regexText, input) expects 2 inputs.".to_string());
            }
            let pat = args[0].display(heap);
            let input = args[1].display(heap);
            let re = regex::Regex::new(&pat)
                .map_err(|e| format!("Invalid regex pattern '{}': {}", pat, e))?;
            let matches: Vec<Value> = re
                .find_iter(&input)
                .map(|m| heap.alloc_string(m.as_str()))
                .collect();
            Ok(heap.alloc_list(matches))
        }
        "replace" => {
            if args.len() != 3 {
                return Err("pattern.replace(regexText, input, replacement) expects 3 inputs.".to_string());
            }
            let pat = args[0].display(heap);
            let input = args[1].display(heap);
            let repl = args[2].display(heap);
            let re = regex::Regex::new(&pat)
                .map_err(|e| format!("Invalid regex pattern '{}': {}", pat, e))?;
            Ok(heap.alloc_string(re.replace_all(&input, repl.as_str()).to_string()))
        }
        _ => Err(format!("Unknown pattern method '{}'.", method)),
    }
}

pub fn paginate(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    if args.len() != 3 {
        return Err("paginate(items, page, limit) expects 3 inputs.".to_string());
    }
    let items = match args[0] {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::List(l)) => l.clone(),
            _ => return Err("paginate() first input must be a list.".to_string()),
        },
        _ => return Err("paginate() first input must be a list.".to_string()),
    };
    let page = match args[1] {
        Value::Int(p) => p.max(1),
        _ => return Err("paginate() page must be a whole number.".to_string()),
    };
    let limit = match args[2] {
        Value::Int(l) => l.clamp(1, 100),
        _ => return Err("paginate() limit must be a whole number.".to_string()),
    };

    let total = items.len() as i64;
    let total_pages = if total == 0 {
        1
    } else {
        (total + limit - 1) / limit
    };
    let start = ((page - 1) * limit) as usize;
    let end = (start + limit as usize).min(items.len());
    let data = if start < items.len() {
        items[start..end].to_vec()
    } else {
        Vec::new()
    };

    let mut meta = std::collections::HashMap::new();
    meta.insert("page".to_string(), Value::Int(page));
    meta.insert("limit".to_string(), Value::Int(limit));
    meta.insert("total".to_string(), Value::Int(total));
    meta.insert("totalPages".to_string(), Value::Int(total_pages));
    meta.insert("hasNext".to_string(), Value::Bool(page < total_pages));
    meta.insert("hasPrev".to_string(), Value::Bool(page > 1));

    let mut out = std::collections::HashMap::new();
    out.insert("data".to_string(), heap.alloc_list(data));
    out.insert("meta".to_string(), heap.alloc_record(meta));
    Ok(heap.alloc_record(out))
}

pub fn parse_page_params(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    if args.len() != 1 {
        return Err("parsePageParams(req) expects 1 request record.".to_string());
    }
    let mut page: i64 = 1;
    let mut limit: i64 = 10;

    if let Value::Obj(id) = args[0] {
        if let Some(Obj::Record(req_map)) = heap.get(id) {
            if let Some(Value::Obj(qid)) = req_map.get("query") {
                if let Some(Obj::Record(qmap)) = heap.get(*qid) {
                    if let Some(pv) = qmap.get("page") {
                        if let Ok(p) = pv.display(heap).trim().parse::<i64>() {
                            page = p.max(1);
                        }
                    }
                    if let Some(lv) = qmap.get("limit") {
                        if let Ok(l) = lv.display(heap).trim().parse::<i64>() {
                            limit = l.clamp(1, 100);
                        }
                    }
                }
            }
        }
    }

    let mut out = std::collections::HashMap::new();
    out.insert("page".to_string(), Value::Int(page));
    out.insert("limit".to_string(), Value::Int(limit));
    Ok(heap.alloc_record(out))
}

pub fn call_mail(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    if method != "send" {
        return Err(format!("Unknown mail method '{}'.", method));
    }
    let rec = match args.first() {
        Some(Value::Obj(id)) => match heap.get(*id) {
            Some(Obj::Record(m)) => m.clone(),
            _ => {
                return Err(
                    "mail.send(options) expects a record like { to, subject, body }.".to_string(),
                )
            }
        },
        _ => {
            return Err(
                "mail.send(options) expects a record like { to, subject, body }.".to_string(),
            )
        }
    };

    let to = rec.get("to").map(|v| v.display(heap)).unwrap_or_default();
    let subject = rec.get("subject").map(|v| v.display(heap)).unwrap_or_default();
    let body = rec.get("body").map(|v| v.display(heap)).unwrap_or_default();
    let html = rec.get("html").map(|v| v.display(heap)).unwrap_or_default();
    let from = crate::env::get("SMTP_FROM").unwrap_or_else(|| "noreply@xiaolang.local".to_string());

    if to.trim().is_empty() || subject.trim().is_empty() {
        return Err("ValidationError: mail.send requires both 'to' and 'subject'.".to_string());
    }

    let smtp_host = crate::env::get("SMTP_HOST").unwrap_or_default();
    if smtp_host.trim().is_empty() {
        let mut meta = std::collections::HashMap::new();
        meta.insert("to".to_string(), heap.alloc_string(&to));
        meta.insert("subject".to_string(), heap.alloc_string(&subject));
        meta.insert("mode".to_string(), heap.alloc_string("mock"));
        let meta_val = heap.alloc_record(meta);
        crate::log::write_log("INFO", heap, "Email logged in mock mode (SMTP_HOST not set)", Some(meta_val));

        let mut out = std::collections::HashMap::new();
        out.insert("ok".to_string(), Value::Bool(true));
        out.insert("mode".to_string(), heap.alloc_string("mock"));
        out.insert("to".to_string(), heap.alloc_string(to));
        out.insert("subject".to_string(), heap.alloc_string(subject));
        return Ok(heap.alloc_record(out));
    }

    let smtp_port = crate::env::get("SMTP_PORT").unwrap_or_else(|| "587".to_string());
    let addr = format!("{}:{}", smtp_host.trim(), smtp_port.trim());
    let mut stream = TcpStream::connect(&addr)
        .map_err(|e| format!("HttpError: Could not connect to SMTP server '{}': {}", addr, e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let mut buf = [0u8; 2048];
    let _ = stream.read(&mut buf);

    let content_body = if !html.is_empty() { html } else { body };
    let content_type = if rec.contains_key("html") {
        "text/html; charset=utf-8"
    } else {
        "text/plain; charset=utf-8"
    };

    let cmds = [
        "EHLO xiaolang.local\r\n".to_string(),
        format!("MAIL FROM:<{}>\r\n", from),
        format!("RCPT TO:<{}>\r\n", to),
        "DATA\r\n".to_string(),
    ];
    for cmd in &cmds {
        stream
            .write_all(cmd.as_bytes())
            .map_err(|e| format!("HttpError: SMTP write failed: {}", e))?;
        let _ = stream.read(&mut buf);
    }

    let message = format!(
        "From: {}\r\nTo: {}\r\nSubject: {}\r\nContent-Type: {}\r\n\r\n{}\r\n.\r\n",
        from, to, subject, content_type, content_body
    );
    stream
        .write_all(message.as_bytes())
        .map_err(|e| format!("HttpError: SMTP DATA failed: {}", e))?;
    let _ = stream.read(&mut buf);
    let _ = stream.write_all(b"QUIT\r\n");

    let mut out = std::collections::HashMap::new();
    out.insert("ok".to_string(), Value::Bool(true));
    out.insert("mode".to_string(), heap.alloc_string("smtp"));
    out.insert("to".to_string(), heap.alloc_string(to));
    out.insert("subject".to_string(), heap.alloc_string(subject));
    Ok(heap.alloc_record(out))
}

pub fn call_notify(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    if method != "webhook" {
        return Err(format!("Unknown notify method '{}'.", method));
    }
    if args.len() < 2 {
        return Err("notify.webhook(url, payload) expects 2 inputs.".to_string());
    }
    let mut opts = std::collections::HashMap::new();
    opts.insert("blockPrivateIps".to_string(), Value::Bool(true));
    opts.insert("timeoutMs".to_string(), Value::Int(5000));
    opts.insert("retries".to_string(), Value::Int(1));
    let opts_val = heap.alloc_record(opts);
    crate::http_client::call_web(heap, "post", &[args[0], args[1], opts_val])
}

fn as_i32(v: Value) -> Result<i32, String> {
    match v {
        Value::Int(i) => Ok(i as i32),
        _ => Err("Expected a whole number.".to_string()),
    }
}

fn days_from_civil(y: i32, m: u8, d: u8) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = m as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + (doe as i64) - 719468
}

fn civil_from_days(z: i64) -> (i32, u8, u8) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m, d)
}

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_year(y) { 29 } else { 28 },
        _ => 30,
    }
}

pub fn resolve_zone_offset(zone: &str) -> Result<i32, String> {
    let z = zone.trim();
    match z {
        "" | "UTC" | "Z" | "Etc/UTC" | "Europe/London" => Ok(0),
        "Asia/Jakarta" | "Asia/Bangkok" | "Asia/Ho_Chi_Minh" => Ok(7 * 3600),
        "Asia/Singapore" | "Asia/Kuala_Lumpur" | "Asia/Shanghai" | "Asia/Makassar" => Ok(8 * 3600),
        "Asia/Tokyo" | "Asia/Seoul" | "Asia/Jayapura" => Ok(9 * 3600),
        "Asia/Kolkata" => Ok(5 * 3600 + 1800),
        "Europe/Berlin" | "Europe/Paris" => Ok(3600),
        "America/New_York" => Ok(-5 * 3600),
        "America/Los_Angeles" => Ok(-8 * 3600),
        _ => {
            if (z.starts_with('+') || z.starts_with('-')) && z.len() >= 6 && z.as_bytes()[3] == b':' {
                let sign = if z.starts_with('-') { -1 } else { 1 };
                let hh: i32 = z[1..3].parse().map_err(|_| format!("Invalid timezone '{}'.", zone))?;
                let mm: i32 = z[4..6].parse().map_err(|_| format!("Invalid timezone '{}'.", zone))?;
                Ok(sign * (hh * 3600 + mm * 60))
            } else {
                Err(format!("Unknown timezone '{}'.", zone))
            }
        }
    }
}

fn datetime_to_epoch_secs(dt: &crate::object::DateTimeVal) -> i64 {
    let days = days_from_civil(dt.year, dt.month, dt.day);
    days * 86400
        + (dt.hour as i64) * 3600
        + (dt.minute as i64) * 60
        + (dt.second as i64)
        - (dt.offset_secs as i64)
}

fn datetime_from_epoch_secs(
    kind: crate::object::DateTimeKind,
    epoch_secs: i64,
    offset_secs: i32,
    zone_name: &str,
) -> crate::object::DateTimeVal {
    let local = epoch_secs + (offset_secs as i64);
    let days = local.div_euclid(86400);
    let rem = local.rem_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    crate::object::DateTimeVal {
        kind,
        year,
        month,
        day,
        hour: (rem / 3600) as u8,
        minute: ((rem % 3600) / 60) as u8,
        second: (rem % 60) as u8,
        offset_secs,
        zone_name: zone_name.to_string(),
    }
}

fn current_datetime(
    kind: crate::object::DateTimeKind,
    offset_secs: i32,
    zone_name: &str,
) -> crate::object::DateTimeVal {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    datetime_from_epoch_secs(kind, secs, offset_secs, zone_name)
}

pub fn parse_datetime_with_kind(
    kind: crate::object::DateTimeKind,
    raw: &str,
) -> Result<crate::object::DateTimeVal, String> {
    use crate::object::{DateTimeKind, DateTimeVal};
    let s = raw.trim();
    match kind {
        DateTimeKind::Date => {
            let parts: Vec<&str> = s.split('-').collect();
            if parts.len() != 3 {
                return Err(format!("ValidationError: Invalid date '{}'. Expected YYYY-MM-DD.", s));
            }
            let year: i32 = parts[0].parse().map_err(|_| "ValidationError: Invalid year.".to_string())?;
            let month: u8 = parts[1].parse().map_err(|_| "ValidationError: Invalid month.".to_string())?;
            let day: u8 = parts[2].parse().map_err(|_| "ValidationError: Invalid day.".to_string())?;
            if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
                return Err(format!("ValidationError: Invalid calendar date '{}'.", s));
            }
            Ok(DateTimeVal {
                kind,
                year,
                month,
                day,
                hour: 0,
                minute: 0,
                second: 0,
                offset_secs: 0,
                zone_name: String::new(),
            })
        }
        DateTimeKind::Time => {
            let parts: Vec<&str> = s.split(':').collect();
            if parts.len() < 2 || parts.len() > 3 {
                return Err(format!("ValidationError: Invalid time '{}'. Expected HH:MM:SS.", s));
            }
            let hour: u8 = parts[0].parse().map_err(|_| "ValidationError: Invalid hour.".to_string())?;
            let minute: u8 = parts[1].parse().map_err(|_| "ValidationError: Invalid minute.".to_string())?;
            let second: u8 = parts
                .get(2)
                .map(|p| p.parse())
                .transpose()
                .map_err(|_| "ValidationError: Invalid second.".to_string())?
                .unwrap_or(0);
            if hour > 23 || minute > 59 || second > 59 {
                return Err(format!("ValidationError: Invalid time '{}'.", s));
            }
            Ok(DateTimeVal {
                kind,
                year: 1970,
                month: 1,
                day: 1,
                hour,
                minute,
                second,
                offset_secs: 0,
                zone_name: String::new(),
            })
        }
        DateTimeKind::DateTime | DateTimeKind::Instant | DateTimeKind::ZonedDateTime => {
            let (date_part, rest) = s
                .split_once('T')
                .or_else(|| s.split_once(' '))
                .ok_or_else(|| format!("ValidationError: Invalid dateTime '{}'.", s))?;
            let d = parse_datetime_with_kind(DateTimeKind::Date, date_part)?;
            let mut zone_name = String::new();
            let mut offset_secs = 0i32;
            let time_part = if let Some((main, z)) = rest.split_once('[') {
                zone_name = z.trim_end_matches(']').to_string();
                offset_secs = resolve_zone_offset(&zone_name).unwrap_or(0);
                main
            } else {
                rest
            };
            let clean_time = if let Some(t) = time_part.strip_suffix('Z') {
                t
            } else if let Some(idx) = time_part.rfind('+') {
                offset_secs = resolve_zone_offset(&time_part[idx..]).unwrap_or(offset_secs);
                &time_part[..idx]
            } else if let Some(idx) = time_part.rfind('-') {
                offset_secs = resolve_zone_offset(&time_part[idx..]).unwrap_or(offset_secs);
                &time_part[..idx]
            } else {
                time_part
            };
            let t = parse_datetime_with_kind(DateTimeKind::Time, clean_time)?;
            Ok(DateTimeVal {
                kind,
                year: d.year,
                month: d.month,
                day: d.day,
                hour: t.hour,
                minute: t.minute,
                second: t.second,
                offset_secs,
                zone_name,
            })
        }
        DateTimeKind::Year => {
            let year: i32 = s.parse().map_err(|_| format!("ValidationError: Invalid year '{}'.", s))?;
            Ok(DateTimeVal {
                kind,
                year,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0,
                second: 0,
                offset_secs: 0,
                zone_name: String::new(),
            })
        }
        DateTimeKind::YearMonth => {
            let parts: Vec<&str> = s.split('-').collect();
            if parts.len() != 2 {
                return Err(format!("ValidationError: Invalid yearMonth '{}'. Expected YYYY-MM.", s));
            }
            let year: i32 = parts[0].parse().map_err(|_| "ValidationError: Invalid year.".to_string())?;
            let month: u8 = parts[1].parse().map_err(|_| "ValidationError: Invalid month.".to_string())?;
            if !(1..=12).contains(&month) {
                return Err(format!("ValidationError: Invalid month in '{}'.", s));
            }
            Ok(DateTimeVal {
                kind,
                year,
                month,
                day: 1,
                hour: 0,
                minute: 0,
                second: 0,
                offset_secs: 0,
                zone_name: String::new(),
            })
        }
        DateTimeKind::MonthDay => {
            let parts: Vec<&str> = s.split('-').collect();
            if parts.len() != 2 {
                return Err(format!("ValidationError: Invalid monthDay '{}'. Expected MM-DD.", s));
            }
            let month: u8 = parts[0].parse().map_err(|_| "ValidationError: Invalid month.".to_string())?;
            let day: u8 = parts[1].parse().map_err(|_| "ValidationError: Invalid day.".to_string())?;
            if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
                return Err(format!("ValidationError: Invalid monthDay '{}'.", s));
            }
            Ok(DateTimeVal {
                kind,
                year: 2000,
                month,
                day,
                hour: 0,
                minute: 0,
                second: 0,
                offset_secs: 0,
                zone_name: String::new(),
            })
        }
    }
}

pub fn format_datetime(dt: &crate::object::DateTimeVal, fmt: &str) -> String {
    fmt.replace("yyyy", &format!("{:04}", dt.year))
        .replace("MM", &format!("{:02}", dt.month))
        .replace("dd", &format!("{:02}", dt.day))
        .replace("HH", &format!("{:02}", dt.hour))
        .replace("mm", &format!("{:02}", dt.minute))
        .replace("ss", &format!("{:02}", dt.second))
}

pub fn call_datetime_ns(
    heap: &mut GcHeap,
    kind: crate::object::DateTimeKind,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    use crate::object::{DateTimeKind, DateTimeVal};
    match method {
        "today" | "now" => {
            let (off, zname) = if kind == DateTimeKind::ZonedDateTime {
                let z = args
                    .first()
                    .map(|v| v.display(heap))
                    .unwrap_or_else(|| "UTC".to_string());
                let off = resolve_zone_offset(&z)?;
                (off, z)
            } else {
                (0, String::new())
            };
            let dt = current_datetime(kind, off, &zname);
            let id = heap.alloc(Obj::DateTimeVal(dt));
            Ok(Value::Obj(id))
        }
        "parse" => {
            let raw = args.first().map(|v| v.display(heap)).unwrap_or_default();
            let dt = parse_datetime_with_kind(kind, &raw)?;
            let id = heap.alloc(Obj::DateTimeVal(dt));
            Ok(Value::Obj(id))
        }
        "of" => {
            let dt = match kind {
                DateTimeKind::Date => {
                    if args.len() != 3 {
                        return Err("date.of(year, month, day) expects 3 numbers.".to_string());
                    }
                    DateTimeVal {
                        kind,
                        year: as_i32(args[0])?,
                        month: as_i32(args[1])?.clamp(1, 12) as u8,
                        day: as_i32(args[2])?.clamp(1, 31) as u8,
                        hour: 0,
                        minute: 0,
                        second: 0,
                        offset_secs: 0,
                        zone_name: String::new(),
                    }
                }
                DateTimeKind::Year => {
                    let y = as_i32(*args.first().ok_or("year.of(year) expects 1 number.")?)?;
                    DateTimeVal {
                        kind,
                        year: y,
                        month: 1,
                        day: 1,
                        hour: 0,
                        minute: 0,
                        second: 0,
                        offset_secs: 0,
                        zone_name: String::new(),
                    }
                }
                DateTimeKind::YearMonth => {
                    if args.len() != 2 {
                        return Err("yearMonth.of(year, month) expects 2 numbers.".to_string());
                    }
                    DateTimeVal {
                        kind,
                        year: as_i32(args[0])?,
                        month: as_i32(args[1])?.clamp(1, 12) as u8,
                        day: 1,
                        hour: 0,
                        minute: 0,
                        second: 0,
                        offset_secs: 0,
                        zone_name: String::new(),
                    }
                }
                DateTimeKind::MonthDay => {
                    if args.len() != 2 {
                        return Err("monthDay.of(month, day) expects 2 numbers.".to_string());
                    }
                    DateTimeVal {
                        kind,
                        year: 2000,
                        month: as_i32(args[0])?.clamp(1, 12) as u8,
                        day: as_i32(args[1])?.clamp(1, 31) as u8,
                        hour: 0,
                        minute: 0,
                        second: 0,
                        offset_secs: 0,
                        zone_name: String::new(),
                    }
                }
                _ => return Err("of(...) is not supported on this date/time type.".to_string()),
            };
            let id = heap.alloc(Obj::DateTimeVal(dt));
            Ok(Value::Obj(id))
        }
        _ => Err(format!("Unknown date/time method '{}'.", method)),
    }
}

pub fn parse_big_decimal(raw: &str) -> Result<crate::object::BigDecimalVal, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("ValidationError: Empty bigDecimal string.".to_string());
    }
    let (neg, unsigned) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = s.strip_prefix('+') {
        (false, rest)
    } else {
        (false, s)
    };
    let (int_part, frac_part) = match unsigned.split_once('.') {
        Some((a, b)) => (a, b),
        None => (unsigned, ""),
    };
    if !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
        || (int_part.is_empty() && frac_part.is_empty())
    {
        return Err(format!("ValidationError: Invalid bigDecimal '{}'.", raw));
    }
    let combined = format!("{}{}", int_part, frac_part);
    let mut coeff: i128 = combined
        .parse()
        .map_err(|_| format!("ValidationError: bigDecimal overflow for '{}'.", raw))?;
    if neg {
        coeff = -coeff;
    }
    Ok(crate::object::BigDecimalVal {
        coeff,
        scale: frac_part.len() as u32,
    })
}

fn align_big_decimals(
    a: &crate::object::BigDecimalVal,
    b: &crate::object::BigDecimalVal,
) -> (i128, i128, u32) {
    let scale = a.scale.max(b.scale);
    let ac = a.coeff.saturating_mul(10i128.pow(scale - a.scale));
    let bc = b.coeff.saturating_mul(10i128.pow(scale - b.scale));
    (ac, bc, scale)
}

pub fn big_decimal_add(
    a: &crate::object::BigDecimalVal,
    b: &crate::object::BigDecimalVal,
) -> crate::object::BigDecimalVal {
    let (ac, bc, scale) = align_big_decimals(a, b);
    crate::object::BigDecimalVal {
        coeff: ac.saturating_add(bc),
        scale,
    }
}

pub fn big_decimal_sub(
    a: &crate::object::BigDecimalVal,
    b: &crate::object::BigDecimalVal,
) -> crate::object::BigDecimalVal {
    let (ac, bc, scale) = align_big_decimals(a, b);
    crate::object::BigDecimalVal {
        coeff: ac.saturating_sub(bc),
        scale,
    }
}

pub fn big_decimal_mul(
    a: &crate::object::BigDecimalVal,
    b: &crate::object::BigDecimalVal,
) -> crate::object::BigDecimalVal {
    crate::object::BigDecimalVal {
        coeff: a.coeff.saturating_mul(b.coeff),
        scale: a.scale + b.scale,
    }
}

pub fn big_decimal_div(
    a: &crate::object::BigDecimalVal,
    b: &crate::object::BigDecimalVal,
) -> Result<crate::object::BigDecimalVal, String> {
    if b.coeff == 0 {
        return Err("Division by zero in bigDecimal.".to_string());
    }
    let target_scale = a.scale.max(b.scale).max(6);
    let shift = target_scale + b.scale - a.scale;
    let scaled_a = a.coeff.saturating_mul(10i128.pow(shift));
    Ok(crate::object::BigDecimalVal {
        coeff: scaled_a / b.coeff,
        scale: target_scale,
    })
}

pub fn big_decimal_cmp(
    a: &crate::object::BigDecimalVal,
    b: &crate::object::BigDecimalVal,
) -> std::cmp::Ordering {
    let (ac, bc, _) = align_big_decimals(a, b);
    ac.cmp(&bc)
}

pub fn call_big_decimal_ns(
    heap: &mut GcHeap,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    match method {
        "of" | "parse" => {
            let s = args
                .first()
                .ok_or("bigDecimal.of(value) expects 1 input.")?
                .display(heap);
            let bd = parse_big_decimal(&s)?;
            let id = heap.alloc(Obj::BigDecimal(bd));
            Ok(Value::Obj(id))
        }
        "zero" => {
            let id = heap.alloc(Obj::BigDecimal(crate::object::BigDecimalVal {
                coeff: 0,
                scale: 0,
            }));
            Ok(Value::Obj(id))
        }
        _ => Err(format!("Unknown bigDecimal method '{}'.", method)),
    }
}

pub fn call_big_decimal_method(
    heap: &mut GcHeap,
    bd: &crate::object::BigDecimalVal,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    match method {
        "toText" => Ok(heap.alloc_string(bd.to_string_exact())),
        "round" => {
            let target_scale = match args.first() {
                Some(Value::Int(s)) if *s >= 0 => *s as u32,
                _ => return Err("bigDecimal.round(scale, [mode]) expects a non-negative scale.".to_string()),
            };
            let mode = args
                .get(1)
                .map(|v| v.display(heap))
                .unwrap_or_else(|| "halfUp".to_string());
            if target_scale >= bd.scale {
                let mult = 10i128.pow(target_scale - bd.scale);
                let out = crate::object::BigDecimalVal {
                    coeff: bd.coeff.saturating_mul(mult),
                    scale: target_scale,
                };
                let id = heap.alloc(Obj::BigDecimal(out));
                return Ok(Value::Obj(id));
            }
            let diff = bd.scale - target_scale;
            let div = 10i128.pow(diff);
            let q = bd.coeff / div;
            let r = (bd.coeff % div).abs();
            let sign = if bd.coeff < 0 { -1 } else { 1 };
            let adj = match mode.as_str() {
                "down" => 0,
                "up" => if r > 0 { sign } else { 0 },
                _ => if r * 2 >= div { sign } else { 0 },
            };
            let out = crate::object::BigDecimalVal {
                coeff: q + adj,
                scale: target_scale,
            };
            let id = heap.alloc(Obj::BigDecimal(out));
            Ok(Value::Obj(id))
        }
        _ => Err(format!("Unknown bigDecimal method '{}'.", method)),
    }
}

pub fn call_encode(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    let s = args
        .first()
        .map(|v| v.display(heap))
        .ok_or_else(|| format!("encode.{}(text) expects 1 input.", method))?;
    match method {
        "base64" => Ok(heap.alloc_string(crate::auth::base64_encode(s.as_bytes(), false))),
        "fromBase64" => {
            let bytes = crate::auth::base64url_decode(&s)?;
            let out = String::from_utf8(bytes)
                .map_err(|_| "encode.fromBase64 decoded bytes are not valid UTF-8.".to_string())?;
            Ok(heap.alloc_string(out))
        }
        "url" => {
            let mut out = String::with_capacity(s.len());
            for b in s.as_bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    out.push(*b as char);
                } else {
                    out.push_str(&format!("%{:02X}", b));
                }
            }
            Ok(heap.alloc_string(out))
        }
        "fromUrl" => Ok(heap.alloc_string(crate::http_runtime::url_decode(&s))),
        "hex" => {
            let mut out = String::with_capacity(s.len() * 2);
            for b in s.as_bytes() {
                out.push_str(&format!("{:02x}", b));
            }
            Ok(heap.alloc_string(out))
        }
        _ => Err(format!("Unknown encode method '{}'.", method)),
    }
}

pub fn call_hash(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    let to_hex = |bytes: &[u8]| -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            s.push_str(&format!("{:02x}", b));
        }
        s
    };
    match method {
        "sha256" => {
            let s = args.first().map(|v| v.display(heap)).unwrap_or_default();
            let digest = crate::auth::sha256(s.as_bytes());
            Ok(heap.alloc_string(to_hex(&digest)))
        }
        "hmacSha256" => {
            if args.len() != 2 {
                return Err("hash.hmacSha256(key, message) expects 2 inputs.".to_string());
            }
            let key = args[0].display(heap);
            let msg = args[1].display(heap);
            let sig = crate::auth::hmac_sha256(key.as_bytes(), msg.as_bytes());
            Ok(heap.alloc_string(to_hex(&sig)))
        }
        _ => Err(format!("Unknown hash method '{}'.", method)),
    }
}

fn check_safe_path(p: &str) -> Result<(), String> {
    if p.contains("..") || p.contains('\0') {
        return Err(format!("AccessError: Unsafe file path '{}'.", p));
    }
    Ok(())
}

pub fn call_file(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    use std::io::Write;
    let p = args
        .first()
        .map(|v| v.display(heap))
        .ok_or_else(|| format!("file.{}(path, ...) expects a file path.", method))?;
    check_safe_path(&p)?;
    match method {
        "read" => {
            let content = std::fs::read_to_string(&p)
                .map_err(|e| format!("Could not read file '{}': {}", p, e))?;
            Ok(heap.alloc_string(content))
        }
        "write" => {
            let content = args.get(1).map(|v| v.display(heap)).unwrap_or_default();
            std::fs::write(&p, content.as_bytes())
                .map_err(|e| format!("Could not write file '{}': {}", p, e))?;
            Ok(Value::Bool(true))
        }
        "append" => {
            let content = args.get(1).map(|v| v.display(heap)).unwrap_or_default();
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&p)
                .map_err(|e| format!("Could not open file '{}' for append: {}", p, e))?;
            f.write_all(content.as_bytes())
                .map_err(|e| format!("Could not append to file '{}': {}", p, e))?;
            Ok(Value::Bool(true))
        }
        "exists" => Ok(Value::Bool(std::path::Path::new(&p).exists())),
        "delete" => {
            std::fs::remove_file(&p)
                .map_err(|e| format!("Could not delete file '{}': {}", p, e))?;
            Ok(Value::Bool(true))
        }
        _ => Err(format!("Unknown file method '{}'.", method)),
    }
}

pub fn call_path(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "join" => {
            if args.len() < 2 {
                return Err("path.join(a, b) expects 2 path segments.".to_string());
            }
            let a = args[0].display(heap);
            let b = args[1].display(heap);
            check_safe_path(&a)?;
            check_safe_path(&b)?;
            let joined = std::path::Path::new(&a).join(&b);
            Ok(heap.alloc_string(joined.to_string_lossy().replace('\\', "/")))
        }
        _ => Err(format!("Unknown path method '{}'.", method)),
    }
}

pub fn get_datetime_prop(
    heap: &mut GcHeap,
    dt: &crate::object::DateTimeVal,
    prop: &str,
) -> Result<Value, String> {
    match prop {
        "year" => Ok(Value::Int(dt.year as i64)),
        "month" => Ok(Value::Int(dt.month as i64)),
        "day" => Ok(Value::Int(dt.day as i64)),
        "hour" => Ok(Value::Int(dt.hour as i64)),
        "minute" => Ok(Value::Int(dt.minute as i64)),
        "second" => Ok(Value::Int(dt.second as i64)),
        "dayOfWeek" => {
            let days = days_from_civil(dt.year, dt.month, dt.day);
            let names = [
                "SUNDAY",
                "MONDAY",
                "TUESDAY",
                "WEDNESDAY",
                "THURSDAY",
                "FRIDAY",
                "SATURDAY",
            ];
            let idx = (days + 4).rem_euclid(7) as usize;
            Ok(heap.alloc_string(names[idx]))
        }
        _ => Err(format!("Date/time value has no property '{}'.", prop)),
    }
}

pub fn call_datetime_method(
    heap: &mut GcHeap,
    dt: &crate::object::DateTimeVal,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    use crate::object::DateTimeKind;
    match method {
        "toText" => Ok(heap.alloc_string(dt.to_iso())),
        "format" => {
            let fmt = args
                .first()
                .map(|v| v.display(heap))
                .unwrap_or_else(|| "yyyy-MM-dd".to_string());
            Ok(heap.alloc_string(format_datetime(dt, &fmt)))
        }
        "addDays" => {
            let n = as_i32(*args.first().ok_or("addDays(n) expects 1 number.")?)? as i64;
            let epoch = datetime_to_epoch_secs(dt) + n * 86400;
            let out = datetime_from_epoch_secs(dt.kind, epoch, dt.offset_secs, &dt.zone_name);
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        "addHours" => {
            let n = as_i32(*args.first().ok_or("addHours(n) expects 1 number.")?)? as i64;
            let epoch = datetime_to_epoch_secs(dt) + n * 3600;
            let out = datetime_from_epoch_secs(dt.kind, epoch, dt.offset_secs, &dt.zone_name);
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        "addMinutes" => {
            let n = as_i32(*args.first().ok_or("addMinutes(n) expects 1 number.")?)? as i64;
            let epoch = datetime_to_epoch_secs(dt) + n * 60;
            let out = datetime_from_epoch_secs(dt.kind, epoch, dt.offset_secs, &dt.zone_name);
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        "addMonths" => {
            let n = as_i32(*args.first().ok_or("addMonths(n) expects 1 number.")?)?;
            let total_months = dt.year * 12 + (dt.month as i32 - 1) + n;
            let new_year = total_months.div_euclid(12);
            let new_month = (total_months.rem_euclid(12) + 1) as u8;
            let new_day = dt.day.min(days_in_month(new_year, new_month));
            let mut out = dt.clone();
            out.year = new_year;
            out.month = new_month;
            out.day = new_day;
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        "addYears" => {
            let n = as_i32(*args.first().ok_or("addYears(n) expects 1 number.")?)?;
            let new_year = dt.year + n;
            let new_day = dt.day.min(days_in_month(new_year, dt.month));
            let mut out = dt.clone();
            out.year = new_year;
            out.day = new_day;
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        "isBefore" | "isAfter" | "diffDays" => {
            let other = match args.first() {
                Some(Value::Obj(oid)) => match heap.get(*oid) {
                    Some(Obj::DateTimeVal(odt)) => odt.clone(),
                    _ => return Err(format!("{}(other) expects a date/time value.", method)),
                },
                _ => return Err(format!("{}(other) expects a date/time value.", method)),
            };
            let a = datetime_to_epoch_secs(dt);
            let b = datetime_to_epoch_secs(&other);
            match method {
                "isBefore" => Ok(Value::Bool(a < b)),
                "isAfter" => Ok(Value::Bool(a > b)),
                _ => Ok(Value::Int((a - b) / 86400)),
            }
        }
        "toZone" => {
            let z = args.first().map(|v| v.display(heap)).unwrap_or_else(|| "UTC".to_string());
            let off = resolve_zone_offset(&z)?;
            let epoch = datetime_to_epoch_secs(dt);
            let out = datetime_from_epoch_secs(DateTimeKind::ZonedDateTime, epoch, off, &z);
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        "toDate" => {
            let mut out = dt.clone();
            out.kind = DateTimeKind::Date;
            out.hour = 0;
            out.minute = 0;
            out.second = 0;
            out.offset_secs = 0;
            out.zone_name.clear();
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        "toTime" => {
            let mut out = dt.clone();
            out.kind = DateTimeKind::Time;
            out.year = 1970;
            out.month = 1;
            out.day = 1;
            out.offset_secs = 0;
            out.zone_name.clear();
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        "toInstant" => {
            let epoch = datetime_to_epoch_secs(dt);
            let out = datetime_from_epoch_secs(DateTimeKind::Instant, epoch, 0, "");
            let id = heap.alloc(Obj::DateTimeVal(out));
            Ok(Value::Obj(id))
        }
        _ => Err(format!("Unknown date/time method '{}'.", method)),
    }
}

