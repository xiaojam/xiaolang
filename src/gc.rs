use std::collections::HashMap;

use crate::object::{Obj, ObjId, Value};

struct Slot {
    obj: Obj,
    marked: bool,
    size_bytes: usize,
}

pub struct GcHeap {
    slots: Vec<Option<Slot>>,
    free_list: Vec<ObjId>,
    pub bytes_allocated: usize,
    pub next_gc: usize,
}

impl GcHeap {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            free_list: Vec::new(),
            bytes_allocated: 0,
            next_gc: 1024 * 1024,
        }
    }

    pub fn alloc(&mut self, obj: Obj) -> ObjId {
        let size = estimate_size(&obj);
        self.bytes_allocated += size;
        let slot = Some(Slot {
            obj,
            marked: false,
            size_bytes: size,
        });
        if let Some(id) = self.free_list.pop() {
            self.slots[id] = slot;
            id
        } else {
            self.slots.push(slot);
            self.slots.len() - 1
        }
    }

    pub fn alloc_string(&mut self, s: impl Into<String>) -> Value {
        Value::Obj(self.alloc(Obj::String(s.into())))
    }

    pub fn alloc_list(&mut self, items: Vec<Value>) -> Value {
        Value::Obj(self.alloc(Obj::List(items)))
    }

    pub fn alloc_record(&mut self, map: HashMap<String, Value>) -> Value {
        Value::Obj(self.alloc(Obj::Record(map)))
    }

    pub fn get(&self, id: ObjId) -> Option<&Obj> {
        self.slots.get(id).and_then(|s| s.as_ref().map(|x| &x.obj))
    }

    pub fn get_mut(&mut self, id: ObjId) -> Option<&mut Obj> {
        self.slots
            .get_mut(id)
            .and_then(|s| s.as_mut().map(|x| &mut x.obj))
    }

    pub fn should_collect(&self) -> bool {
        self.bytes_allocated > self.next_gc
    }

    pub fn collect(&mut self, roots: &[Value], root_ids: &[ObjId]) {
        let mut gray: Vec<ObjId> = Vec::new();

        for v in roots {
            if let Value::Obj(id) = v {
                self.mark_id(*id, &mut gray);
            }
        }
        for id in root_ids {
            self.mark_id(*id, &mut gray);
        }

        while let Some(id) = gray.pop() {
            self.trace_object(id, &mut gray);
        }

        let mut freed_bytes = 0usize;
        for (id, slot_opt) in self.slots.iter_mut().enumerate() {
            if let Some(slot) = slot_opt {
                if slot.marked {
                    slot.marked = false;
                } else {
                    freed_bytes += slot.size_bytes;
                    *slot_opt = None;
                    self.free_list.push(id);
                }
            }
        }
        self.bytes_allocated = self.bytes_allocated.saturating_sub(freed_bytes);
        self.next_gc = (self.bytes_allocated * 2).max(1024 * 1024);
    }

    fn mark_id(&mut self, id: ObjId, gray: &mut Vec<ObjId>) {
        if let Some(Some(slot)) = self.slots.get_mut(id) {
            if !slot.marked {
                slot.marked = true;
                gray.push(id);
            }
        }
    }

    fn trace_object(&mut self, id: ObjId, gray: &mut Vec<ObjId>) {
        let children: Vec<ObjId> = match self.get(id) {
            Some(Obj::List(items)) => items
                .iter()
                .filter_map(|v| match v {
                    Value::Obj(cid) => Some(*cid),
                    _ => None,
                })
                .collect(),
            Some(Obj::Record(map)) => map
                .values()
                .filter_map(|v| match v {
                    Value::Obj(cid) => Some(*cid),
                    _ => None,
                })
                .collect(),
            Some(Obj::Closure(c)) => c.upvalues.clone(),
            Some(Obj::Upvalue(u)) => match u.closed {
                Some(Value::Obj(cid)) => vec![cid],
                _ => Vec::new(),
            },
            Some(Obj::Class(c)) => {
                let mut ids = Vec::new();
                if let Some(sc) = c.superclass {
                    ids.push(sc);
                }
                ids.extend(c.methods.values().copied());
                ids.extend(c.static_methods.values().copied());
                ids
            }
            Some(Obj::Instance(inst)) => {
                let mut ids = vec![inst.class];
                for v in inst.fields.values() {
                    if let Value::Obj(cid) = v {
                        ids.push(*cid);
                    }
                }
                ids
            }
            Some(Obj::BoundMethod(bm)) => {
                let mut ids = vec![bm.method];
                if let Value::Obj(cid) = bm.receiver {
                    ids.push(cid);
                }
                ids
            }
            Some(Obj::DecoratedFn(df)) => {
                if let Value::Obj(inner_id) = df.inner {
                    vec![inner_id]
                } else {
                    Vec::new()
                }
            }
            Some(Obj::Builder(b)) => {
                let mut ids = vec![b.class_id];
                for v in b.values.values() {
                    if let Value::Obj(vid) = v {
                        ids.push(*vid);
                    }
                }
                ids
            }
            Some(Obj::Repository(r)) => {
                let mut ids = vec![r.entity_class_id];
                for mid in r.custom_methods.values() {
                    ids.push(*mid);
                }
                ids
            }
            Some(Obj::QueryBuilder(qb)) => {
                let mut ids = vec![qb.entity_class_id];
                for (_, _, _, v) in &qb.wheres {
                    if let Value::Obj(vid) = v {
                        ids.push(*vid);
                    }
                }
                for (_, _, _, vals) in &qb.in_clauses {
                    for v in vals {
                        if let Value::Obj(vid) = v {
                            ids.push(*vid);
                        }
                    }
                }
                if let Some((_, _, Value::Obj(vid))) = &qb.having {
                    ids.push(*vid);
                }
                ids
            }
            Some(Obj::Mapper(m)) => {
                let mut ids = Vec::new();
                for v in m.field_fns.values() {
                    if let Value::Obj(vid) = v {
                        ids.push(*vid);
                    }
                }
                ids
            }
            Some(Obj::MapColl(m)) => {
                let mut ids = Vec::new();
                for (k, v) in &m.entries {
                    if let Value::Obj(kid) = k {
                        ids.push(*kid);
                    }
                    if let Value::Obj(vid) = v {
                        ids.push(*vid);
                    }
                }
                ids
            }
            Some(Obj::SetColl(items)) | Some(Obj::StackColl(items)) => items
                .iter()
                .filter_map(|v| match v {
                    Value::Obj(vid) => Some(*vid),
                    _ => None,
                })
                .collect(),
            Some(Obj::QueueColl(items)) => items
                .iter()
                .filter_map(|v| match v {
                    Value::Obj(vid) => Some(*vid),
                    _ => None,
                })
                .collect(),
            Some(Obj::PriorityQueueColl(pq)) => pq
                .items
                .iter()
                .filter_map(|(_, v)| match v {
                    Value::Obj(vid) => Some(*vid),
                    _ => None,
                })
                .collect(),
            Some(Obj::OverloadedFn(ids)) => ids.clone(),
            _ => Vec::new(),
        };

        for cid in children {
            self.mark_id(cid, gray);
        }
    }
}

fn estimate_size(obj: &Obj) -> usize {
    match obj {
        Obj::String(s) => 24 + s.len(),
        Obj::List(v) => 24 + v.len() * std::mem::size_of::<Value>(),
        Obj::Record(m) => 48 + m.len() * 48,
        Obj::Instance(i) => 48 + i.fields.len() * 48,
        Obj::Class(c) => 64 + (c.methods.len() + c.static_methods.len()) * 48,
        _ => 64,
    }
}
