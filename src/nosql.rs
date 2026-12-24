use std::collections::HashMap;
use std::fs;
use std::sync::{Mutex, OnceLock};

use crate::gc::GcHeap;
use crate::json;
use crate::object::{Obj, Value};

static NOSQL_URL: OnceLock<Mutex<String>> = OnceLock::new();
static NOSQL_DATA: OnceLock<Mutex<HashMap<String, Vec<String>>>> = OnceLock::new();
static NEXT_DOC_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn store() -> &'static Mutex<HashMap<String, Vec<String>>> {
    NOSQL_DATA.get_or_init(|| Mutex::new(HashMap::new()))
}

fn persist_if_file() {
    let url = NOSQL_URL
        .get()
        .and_then(|u| u.lock().ok().map(|s| s.clone()))
        .unwrap_or_default();
    if let Some(path) = url.strip_prefix("file://") {
        if let Ok(map) = store().lock() {
            let mut entries = Vec::new();
            for (col, docs) in map.iter() {
                entries.push(format!("{}:[{}]", json::escape_json(col), docs.join(",")));
            }
            let _ = fs::write(path, format!("{{{}}}", entries.join(",")));
        }
    }
}

pub fn connect(url: &str) -> Result<(), String> {
    let lock = NOSQL_URL.get_or_init(|| Mutex::new(String::new()));
    if let Ok(mut u) = lock.lock() {
        *u = url.to_string();
    }
    if let Some(path) = url.strip_prefix("file://") {
        if let Ok(raw) = fs::read_to_string(path) {
            let mut tmp_heap = GcHeap::new();
            if let Ok(Value::Obj(rid)) = json::parse_json(&mut tmp_heap, &raw) {
                if let Some(Obj::Record(m)) = tmp_heap.get(rid).cloned() {
                    if let Ok(mut map) = store().lock() {
                        map.clear();
                        for (col, list_val) in m {
                            if let Value::Obj(lid) = list_val {
                                if let Some(Obj::List(items)) = tmp_heap.get(lid) {
                                    let docs = items
                                        .iter()
                                        .map(|d| json::to_json(&tmp_heap, d))
                                        .collect();
                                    map.insert(col, docs);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn doc_matches(heap: &mut GcHeap, doc_json: &str, filter_map: &HashMap<String, Value>, caller_heap: &GcHeap) -> bool {
    if filter_map.is_empty() {
        return true;
    }
    let parsed = match json::parse_json(heap, doc_json) {
        Ok(Value::Obj(id)) => match heap.get(id) {
            Some(Obj::Record(m)) => m.clone(),
            _ => return false,
        },
        _ => return false,
    };
    for (k, fv) in filter_map {
        let f_json = json::to_json(caller_heap, fv);
        match parsed.get(k) {
            Some(dv) => {
                if json::to_json(heap, dv) != f_json {
                    return false;
                }
            }
            None => return false,
        }
    }
    true
}

pub fn collection_call(
    heap: &mut GcHeap,
    col_name: &str,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    match method {
        "insert" | "insertOne" => {
            let doc_val = *args
                .first()
                .ok_or_else(|| format!("nosql.collection(\"{}\").insert(doc) expects 1 record.", col_name))?;
            let mut doc_map = match doc_val {
                Value::Obj(id) => match heap.get(id) {
                    Some(Obj::Record(m)) => m.clone(),
                    Some(Obj::Instance(inst)) => inst.fields.clone(),
                    _ => return Err("insert(doc) expects a record or object.".to_string()),
                },
                _ => return Err("insert(doc) expects a record or object.".to_string()),
            };
            if !doc_map.contains_key("_id") {
                let seq = NEXT_DOC_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                doc_map.insert("_id".to_string(), heap.alloc_string(format!("doc_{}", seq)));
            }
            let rec_val = heap.alloc_record(doc_map);
            let doc_json = json::to_json(heap, &rec_val);
            if let Ok(mut map) = store().lock() {
                map.entry(col_name.to_string()).or_default().push(doc_json);
            }
            persist_if_file();
            Ok(rec_val)
        }
        "find" | "findOne" => {
            let filter_map = match args.first().copied() {
                Some(Value::Obj(id)) => match heap.get(id) {
                    Some(Obj::Record(m)) => m.clone(),
                    _ => HashMap::new(),
                },
                _ => HashMap::new(),
            };
            let docs = store()
                .lock()
                .map_err(|_| "NoSQL lock error.".to_string())?
                .get(col_name)
                .cloned()
                .unwrap_or_default();
            let mut tmp_heap = GcHeap::new();
            let mut matched = Vec::new();
            for dj in docs {
                if doc_matches(&mut tmp_heap, &dj, &filter_map, heap) {
                    let parsed = json::parse_json(heap, &dj)?;
                    if method == "findOne" {
                        return Ok(parsed);
                    }
                    matched.push(parsed);
                }
            }
            if method == "findOne" {
                Ok(Value::Null)
            } else {
                Ok(heap.alloc_list(matched))
            }
        }
        "update" | "updateOne" => {
            if args.len() < 2 {
                return Err("nosql update(filter, patch) expects 2 records.".to_string());
            }
            let filter_map = match args[0] {
                Value::Obj(id) => match heap.get(id) {
                    Some(Obj::Record(m)) => m.clone(),
                    _ => HashMap::new(),
                },
                _ => HashMap::new(),
            };
            let patch_map = match args[1] {
                Value::Obj(id) => match heap.get(id) {
                    Some(Obj::Record(m)) => m.clone(),
                    _ => return Err("update patch must be a record.".to_string()),
                },
                _ => return Err("update patch must be a record.".to_string()),
            };
            let mut updated_count: i64 = 0;
            {
                let mut guard = store().lock().map_err(|_| "NoSQL lock error.".to_string())?;
                if let Some(docs) = guard.get_mut(col_name) {
                    let mut tmp_heap = GcHeap::new();
                    for dj in docs.iter_mut() {
                        if doc_matches(&mut tmp_heap, dj, &filter_map, heap) {
                            if let Ok(Value::Obj(rid)) = json::parse_json(heap, dj) {
                                if let Some(Obj::Record(mut rec)) = heap.get(rid).cloned() {
                                    for (k, v) in &patch_map {
                                        rec.insert(k.clone(), *v);
                                    }
                                    let new_v = heap.alloc_record(rec);
                                    *dj = json::to_json(heap, &new_v);
                                    updated_count += 1;
                                    if method == "updateOne" {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            persist_if_file();
            Ok(Value::Int(updated_count))
        }
        "delete" | "deleteOne" => {
            let filter_map = match args.first().copied() {
                Some(Value::Obj(id)) => match heap.get(id) {
                    Some(Obj::Record(m)) => m.clone(),
                    _ => HashMap::new(),
                },
                _ => HashMap::new(),
            };
            let mut deleted_count: i64 = 0;
            {
                let mut guard = store().lock().map_err(|_| "NoSQL lock error.".to_string())?;
                if let Some(docs) = guard.get_mut(col_name) {
                    let mut tmp_heap = GcHeap::new();
                    let mut kept = Vec::with_capacity(docs.len());
                    for dj in docs.drain(..) {
                        let is_match = doc_matches(&mut tmp_heap, &dj, &filter_map, heap);
                        if is_match && (method == "delete" || deleted_count == 0) {
                            deleted_count += 1;
                        } else {
                            kept.push(dj);
                        }
                    }
                    *docs = kept;
                }
            }
            persist_if_file();
            Ok(Value::Int(deleted_count))
        }
        _ => Err(format!("Unknown nosql collection method '{}'.", method)),
    }
}
