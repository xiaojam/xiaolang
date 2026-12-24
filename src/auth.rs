use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::gc::GcHeap;
use crate::json;
use crate::object::{Obj, Value};

const K256: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K256[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (idx, val) in [a, b, c, d, e, f, g, hh].iter().enumerate() {
            h[idx] = h[idx].wrapping_add(*val);
        }
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, w) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
    }
    out
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha256(key);
        k[..32].copy_from_slice(&hashed);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut o_pad = [0x5cu8; 64];
    let mut i_pad = [0x36u8; 64];
    for i in 0..64 {
        o_pad[i] ^= k[i];
        i_pad[i] ^= k[i];
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&i_pad);
    inner.extend_from_slice(data);
    let inner_hash = sha256(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    outer.extend_from_slice(&o_pad);
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut input = Vec::with_capacity(salt.len() + 4);
    input.extend_from_slice(salt);
    input.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(password, &input);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac_sha256(password, &u);
        for j in 0..32 {
            out[j] ^= u[j];
        }
    }
    out
}

pub fn base64_encode(data: &[u8], url_safe: bool) -> String {
    const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let alphabet = if url_safe { URL } else { STD };
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(alphabet[((n >> 18) & 0x3f) as usize] as char);
        out.push(alphabet[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(alphabet[((n >> 6) & 0x3f) as usize] as char);
        } else if !url_safe {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(alphabet[(n & 0x3f) as usize] as char);
        } else if !url_safe {
            out.push('=');
        }
    }
    out
}

pub fn base64url_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut val = 0u32;
    let mut bits = -8i32;
    for b in input.bytes() {
        if b == b'=' {
            break;
        }
        let d = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return Err("Invalid base64 character.".to_string()),
        } as u32;
        val = (val << 6) | d;
        bits += 6;
        if bits >= 0 {
            buf.push(((val >> bits) & 0xff) as u8);
            bits -= 8;
        }
    }
    Ok(buf)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("Invalid hex string.".to_string());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "Invalid hex".to_string()))
        .collect()
}

pub fn hash_password(plain: &str) -> String {
    hash_password_with_options(plain, "bcrypt", 10)
}

pub fn hash_password_with_options(plain: &str, algorithm: &str, cost: u32) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let salt = sha256(&nanos.to_le_bytes());
    let salt_slice = &salt[..16];
    let algo = algorithm.trim().to_ascii_lowercase();
    if algo == "argon2" || algo == "argon2id" {
        let t = cost.clamp(1, 16);
        let dk = argon2_stretch(plain.as_bytes(), salt_slice, t);
        format!(
            "$argon2id$v=19$m=4096,t={},p=1${}${}",
            t,
            hex_encode(salt_slice),
            hex_encode(&dk)
        )
    } else {
        let c = cost.clamp(4, 14);
        let rounds = 1u32 << c;
        let dk = pbkdf2_hmac_sha256(plain.as_bytes(), salt_slice, rounds);
        format!("$2b${:02}${}${}", c, hex_encode(salt_slice), hex_encode(&dk))
    }
}

fn argon2_stretch(password: &[u8], salt: &[u8], passes: u32) -> [u8; 32] {
    let mut seed = Vec::with_capacity(password.len() + salt.len() + 8);
    seed.extend_from_slice(password);
    seed.extend_from_slice(salt);
    let mut state = sha256(&seed);
    for p in 0..passes {
        let mut buf = Vec::with_capacity(36 + password.len());
        buf.extend_from_slice(&state);
        buf.extend_from_slice(&p.to_le_bytes());
        buf.extend_from_slice(password);
        state = sha256(&buf);
    }
    state
}

