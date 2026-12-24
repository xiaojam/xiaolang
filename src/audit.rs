use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::db;
use crate::gc::GcHeap;
use crate::json;
use crate::log;
use crate::object::Value;

static NEXT_AUDIT_ID: AtomicU64 = AtomicU64::new(1);

pub fn record_audit(
    heap: &mut GcHeap,
    entity: &str,
    record_id: &str,
    action: &str,
    actor: &str,
    old_json: Option<&str>,
    new_json: Option<&str>,
) {
    let seq = NEXT_AUDIT_ID.fetch_add(1, Ordering::Relaxed);
    let id = format!("audit_{}", seq);
    let trace_id = log::get_trace_id().unwrap_or_default();
    let created_at = db::now_iso_utc();

    if db::write_audit_log(
        &id,
        entity,
        record_id,
        action,
        actor,
        old_json.unwrap_or(""),
        new_json.unwrap_or(""),
        &trace_id,
        &created_at,
    )
    .is_err()
    {
        let mut meta = HashMap::new();
        meta.insert("id".to_string(), heap.alloc_string(&id));
        meta.insert("entity".to_string(), heap.alloc_string(entity));
        meta.insert("recordId".to_string(), heap.alloc_string(record_id));
        meta.insert("action".to_string(), heap.alloc_string(action));
        meta.insert("actor".to_string(), heap.alloc_string(actor));
        if let Some(oj) = old_json {
            meta.insert("oldValue".to_string(), heap.alloc_string(oj));
        }
        if let Some(nj) = new_json {
            meta.insert("newValue".to_string(), heap.alloc_string(nj));
        }
        let meta_val = heap.alloc_record(meta);
        let msg = format!("Audit {} {} ({})", action, entity, record_id);
        log::write_log("AUDIT", heap, &msg, Some(meta_val));
    }
}

pub fn serialize_masked(heap: &GcHeap, val: &Value) -> String {
    json::to_json(heap, val)
}
