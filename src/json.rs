use std::collections::HashMap;

use crate::gc::GcHeap;
use crate::object::{Obj, Value};

pub fn to_json(heap: &GcHeap, val: &Value) -> String {
    match val {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => {
            if f.is_finite() {
                f.to_string()
            } else {
                "null".to_string()
            }
        }
        Value::Obj(id) => match heap.get(*id) {
            Some(Obj::String(s)) => escape_json(s),
            Some(Obj::Secret(_)) => "\"***\"".to_string(),
            Some(Obj::List(items)) => {
                let parts: Vec<String> = items.iter().map(|v| to_json(heap, v)).collect();
                format!("[{}]", parts.join(","))
            }
            Some(Obj::Record(map)) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                let parts: Vec<String> = keys
                    .into_iter()
                    .map(|k| format!("{}:{}", escape_json(k), to_json(heap, &map[k])))
                    .collect();
                format!("{{{}}}", parts.join(","))
            }
            Some(Obj::DateTimeVal(dt)) => escape_json(&dt.to_iso()),
            Some(Obj::BigDecimal(bd)) => escape_json(&bd.to_string_exact()),
            Some(Obj::Instance(inst)) => {
                let jm = match heap.get(inst.class) {
                    Some(Obj::Class(c)) => c.json_meta.clone(),
                    _ => None,
                };
                let mut keys: Vec<&String> = inst.fields.keys().collect();
                keys.sort();
                let mut parts: Vec<String> = Vec::new();
                for k in keys {
                    if let Some(ref meta) = jm {
                        if meta.ignore.iter().any(|ig| ig == k) {
                            continue;
                        }
                    }
                    let json_key = if let Some(ref meta) = jm {
                        if let Some(custom) = meta.names.get(k) {
                            custom.clone()
                        } else if meta.style.as_deref() == Some("snake_case") {
                            crate::parser::to_snake_case(k)
                        } else {
                            k.clone()
                        }
                    } else {
                        k.clone()
                    };
                    let val_json = if let Some(fmt) = jm.as_ref().and_then(|m| m.date_formats.get(k)) {
                        if let Value::Obj(vid) = inst.fields[k] {
                            if let Some(Obj::DateTimeVal(dt)) = heap.get(vid) {
                                escape_json(&crate::stdlib::format_datetime(dt, fmt))
                            } else {
                                to_json(heap, &inst.fields[k])
                            }
                        } else {
                            to_json(heap, &inst.fields[k])
                        }
                    } else {
                        to_json(heap, &inst.fields[k])
                    };
                    parts.push(format!("{}:{}", escape_json(&json_key), val_json));
                }
                format!("{{{}}}", parts.join(","))
            }
            _ => escape_json(&val.display(heap)),
        },
    }
}

pub fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

const MAX_JSON_DEPTH: usize = 64;

pub fn parse_json(heap: &mut GcHeap, input: &str) -> Result<Value, String> {
    let chars: Vec<char> = input.chars().collect();
    let mut pos = 0usize;
    let val = parse_value(heap, &chars, &mut pos, 0)?;
    skip_ws(&chars, &mut pos);
    if pos < chars.len() {
        return Err("Unexpected extra characters after JSON value.".to_string());
    }
    Ok(val)
}

fn skip_ws(chars: &[char], pos: &mut usize) {
    while *pos < chars.len() && chars[*pos].is_whitespace() {
        *pos += 1;
    }
}

fn parse_value(
    heap: &mut GcHeap,
    chars: &[char],
    pos: &mut usize,
    depth: usize,
) -> Result<Value, String> {
    if depth > MAX_JSON_DEPTH {
        return Err(format!(
            "JSON nesting exceeds maximum depth of {}.",
            MAX_JSON_DEPTH
        ));
    }
    skip_ws(chars, pos);
    if *pos >= chars.len() {
        return Err("Unexpected end of JSON input.".to_string());
    }
    match chars[*pos] {
        '{' => parse_object(heap, chars, pos, depth),
        '[' => parse_array(heap, chars, pos, depth),
        '"' => {
            let s = parse_string(chars, pos)?;
            Ok(heap.alloc_string(s))
        }
        't' => {
            if chars[*pos..].starts_with(&['t', 'r', 'u', 'e']) {
                *pos += 4;
                Ok(Value::Bool(true))
            } else {
                Err("Invalid JSON value starting with 't'.".to_string())
            }
        }
        'f' => {
            if chars[*pos..].starts_with(&['f', 'a', 'l', 's', 'e']) {
                *pos += 5;
                Ok(Value::Bool(false))
            } else {
                Err("Invalid JSON value starting with 'f'.".to_string())
            }
        }
        'n' => {
            if chars[*pos..].starts_with(&['n', 'u', 'l', 'l']) {
                *pos += 4;
                Ok(Value::Null)
            } else {
                Err("Invalid JSON value starting with 'n'.".to_string())
            }
        }
        c if c == '-' || c.is_ascii_digit() => parse_number(chars, pos),
        c => Err(format!("Unexpected character '{}' in JSON.", c)),
    }
}