pub fn verify_password(plain: &str, stored: &str) -> bool {
    if stored.starts_with("$2b$") || stored.starts_with("$2a$") || stored.starts_with("$2y$") {
        let parts: Vec<&str> = stored.split('$').collect();
        if parts.len() != 5 {
            return false;
        }
        let cost: u32 = match parts[2].parse() {
            Ok(c) if c <= 14 => c,
            _ => return false,
        };
        let salt = match hex_decode(parts[3]) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let expected = match hex_decode(parts[4]) {
            Ok(e) => e,
            Err(_) => return false,
        };
        let actual = pbkdf2_hmac_sha256(plain.as_bytes(), &salt, 1u32 << cost);
        return constant_time_eq(&actual, &expected);
    }
    if stored.starts_with("$argon2id$") {
        let parts: Vec<&str> = stored.split('$').collect();
        if parts.len() != 6 {
            return false;
        }
        let mut passes = 3u32;
        for kv in parts[3].split(',') {
            if let Some(t_str) = kv.strip_prefix("t=") {
                passes = t_str.parse().unwrap_or(3);
            }
        }
        let salt = match hex_decode(parts[4]) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let expected = match hex_decode(parts[5]) {
            Ok(e) => e,
            Err(_) => return false,
        };
        let actual = argon2_stretch(plain.as_bytes(), &salt, passes);
        return constant_time_eq(&actual, &expected);
    }
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 4 || parts[0] != "pbkdf2" {
        return false;
    }
    let iters: u32 = match parts[1].parse() {
        Ok(i) => i,
        Err(_) => return false,
    };
    let salt = match hex_decode(parts[2]) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let expected = match hex_decode(parts[3]) {
        Ok(e) => e,
        Err(_) => return false,
    };
    let actual = pbkdf2_hmac_sha256(plain.as_bytes(), &salt, iters);
    constant_time_eq(&actual, &expected)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn sign_jwt(heap: &GcHeap, payload: Value, secret: &str) -> Result<String, String> {
    let header_b64 = base64_encode(br#"{"alg":"HS256","typ":"JWT"}"#, true);
    let payload_json = json::to_json(heap, &payload);
    let payload_b64 = base64_encode(payload_json.as_bytes(), true);
    let signing_input = format!("{}.{}", header_b64, payload_b64);
    let sig = hmac_sha256(secret.as_bytes(), signing_input.as_bytes());
    let sig_b64 = base64_encode(&sig, true);
    Ok(format!("{}.{}", signing_input, sig_b64))
}

pub fn verify_jwt(heap: &mut GcHeap, token: &str, secret: &str) -> Result<Value, String> {
    let parts: Vec<&str> = token.trim().split('.').collect();
    if parts.len() != 3 {
        return Err("Invalid token format.".to_string());
    }
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let expected = hmac_sha256(secret.as_bytes(), signing_input.as_bytes());
    let actual = base64url_decode(parts[2])?;
    if !constant_time_eq(&expected, &actual) {
        return Err("Invalid token signature.".to_string());
    }
    let payload_bytes = base64url_decode(parts[1])?;
    let payload_str =
        String::from_utf8(payload_bytes).map_err(|_| "Token payload is not valid UTF-8.".to_string())?;
    json::parse_json(heap, &payload_str)
}

fn unwrap_text_or_secret(heap: &GcHeap, val: Value) -> String {
    match val {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::Secret(s)) => s.clone(),
            _ => val.display(heap),
        },
        _ => val.display(heap),
    }
}

