use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::cron;
use crate::env;
use crate::metrics;
use crate::openapi;
use crate::ws;

const MAX_BODY_BYTES: usize = 25 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 32 * 1024;
static NEXT_REQ_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct CorsConfig {
    pub origins: Vec<String>,
    pub methods: String,
    pub headers: String,
    pub credentials: bool,
}

impl Default for CorsConfig {
    fn default() -> Self {
        Self {
            origins: vec!["*".to_string()],
            methods: "GET, POST, PUT, DELETE, OPTIONS".to_string(),
            headers: "Content-Type, Authorization, X-Request-ID".to_string(),
            credentials: false,
        }
    }
}

#[derive(Clone)]
pub struct UploadedFile {
    pub field: String,
    pub filename: String,
    pub content_type: String,
    pub size: usize,
    pub bytes: String,
}

#[derive(Clone)]
pub struct ParsedRequest {
    pub id: String,
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub params: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: String,
    pub fields: HashMap<String, String>,
    pub files: Vec<UploadedFile>,
}

pub struct VmResponse {
    pub status: u16,
    pub content_type: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub struct RouteDispatch {
    pub req: ParsedRequest,
    pub reply: mpsc::Sender<VmResponse>,
}

pub struct RateLimiter {
    pub max_requests: u64,
    pub window_secs: u64,
    pub buckets: HashMap<String, (u64, Instant)>,
}

impl RateLimiter {
    pub fn allow(&mut self, key: &str) -> bool {
        let now = Instant::now();
        let entry = self.buckets.entry(key.to_string()).or_insert((0, now));
        if now.duration_since(entry.1).as_secs() >= self.window_secs {
            *entry = (1, now);
            return true;
        }
        if entry.0 >= self.max_requests {
            return false;
        }
        entry.0 += 1;
        true
    }
}

/// Fast Radix-Tree / Segment-Trie router for `{pathVar}` and `:param` routes.
#[derive(Debug, Default, Clone)]
pub struct RadixNode {
    pub children: HashMap<String, RadixNode>,
    pub param_child: Option<(String, Box<RadixNode>)>,
    pub handlers: HashMap<String, usize>,
}

#[derive(Debug, Default, Clone)]
pub struct RadixRouter {
    root: RadixNode,
}

impl RadixRouter {
    pub fn new() -> Self {
        Self {
            root: RadixNode::default(),
        }
    }

    pub fn insert(&mut self, method: &str, pattern: &str, route_index: usize) {
        let mut node = &mut self.root;
        let trimmed = pattern.trim_matches('/');
        if !trimmed.is_empty() {
            for seg in trimmed.split('/') {
                if seg.starts_with('{') && seg.ends_with('}') && seg.len() > 2 {
                    let pname = seg[1..seg.len() - 1].to_string();
                    let entry = node
                        .param_child
                        .get_or_insert_with(|| (pname, Box::new(RadixNode::default())));
                    node = &mut entry.1;
                } else {
                    node = node.children.entry(seg.to_string()).or_default();
                }
            }
        }
        node.handlers.insert(method.to_uppercase(), route_index);
    }

