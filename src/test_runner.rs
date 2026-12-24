use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::gc::GcHeap;
use crate::object::{Obj, Value};

#[derive(Clone, Default)]
pub struct MockState {
    pub stubs: HashMap<String, String>, // method -> serialized JSON or "__null__"
    pub calls: HashMap<String, usize>,
}

static MOCK_STORE: OnceLock<Mutex<HashMap<usize, MockState>>> = OnceLock::new();
static NEXT_MOCK_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

fn store() -> &'static Mutex<HashMap<usize, MockState>> {
    MOCK_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn create_mock(heap: &mut GcHeap, _args: &[Value]) -> Result<Value, String> {
    let mid = NEXT_MOCK_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut map) = store().lock() {
        map.insert(mid, MockState::default());
    }
    let id = heap.alloc(Obj::Mock(mid));
    Ok(Value::Obj(id))
}

pub fn invoke_mock(
    heap: &mut GcHeap,
    mid: usize,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    match method {
        "when" => {
            let target_method = args
                .first()
                .map(|v| v.display(heap))
                .ok_or("mock.when(methodName, [args]) expects a method name.")?;
            let id = heap.alloc(Obj::MockWhen(mid, target_method));
            Ok(Value::Obj(id))
        }
        "verify" => {
            let target_method = args
                .first()
                .map(|v| v.display(heap))
                .ok_or("mock.verify(methodName, [times]) expects a method name.")?;
            let expected_times = args.get(1).and_then(|v| match v {
                Value::Int(i) => Some(*i as usize),
                _ => None,
            });
            let actual = store()
                .lock()
                .ok()
                .and_then(|m| m.get(&mid).and_then(|s| s.calls.get(&target_method).copied()))
                .unwrap_or(0);
            if let Some(exp) = expected_times {
                if actual != exp {
                    return Err(format!(
                        "Assertion failed: expected mock.{}() to be called {} time(s), but was called {} time(s).",
                        target_method, exp, actual
                    ));
                }
            } else if actual == 0 {
                return Err(format!(
                    "Assertion failed: expected mock.{}() to be called at least once, but it was never called.",
                    target_method
                ));
            }
            Ok(Value::Bool(true))
        }
        _ => {
            let stub_json = {
                let mut map = store().lock().map_err(|_| "Mock lock error.".to_string())?;
                let st = map.entry(mid).or_default();
                *st.calls.entry(method.to_string()).or_insert(0) += 1;
                st.stubs.get(method).cloned()
            };
            match stub_json {
                Some(raw) if raw == "__null__" => Ok(Value::Null),
                Some(raw) => crate::json::parse_json(heap, &raw),
                None => Ok(Value::Null),
            }
        }
    }
}

pub fn invoke_mock_when(
    heap: &mut GcHeap,
    mid: usize,
    target_method: &str,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    if method != "returns" {
        return Err(format!("mock.when(...).{}() is unknown; use .returns(value).", method));
    }
    let val = args.first().copied().unwrap_or(Value::Null);
    let serialized = if matches!(val, Value::Null) {
        "__null__".to_string()
    } else {
        crate::json::to_json(heap, &val)
    };
    if let Ok(mut map) = store().lock() {
        map.entry(mid)
            .or_default()
            .stubs
            .insert(target_method.to_string(), serialized);
    }
    let id = heap.alloc(Obj::Mock(mid));
    Ok(Value::Obj(id))
}
