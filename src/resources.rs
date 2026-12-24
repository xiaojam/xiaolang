use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::auth;
use crate::gc::GcHeap;
use crate::json;
use crate::object::{Obj, Value};

fn safe_resource_path(rel: &str) -> Result<std::path::PathBuf, String> {
    if rel.contains("..") || rel.contains('\0') || rel.starts_with('/') || rel.starts_with('\\') {
        return Err(format!("AccessError: Unsafe resource path '{}'.", rel));
    }
    Ok(Path::new("resources").join(rel))
}

pub fn call_resources(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    let rel = args
        .first()
        .map(|v| v.display(heap))
        .ok_or_else(|| format!("resources.{}(path) expects 1 path inside resources/.", method))?;
    let full = safe_resource_path(&rel)?;
    let content = fs::read_to_string(&full)
        .map_err(|e| format!("Could not read resource '{}': {}", full.display(), e))?;
    match method {
        "read" => Ok(heap.alloc_string(content)),
        "readJson" => json::parse_json(heap, &content),
        _ => Err(format!("Unknown resources method '{}'.", method)),
    }
}

fn lookup_template_path(heap: &GcHeap, data: Value, key_path: &str) -> Option<String> {
    let mut cur = data;
    for part in key_path.split('.') {
        cur = match cur {
            Value::Obj(id) => match heap.get(id) {
                Some(Obj::Record(m)) => m.get(part).copied()?,
                Some(Obj::Instance(inst)) => inst.fields.get(part).copied()?,
                _ => return None,
            },
            _ => return None,
        };
    }
    Some(cur.display(heap))
}

pub fn call_template(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    if method != "render" {
        return Err(format!("Unknown template method '{}'.", method));
    }
    if args.len() < 2 {
        return Err("template.render(path, dataRecord) expects 2 inputs.".to_string());
    }
    let rel = args[0].display(heap);
    let full = safe_resource_path(&rel)?;
    let raw = fs::read_to_string(&full)
        .map_err(|e| format!("Could not read template '{}': {}", full.display(), e))?;
    let data = args[1];

    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '{' && chars[i + 1] == '{' {
            if let Some(end_rel) = chars[i + 2..].windows(2).position(|w| w == ['}', '}']) {
                let key: String = chars[i + 2..i + 2 + end_rel].iter().collect();
                let val_str = lookup_template_path(heap, data, key.trim()).unwrap_or_default();
                out.push_str(&auth::escape_html(&val_str));
                i += 2 + end_rel + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    Ok(heap.alloc_string(out))
}

pub fn call_i18n(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    if method != "t" {
        return Err(format!("Unknown i18n method '{}'.", method));
    }
    if args.is_empty() {
        return Err("i18n.t(key, [locale]) expects at least 1 input.".to_string());
    }
    let key = args[0].display(heap);
    let locale = args
        .get(1)
        .map(|v| v.display(heap))
        .unwrap_or_else(|| "en".to_string());
    let rel = format!("messages/{}.properties", locale.trim());
    let full = safe_resource_path(&rel)?;
    let mut map = HashMap::new();
    if let Ok(content) = fs::read_to_string(&full) {
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    let resolved = map.get(&key).cloned().unwrap_or(key);
    Ok(heap.alloc_string(resolved))
}
