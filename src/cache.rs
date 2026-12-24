use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

struct CacheEntry {
    value: String,
    expires_at: Option<Instant>,
}

static CACHE_STORE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
static HASH_STORE: OnceLock<Mutex<HashMap<String, HashMap<String, String>>>> = OnceLock::new();
static LOCK_STORE: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
static CACHE_URL: OnceLock<Mutex<String>> = OnceLock::new();

fn store() -> &'static Mutex<HashMap<String, CacheEntry>> {
    CACHE_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn hash_store() -> &'static Mutex<HashMap<String, HashMap<String, String>>> {
    HASH_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn prune_if_expired(map: &mut HashMap<String, CacheEntry>, key: &str) -> bool {
    if let Some(entry) = map.get(key) {
        if let Some(exp) = entry.expires_at {
            if Instant::now() > exp {
                map.remove(key);
                return true;
            }
        }
    }
    false
}

pub fn connect(url: &str) -> Result<(), String> {
    let lock = CACHE_URL.get_or_init(|| Mutex::new(String::new()));
    if let Ok(mut u) = lock.lock() {
        *u = url.to_string();
    }
    Ok(())
}

pub fn set(key: &str, value: &str, ttl_seconds: Option<u64>) -> Result<(), String> {
    let expires_at = ttl_seconds.map(|s| Instant::now() + Duration::from_secs(s));
    let mut map = store()
        .lock()
        .map_err(|_| "Cache lock error.".to_string())?;
    map.insert(
        key.to_string(),
        CacheEntry {
            value: value.to_string(),
            expires_at,
        },
    );
    Ok(())
}

pub fn get(key: &str) -> Result<Option<String>, String> {
    let mut map = store()
        .lock()
        .map_err(|_| "Cache lock error.".to_string())?;
    prune_if_expired(&mut map, key);
    Ok(map.get(key).map(|e| e.value.clone()))
}

pub fn del(key: &str) -> Result<bool, String> {
    let mut map = store()
        .lock()
        .map_err(|_| "Cache lock error.".to_string())?;
    let removed = map.remove(key).is_some();
    if let Ok(mut h) = hash_store().lock() {
        h.remove(key);
    }
    Ok(removed)
}

pub fn exists(key: &str) -> Result<bool, String> {
    let mut map = store()
        .lock()
        .map_err(|_| "Cache lock error.".to_string())?;
    prune_if_expired(&mut map, key);
    if map.contains_key(key) {
        return Ok(true);
    }
    let h = hash_store()
        .lock()
        .map_err(|_| "Cache hash lock error.".to_string())?;
    Ok(h.contains_key(key))
}

pub fn ttl(key: &str) -> Result<i64, String> {
    let mut map = store()
        .lock()
        .map_err(|_| "Cache lock error.".to_string())?;
    prune_if_expired(&mut map, key);
    match map.get(key) {
        None => Ok(-2),
        Some(entry) => match entry.expires_at {
            None => Ok(-1),
            Some(exp) => {
                let now = Instant::now();
                if exp <= now {
                    map.remove(key);
                    Ok(-2)
                } else {
                    Ok(exp.duration_since(now).as_secs() as i64)
                }
            }
        },
    }
}

pub fn expire(key: &str, seconds: u64) -> Result<bool, String> {
    let mut map = store()
        .lock()
        .map_err(|_| "Cache lock error.".to_string())?;
    prune_if_expired(&mut map, key);
    if let Some(entry) = map.get_mut(key) {
        entry.expires_at = Some(Instant::now() + Duration::from_secs(seconds));
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn incr_by(key: &str, delta: i64) -> Result<i64, String> {
    let mut map = store()
        .lock()
        .map_err(|_| "Cache lock error.".to_string())?;
    prune_if_expired(&mut map, key);
    let (current, existing_exp) = match map.get(key) {
        Some(entry) => {
            let n = entry
                .value
                .trim()
                .parse::<i64>()
                .map_err(|_| format!("Cache key '{}' does not hold a whole number.", key))?;
            (n, entry.expires_at)
        }
        None => (0, None),
    };
    let next = current + delta;
    map.insert(
        key.to_string(),
        CacheEntry {
            value: next.to_string(),
            expires_at: existing_exp,
        },
    );
    Ok(next)
}

pub fn set_field(hash_key: &str, field: &str, value: &str) -> Result<bool, String> {
    let mut h = hash_store()
        .lock()
        .map_err(|_| "Cache hash lock error.".to_string())?;
    let bucket = h.entry(hash_key.to_string()).or_default();
    let is_new = !bucket.contains_key(field);
    bucket.insert(field.to_string(), value.to_string());
    Ok(is_new)
}

pub fn get_field(hash_key: &str, field: &str) -> Result<Option<String>, String> {
    let h = hash_store()
        .lock()
        .map_err(|_| "Cache hash lock error.".to_string())?;
    Ok(h.get(hash_key).and_then(|b| b.get(field).cloned()))
}

pub fn del_field(hash_key: &str, field: &str) -> Result<bool, String> {
    let mut h = hash_store()
        .lock()
        .map_err(|_| "Cache hash lock error.".to_string())?;
    if let Some(bucket) = h.get_mut(hash_key) {
        return Ok(bucket.remove(field).is_some());
    }
    Ok(false)
}

pub fn acquire_lock(key: &str, ttl_ms: u64) -> Result<(), String> {
    let store = LOCK_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut locks = store
        .lock()
        .map_err(|_| "Cache lock error.".to_string())?;
    let now = Instant::now();
    if let Some(exp) = locks.get(key) {
        if *exp > now {
            return Err(format!("ConflictError: Lock '{}' is already held.", key));
        }
    }
    locks.insert(key.to_string(), now + Duration::from_millis(ttl_ms.max(1)));
    Ok(())
}

pub fn release_lock(key: &str) {
    let store = LOCK_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut locks) = store.lock() {
        locks.remove(key);
    }
}

pub fn ping() -> &'static str {
    "ok"
}
