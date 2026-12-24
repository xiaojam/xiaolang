use std::cell::RefCell;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::gc::GcHeap;
use crate::json;
use crate::object::Value;

thread_local! {
    static TRACE_ID: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn set_trace_id(id: Option<String>) {
    TRACE_ID.with(|cell| {
        *cell.borrow_mut() = id;
    });
}

pub fn get_trace_id() -> Option<String> {
    TRACE_ID.with(|cell| cell.borrow().clone())
}

pub fn write_log(level: &str, heap: &GcHeap, msg: &str, meta: Option<Value>) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let meta_json = meta
        .map(|v| json::to_json(heap, &v))
        .unwrap_or_else(|| "{}".to_string());
    if let Some(tid) = get_trace_id() {
        println!(
            "{{\"ts\":{},\"level\":{},\"traceId\":{},\"message\":{},\"meta\":{}}}",
            ts,
            json::escape_json(level),
            json::escape_json(&tid),
            json::escape_json(msg),
            meta_json
        );
    } else {
        println!(
            "{{\"ts\":{},\"level\":{},\"message\":{},\"meta\":{}}}",
            ts,
            json::escape_json(level),
            json::escape_json(msg),
            meta_json
        );
    }
}