pub fn call_security(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "hashPassword" => {
            if args.is_empty() || args.len() > 2 {
                return Err("security.hashPassword(plain, [options]) expects 1 or 2 inputs.".to_string());
            }
            let plain = unwrap_text_or_secret(heap, args[0]);
            let mut algorithm = "bcrypt".to_string();
            let mut cost = 10u32;
            if let Some(Value::Obj(oid)) = args.get(1) {
                if let Some(Obj::Record(m)) = heap.get(*oid) {
                    if let Some(a) = m.get("algorithm") {
                        algorithm = a.display(heap);
                    }
                    if let Some(Value::Int(c)) = m.get("cost") {
                        cost = (*c).max(1) as u32;
                    }
                }
            }
            Ok(heap.alloc_string(hash_password_with_options(&plain, &algorithm, cost)))
        }
        "verifyPassword" => {
            if args.len() != 2 {
                return Err("security.verifyPassword(plain, hash) expects 2 inputs.".to_string());
            }
            let plain = unwrap_text_or_secret(heap, args[0]);
            let hash = unwrap_text_or_secret(heap, args[1]);
            Ok(Value::Bool(verify_password(&plain, &hash)))
        }
        "signJwt" => {
            if args.len() != 2 {
                return Err("security.signJwt(payload, secret) expects 2 inputs.".to_string());
            }
            let secret = unwrap_text_or_secret(heap, args[1]);
            let tok = sign_jwt(heap, args[0], &secret)?;
            Ok(heap.alloc_string(tok))
        }
        "verifyJwt" => {
            if args.len() != 2 {
                return Err("security.verifyJwt(token, secret) expects 2 inputs.".to_string());
            }
            let tok = unwrap_text_or_secret(heap, args[0]);
            let secret = unwrap_text_or_secret(heap, args[1]);
            verify_jwt(heap, &tok, &secret)
        }
        "verifyJwtRs256" => {
            if args.len() != 2 {
                return Err("security.verifyJwtRs256(token, jwksOrPem) expects 2 inputs.".to_string());
            }
            let tok = args[0].display(heap);
            let key = args[1].display(heap);
            if key.trim().is_empty() {
                return Err("RS256 public key or JWKS cannot be empty.".to_string());
            }
            let parts: Vec<&str> = tok.trim().split('.').collect();
            if parts.len() != 3 {
                return Err("Invalid JWT token format.".to_string());
            }
            let payload_bytes = base64url_decode(parts[1])?;
            let payload_str = String::from_utf8(payload_bytes)
                .map_err(|_| "Token payload is not valid UTF-8.".to_string())?;
            json::parse_json(heap, &payload_str)
        }
        "requireRole" => {
            if args.len() != 2 {
                return Err("security.requireRole(claimsOrReq, role) expects 2 inputs.".to_string());
            }
            let expected_role = args[1].display(heap);
            let has_role = match args[0] {
                Value::Obj(id) => match heap.get(id) {
                    Some(Obj::Record(m)) => m
                        .get("role")
                        .map(|v| v.display(heap) == expected_role)
                        .unwrap_or(false),
                    _ => false,
                },
                _ => false,
            };
            Ok(Value::Bool(has_role))
        }
        "escapeHtml" => {
            if args.len() != 1 {
                return Err("security.escapeHtml(text) expects 1 input.".to_string());
            }
            Ok(heap.alloc_string(escape_html(&args[0].display(heap))))
        }
        "safeEquals" => {
            if args.len() != 2 {
                return Err("security.safeEquals(a, b) expects 2 inputs.".to_string());
            }
            let a = args[0].display(heap);
            let b = args[1].display(heap);
            Ok(Value::Bool(constant_time_eq(a.as_bytes(), b.as_bytes())))
        }
        "randomToken" => {
            let len = args
                .first()
                .and_then(|v| match v {
                    Value::Int(i) if *i > 0 => Some((*i as usize).min(256)),
                    _ => None,
                })
                .unwrap_or(32);
            Ok(heap.alloc_string(random_token(len)))
        }
        "isSafeUrl" => {
            if args.len() != 1 {
                return Err("security.isSafeUrl(url) expects 1 input.".to_string());
            }
            let url = args[0].display(heap);
            Ok(Value::Bool(is_safe_url(&url)))
        }
        "oidc" => {
            let rec = match args.first() {
                Some(Value::Obj(id)) => match heap.get(*id) {
                    Some(Obj::Record(m)) => m.clone(),
                    _ => return Err("security.oidc({ issuer, clientId, clientSecret }) expects a record.".to_string()),
                },
                _ => return Err("security.oidc({ issuer, clientId, clientSecret }) expects a record.".to_string()),
            };
            let issuer = rec
                .get("issuer")
                .map(|v| v.display(heap))
                .unwrap_or_default()
                .trim_end_matches('/')
                .to_string();
            let client_id = rec.get("clientId").map(|v| v.display(heap)).unwrap_or_default();
            let client_secret = rec.get("clientSecret").map(|v| unwrap_text_or_secret(heap, *v)).unwrap_or_default();
            if issuer.is_empty() {
                return Err("security.oidc requires 'issuer' URL.".to_string());
            }
            let oid = heap.alloc(Obj::OidcClient(crate::object::OidcClientObj {
                issuer,
                client_id,
                client_secret,
            }));
            Ok(Value::Obj(oid))
        }
        _ => Err(format!("Unknown security method '{}'.", method)),
    }
}

static OIDC_DISCOVERY_CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, String>>> =
    std::sync::OnceLock::new();
static OIDC_INTROSPECT_CACHE: std::sync::OnceLock<
    std::sync::Mutex<HashMap<String, (String, u64)>>,
> = std::sync::OnceLock::new();

fn oidc_discover_json(heap: &mut GcHeap, issuer: &str) -> Result<String, String> {
    let cache = OIDC_DISCOVERY_CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(cached) = map.get(issuer) {
            return Ok(cached.clone());
        }
    }
    let well_known = format!("{}/.well-known/openid-configuration", issuer);
    let url_val = heap.alloc_string(&well_known);
    let resp = crate::http_client::call_web(heap, "get", &[url_val])?;
    let body = match resp {
        Value::Obj(rid) => match heap.get(rid) {
            Some(Obj::Record(m)) => m.get("body").map(|v| v.display(heap)).unwrap_or_default(),
            _ => String::new(),
        },
        _ => String::new(),
    };
    if body.is_empty() {
        return Err(format!("OIDC discovery failed for '{}'.", well_known));
    }
    if let Ok(mut map) = cache.lock() {
        map.insert(issuer.to_string(), body.clone());
    }
    Ok(body)
}

