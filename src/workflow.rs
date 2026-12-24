use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::db;
use crate::gc::GcHeap;
use crate::json;
use crate::object::{Obj, Value};

#[derive(Clone)]
struct WorkflowInstance {
    id: String,
    name: String,
    steps: Vec<String>,
    step_index: usize,
    status: String,
    payload_json: String,
    history: Vec<(String, String, String, String)>,
}

static WORKFLOW_DEFS: OnceLock<Mutex<HashMap<String, Vec<String>>>> = OnceLock::new();
static WORKFLOW_INSTANCES: OnceLock<Mutex<HashMap<String, WorkflowInstance>>> = OnceLock::new();
static NEXT_WF_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn defs() -> &'static Mutex<HashMap<String, Vec<String>>> {
    WORKFLOW_DEFS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn instances() -> &'static Mutex<HashMap<String, WorkflowInstance>> {
    WORKFLOW_INSTANCES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn instance_to_value(heap: &mut GcHeap, inst: &WorkflowInstance) -> Value {
    let mut rec = HashMap::new();
    rec.insert("id".to_string(), heap.alloc_string(&inst.id));
    rec.insert("name".to_string(), heap.alloc_string(&inst.name));
    rec.insert("status".to_string(), heap.alloc_string(&inst.status));
    let cur_step = inst
        .steps
        .get(inst.step_index)
        .cloned()
        .unwrap_or_else(|| "DONE".to_string());
    rec.insert("currentStep".to_string(), heap.alloc_string(cur_step));
    let payload = json::parse_json(heap, &inst.payload_json).unwrap_or(Value::Null);
    rec.insert("payload".to_string(), payload);

    let mut hist_vals = Vec::with_capacity(inst.history.len());
    for (step, action, actor, at) in &inst.history {
        let mut h = HashMap::new();
        h.insert("step".to_string(), heap.alloc_string(step));
        h.insert("action".to_string(), heap.alloc_string(action));
        h.insert("actor".to_string(), heap.alloc_string(actor));
        h.insert("at".to_string(), heap.alloc_string(at));
        hist_vals.push(heap.alloc_record(h));
    }
    rec.insert("history".to_string(), heap.alloc_list(hist_vals));
    heap.alloc_record(rec)
}

pub fn call_workflow(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "define" => {
            if args.len() != 2 {
                return Err("workflow.define(name, stepsList) expects 2 inputs.".to_string());
            }
            let name = args[0].display(heap);
            let steps = match args[1] {
                Value::Obj(lid) => match heap.get(lid) {
                    Some(Obj::List(items)) => items
                        .iter()
                        .map(|v| match v {
                            Value::Obj(rid) => match heap.get(*rid) {
                                Some(Obj::Record(m)) => m
                                    .get("name")
                                    .map(|nv| nv.display(heap))
                                    .unwrap_or_else(|| v.display(heap)),
                                _ => v.display(heap),
                            },
                            _ => v.display(heap),
                        })
                        .collect::<Vec<_>>(),
                    _ => return Err("workflow.define second input must be a list of steps.".to_string()),
                },
                _ => return Err("workflow.define second input must be a list of steps.".to_string()),
            };
            if steps.is_empty() {
                return Err("workflow.define requires at least 1 step.".to_string());
            }
            if let Ok(mut map) = defs().lock() {
                map.insert(name, steps);
            }
            Ok(Value::Bool(true))
        }
        "start" => {
            if args.is_empty() {
                return Err("workflow.start(name, [payload]) expects at least 1 input.".to_string());
            }
            let name = args[0].display(heap);
            let steps = defs()
                .lock()
                .ok()
                .and_then(|m| m.get(&name).cloned())
                .ok_or_else(|| format!("Unknown workflow '{}'. Call workflow.define(...) first.", name))?;
            let payload_json = args
                .get(1)
                .map(|v| json::to_json(heap, v))
                .unwrap_or_else(|| "{}".to_string());
            let seq = NEXT_WF_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let id = format!("wf_{}", seq);
            let first_step = steps[0].clone();
            let inst = WorkflowInstance {
                id: id.clone(),
                name,
                steps,
                step_index: 0,
                status: "RUNNING".to_string(),
                payload_json,
                history: vec![(
                    first_step,
                    "START".to_string(),
                    "system".to_string(),
                    db::now_iso_utc(),
                )],
            };
            let val = instance_to_value(heap, &inst);
            if let Ok(mut map) = instances().lock() {
                map.insert(id, inst);
            }
            Ok(val)
        }
        "advance" => {
            if args.len() < 2 {
                return Err("workflow.advance(instanceId, action, [actor]) expects at least 2 inputs.".to_string());
            }
            let id = args[0].display(heap);
            let action = args[1].display(heap);
            let actor = args
                .get(2)
                .map(|v| v.display(heap))
                .unwrap_or_else(|| "system".to_string());

            let updated = {
                let mut map = instances().lock().map_err(|_| "Workflow lock error.".to_string())?;
                let inst = map
                    .get_mut(&id)
                    .ok_or_else(|| format!("Workflow instance '{}' not found.", id))?;
                if inst.status != "RUNNING" {
                    return Err(format!(
                        "Workflow '{}' is already {} and cannot be advanced.",
                        id, inst.status
                    ));
                }
                let cur_step = inst
                    .steps
                    .get(inst.step_index)
                    .cloned()
                    .unwrap_or_else(|| "DONE".to_string());
                inst.history
                    .push((cur_step, action.clone(), actor, db::now_iso_utc()));
                if action.eq_ignore_ascii_case("reject") || action.eq_ignore_ascii_case("cancel") {
                    inst.status = "REJECTED".to_string();
                } else if inst.step_index + 1 >= inst.steps.len() {
                    inst.step_index = inst.steps.len();
                    inst.status = "COMPLETED".to_string();
                } else {
                    inst.step_index += 1;
                }
                inst.clone()
            };
            Ok(instance_to_value(heap, &updated))
        }
        "status" => {
            let id = args
                .first()
                .map(|v| v.display(heap))
                .ok_or("workflow.status(instanceId) expects 1 input.")?;
            let inst = instances()
                .lock()
                .ok()
                .and_then(|m| m.get(&id).cloned())
                .ok_or_else(|| format!("Workflow instance '{}' not found.", id))?;
            Ok(instance_to_value(heap, &inst))
        }
        _ => Err(format!("Unknown workflow method '{}'.", method)),
    }
}
