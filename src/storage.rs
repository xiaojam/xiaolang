use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Default)]
pub struct StorageConfig {
    pub endpoint: String,
    pub bucket: String,
    pub access_key: String,
    pub secret_key: String,
}

#[derive(Clone)]
pub struct StoredObject {
    pub content_type: String,
    pub data: String,
}

static CONFIG: OnceLock<Mutex<StorageConfig>> = OnceLock::new();
static BUCKET_DATA: OnceLock<Mutex<HashMap<String, StoredObject>>> = OnceLock::new();

fn cfg_store() -> &'static Mutex<StorageConfig> {
    CONFIG.get_or_init(|| Mutex::new(StorageConfig::default()))
}

fn data_store() -> &'static Mutex<HashMap<String, StoredObject>> {
    BUCKET_DATA.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn configure(endpoint: &str, bucket: &str, access_key: &str, secret_key: &str) {
    if let Ok(mut cfg) = cfg_store().lock() {
        cfg.endpoint = endpoint.to_string();
        cfg.bucket = bucket.to_string();
        cfg.access_key = access_key.to_string();
        cfg.secret_key = secret_key.to_string();
    }
}

pub fn upload(key: &str, data: &str, content_type: &str) -> Result<String, String> {
    let bucket = cfg_store()
        .lock()
        .map(|c| {
            if c.bucket.is_empty() {
                "default".to_string()
            } else {
                c.bucket.clone()
            }
        })
        .unwrap_or_else(|_| "default".to_string());
    let mut map = data_store()
        .lock()
        .map_err(|_| "Storage lock error.".to_string())?;
    map.insert(
        key.to_string(),
        StoredObject {
            content_type: content_type.to_string(),
            data: data.to_string(),
        },
    );
    Ok(format!("s3://{}/{}", bucket, key))
}

pub fn download(key: &str) -> Result<Option<(String, String)>, String> {
    let map = data_store()
        .lock()
        .map_err(|_| "Storage lock error.".to_string())?;
    Ok(map
        .get(key)
        .map(|o| (o.data.clone(), o.content_type.clone())))
}

pub fn delete(key: &str) -> Result<bool, String> {
    let mut map = data_store()
        .lock()
        .map_err(|_| "Storage lock error.".to_string())?;
    Ok(map.remove(key).is_some())
}