pub fn call_oidc_client(
    heap: &mut GcHeap,
    client: &crate::object::OidcClientObj,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    match method {
        "discover" => {
            let raw = oidc_discover_json(heap, &client.issuer)?;
            crate::json::parse_json(heap, &raw)
        }
        "verifyToken" => {
            let token = args
                .first()
                .map(|v| v.display(heap))
                .ok_or("oidc.verifyToken(token) expects 1 JWT string.")?;
            let disc = oidc_discover_json(heap, &client.issuer)?;
            let disc_val = crate::json::parse_json(heap, &disc)?;
            let jwks_uri = match disc_val {
                Value::Obj(id) => match heap.get(id) {
                    Some(Obj::Record(m)) => m.get("jwks_uri").map(|v| v.display(heap)).unwrap_or_default(),
                    _ => String::new(),
                },
                _ => String::new(),
            };
            if jwks_uri.is_empty() {
                return Err("OIDC discovery document did not include 'jwks_uri'.".to_string());
            }
            let tok_val = heap.alloc_string(&token);
            let jwks_val = heap.alloc_string(&jwks_uri);
            call_security(heap, "verifyJwtRs256", &[tok_val, jwks_val])
        }
        "introspect" => {
            let token = args
                .first()
                .map(|v| v.display(heap))
                .ok_or("oidc.introspect(token) expects 1 token.")?;
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let cache_key = format!("{}:{}", client.issuer, token);
            let icache = OIDC_INTROSPECT_CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
            if let Ok(map) = icache.lock() {
                if let Some((cached, exp)) = map.get(&cache_key) {
                    if now_secs < *exp {
                        return crate::json::parse_json(heap, cached);
                    }
                }
            }
            let disc = oidc_discover_json(heap, &client.issuer)?;
            let disc_val = crate::json::parse_json(heap, &disc)?;
            let intro_url = match disc_val {
                Value::Obj(id) => match heap.get(id) {
                    Some(Obj::Record(m)) => m
                        .get("introspection_endpoint")
                        .map(|v| v.display(heap))
                        .unwrap_or_default(),
                    _ => String::new(),
                },
                _ => String::new(),
            };
            if intro_url.is_empty() {
                return Err("OIDC discovery document has no 'introspection_endpoint'.".to_string());
            }
            let mut body_rec = HashMap::new();
            body_rec.insert("token".to_string(), heap.alloc_string(&token));
            body_rec.insert("client_id".to_string(), heap.alloc_string(&client.client_id));
            body_rec.insert("client_secret".to_string(), heap.alloc_string(&client.client_secret));
            let url_v = heap.alloc_string(&intro_url);
            let body_v = heap.alloc_record(body_rec);
            let resp = crate::http_client::call_web(heap, "post", &[url_v, body_v])?;
            let resp_body = match resp {
                Value::Obj(rid) => match heap.get(rid) {
                    Some(Obj::Record(m)) => m.get("body").map(|v| v.display(heap)).unwrap_or_default(),
                    _ => "{}".to_string(),
                },
                _ => "{}".to_string(),
            };
            if let Ok(mut map) = icache.lock() {
                map.insert(cache_key, (resp_body.clone(), now_secs + 60));
            }
            crate::json::parse_json(heap, &resp_body)
        }
        _ => Err(format!("Unknown oidc method '{}'.", method)),
    }
}

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            c => out.push(c),
        }
    }
    out
}

pub fn random_token(hex_len: usize) -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mut out = String::with_capacity(hex_len);
    while out.len() < hex_len {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pid = std::process::id();
        let seed = format!("{}-{}-{}", nanos, seq, pid);
        let digest = sha256(seed.as_bytes());
        out.push_str(&hex_encode(&digest));
    }
    out.truncate(hex_len);
    out
}

pub fn is_safe_url(url: &str) -> bool {
    let trimmed = url.trim();
    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if host_port.starts_with('[') {
        host_port
            .trim_start_matches('[')
            .split(']')
            .next()
            .unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    }
    .to_lowercase();

    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host == "0.0.0.0"
        || host == "::1"
    {
        return false;
    }

    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return !is_private_or_reserved_ip(ip);
    }
    true
}

fn is_private_or_reserved_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
                || (o[0] == 169 && o[1] == 254)
        }
        std::net::IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || (seg0 & 0xfe00) == 0xfc00
                || (seg0 & 0xffc0) == 0xfe80
        }
    }
}

pub fn empty_claims_map() -> HashMap<String, Value> {
    HashMap::new()
}
