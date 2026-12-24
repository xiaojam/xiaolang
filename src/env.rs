use std::collections::HashMap;
use std::fs;
use std::sync::{Mutex, OnceLock};

static ENV_STORE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn store() -> &'static Mutex<HashMap<String, String>> {
    ENV_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn load_dotenv(path: &str) -> HashMap<String, String> {
    let mut loaded = HashMap::new();
    if let Ok(content) = fs::read_to_string(path) {
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_string();
                let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
                loaded.insert(key.clone(), val.clone());
                if let Ok(mut map) = store().lock() {
                    map.insert(key, val);
                }
            }
        }
    }
    loaded
}

pub fn get(key: &str) -> Option<String> {
    if let Ok(v) = std::env::var(key) {
        return Some(v);
    }
    store().lock().ok().and_then(|m| m.get(key).cloned())
}