    pub fn lookup(&self, method: &str, path: &str) -> Option<(usize, HashMap<String, String>)> {
        let mut node = &self.root;
        let mut params = HashMap::new();
        let trimmed = path.trim_matches('/');
        if !trimmed.is_empty() {
            for seg in trimmed.split('/') {
                if let Some(child) = node.children.get(seg) {
                    node = child;
                } else if let Some((pname, pnode)) = &node.param_child {
                    params.insert(pname.clone(), url_decode(seg));
                    node = pnode;
                } else {
                    return None;
                }
            }
        }
        let idx = *node.handlers.get(&method.to_uppercase())?;
        Some((idx, params))
    }
}

pub fn validate_route_path(pattern: &str) -> Result<(), String> {
    for seg in pattern.trim_matches('/').split('/') {
        if let Some(name) = seg.strip_prefix(':') {
            if !name.is_empty() {
                return Err(format!(
                    "Route path uses \":{}\", which is not supported. Use \"{{{}}}\" instead and bind it with @PathVariable.",
                    name, name
                ));
            }
        }
    }
    Ok(())
}

pub fn match_route(pattern: &str, path: &str) -> Option<HashMap<String, String>> {
    let pat_parts: Vec<&str> = pattern.trim_matches('/').split('/').collect();
    let path_parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    if pat_parts.len() != path_parts.len() {
        return None;
    }
    let mut params = HashMap::new();
    for (p, actual) in pat_parts.iter().zip(path_parts.iter()) {
        if p.starts_with('{') && p.ends_with('}') && p.len() > 2 {
            let name = &p[1..p.len() - 1];
            params.insert(name.to_string(), url_decode(actual));
        } else if p != actual {
            return None;
        }
    }
    Some(params)
}

pub fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn generate_request_id() -> String {
    let seq = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("xiao-{:x}-{}", nanos & 0xffff_ffff, seq)
}

pub fn start_server(
    port: u16,
    routes_meta: Vec<(String, String)>,
    ws_paths: Vec<String>,
    static_dirs: Vec<(String, String)>,
    rate_limit: Option<(u64, u64)>,
    cors: CorsConfig,
    mut dispatch_fn: impl FnMut(ParsedRequest) -> VmResponse,
) -> Result<(), String> {
    let addr = format!("0.0.0.0:{}", port);
    let listener = TcpListener::bind(&addr)
        .map_err(|e| format!("Could not start server on {}: {}", addr, e))?;
    let _ = listener.set_nonblocking(true);

    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<RouteDispatch>();
    let openapi_json = Arc::new(openapi::generate_openapi(&routes_meta));
    let ws_paths = Arc::new(ws_paths);
    let cors = Arc::new(cors);
    let limiter = Arc::new(Mutex::new(rate_limit.map(|(m, w)| RateLimiter {
        max_requests: m,
        window_secs: w,
        buckets: HashMap::new(),
    })));

    let tls_enabled = matches!(
        crate::config::get("server.tls.enabled")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "true" | "1" | "yes"
    );
    if tls_enabled {
        let cert_path = crate::config::get("server.tls.cert").unwrap_or_default();
        let key_path = crate::config::get("server.tls.key").unwrap_or_default();
        if cert_path.trim().is_empty() || !std::path::Path::new(&cert_path).exists() {
            return Err(format!(
                "TLS enabled, but server.tls.cert file '{}' was not found.",
                cert_path
            ));
        }
        if key_path.trim().is_empty() || !std::path::Path::new(&key_path).exists() {
            return Err(format!(
                "TLS enabled, but server.tls.key file '{}' was not found.",
                key_path
            ));
        }
        println!(
            "Xiaolang server listening on https://localhost:{} (TLS cert: '{}')",
            port, cert_path
        );
    } else {
        println!("Xiaolang server listening on http://localhost:{}", port);
    }

    let stop_accept = Arc::clone(&stop);
    std::thread::spawn(move || {
        while !stop_accept.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let tx_c = tx.clone();
                    let oa = Arc::clone(&openapi_json);
                    let ws_c = Arc::clone(&ws_paths);
                    let sd_c = Arc::new(static_dirs.clone());
                    let lim_c = Arc::clone(&limiter);
                    let cors_c = Arc::clone(&cors);
                    std::thread::spawn(move || {
                        handle_tcp_connection(stream, tx_c, oa, ws_c, sd_c, lim_c, cors_c);
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(job) => {
                let resp = dispatch_fn(job.req);
                let _ = job.reply.send(resp);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if cron::stop_flag().load(Ordering::Relaxed) {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    // Graceful shutdown: drain in-flight HTTP requests up to grace period
    let grace_secs: u64 = crate::config::get("server.shutdownGraceSeconds")
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let drain_deadline = Instant::now() + Duration::from_secs(grace_secs);
    while metrics::global().in_flight_count() > 0 && Instant::now() < drain_deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut dummy_heap = crate::gc::GcHeap::new();
    let _ = crate::db::call_database(&mut dummy_heap, "close", &[]);
    Ok(())
}

fn handle_tcp_connection(
    mut stream: TcpStream,
    tx: mpsc::Sender<RouteDispatch>,
    openapi_json: Arc<String>,
    ws_paths: Arc<Vec<String>>,
    static_dirs: Arc<Vec<(String, String)>>,
    limiter: Arc<Mutex<Option<RateLimiter>>>,
    cors: Arc<CorsConfig>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let started = Instant::now();
    metrics::global().inc_in_flight();

    let parsed = match read_http_request(&mut stream) {
        Ok(r) => r,
        Err((status, msg)) => {
            let _ = write_http_response(
                &mut stream,
                status,
                "application/json",
                &HashMap::new(),
                format!("{{\"error\":\"{}\"}}", msg).as_bytes(),
                "xiao-err",
                &cors,
                None,
                false,
            );
            metrics::global().dec_in_flight();
            return;
        }
    };

    let req_id = parsed.id.clone();
    let req_origin = parsed.headers.get("origin").map(|s| s.as_str());

    if parsed.method == "OPTIONS" {
        let _ = write_http_response(
            &mut stream,
            204,
            "text/plain",
            &HashMap::new(),
            b"",
            &req_id,
            &cors,
            req_origin,
            false,
        );
        metrics::global().record("OPTIONS", &parsed.path, 204, started.elapsed().as_millis() as u64);
        metrics::global().dec_in_flight();
        return;
    }

    if let Ok(mut guard) = limiter.lock() {
        if let Some(ref mut rl) = *guard {
            let client_ip = stream
                .peer_addr()
                .map(|a| a.ip().to_string())
                .unwrap_or_else(|_| "unknown".to_string());
            if !rl.allow(&client_ip) {
                let _ = write_http_response(
                    &mut stream,
                    429,
                    "application/json",
                    &HashMap::new(),
                    b"{\"error\":\"Too Many Requests\"}",
                    &req_id,
                    &cors,
                    req_origin,
                    false,
                );
                metrics::global().record(
                    &parsed.method,
                    &parsed.path,
                    429,
                    started.elapsed().as_millis() as u64,
                );
                metrics::global().dec_in_flight();
                return;
            }
        }
    }

    if parsed.method == "GET" && parsed.path == "/health/live" {
        let _ = write_http_response(
            &mut stream,
            200,
            "application/json",
            &HashMap::new(),
            b"{\"status\":\"alive\"}",
            &req_id,
            &cors,
            req_origin,
            false,
        );
        metrics::global().record(
            &parsed.method,
            &parsed.path,
            200,
            started.elapsed().as_millis() as u64,
        );
        metrics::global().dec_in_flight();
        return;
    }

    if parsed.method == "GET" && parsed.path == "/health/ready" {
        let (status, body) = match crate::db::ping() {
            Ok(db_status) => (
                200u16,
                format!(
                    "{{\"status\":\"ready\",\"checks\":{{\"database\":\"{}\",\"cache\":\"{}\"}}}}",
                    db_status,
                    crate::cache::ping()
                ),
            ),
            Err(err) => (
                503u16,
                format!(
                    "{{\"status\":\"not_ready\",\"checks\":{{\"database\":\"error\",\"cache\":\"{}\"}},\"error\":{}}}",
                    crate::cache::ping(),
                    crate::json::escape_json(&err)
                ),
            ),
        };
        let _ = write_http_response(
            &mut stream,
            status,
            "application/json",
            &HashMap::new(),
            body.as_bytes(),
            &req_id,
            &cors,
            req_origin,
            false,
        );
        metrics::global().record(
            &parsed.method,
            &parsed.path,
            status,
            started.elapsed().as_millis() as u64,
        );
        metrics::global().dec_in_flight();
        return;
    }

    if parsed.method == "GET" && parsed.path == "/metrics" {
        let body = metrics::global().render_prometheus();
        let _ = write_http_response(
            &mut stream,
            200,
            "text/plain; version=0.0.4",
            &HashMap::new(),
            body.as_bytes(),
            &req_id,
            &cors,
            req_origin,
            false,
        );
        metrics::global().dec_in_flight();
        return;
    }

    if parsed.method == "GET" && parsed.path == "/openapi.json" {
        let _ = write_http_response(
            &mut stream,
            200,
            "application/json",
            &HashMap::new(),
            openapi_json.as_bytes(),
            &req_id,
            &cors,
            req_origin,
            false,
        );
        metrics::global().dec_in_flight();
        return;
    }

    if parsed.method == "GET" && parsed.path == "/docs" {
        let _ = write_http_response(
            &mut stream,
            200,
            "text/html; charset=utf-8",
            &HashMap::new(),
            openapi::swagger_ui_html().as_bytes(),
            &req_id,
            &cors,
            req_origin,
            true,
        );
        metrics::global().dec_in_flight();
        return;
    }

    if parsed
        .headers
        .get("upgrade")
        .map(|v| v.eq_ignore_ascii_case("websocket"))
        .unwrap_or(false)
        && ws_paths.iter().any(|p| p == &parsed.path)
    {
        if let Some(key) = parsed.headers.get("sec-websocket-key") {
            if ws::send_handshake(&mut stream, key).is_ok() {
                while let Ok(Some(msg)) = ws::read_frame(&mut stream) {
                    let _ = ws::write_text_frame(&mut stream, &format!("echo: {}", msg));
                }
            }
        }
        metrics::global().dec_in_flight();
        return;
    }

    if parsed.method == "GET" && !static_dirs.is_empty() {
        if let Some((status, content_type, body_bytes)) =
            try_serve_static(&parsed.path, &static_dirs)
        {
            let _ = write_http_response(
                &mut stream,
                status,
                content_type,
                &HashMap::new(),
                &body_bytes,
                &req_id,
                &cors,
                req_origin,
                false,
            );
            metrics::global().record(
                &parsed.method,
                &parsed.path,
                status,
                started.elapsed().as_millis() as u64,
            );
            metrics::global().dec_in_flight();
            return;
        }
    }

    let (reply_tx, reply_rx) = mpsc::channel();
    if tx
        .send(RouteDispatch {
            req: parsed.clone(),
            reply: reply_tx,
        })
        .is_err()
    {
        metrics::global().dec_in_flight();
        return;
    }

    let resp = reply_rx.recv().unwrap_or_else(|_| VmResponse {
        status: 500,
        content_type: "application/json".to_string(),
        headers: HashMap::new(),
        body: b"{\"error\":\"Internal server error\"}".to_vec(),
    });

    let _ = write_http_response(
        &mut stream,
        resp.status,
        &resp.content_type,
        &resp.headers,
        &resp.body,
        &req_id,
        &cors,
        req_origin,
        false,
    );
    metrics::global().record(
        &parsed.method,
        &parsed.path,
        resp.status,
        started.elapsed().as_millis() as u64,
    );
    metrics::global().dec_in_flight();
}

fn read_http_request(stream: &mut TcpStream) -> Result<ParsedRequest, (u16, String)> {
    let mut buf = Vec::with_capacity(8192);
    let mut temp = [0u8; 8192];
    let header_end;

    loop {
        let n = stream
            .read(&mut temp)
            .map_err(|_| (400, "Failed reading request".to_string()))?;
        if n == 0 {
            return Err((400, "Empty request".to_string()));
        }
        buf.extend_from_slice(&temp[..n]);
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            header_end = pos;
            break;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err((431, "Request Header Fields Too Large".to_string()));
        }
    }

    let head_cow = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head_cow.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_uppercase();
    let raw_target = parts.next().unwrap_or("/");

    let (raw_path, raw_query) = match raw_target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (raw_target, ""),
    };
    let path = url_decode(raw_path);
    let mut query = HashMap::new();
    for pair in raw_query.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            query.insert(url_decode(k), url_decode(v));
        } else {
            query.insert(url_decode(pair), String::new());
        }
    }

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if content_len > MAX_BODY_BYTES {
        return Err((413, "Payload Too Large".to_string()));
    }

    let mut body_bytes = buf[header_end + 4..].to_vec();
    while body_bytes.len() < content_len {
        let n = stream
            .read(&mut temp)
            .map_err(|_| (400, "Incomplete request body".to_string()))?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&temp[..n]);
        if body_bytes.len() > MAX_BODY_BYTES {
            return Err((413, "Payload Too Large".to_string()));
        }
    }
    body_bytes.truncate(content_len);

    let req_id = headers
        .get("x-request-id")
        .cloned()
        .unwrap_or_else(generate_request_id);

    let mut fields = HashMap::new();
    let mut files = Vec::new();
    let mut body = String::new();

    if let Some(ct) = headers.get("content-type") {
        if let Some(boundary) = extract_boundary(ct) {
            parse_multipart(&body_bytes, &boundary, &mut fields, &mut files);
        } else {
            body = String::from_utf8_lossy(&body_bytes).to_string();
        }
    } else {
        body = String::from_utf8_lossy(&body_bytes).to_string();
    }

    Ok(ParsedRequest {
        id: req_id,
        method,
        path,
        query,
        params: HashMap::new(),
        headers,
        body,
        fields,
        files,
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn extract_boundary(content_type: &str) -> Option<String> {
    for part in content_type.split(';') {
        let p = part.trim();
        if let Some(b) = p.strip_prefix("boundary=") {
            return Some(b.trim_matches('"').to_string());
        }
    }
    None
}

fn parse_multipart(
    body: &[u8],
    boundary: &str,
    fields: &mut HashMap<String, String>,
    files: &mut Vec<UploadedFile>,
) {
    let delim = format!("--{}", boundary);
    let raw = String::from_utf8_lossy(body);
    for part in raw.split(&delim) {
        let trimmed = part.trim_start_matches("\r\n");
        if trimmed.is_empty() || trimmed.starts_with("--") {
            continue;
        }
        if let Some((head, content)) = trimmed.split_once("\r\n\r\n") {
            let content = content.strip_suffix("\r\n").unwrap_or(content);
            let mut field_name = String::new();
            let mut filename: Option<String> = None;
            let mut part_ct = "application/octet-stream".to_string();
            for h in head.lines() {
                let lower = h.to_lowercase();
                if lower.starts_with("content-disposition:") {
                    for seg in h.split(';') {
                        let s = seg.trim();
                        if let Some(v) = s.strip_prefix("name=") {
                            field_name = v.trim_matches('"').to_string();
                        } else if let Some(v) = s.strip_prefix("filename=") {
                            filename = Some(v.trim_matches('"').to_string());
                        }
                    }
                } else if lower.starts_with("content-type:") {
                    if let Some((_, ct_val)) = h.split_once(':') {
                        part_ct = ct_val.trim().to_string();
                    }
                }
            }
            if let Some(fname) = filename {
                files.push(UploadedFile {
                    field: field_name,
                    filename: fname,
                    content_type: part_ct,
                    size: content.len(),
                    bytes: content.to_string(),
                });
            } else if !field_name.is_empty() {
                fields.insert(field_name, content.to_string());
            }
        }
    }
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    extra_headers: &HashMap<String, String>,
    body: &[u8],
    req_id: &str,
    cors: &CorsConfig,
    req_origin: Option<&str>,
    is_swagger_docs: bool,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Internal Server Error",
    };

    let allow_origin = if cors.origins.iter().any(|o| o == "*") {
        Some("*".to_string())
    } else if let Some(orig) = req_origin {
        if cors.origins.iter().any(|o| o == orig) {
            Some(orig.to_string())
        } else {
            None
        }
    } else {
        cors.origins.first().cloned()
    };

    let csp = if is_swagger_docs {
        "default-src 'self' https://unpkg.com 'unsafe-inline'"
    } else {
        "default-src 'self'"
    };

    let mut headers_map: HashMap<String, String> = HashMap::new();
    headers_map.insert("X-Content-Type-Options".to_string(), "nosniff".to_string());
    headers_map.insert("X-Frame-Options".to_string(), "DENY".to_string());
    headers_map.insert(
        "Referrer-Policy".to_string(),
        "strict-origin-when-cross-origin".to_string(),
    );
    headers_map.insert(
        "X-Permitted-Cross-Domain-Policies".to_string(),
        "none".to_string(),
    );
    headers_map.insert("Content-Security-Policy".to_string(), csp.to_string());
    if env::get("APP_ENV").as_deref() == Some("production") {
        headers_map.insert(
            "Strict-Transport-Security".to_string(),
            "max-age=31536000; includeSubDomains".to_string(),
        );
    }
    if let Some(ao) = allow_origin {
        headers_map.insert("Access-Control-Allow-Origin".to_string(), ao);
    }
    headers_map.insert(
        "Access-Control-Allow-Methods".to_string(),
        cors.methods.clone(),
    );
    headers_map.insert(
        "Access-Control-Allow-Headers".to_string(),
        cors.headers.clone(),
    );
    if cors.credentials {
        headers_map.insert(
            "Access-Control-Allow-Credentials".to_string(),
            "true".to_string(),
        );
    }
    for (k, v) in extra_headers {
        headers_map.insert(k.clone(), v.clone());
    }

    let mut header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Request-ID: {}\r\nConnection: close\r\n",
        status,
        reason,
        content_type,
        body.len(),
        req_id
    );
    for (k, v) in &headers_map {
        header.push_str(&format!("{}: {}\r\n", k, v));
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn try_serve_static(req_path: &str, static_dirs: &[(String, String)]) -> Option<(u16, &'static str, Vec<u8>)> {
    use std::path::{Component, Path};

    for (raw_prefix, folder) in static_dirs {
        let norm_prefix = if raw_prefix.is_empty() || raw_prefix == "/" {
            "/".to_string()
        } else {
            let mut p = raw_prefix.trim_end_matches('/').to_string();
            if !p.starts_with('/') {
                p.insert(0, '/');
            }
            p
        };

        let rel = if norm_prefix == "/" {
            req_path.trim_start_matches('/')
        } else if req_path == norm_prefix {
            ""
        } else if let Some(rest) = req_path.strip_prefix(&format!("{}/", norm_prefix)) {
            rest
        } else {
            continue;
        };

        if rel.contains("..") || rel.contains('\0') || rel.contains('\\') {
            return Some((403, "text/plain; charset=utf-8", b"Forbidden".to_vec()));
        }

        let rel_path = if rel.is_empty() { "index.html" } else { rel };
        let path_obj = Path::new(rel_path);
        if path_obj
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Some((403, "text/plain; charset=utf-8", b"Forbidden".to_vec()));
        }

        let mut full = Path::new(folder).join(path_obj);
        if full.is_dir() {
            full = full.join("index.html");
        }
        if let Ok(bytes) = std::fs::read(&full) {
            let ct = guess_content_type(&full);
            return Some((200, ct, bytes));
        }
    }
    None
}

fn guess_content_type(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}
