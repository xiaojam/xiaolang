use std::collections::HashMap;
use std::fs;
use std::sync::{Mutex, OnceLock};

use crate::env;

static CONFIG_STORE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
static CONFIG_LOADED: OnceLock<Mutex<bool>> = OnceLock::new();
static CLI_PROFILE: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static CLI_OVERRIDES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn store() -> &'static Mutex<HashMap<String, String>> {
    CONFIG_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn loaded_flag() -> &'static Mutex<bool> {
    CONFIG_LOADED.get_or_init(|| Mutex::new(false))
}

fn cli_profile_lock() -> &'static Mutex<Option<String>> {
    CLI_PROFILE.get_or_init(|| Mutex::new(None))
}

fn cli_overrides_lock() -> &'static Mutex<HashMap<String, String>> {
    CLI_OVERRIDES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn set_cli_overrides(
    profile: Option<String>,
    env_vars: Vec<(String, String)>,
    port: Option<u16>,
) {
    if let Ok(mut p) = cli_profile_lock().lock() {
        *p = profile.clone();
    }
    if let Ok(mut ov) = cli_overrides_lock().lock() {
        ov.clear();
        if let Some(ref prof) = profile {
            ov.insert("APP_ENV".to_string(), prof.clone());
            ov.insert("app.env".to_string(), prof.clone());
        }
        for (k, v) in env_vars {
            ov.insert(k, v);
        }
        if let Some(pt) = port {
            ov.insert("PORT".to_string(), pt.to_string());
            ov.insert("server.port".to_string(), pt.to_string());
        }
    }
    if let Ok(mut flag) = loaded_flag().lock() {
        *flag = false;
    }
}

fn parse_properties_file(path: &str, out: &mut HashMap<String, String>) {
    if let Ok(content) = fs::read_to_string(path) {
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                out.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
}

fn strip_yaml_inline_comment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut quote: Option<char> = None;
    for ch in s.chars() {
        if let Some(q) = quote {
            out.push(ch);
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            out.push(ch);
        } else if ch == '#' {
            break;
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim();
    if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_yaml_file(path: &str, out: &mut HashMap<String, String>) {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut stack: Vec<(usize, String)> = Vec::new();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" {
            continue;
        }
        let indent = raw_line.chars().take_while(|c| *c == ' ').count();
        while let Some((top_indent, _)) = stack.last() {
            if *top_indent >= indent {
                stack.pop();
            } else {
                break;
            }
        }
        if let Some((k_raw, v_raw)) = trimmed.split_once(':') {
            let key = k_raw.trim().trim_matches('"').trim_matches('\'').to_string();
            let val = strip_yaml_inline_comment(v_raw);
            if val.is_empty() {
                stack.push((indent, key));
            } else {
                let mut full_key = stack
                    .iter()
                    .map(|(_, s)| s.as_str())
                    .collect::<Vec<_>>()
                    .join(".");
                if !full_key.is_empty() {
                    full_key.push('.');
                }
                full_key.push_str(&key);
                out.insert(full_key, val);
            }
        }
    }
}

fn expand_placeholders(raw: &str, props: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() && chars[i + 1] == '{' {
            if let Some(end_rel) = chars[i + 2..].iter().position(|&c| c == '}') {
                let inner: String = chars[i + 2..i + 2 + end_rel].iter().collect();
                let (var_name, default_val) = match inner.split_once(':') {
                    Some((v, d)) => (v.trim(), Some(d)),
                    None => (inner.trim(), None),
                };
                let resolved = env::get(var_name)
                    .or_else(|| props.get(var_name).cloned())
                    .or_else(|| default_val.map(|s| s.to_string()))
                    .unwrap_or_default();
                out.push_str(&resolved);
                i += 2 + end_rel + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn load_all() -> usize {
    load_all_in_dir(".")
}

pub fn load_all_in_dir(base_dir: &str) -> usize {
    let base = std::path::Path::new(base_dir);
    let dotenv_path = base.join(".env");
    if dotenv_path.exists() {
        let _ = env::load_dotenv(&dotenv_path.to_string_lossy());
    }

    let mut props = HashMap::new();
    for rel in ["config/app.properties", "config/app.yaml", "config/app.yml"] {
        let full = base.join(rel);
        let s = full.to_string_lossy().to_string();
        if rel.ends_with(".properties") {
            parse_properties_file(&s, &mut props);
        } else {
            parse_yaml_file(&s, &mut props);
        }
    }

    let cli_prof = cli_profile_lock().lock().ok().and_then(|g| g.clone());
    let active_env = cli_prof
        .or_else(|| {
            cli_overrides_lock()
                .lock()
                .ok()
                .and_then(|m| m.get("APP_ENV").cloned())
        })
        .or_else(|| env::get("APP_ENV"))
        .or_else(|| props.get("app.env").cloned())
        .unwrap_or_else(|| "dev".to_string());

    let env_trimmed = active_env.trim();
    for ext in ["properties", "yaml", "yml"] {
        let full = base.join(format!("config/app-{}.{}", env_trimmed, ext));
        let s = full.to_string_lossy().to_string();
        if ext == "properties" {
            parse_properties_file(&s, &mut props);
        } else {
            parse_yaml_file(&s, &mut props);
        }
    }

    let keys: Vec<String> = props.keys().cloned().collect();
    for k in keys {
        if let Some(v) = props.get(&k).cloned() {
            let expanded = expand_placeholders(&v, &props);
            props.insert(k, expanded);
        }
    }

    let count = props.len();
    if let Ok(mut map) = store().lock() {
        *map = props;
    }
    if let Ok(mut flag) = loaded_flag().lock() {
        *flag = true;
    }
    count
}

pub fn get(key: &str) -> Option<String> {
    if let Ok(flag) = loaded_flag().lock() {
        if !*flag {
            drop(flag);
            load_all();
        }
    }
    if let Ok(ov) = cli_overrides_lock().lock() {
        if let Some(v) = ov.get(key) {
            return Some(v.clone());
        }
    }
    if let Some(v) = env::get(key) {
        return Some(v);
    }
    store().lock().ok().and_then(|m| m.get(key).cloned())
}