fn parse_object(
    heap: &mut GcHeap,
    chars: &[char],
    pos: &mut usize,
    depth: usize,
) -> Result<Value, String> {
    *pos += 1; // '{'
    skip_ws(chars, pos);
    let mut map = HashMap::new();
    if *pos < chars.len() && chars[*pos] == '}' {
        *pos += 1;
        return Ok(heap.alloc_record(map));
    }
    loop {
        skip_ws(chars, pos);
        if *pos >= chars.len() || chars[*pos] != '"' {
            return Err("Expected quoted key in JSON object.".to_string());
        }
        let key = parse_string(chars, pos)?;
        skip_ws(chars, pos);
        if *pos >= chars.len() || chars[*pos] != ':' {
            return Err("Expected ':' after key in JSON object.".to_string());
        }
        *pos += 1;
        let val = parse_value(heap, chars, pos, depth + 1)?;
        map.insert(key, val);
        skip_ws(chars, pos);
        if *pos < chars.len() && chars[*pos] == ',' {
            *pos += 1;
        } else if *pos < chars.len() && chars[*pos] == '}' {
            *pos += 1;
            break;
        } else {
            return Err("Expected ',' or '}' in JSON object.".to_string());
        }
    }
    Ok(heap.alloc_record(map))
}

fn parse_array(
    heap: &mut GcHeap,
    chars: &[char],
    pos: &mut usize,
    depth: usize,
) -> Result<Value, String> {
    *pos += 1; // '['
    skip_ws(chars, pos);
    let mut items = Vec::new();
    if *pos < chars.len() && chars[*pos] == ']' {
        *pos += 1;
        return Ok(heap.alloc_list(items));
    }
    loop {
        let val = parse_value(heap, chars, pos, depth + 1)?;
        items.push(val);
        skip_ws(chars, pos);
        if *pos < chars.len() && chars[*pos] == ',' {
            *pos += 1;
        } else if *pos < chars.len() && chars[*pos] == ']' {
            *pos += 1;
            break;
        } else {
            return Err("Expected ',' or ']' in JSON array.".to_string());
        }
    }
    Ok(heap.alloc_list(items))
}

fn parse_string(chars: &[char], pos: &mut usize) -> Result<String, String> {
    *pos += 1; // '"'
    let mut out = String::new();
    while *pos < chars.len() {
        let c = chars[*pos];
        *pos += 1;
        if c == '"' {
            return Ok(out);
        }
        if c == '\\' {
            if *pos >= chars.len() {
                return Err("Unterminated escape sequence in JSON string.".to_string());
            }
            let esc = chars[*pos];
            *pos += 1;
            match esc {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\x08'),
                'f' => out.push('\x0c'),
                'u' => {
                    if *pos + 4 > chars.len() {
                        return Err("Invalid \\u escape in JSON string.".to_string());
                    }
                    let hex: String = chars[*pos..*pos + 4].iter().collect();
                    *pos += 4;
                    let code = u32::from_str_radix(&hex, 16)
                        .map_err(|_| "Invalid hex digits in \\u escape.".to_string())?;
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                    }
                }
                other => out.push(other),
            }
        } else {
            out.push(c);
        }
    }
    Err("Unterminated JSON string.".to_string())
}

fn parse_number(chars: &[char], pos: &mut usize) -> Result<Value, String> {
    let start = *pos;
    if chars[*pos] == '-' {
        *pos += 1;
    }
    let mut is_float = false;
    while *pos < chars.len() {
        let c = chars[*pos];
        if c.is_ascii_digit() {
            *pos += 1;
        } else if (c == '.' || c == 'e' || c == 'E' || c == '+' || c == '-') && *pos > start {
            if c == '.' || c == 'e' || c == 'E' {
                is_float = true;
            }
            *pos += 1;
        } else {
            break;
        }
    }
    let raw: String = chars[start..*pos].iter().collect();
    if is_float {
        raw.parse::<f64>()
            .map(Value::Float)
            .map_err(|_| format!("Invalid JSON decimal '{}'.", raw))
    } else {
        raw.parse::<i64>()
            .map(Value::Int)
            .map_err(|_| format!("Invalid JSON number '{}'.", raw))
    }
}
