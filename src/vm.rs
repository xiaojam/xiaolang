use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};

use crate::auth;
use crate::cache;
use crate::chunk::{ConstantValue, FunctionData, OpCode};
use crate::compiler::Compiler;
use crate::cron;
use crate::db;
use crate::env;
use crate::gc::GcHeap;
use crate::http_client;
use crate::http_runtime::{self, ParsedRequest, VmResponse};
use crate::json;
use crate::lexer::Lexer;
use crate::log;
use crate::mq;
use crate::object::*;
use crate::parser::Parser;
use crate::stdlib;
use crate::storage;
use crate::typecheck::TypeChecker;
use crate::validate;

static CHANNELS: OnceLock<Mutex<HashMap<usize, (mpsc::Sender<ValueForChan>, Arc<Mutex<mpsc::Receiver<ValueForChan>>>)>>> = OnceLock::new();
static NEXT_CHAN_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

static TASKS: OnceLock<
    Mutex<HashMap<usize, Arc<Mutex<Option<std::thread::JoinHandle<Result<SendValue, String>>>>>>>,
> = OnceLock::new();
static NEXT_TASK_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

static JOB_HANDLERS: OnceLock<Mutex<HashMap<String, SendClosure>>> = OnceLock::new();
static DEAD_LETTERS: OnceLock<Mutex<Vec<DeadLetter>>> = OnceLock::new();
static ROUTE_LIMITERS: OnceLock<Mutex<HashMap<String, (u64, std::time::Instant)>>> = OnceLock::new();
static NEXT_RATE_LIMIT_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
static NEXT_CB_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
static CIRCUIT_BREAKERS: OnceLock<Mutex<HashMap<String, CircuitState>>> = OnceLock::new();

#[derive(Clone, Default)]
struct CircuitState {
    failures: usize,
    open_until: Option<std::time::Instant>,
    half_open: bool,
}
static NEXT_UUID_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Clone)]
struct DeadLetter {
    job: String,
    payload: SendValue,
    error: String,
    attempts: usize,
}

#[derive(Clone)]
enum SendConstant {
    Int(i64),
    Float(f64),
    String(String),
    Function(SendFunction),
}

#[derive(Clone)]
struct SendFunction {
    name: String,
    min_arity: usize,
    arity: usize,
    upvalues: Vec<crate::chunk::UpvalueDesc>,
    code: Vec<OpCode>,
    lines: Vec<usize>,
    constants: Vec<SendConstant>,
}

#[derive(Clone)]
struct SendClosure {
    function: SendFunction,
    upvalues: Vec<SendValue>,
}

#[derive(Clone)]
enum SendValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Secret(String),
    List(Vec<SendValue>),
    Record(HashMap<String, SendValue>),
    Closure(SendClosure),
    MsgChannel(crate::object::ChannelObj),
}

#[derive(Clone)]
enum ValueForChan {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

struct CallFrame {
    closure: ObjId,
    ip: usize,
    slot_base: usize,
    cleanups: Vec<ObjId>,
}

struct TryHandler {
    catch_ip: usize,
    frame_depth: usize,
    stack_len: usize,
}

#[derive(Clone)]
struct RouteEntry {
    method: String,
    path: String,
    handler: Value,
    raw_response: bool,
    custom_message: Option<String>,
}

pub struct VM {
    pub heap: GcHeap,
    stack: Vec<Value>,
    frames: Vec<CallFrame>,
    globals: HashMap<String, Value>,
    open_upvalues: Vec<ObjId>,
    try_handlers: Vec<TryHandler>,
    routes: Vec<RouteEntry>,
    ws_routes: Vec<(String, Value)>,
    static_dirs: Vec<(String, String)>,
    middlewares: Vec<Value>,
    error_handler: Option<Value>,
    cors_config: http_runtime::CorsConfig,
    rate_limit: Option<(u64, u64)>,
    idempotent_enabled: bool,
    pub test_mode: bool,
    pub test_passed: usize,
    pub test_failed: usize,
    exports: HashMap<String, Value>,
    loaded_modules: HashSet<String>,
    source_name: String,
    extensions: HashMap<(String, String), ObjId>,
}

impl VM {
    pub fn new(source_name: &str) -> Self {
        let mut vm = Self {
            heap: GcHeap::new(),
            stack: Vec::with_capacity(2048),
            frames: Vec::with_capacity(256),
            globals: HashMap::new(),
            open_upvalues: Vec::new(),
            try_handlers: Vec::new(),
            routes: Vec::new(),
            ws_routes: Vec::new(),
            static_dirs: Vec::new(),
            middlewares: Vec::new(),
            error_handler: None,
            cors_config: http_runtime::CorsConfig::default(),
            rate_limit: None,
            idempotent_enabled: false,
            test_mode: false,
            test_passed: 0,
            test_failed: 0,
            exports: HashMap::new(),
            loaded_modules: HashSet::new(),
            source_name: source_name.to_string(),
            extensions: HashMap::new(),
        };
        vm.register_builtins();
        vm
    }

    fn register_builtins(&mut self) {
        self.define_native("toJson", None, native_json);
        self.define_native("textResponse", None, native_text);
        self.define_native("fromJson", Some(1), native_parse_json);
        self.define_native("validate", Some(2), validate::native_validate);
        self.define_native("length", Some(1), native_len);
        self.define_native("push", Some(2), native_push);
        self.define_native("pop", Some(1), native_pop);
        self.define_native("toText", Some(1), native_str);
        self.define_native("secret", Some(1), native_secret);
        self.define_native("toNumber", Some(1), native_int);
        self.define_native("toDecimal", Some(1), native_float);
        self.define_native("toYesNo", Some(1), native_bool);
        self.define_native("typeOf", Some(1), native_typeof);
        self.define_native("isEmpty", Some(1), native_is_empty);
        self.define_native("range", None, native_range);
        self.define_native("paginate", Some(3), stdlib::paginate);
        self.define_native("parsePageParams", Some(1), stdlib::parse_page_params);
        self.define_native("input", None, native_input);
        self.define_native("Ok", Some(1), native_ok);
        self.define_native("Err", Some(1), native_err);
        self.define_native("chan", Some(0), native_chan_stub);
        self.define_native("test", Some(2), native_test_stub);
        self.define_native("mock", None, crate::test_runner::create_mock);
        self.define_native("assertEquals", Some(2), native_assert_eq_stub);
        self.define_native("assertTrue", Some(1), native_assert_true_stub);
        self.define_native("assertThrows", Some(1), native_chan_stub);
        self.define_native("step", Some(1), native_step);

        let globals_to_alloc = [
            ("server", Obj::Server),
            ("database", Obj::Database),
            ("mongo", Obj::Mongo),
            ("cache", Obj::Cache),
            ("storage", Obj::Storage),
            ("messages", Obj::Messages),
            ("cron", Obj::Cron),
            ("web", Obj::WebClient),
            ("settings", Obj::Settings),
            ("log", Obj::Log),
            ("security", Obj::Security),
            ("assert", Obj::Assert),
            ("fs", Obj::Fs),
            ("time", Obj::Time),
            ("math", Obj::Math),
            ("strings", Obj::Strings),
            ("pattern", Obj::Pattern),
            ("report", Obj::Report),
            ("job", Obj::Job),
            ("mail", Obj::Mail),
            ("notify", Obj::Notify),
            ("uuid", Obj::Uuid),
            ("date", Obj::DateNs),
            ("dateTime", Obj::DateTimeNs),
            ("zonedDateTime", Obj::ZonedDateTimeNs),
            ("instant", Obj::InstantNs),
            ("year", Obj::YearNs),
            ("yearMonth", Obj::YearMonthNs),
            ("monthDay", Obj::MonthDayNs),
            ("bigDecimal", Obj::BigDecimalNs),
            ("encode", Obj::Encode),
            ("hash", Obj::Hash),
            ("file", Obj::File),
            ("path", Obj::Path),
            ("nosql", Obj::Nosql),
            ("migrate", Obj::Migrate),
            ("resources", Obj::Resources),
            ("template", Obj::Template),
            ("i18n", Obj::I18n),
            ("features", Obj::Features),
            ("workflow", Obj::Workflow),
            ("map", Obj::MapNs(false)),
            ("orderedMap", Obj::MapNs(true)),
            ("set", Obj::SetNs),
            ("queue", Obj::QueueNs),
            ("stack", Obj::StackNs),
            ("priorityQueue", Obj::PriorityQueueNs),
            ("channel", Obj::ChannelNs),
            ("list", Obj::ListNs),
            ("plugin", Obj::PluginNs),
        ];
        for (name, obj) in globals_to_alloc {
            let id = self.heap.alloc(obj);
            self.globals.insert(name.to_string(), Value::Obj(id));
        }
    }

    fn define_native(&mut self, name: &str, arity: Option<usize>, func: NativeFnPtr) {
        let id = self.heap.alloc(Obj::NativeFn(NativeFnObj {
            name: name.to_string(),
            arity,
            func,
        }));
        self.globals.insert(name.to_string(), Value::Obj(id));
    }

    fn alloc_checked(&mut self, obj: Obj) -> ObjId {
        if self.heap.should_collect() {
            let mut roots = self.stack.clone();
            roots.extend(self.globals.values().copied());
            roots.extend(self.middlewares.iter().copied());
            roots.extend(self.routes.iter().map(|r| r.handler));
            roots.extend(self.ws_routes.iter().map(|w| w.1));
            roots.extend(self.exports.values().copied());
            let mut root_ids: Vec<ObjId> = self.frames.iter().map(|f| f.closure).collect();
            for f in &self.frames {
                root_ids.extend(f.cleanups.iter().copied());
            }
            root_ids.extend(self.extensions.values().copied());
            root_ids.extend(self.open_upvalues.iter().copied());
            self.heap.collect(&roots, &root_ids);
        }
        self.heap.alloc(obj)
    }

    pub fn interpret(&mut self, func: Rc<FunctionData>) -> Result<Value, String> {
        let closure_id = self.alloc_checked(Obj::Closure(ClosureObj {
            function: func,
            upvalues: Vec::new(),
        }));
        self.stack.push(Value::Obj(closure_id));
        self.frames.push(CallFrame {
            closure: closure_id,
            ip: 0,
            slot_base: 0,
            cleanups: Vec::new(),
        });
        self.run(0)
    }

    fn current_frame(&self) -> &CallFrame {
        self.frames.last().unwrap()
    }

    fn current_frame_mut(&mut self) -> &mut CallFrame {
        self.frames.last_mut().unwrap()
    }

    fn current_fn(&self) -> Rc<FunctionData> {
        let cid = self.current_frame().closure;
        match self.heap.get(cid) {
            Some(Obj::Closure(c)) => Rc::clone(&c.function),
            _ => unreachable!("Frame closure missing"),
        }
    }

    fn pop_stack(&mut self) -> Result<Value, String> {
        self.stack
            .pop()
            .ok_or_else(|| "Internal VM error: stack underflow.".to_string())
    }

    fn peek_stack(&self) -> Result<Value, String> {
        self.stack
            .last()
            .copied()
            .ok_or_else(|| "Internal VM error: empty stack.".to_string())
    }

    fn get_string_const(&self, idx: usize) -> Result<String, String> {
        let f = self.current_fn();
        match f.chunk.constants.get(idx) {
            Some(ConstantValue::String(s)) => Ok(s.clone()),
            _ => Err("Internal VM error: expected text constant.".to_string()),
        }
    }

    fn run(&mut self, stop_frame_depth: usize) -> Result<Value, String> {
        loop {
            let f = self.current_fn();
            let ip = self.current_frame().ip;
            if ip >= f.chunk.code.len() {
                return Ok(Value::Null);
            }
            let op = f.chunk.code[ip].clone();
            let line = f.chunk.lines.get(ip).copied().unwrap_or(0);
            let slot_base = self.current_frame().slot_base;
            self.current_frame_mut().ip += 1;

            let step_res: Result<Option<Value>, String> = match op {
                OpCode::Constant(idx) => {
                    let c = f.chunk.constants[idx].clone();
                    let val = match c {
                        ConstantValue::Int(i) => Value::Int(i),
                        ConstantValue::Float(fl) => Value::Float(fl),
                        ConstantValue::String(s) => self.heap.alloc_string(s),
                        ConstantValue::Function(_) => Value::Null,
                    };
                    self.stack.push(val);
                    Ok(None)
                }
                OpCode::Null => {
                    self.stack.push(Value::Null);
                    Ok(None)
                }
                OpCode::True => {
                    self.stack.push(Value::Bool(true));
                    Ok(None)
                }
                OpCode::False => {
                    self.stack.push(Value::Bool(false));
                    Ok(None)
                }
                OpCode::Pop => {
                    let _ = self.pop_stack()?;
                    Ok(None)
                }
                OpCode::Dup => {
                    let top = self.peek_stack()?;
                    self.stack.push(top);
                    Ok(None)
                }
                OpCode::GetLocal(slot) => {
                    let val = self.stack[slot_base + slot];
                    self.stack.push(val);
                    Ok(None)
                }
                OpCode::SetLocal(slot) => {
                    let val = self.peek_stack()?;
                    self.stack[slot_base + slot] = val;
                    Ok(None)
                }
                OpCode::GetGlobal(idx) => {
                    let name = self.get_string_const(idx)?;
                    if let Some(v) = self.globals.get(&name).copied() {
                        self.stack.push(v);
                        Ok(None)
                    } else {
                        Err(format!("Undefined variable or function '{}'.", name))
                    }
                }
                OpCode::DefineGlobal(idx) => {
                    let name = self.get_string_const(idx)?;
                    let val = self.pop_stack()?;
                    let mut handled_overload = false;
                    if let (Some(Value::Obj(existing_id)), Value::Obj(new_id)) =
                        (self.globals.get(&name).copied(), val)
                    {
                        if matches!(self.heap.get(new_id), Some(Obj::Closure(_))) {
                            match self.heap.get(existing_id).cloned() {
                                Some(Obj::Closure(_)) => {
                                    let oid = self.alloc_checked(Obj::OverloadedFn(vec![existing_id, new_id]));
                                    self.globals.insert(name.clone(), Value::Obj(oid));
                                    handled_overload = true;
                                }
                                Some(Obj::OverloadedFn(mut ids)) => {
                                    ids.push(new_id);
                                    if let Some(Obj::OverloadedFn(slot)) = self.heap.get_mut(existing_id) {
                                        *slot = ids;
                                    }
                                    handled_overload = true;
                                }
                                _ => {}
                            }
                        }
                    }
                    if !handled_overload {
                        self.globals.insert(name, val);
                    }
                    Ok(None)
                }
                OpCode::SetGlobal(idx) => {
                    let name = self.get_string_const(idx)?;
                    let val = self.peek_stack()?;
                    if self.globals.contains_key(&name) {
                        self.globals.insert(name, val);
                        Ok(None)
                    } else {
                        Err(format!("Cannot assign to undefined variable '{}'.", name))
                    }
                }
                OpCode::GetUpvalue(idx) => {
                    let cid = self.current_frame().closure;
                    let uvid = match self.heap.get(cid) {
                        Some(Obj::Closure(c)) => c.upvalues[idx],
                        _ => return Err("Missing closure for upvalue.".to_string()),
                    };
                    let val = match self.heap.get(uvid) {
                        Some(Obj::Upvalue(u)) => match u.closed {
                            Some(v) => v,
                            None => self.stack[u.location],
                        },
                        _ => return Err("Missing upvalue.".to_string()),
                    };
                    self.stack.push(val);
                    Ok(None)
                }
                OpCode::SetUpvalue(idx) => {
                    let val = self.peek_stack()?;
                    let cid = self.current_frame().closure;
                    let uvid = match self.heap.get(cid) {
                        Some(Obj::Closure(c)) => c.upvalues[idx],
                        _ => return Err("Missing closure for upvalue.".to_string()),
                    };
                    let loc = match self.heap.get(uvid) {
                        Some(Obj::Upvalue(u)) => {
                            if u.closed.is_some() {
                                None
                            } else {
                                Some(u.location)
                            }
                        }
                        _ => None,
                    };
                    if let Some(l) = loc {
                        self.stack[l] = val;
                    } else if let Some(Obj::Upvalue(u)) = self.heap.get_mut(uvid) {
                        u.closed = Some(val);
                    }
                    Ok(None)
                }
                OpCode::CloseUpvalue => {
                    let top_idx = self.stack.len() - 1;
                    self.close_upvalues(top_idx);
                    self.stack.pop();
                    Ok(None)
                }
                OpCode::Jump(target) => {
                    self.current_frame_mut().ip = target;
                    Ok(None)
                }
                OpCode::JumpIfFalse(target) => {
                    let cond = self.peek_stack()?;
                    if !cond.is_truthy(&self.heap) {
                        self.current_frame_mut().ip = target;
                    }
                    Ok(None)
                }
                OpCode::Loop(target) => {
                    self.current_frame_mut().ip = target;
                    Ok(None)
                }
                OpCode::Show => {
                    let val = self.pop_stack()?;
                    println!("{}", val.display(&self.heap));
                    Ok(None)
                }
                OpCode::Closure(idx) => {
                    let fn_data = match f.chunk.constants[idx].clone() {
                        ConstantValue::Function(fd) => fd,
                        _ => return Err("Expected function constant.".to_string()),
                    };
                    let cur_cid = self.current_frame().closure;
                    let parent_ups = match self.heap.get(cur_cid) {
                        Some(Obj::Closure(c)) => c.upvalues.clone(),
                        _ => Vec::new(),
                    };
                    let mut uv_ids = Vec::with_capacity(fn_data.upvalues.len());
                    for uv in &fn_data.upvalues {
                        if uv.is_local {
                            uv_ids.push(self.capture_upvalue(slot_base + uv.index));
                        } else {
                            uv_ids.push(parent_ups[uv.index]);
                        }
                    }
                    let cid = self.alloc_checked(Obj::Closure(ClosureObj {
                        function: fn_data,
                        upvalues: uv_ids,
                    }));
                    self.stack.push(Value::Obj(cid));
                    Ok(None)
                }
                OpCode::Call(argc) => self.do_call(argc as usize).map(|_| None),
                OpCode::Invoke(m_idx, argc) => {
                    let m_name = self.get_string_const(m_idx)?;
                    self.do_invoke(&m_name, argc as usize).map(|_| None)
                }
                OpCode::Make(argc) => {
                    let argc = argc as usize;
                    let cls_pos = self.stack.len() - 1 - argc;
                    let cls_val = self.stack[cls_pos];
                    let cls_id = match cls_val {
                        Value::Obj(id) if matches!(self.heap.get(id), Some(Obj::Class(_))) => id,
                        _ => return Err("You can only use 'make' with a class.".to_string()),
                    };
                    let inst_id = self.alloc_checked(Obj::Instance(InstanceObj {
                        class: cls_id,
                        fields: HashMap::new(),
                    }));
                    let inst_val = Value::Obj(inst_id);
                    self.stack[cls_pos] = inst_val;

                    let init_method = self.find_method(cls_id, "init");
                    if let Some(mid) = init_method {
                        let stop_depth = self.frames.len();
                        self.call_closure_id(mid, argc)?;
                        let _ = self.run(stop_depth)?;
                        self.stack.push(inst_val);
                    } else if argc != 0 {
                        return Err(format!(
                            "This class takes no inputs in 'make', but {} were given.",
                            argc
                        ));
                    }
                    if argc > 0 {
                        self.validate_instance(cls_id, inst_id)?;
                    }
                    Ok(None)
                }
                OpCode::Return => {
                    let result = self.pop_stack()?;
                    let finished = self.frames.pop().unwrap();
                    for cid in finished.cleanups.into_iter().rev() {
                        let _ = self.call_handler(Value::Obj(cid), vec![]);
                    }
                    self.close_upvalues(finished.slot_base);
                    self.stack.truncate(finished.slot_base);
                    if self.frames.len() <= stop_frame_depth {
                        Ok(Some(result))
                    } else {
                        self.stack.push(result);
                        Ok(None)
                    }
                }
                OpCode::PushCleanup => {
                    let val = self.pop_stack()?;
                    if let Value::Obj(cid) = val {
                        if let Some(frame) = self.frames.last_mut() {
                            frame.cleanups.push(cid);
                        }
                    }
                    Ok(None)
                }
                OpCode::RegisterExtension(type_idx, method_idx) => {
                    let tname = self.get_string_const(type_idx)?;
                    let mname = self.get_string_const(method_idx)?;
                    let val = self.pop_stack()?;
                    if let Value::Obj(cid) = val {
                        self.extensions.insert((tname, mname), cid);
                    }
                    Ok(None)
                }
                OpCode::Class(idx) => {
                    let name = self.get_string_const(idx)?;
                    let cid = self.alloc_checked(Obj::Class(ClassObj {
                        name,
                        superclass: None,
                        methods: HashMap::new(),
                        static_methods: HashMap::new(),
                        static_fields: HashMap::new(),
                        field_rules: HashMap::new(),
                        has_builder: false,
                        entity_meta: None,
                        json_meta: None,
                    }));
                    self.stack.push(Value::Obj(cid));
                    Ok(None)
                }
                OpCode::AddFieldRule(f_idx, r_idx) => {
                    let fname = self.get_string_const(f_idx)?;
                    let rules_str = self.get_string_const(r_idx)?;
                    let rules: Vec<String> = rules_str
                        .split('|')
                        .map(|s| s.to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let cls_val = self.peek_stack()?;
                    if let Value::Obj(cid) = cls_val {
                        if let Some(Obj::Class(c)) = self.heap.get_mut(cid) {
                            c.field_rules.insert(fname, rules);
                        }
                    }
                    Ok(None)
                }
                OpCode::EnableBuilder => {
                    let cls_val = self.peek_stack()?;
                    if let Value::Obj(cid) = cls_val {
                        if let Some(Obj::Class(c)) = self.heap.get_mut(cid) {
                            c.has_builder = true;
                        }
                    }
                    Ok(None)
                }
                OpCode::SetEntityMeta(idx) => {
                    let raw = self.get_string_const(idx)?;
                    let meta = EntityMeta::from_wire(&raw);
                    let cls_val = self.peek_stack()?;
                    if let Value::Obj(cid) = cls_val {
                        if let Some(Obj::Class(c)) = self.heap.get_mut(cid) {
                            c.entity_meta = Some(meta);
                        }
                    }
                    Ok(None)
                }
                OpCode::SetJsonMeta(idx) => {
                    let raw = self.get_string_const(idx)?;
                    let jm = JsonClassMeta::from_wire(&raw);
                    let cls_val = self.peek_stack()?;
                    if let Value::Obj(cid) = cls_val {
                        if let Some(Obj::Class(c)) = self.heap.get_mut(cid) {
                            c.json_meta = Some(jm);
                        }
                    }
                    Ok(None)
                }
                OpCode::DefineMapper(n_idx, t_idx) => {
                    let name = self.get_string_const(n_idx)?;
                    let target_type = self.get_string_const(t_idx)?;
                    let mid = self.alloc_checked(Obj::Mapper(MapperObj {
                        name: name.clone(),
                        target_type,
                        field_fns: HashMap::new(),
                        ignores: Vec::new(),
                    }));
                    let mv = Value::Obj(mid);
                    self.globals.insert(name, mv);
                    self.stack.push(mv);
                    Ok(None)
                }
                OpCode::MapperRule(f_idx) => {
                    let fname = self.get_string_const(f_idx)?;
                    let fn_val = self.pop_stack()?;
                    let mapper_val = self.peek_stack()?;
                    if let Value::Obj(mid) = mapper_val {
                        if let Some(Obj::Mapper(m)) = self.heap.get_mut(mid) {
                            m.field_fns.insert(fname, fn_val);
                        }
                    }
                    Ok(None)
                }
                OpCode::MapperIgnore(f_idx) => {
                    let fname = self.get_string_const(f_idx)?;
                    let mapper_val = self.peek_stack()?;
                    if let Value::Obj(mid) = mapper_val {
                        if let Some(Obj::Mapper(m)) = self.heap.get_mut(mid) {
                            m.ignores.push(fname);
                        }
                    }
                    Ok(None)
                }
                OpCode::DefineRepository(r_idx, e_idx) => {
                    let rname = self.get_string_const(r_idx)?;
                    let ename = self.get_string_const(e_idx)?;
                    let entity_class_id = match self.globals.get(&ename).copied() {
                        Some(Value::Obj(cid)) if matches!(self.heap.get(cid), Some(Obj::Class(_))) => cid,
                        _ => {
                            return Err(format!(
                                "Repository '{}' references unknown entity class '{}'.",
                                rname, ename
                            ))
                        }
                    };
                    let rid = self.alloc_checked(Obj::Repository(RepositoryObj {
                        name: rname.clone(),
                        entity_class_id,
                        custom_methods: HashMap::new(),
                    }));
                    let rval = Value::Obj(rid);
                    self.globals.insert(rname, rval);
                    self.stack.push(rval);
                    Ok(None)
                }
                OpCode::RepoMethod(idx) => {
                    let mname = self.get_string_const(idx)?;
                    let method_val = self.pop_stack()?;
                    let repo_val = self.peek_stack()?;
                    if let (Value::Obj(rid), Value::Obj(mid)) = (repo_val, method_val) {
                        if let Some(Obj::Repository(r)) = self.heap.get_mut(rid) {
                            r.custom_methods.insert(mname, mid);
                        }
                    }
                    Ok(None)
                }
                OpCode::Inherit => {
                    let sub_val = self.pop_stack()?;
                    let sup_val = self.pop_stack()?;
                    let (sub_id, sup_id) = match (sub_val, sup_val) {
                        (Value::Obj(sub), Value::Obj(sup)) => (sub, sup),
                        _ => return Err("Superclass must be a class.".to_string()),
                    };
                    let sup_methods = match self.heap.get(sup_id) {
                        Some(Obj::Class(c)) => c.methods.clone(),
                        _ => return Err("Superclass must be a class.".to_string()),
                    };
                    if let Some(Obj::Class(sub_cls)) = self.heap.get_mut(sub_id) {
                        sub_cls.superclass = Some(sup_id);
                        for (k, v) in sup_methods {
                            sub_cls.methods.entry(k).or_insert(v);
                        }
                    }
                    Ok(None)
                }
                OpCode::Method(idx) => {
                    let mname = self.get_string_const(idx)?;
                    let method_val = self.pop_stack()?;
                    let cls_val = self.peek_stack()?;
                    if let (Value::Obj(cid), Value::Obj(mid)) = (cls_val, method_val) {
                        let new_arity = match self.heap.get(mid) {
                            Some(Obj::Closure(c)) => Some((c.function.arity, c.function.is_variadic)),
                            _ => None,
                        };
                        let existing = match self.heap.get(cid) {
                            Some(Obj::Class(c)) => c.methods.get(&mname).copied(),
                            _ => None,
                        };
                        match existing {
                            Some(ex_id) if matches!(self.heap.get(ex_id), Some(Obj::Closure(_))) => {
                                let ex_arity = match self.heap.get(ex_id) {
                                    Some(Obj::Closure(c)) => Some((c.function.arity, c.function.is_variadic)),
                                    _ => None,
                                };
                                if ex_arity == new_arity {
                                    // Same-arity method in subclass overrides parent method
                                    if let Some(Obj::Class(c)) = self.heap.get_mut(cid) {
                                        c.methods.insert(mname, mid);
                                    }
                                } else {
                                    let oid = self.alloc_checked(Obj::OverloadedFn(vec![ex_id, mid]));
                                    if let Some(Obj::Class(c)) = self.heap.get_mut(cid) {
                                        c.methods.insert(mname, oid);
                                    }
                                }
                            }
                            Some(ex_id) if matches!(self.heap.get(ex_id), Some(Obj::OverloadedFn(_))) => {
                                if let Some(Obj::OverloadedFn(ids)) = self.heap.get_mut(ex_id) {
                                    ids.push(mid);
                                }
                            }
                            _ => {
                                if let Some(Obj::Class(c)) = self.heap.get_mut(cid) {
                                    c.methods.insert(mname, mid);
                                }
                            }
                        }
                    }
                    Ok(None)
                }
                OpCode::StaticMethod(idx) => {
                    let mname = self.get_string_const(idx)?;
                    let method_val = self.pop_stack()?;
                    let cls_val = self.peek_stack()?;
                    if let (Value::Obj(cid), Value::Obj(mid)) = (cls_val, method_val) {
                        if let Some(Obj::Class(c)) = self.heap.get_mut(cid) {
                            c.static_methods.insert(mname, mid);
                        }
                    }
                    Ok(None)
                }
                OpCode::GetProperty(idx) => {
                    let prop = self.get_string_const(idx)?;
                    let obj_val = self.pop_stack()?;
                    let val = self.get_property(obj_val, &prop)?;
                    self.stack.push(val);
                    Ok(None)
                }
                OpCode::GetPropertyIC(idx, _ic_slot) => {
                    let prop = self.get_string_const(idx)?;
                    let obj_val = self.pop_stack()?;
                    let mut fast_hit: Option<Value> = None;
                    if let Value::Obj(id) = obj_val {
                        if let Some(Obj::Instance(inst)) = self.heap.get(id) {
                            if let Some(v) = inst.fields.get(&prop).copied() {
                                fast_hit = Some(v);
                            }
                        } else if let Some(Obj::Record(rec)) = self.heap.get(id) {
                            fast_hit = Some(rec.get(&prop).copied().unwrap_or(Value::Null));
                        }
                    }
                    let val = match fast_hit {
                        Some(v) => v,
                        None => self.get_property(obj_val, &prop)?,
                    };
                    self.stack.push(val);
                    Ok(None)
                }
                OpCode::SetProperty(idx) => {
                    let prop = self.get_string_const(idx)?;
                    let val = self.pop_stack()?;
                    let obj_val = self.pop_stack()?;
                    match obj_val {
                        Value::Obj(id) => match self.heap.get_mut(id) {
                            Some(Obj::Instance(inst)) => {
                                inst.fields.insert(prop, val);
                                self.stack.push(val);
                                Ok(None)
                            }
                            Some(Obj::Record(rec)) => {
                                rec.insert(prop, val);
                                self.stack.push(val);
                                Ok(None)
                            }
                            Some(Obj::Class(cls)) => {
                                cls.static_fields.insert(prop, val);
                                self.stack.push(val);
                                Ok(None)
                            }
                            _ => Err(format!("Cannot set property '{}' on this value.", prop)),
                        },
                        _ => Err(format!("Cannot set property '{}' on this value.", prop)),
                    }
                }
                OpCode::GetSuper(idx) => {
                    let mname = self.get_string_const(idx)?;
                    let sup_val = self.pop_stack()?;
                    let receiver = self.pop_stack()?;
                    let sup_id = match sup_val {
                        Value::Obj(id) => id,
                        _ => return Err("Missing superclass.".to_string()),
                    };
                    if let Some(mid) = self.find_method(sup_id, &mname) {
                        let bm = self.alloc_checked(Obj::BoundMethod(BoundMethodObj {
                            receiver,
                            method: mid,
                        }));
                        self.stack.push(Value::Obj(bm));
                        Ok(None)
                    } else {
                        Err(format!("Parent class has no method '{}'.", mname))
                    }
                }
                OpCode::BuildList(count) => {
                    let start = self.stack.len() - count;
                    let items = self.stack.drain(start..).collect();
                    let id = self.alloc_checked(Obj::List(items));
                    self.stack.push(Value::Obj(id));
                    Ok(None)
                }
                OpCode::BuildRecord(count) => {
                    let start = self.stack.len() - count * 2;
                    let pairs: Vec<Value> = self.stack.drain(start..).collect();
                    let mut map = HashMap::new();
                    for chunk in pairs.chunks_exact(2) {
                        let k = chunk[0].display(&self.heap);
                        map.insert(k, chunk[1]);
                    }
                    let id = self.alloc_checked(Obj::Record(map));
                    self.stack.push(Value::Obj(id));
                    Ok(None)
                }
                OpCode::IndexGet => {
                    let idx_val = self.pop_stack()?;
                    let obj_val = self.pop_stack()?;
                    match obj_val {
                        Value::Obj(id) => match self.heap.get(id) {
                            Some(Obj::List(items)) => match idx_val {
                                Value::Int(i) => {
                                    let len = items.len() as isize;
                                    let pos = if i < 0 { len + (i as isize) } else { i as isize };
                                    if pos >= 0 && pos < len {
                                        self.stack.push(items[pos as usize]);
                                        Ok(None)
                                    } else {
                                        Err(format!("List index {} is out of bounds.", i))
                                    }
                                }
                                _ => Err("List index must be a whole number.".to_string()),
                            },
                            Some(Obj::String(s)) => match idx_val {
                                Value::Int(i) => {
                                    let chars: Vec<char> = s.chars().collect();
                                    let len = chars.len() as isize;
                                    let pos = if i < 0 { len + (i as isize) } else { i as isize };
                                    if pos >= 0 && pos < len {
                                        let ch = self.heap.alloc_string(chars[pos as usize].to_string());
                                        self.stack.push(ch);
                                        Ok(None)
                                    } else {
                                        Err(format!("Text index {} is out of bounds.", i))
                                    }
                                }
                                _ => Err("Text index must be a whole number.".to_string()),
                            },
                            Some(Obj::Record(map)) => {
                                let key = idx_val.display(&self.heap);
                                let val = map.get(&key).copied().unwrap_or(Value::Null);
                                self.stack.push(val);
                                Ok(None)
                            }
                            _ => Err("This value cannot be indexed with [...].".to_string()),
                        },
                        _ => Err("This value cannot be indexed with [...].".to_string()),
                    }
                }
                OpCode::IndexSet => {
                    let val = self.pop_stack()?;
                    let idx_val = self.pop_stack()?;
                    let obj_val = self.pop_stack()?;
                    let rec_key = idx_val.display(&self.heap);
                    match obj_val {
                        Value::Obj(id) => match self.heap.get_mut(id) {
                            Some(Obj::List(items)) => match idx_val {
                                Value::Int(i) => {
                                    let len = items.len() as isize;
                                    let pos = if i < 0 { len + (i as isize) } else { i as isize };
                                    if pos >= 0 && pos < len {
                                        items[pos as usize] = val;
                                        self.stack.push(val);
                                        Ok(None)
                                    } else {
                                        Err(format!("List index {} is out of bounds.", i))
                                    }
                                }
                                _ => Err("List index must be a whole number.".to_string()),
                            },
                            Some(Obj::Record(map)) => {
                                map.insert(rec_key, val);
                                self.stack.push(val);
                                Ok(None)
                            }
                            _ => Err("Cannot assign by index on this value.".to_string()),
                        },
                        _ => Err("Cannot assign by index on this value.".to_string()),
                    }
                }
                OpCode::RegisterRoute(m_idx, p_idx) => {
                    let method = self.get_string_const(m_idx)?;
                    let path = self.get_string_const(p_idx)?;
                    http_runtime::validate_route_path(&path)?;
                    let handler = self.pop_stack()?;
                    self.routes.push(RouteEntry {
                        method,
                        path,
                        handler,
                        raw_response: false,
                        custom_message: None,
                    });
                    Ok(None)
                }
                OpCode::RegisterRouteMeta(m_idx, p_idx, is_raw, msg_idx) => {
                    let method = self.get_string_const(m_idx)?;
                    let path = self.get_string_const(p_idx)?;
                    http_runtime::validate_route_path(&path)?;
                    let msg = self.get_string_const(msg_idx)?;
                    let handler = self.pop_stack()?;
                    self.routes.push(RouteEntry {
                        method,
                        path,
                        handler,
                        raw_response: is_raw,
                        custom_message: if msg.is_empty() { None } else { Some(msg) },
                    });
                    Ok(None)
                }
                OpCode::RegisterWsRoute(p_idx) => {
                    let path = self.get_string_const(p_idx)?;
                    let handler = self.pop_stack()?;
                    self.ws_routes.push((path, handler));
                    Ok(None)
                }
                OpCode::RegisterCron(e_idx) => {
                    let expr = self.get_string_const(e_idx)?;
                    let handler = self.pop_stack()?;
                    if let Value::Obj(id) = handler {
                        if let Some(Obj::Closure(c)) = self.heap.get(id) {
                            cron::register_cron(expr, Rc::clone(&c.function));
                        }
                    }
                    Ok(None)
                }
                OpCode::ImportModule(name_idxs, path_idx) => {
                    let rel_path = self.get_string_const(path_idx)?;
                    let mut names = Vec::with_capacity(name_idxs.len());
                    for nidx in name_idxs {
                        names.push(self.get_string_const(nidx)?);
                    }
                    self.import_module(&rel_path, &names)?;
                    Ok(None)
                }
                OpCode::ExportSymbol(idx) => {
                    let name = self.get_string_const(idx)?;
                    if let Some(v) = self.globals.get(&name).copied() {
                        self.exports.insert(name, v);
                    }
                    Ok(None)
                }
                OpCode::SpawnTask => {
                    let task_val = self.pop_stack()?;
                    self.spawn_background_task(task_val)?;
                    Ok(None)
                }
                OpCode::BackgroundTask => {
                    let fn_val = self.pop_stack()?;
                    let task_val = self.spawn_background_closure(fn_val)?;
                    self.stack.push(task_val);
                    Ok(None)
                }
                OpCode::Sleep => {
                    let dur_val = self.pop_stack()?;
                    let dur = match dur_val {
                        Value::Int(s) => std::time::Duration::from_secs(s.max(0) as u64),
                        Value::Float(f) => std::time::Duration::from_secs_f64(f.max(0.0)),
                        _ => return Err("sleep expects a duration (like 2 seconds or 500 milliseconds).".to_string()),
                    };
                    std::thread::sleep(dur);
                    Ok(None)
                }
                OpCode::WaitFor(all) => {
                    let target = self.pop_stack()?;
                    let out = if all {
                        let list = match target {
                            Value::Obj(id) => match self.heap.get(id) {
                                Some(Obj::List(items)) => items.clone(),
                                _ => return Err("wait for all expects a list of background tasks.".to_string()),
                            },
                            _ => return Err("wait for all expects a list of background tasks.".to_string()),
                        };
                        let mut results = Vec::with_capacity(list.len());
                        for item in list {
                            results.push(self.wait_for_task_value(item)?);
                        }
                        self.heap.alloc_list(results)
                    } else {
                        self.wait_for_task_value(target)?
                    };
                    self.stack.push(out);
                    Ok(None)
                }
                OpCode::WrapDecorator(name_idx, argc) => {
                    let dec_name = self.get_string_const(name_idx)?;
                    let mut dec_args = Vec::with_capacity(argc as usize);
                    for _ in 0..argc {
                        dec_args.push(self.pop_stack()?);
                    }
                    dec_args.reverse();
                    let inner = self.pop_stack()?;
                    let wrapped = self.build_decorated_fn(inner, &dec_name, &dec_args)?;
                    self.stack.push(wrapped);
                    Ok(None)
                }
                OpCode::TryBegin(catch_ip) => {
                    self.try_handlers.push(TryHandler {
                        catch_ip,
                        frame_depth: self.frames.len(),
                        stack_len: self.stack.len(),
                    });
                    Ok(None)
                }
                OpCode::TryEnd => {
                    self.try_handlers.pop();
                    Ok(None)
                }
                OpCode::Throw => {
                    let val = self.pop_stack()?;
                    Err(val.display(&self.heap))
                }
                OpCode::UnwrapResult => {
                    let val = self.pop_stack()?;
                    let info = match val {
                        Value::Obj(id) => match self.heap.get(id) {
                            Some(Obj::Record(m))
                                if matches!(m.get("__xiao_result"), Some(Value::Bool(true))) =>
                            {
                                let ok = matches!(m.get("ok"), Some(Value::Bool(true)));
                                let inner = m.get("value").copied().unwrap_or(Value::Null);
                                Some((ok, inner))
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    match info {
                        Some((true, inner)) => {
                            self.stack.push(inner);
                            Ok(None)
                        }
                        Some((false, inner)) => Err(inner.display(&self.heap)),
                        None => Err("The '?' operator can only be used on Ok(...) or Err(...) results.".to_string()),
                    }
                }
                OpCode::Add => self.op_add(),
                OpCode::Subtract => self.op_sub(),
                OpCode::Multiply => self.op_mul(),
                OpCode::Divide => self.op_div(),
                OpCode::Modulo => self.op_mod(),
                OpCode::AddInt => {
                    let b = self.pop_stack()?;
                    let a = self.pop_stack()?;
                    if let (Value::Int(ia), Value::Int(ib)) = (a, b) {
                        self.stack.push(Value::Int(ia.wrapping_add(ib)));
                        Ok(None)
                    } else {
                        self.stack.push(a);
                        self.stack.push(b);
                        self.op_add()
                    }
                }
                OpCode::SubInt => {
                    let b = self.pop_stack()?;
                    let a = self.pop_stack()?;
                    if let (Value::Int(ia), Value::Int(ib)) = (a, b) {
                        self.stack.push(Value::Int(ia.wrapping_sub(ib)));
                        Ok(None)
                    } else {
                        self.stack.push(a);
                        self.stack.push(b);
                        self.op_sub()
                    }
                }
                OpCode::MulInt => {
                    let b = self.pop_stack()?;
                    let a = self.pop_stack()?;
                    if let (Value::Int(ia), Value::Int(ib)) = (a, b) {
                        self.stack.push(Value::Int(ia.wrapping_mul(ib)));
                        Ok(None)
                    } else {
                        self.stack.push(a);
                        self.stack.push(b);
                        self.op_mul()
                    }
                }
                OpCode::LessInt => {
                    let b = self.pop_stack()?;
                    let a = self.pop_stack()?;
                    if let (Value::Int(ia), Value::Int(ib)) = (a, b) {
                        self.stack.push(Value::Bool(ia < ib));
                        Ok(None)
                    } else {
                        self.stack.push(a);
                        self.stack.push(b);
                        self.op_cmp_ord(std::cmp::Ordering::Less, false)
                    }
                }
                OpCode::IncLocalAndJump(slot, step, target) => {
                    let idx = slot_base + slot;
                    if let Some(Value::Int(cur)) = self.stack.get(idx).copied() {
                        self.stack[idx] = Value::Int(cur.wrapping_add(step));
                    } else {
                        return Err("Loop counter must be a number.".to_string());
                    }
                    let frame_idx = self.frames.len() - 1;
                    self.frames[frame_idx].ip = target;
                    Ok(None)
                }
                OpCode::Negate => match self.pop_stack()? {
                    Value::Int(i) => {
                        self.stack.push(Value::Int(-i));
                        Ok(None)
                    }
                    Value::Float(f) => {
                        self.stack.push(Value::Float(-f));
                        Ok(None)
                    }
                    Value::Obj(id) => match self.heap.get(id).cloned() {
                        Some(Obj::BigDecimal(bd)) => {
                            let neg = BigDecimalVal {
                                coeff: -bd.coeff,
                                scale: bd.scale,
                            };
                            let nid = self.alloc_checked(Obj::BigDecimal(neg));
                            self.stack.push(Value::Obj(nid));
                            Ok(None)
                        }
                        _ => Err("You can only use '-' in front of a number or decimal.".to_string()),
                    },
                    _ => Err("You can only use '-' in front of a number or decimal.".to_string()),
                },
                OpCode::Not => {
                    let b = !self.pop_stack()?.is_truthy(&self.heap);
                    self.stack.push(Value::Bool(b));
                    Ok(None)
                }
                OpCode::Equal => {
                    let b = self.pop_stack()?;
                    let a = self.pop_stack()?;
                    self.stack.push(Value::Bool(self.values_equal(a, b)));
                    Ok(None)
                }
                OpCode::NotEqual => {
                    let b = self.pop_stack()?;
                    let a = self.pop_stack()?;
                    self.stack.push(Value::Bool(!self.values_equal(a, b)));
                    Ok(None)
                }
                OpCode::Greater => self.op_cmp_ord(std::cmp::Ordering::Greater, false),
                OpCode::GreaterEqual => self.op_cmp_ord(std::cmp::Ordering::Greater, true),
                OpCode::Less => self.op_cmp_ord(std::cmp::Ordering::Less, false),
                OpCode::LessEqual => self.op_cmp_ord(std::cmp::Ordering::Less, true),
                OpCode::Contains => {
                    let container = self.pop_stack()?;
                    let needle = self.pop_stack()?;
                    let found = match container {
                        Value::Obj(id) => match self.heap.get(id) {
                            Some(Obj::List(items)) => {
                                items.iter().any(|it| self.values_equal(*it, needle))
                            }
                            Some(Obj::Record(map)) => map.contains_key(&needle.display(&self.heap)),
                            Some(Obj::String(haystack)) => haystack.contains(&needle.display(&self.heap)),
                            _ => return Err("'in' expects a list, record, or text.".to_string()),
                        },
                        _ => return Err("'in' expects a list, record, or text.".to_string()),
                    };
                    self.stack.push(Value::Bool(found));
                    Ok(None)
                }
                OpCode::IsType(idx) => {
                    let type_name = self.get_string_const(idx)?;
                    let val = self.pop_stack()?;
                    let matched = self.check_is_type(val, &type_name);
                    self.stack.push(Value::Bool(matched));
                    Ok(None)
                }
            };

            match step_res {
                Ok(Some(ret_val)) => return Ok(ret_val),
                Ok(None) => {}
                Err(msg) => {
                    if let Err(fatal) = self.handle_error(&msg, line, stop_frame_depth) {
                        return Err(fatal);
                    }
                }
            }
        }
    }

    fn check_is_type(&self, val: Value, type_name: &str) -> bool {
        match type_name {
            "null" => matches!(val, Value::Null),
            "empty" => match val {
                Value::Null => true,
                Value::Obj(id) => match self.heap.get(id) {
                    Some(Obj::String(s)) => s.is_empty(),
                    Some(Obj::List(l)) => l.is_empty(),
                    Some(Obj::Record(m)) => m.is_empty(),
                    _ => false,
                },
                _ => false,
            },
            "blank" => match val {
                Value::Null => true,
                Value::Obj(id) => match self.heap.get(id) {
                    Some(Obj::String(s)) => s.trim().is_empty(),
                    _ => false,
                },
                _ => false,
            },
            "number" => matches!(val, Value::Int(_)),
            "decimal" => matches!(val, Value::Float(_)),
            "yesno" => matches!(val, Value::Bool(_)),
            "text" => matches!(val, Value::Obj(id) if matches!(self.heap.get(id), Some(Obj::String(_)))),
            "list" => matches!(val, Value::Obj(id) if matches!(self.heap.get(id), Some(Obj::List(_)))),
            "record" => matches!(val, Value::Obj(id) if matches!(self.heap.get(id), Some(Obj::Record(_)))),
            "function" => matches!(val, Value::Obj(id) if matches!(
                self.heap.get(id),
                Some(Obj::Closure(_) | Obj::NativeFn(_) | Obj::BoundMethod(_))
            )),
            expected_cls => {
                if let Value::Obj(id) = val {
                    if let Some(Obj::Instance(inst)) = self.heap.get(id) {
                        let mut cur = Some(inst.class);
                        while let Some(cid) = cur {
                            if let Some(Obj::Class(cls)) = self.heap.get(cid) {
                                if cls.name == expected_cls {
                                    return true;
                                }
                                cur = cls.superclass;
                            } else {
                                break;
                            }
                        }
                    }
                }
                false
            }
        }
    }

    fn handle_error(
        &mut self,
        msg: &str,
        line: usize,
        stop_frame_depth: usize,
    ) -> Result<(), String> {
        if let Some(handler) = self.try_handlers.pop() {
            if handler.frame_depth > stop_frame_depth {
                while self.frames.len() > handler.frame_depth {
                    let f = self.frames.pop().unwrap();
                    self.close_upvalues(f.slot_base);
                }
                self.stack.truncate(handler.stack_len);

                let kind = classify_error_kind(msg);
                let mut err_rec = HashMap::new();
                err_rec.insert("message".to_string(), self.heap.alloc_string(msg));
                err_rec.insert("line".to_string(), Value::Int(line as i64));
                err_rec.insert("kind".to_string(), self.heap.alloc_string(kind));
                err_rec.insert("type".to_string(), self.heap.alloc_string(kind));
                let err_val = self.heap.alloc_record(err_rec);

                self.stack.push(err_val);
                self.current_frame_mut().ip = handler.catch_ip;
                return Ok(());
            } else {
                self.try_handlers.push(handler);
            }
        }
        Err(format!("In {} (line {}): {}", self.source_name, line, msg))
    }

    fn capture_upvalue(&mut self, stack_idx: usize) -> ObjId {
        for &uv_id in &self.open_upvalues {
            if let Some(Obj::Upvalue(u)) = self.heap.get(uv_id) {
                if u.location == stack_idx && u.closed.is_none() {
                    return uv_id;
                }
            }
        }
        let id = self.heap.alloc(Obj::Upvalue(UpvalueObj {
            location: stack_idx,
            closed: None,
        }));
        self.open_upvalues.push(id);
        id
    }

    fn close_upvalues(&mut self, last_idx: usize) {
        let mut remaining = Vec::new();
        for &uv_id in &self.open_upvalues {
            let should_close = match self.heap.get(uv_id) {
                Some(Obj::Upvalue(u)) => u.location >= last_idx,
                _ => false,
            };
            if should_close {
                let loc = match self.heap.get(uv_id) {
                    Some(Obj::Upvalue(u)) => u.location,
                    _ => 0,
                };
                let val = self.stack.get(loc).copied().unwrap_or(Value::Null);
                if let Some(Obj::Upvalue(u)) = self.heap.get_mut(uv_id) {
                    u.closed = Some(val);
                }
            } else {
                remaining.push(uv_id);
            }
        }
        self.open_upvalues = remaining;
    }

    fn find_method(&self, class_id: ObjId, name: &str) -> Option<ObjId> {
        let mut cur = Some(class_id);
        while let Some(cid) = cur {
            if let Some(Obj::Class(c)) = self.heap.get(cid) {
                if let Some(&mid) = c.methods.get(name) {
                    return Some(mid);
                }
                cur = c.superclass;
            } else {
                break;
            }
        }
        None
    }

    fn get_property(&mut self, obj_val: Value, prop: &str) -> Result<Value, String> {
        match obj_val {
            Value::Obj(id) => match self.heap.get(id).cloned() {
                Some(Obj::Instance(inst)) => {
                    if let Some(&v) = inst.fields.get(prop) {
                        return Ok(v);
                    }
                    if let Some(mid) = self.find_method(inst.class, prop) {
                        let bm = self.alloc_checked(Obj::BoundMethod(BoundMethodObj {
                            receiver: obj_val,
                            method: mid,
                        }));
                        return Ok(Value::Obj(bm));
                    }
                    Err(format!("This object has no property '{}'.", prop))
                }
                Some(Obj::Class(cls)) => {
                    if let Some(&val) = cls.static_fields.get(prop) {
                        return Ok(val);
                    }
                    if let Some(&mid) = cls.static_methods.get(prop) {
                        return Ok(Value::Obj(mid));
                    }
                    Err(format!("Class '{}' has no shared member '{}'.", cls.name, prop))
                }
                Some(Obj::Record(map)) => Ok(map.get(prop).copied().unwrap_or(Value::Null)),
                Some(Obj::Math) => match prop {
                    "pi" => Ok(Value::Float(std::f64::consts::PI)),
                    "e" => Ok(Value::Float(std::f64::consts::E)),
                    _ => Err(format!("math has no property '{}'.", prop)),
                },
                Some(Obj::DateTimeVal(dt)) => {
                    let dt_c = dt.clone();
                    stdlib::get_datetime_prop(&mut self.heap, &dt_c, prop)
                }
                _ => Err(format!("Cannot read property '{}' from this value.", prop)),
            },
            _ => Err(format!("Cannot read property '{}' from this value.", prop)),
        }
    }

    fn do_call(&mut self, argc: usize) -> Result<(), String> {
        let callee_pos = self.stack.len() - 1 - argc;
        let callee = self.stack[callee_pos];
        match callee {
            Value::Obj(id) => match self.heap.get(id).cloned() {
                Some(Obj::Closure(_)) => self.call_closure_id(id, argc),
                Some(Obj::OverloadedFn(ids)) => {
                    let chosen = self.pick_overload(&ids, argc, callee_pos + 1)?;
                    self.call_closure_id(chosen, argc)
                }
                Some(Obj::BoundMethod(bm)) => {
                    self.stack[callee_pos] = bm.receiver;
                    match self.heap.get(bm.method).cloned() {
                        Some(Obj::OverloadedFn(ids)) => {
                            let chosen = self.pick_overload(&ids, argc, callee_pos + 1)?;
                            self.call_closure_id(chosen, argc)
                        }
                        _ => self.call_closure_id(bm.method, argc),
                    }
                }
                Some(Obj::NativeFn(nf)) => {
                    if let Some(expected) = nf.arity {
                        if argc != expected {
                            return Err(format!(
                                "{}() expects {} input(s), but got {}.",
                                nf.name, expected, argc
                            ));
                        }
                    }
                    let args: Vec<Value> = self.stack[callee_pos + 1..].to_vec();
                    let res = self.dispatch_special_native(&nf.name, &args, nf.func)?;
                    self.stack.truncate(callee_pos);
                    self.stack.push(res);
                    Ok(())
                }
                Some(Obj::DecoratedFn(df)) => {
                    let args: Vec<Value> = self.stack[callee_pos + 1..].to_vec();
                    let res = self.call_decorated_fn(&df, &args)?;
                    self.stack.truncate(callee_pos);
                    self.stack.push(res);
                    Ok(())
                }
                _ => Err("You can only call functions or methods.".to_string()),
            },
            _ => Err("You can only call functions or methods.".to_string()),
        }
    }

    fn dispatch_special_native(
        &mut self,
        name: &str,
        args: &[Value],
        func: NativeFnPtr,
    ) -> Result<Value, String> {
        match name {
            "chan" => {
                let cid = NEXT_CHAN_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let (tx, rx) = mpsc::channel();
                let store = CHANNELS.get_or_init(|| Mutex::new(HashMap::new()));
                if let Ok(mut map) = store.lock() {
                    map.insert(cid, (tx, Arc::new(Mutex::new(rx))));
                }
                let id = self.alloc_checked(Obj::Channel(cid));
                Ok(Value::Obj(id))
            }
            "test" => {
                let test_name = args[0].display(&self.heap);
                let fn_val = args[1];
                match self.call_handler(fn_val, vec![]) {
                    Ok(_) => {
                        self.test_passed += 1;
                        println!("  PASS: {}", test_name);
                    }
                    Err(e) => {
                        self.test_failed += 1;
                        println!("  FAIL: {} -> {}", test_name, e);
                    }
                }
                Ok(Value::Null)
            }
            "assertEquals" => {
                if !self.values_equal(args[0], args[1]) {
                    return Err(format!(
                        "Assertion failed: expected {}, got {}.",
                        args[1].display(&self.heap),
                        args[0].display(&self.heap)
                    ));
                }
                Ok(Value::Bool(true))
            }
            "assertThrows" => {
                match self.call_handler(args[0], vec![]) {
                    Ok(_) => Err("Assertion failed: expected function to throw an error, but it succeeded.".to_string()),
                    Err(_) => Ok(Value::Bool(true)),
                }
            }
            _ => (func)(&mut self.heap, args),
        }
    }

    fn pick_overload(&self, ids: &[ObjId], argc: usize, first_arg_pos: usize) -> Result<ObjId, String> {
        let mut candidates = Vec::new();
        for &cid in ids {
            if let Some(Obj::Closure(c)) = self.heap.get(cid) {
                let ok = if c.function.is_variadic {
                    argc >= c.function.min_arity
                } else {
                    argc >= c.function.min_arity && argc <= c.function.arity
                };
                if ok {
                    candidates.push(cid);
                }
            }
        }
        if candidates.len() == 1 {
            return Ok(candidates[0]);
        }
        if candidates.len() > 1 {
            // Prefer exact non-variadic arity match, or matching first arg type
            for &cid in &candidates {
                if let Some(Obj::Closure(c)) = self.heap.get(cid) {
                    if !c.function.is_variadic && c.function.arity == argc {
                        if argc == 0 || first_arg_pos < self.stack.len() {
                            return Ok(cid);
                        }
                    }
                }
            }
            return Ok(candidates[0]);
        }
        Err(format!("No overloaded function/method matches {} argument(s).", argc))
    }

    fn call_closure_id(&mut self, closure_id: ObjId, argc: usize) -> Result<(), String> {
        let actual_id = match self.heap.get(closure_id).cloned() {
            Some(Obj::OverloadedFn(ids)) => {
                let first_arg_pos = self.stack.len() - argc;
                self.pick_overload(&ids, argc, first_arg_pos)?
            }
            _ => closure_id,
        };
        let (min_arity, arity, is_variadic, name) = match self.heap.get(actual_id) {
            Some(Obj::Closure(c)) => (
                c.function.min_arity,
                c.function.arity,
                c.function.is_variadic,
                c.function.name.clone(),
            ),
            _ => return Err("Expected closure.".to_string()),
        };
        let closure_id = actual_id;
        if is_variadic {
            if argc < min_arity {
                return Err(format!(
                    "Function '{}' expects at least {} input(s), but got {}.",
                    name, min_arity, argc
                ));
            }
            let fixed_count = arity.saturating_sub(1);
            let var_start = self.stack.len() - argc + fixed_count;
            let extra: Vec<Value> = self.stack.drain(var_start..).collect();
            let list_id = self.alloc_checked(Obj::List(extra));
            self.stack.push(Value::Obj(list_id));
            let slot_base = self.stack.len() - 1 - arity;
            self.frames.push(CallFrame {
                closure: closure_id,
                ip: 0,
                slot_base,
                cleanups: Vec::new(),
            });
            return Ok(());
        }
        if argc < min_arity || argc > arity {
            return Err(format!(
                "Function '{}' expects {} to {} input(s), but got {}.",
                name, min_arity, arity, argc
            ));
        }
        let missing = arity - argc;
        for _ in 0..missing {
            self.stack.push(Value::Null);
        }
        let slot_base = self.stack.len() - 1 - arity;
        if let Some(Obj::Closure(c)) = self.heap.get(closure_id) {
            if let Some(jit_res) = crate::jit::try_execute_jit(&c.function, &self.stack[slot_base + 1..]) {
                self.stack.truncate(slot_base);
                self.stack.push(jit_res);
                return Ok(());
            }
        }
        self.frames.push(CallFrame {
            closure: closure_id,
            ip: 0,
            slot_base,
            cleanups: Vec::new(),
        });
        Ok(())
    }

    fn call_handler(&mut self, handler: Value, args: Vec<Value>) -> Result<Value, String> {
        let stop_depth = self.frames.len();
        let argc = args.len();
        self.stack.push(handler);
        for a in args {
            self.stack.push(a);
        }
        match handler {
            Value::Obj(id) => match self.heap.get(id).cloned() {
                Some(Obj::Closure(_)) => {
                    self.call_closure_id(id, argc)?;
                    self.run(stop_depth)
                }
                Some(Obj::BoundMethod(bm)) => {
                    let pos = self.stack.len() - 1 - argc;
                    self.stack[pos] = bm.receiver;
                    self.call_closure_id(bm.method, argc)?;
                    self.run(stop_depth)
                }
                Some(Obj::NativeFn(nf)) => {
                    let pos = self.stack.len() - 1 - argc;
                    let slice = self.stack[pos + 1..].to_vec();
                    let res = (nf.func)(&mut self.heap, &slice)?;
                    self.stack.truncate(pos);
                    Ok(res)
                }
                Some(Obj::DecoratedFn(df)) => {
                    let pos = self.stack.len() - 1 - argc;
                    let slice = self.stack[pos + 1..].to_vec();
                    self.stack.truncate(pos);
                    self.call_decorated_fn(&df, &slice)
                }
                _ => Err("Expected callable function.".to_string()),
            },
            _ => Err("Expected callable function.".to_string()),
        }
    }

    fn do_invoke(&mut self, method: &str, argc: usize) -> Result<(), String> {
        let recv_pos = self.stack.len() - 1 - argc;
        let receiver = self.stack[recv_pos];
        let args: Vec<Value> = self.stack[recv_pos + 1..].to_vec();

        if let Value::Obj(id) = receiver {
            let obj_clone = self.heap.get(id).cloned();
            match obj_clone {
                Some(Obj::Server) => {
                    let res = self.invoke_server(method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Database) => {
                    if method == "from" {
                        let cls_val = *args
                            .first()
                            .ok_or("database.from(EntityClass) expects 1 entity class.")?;
                        let cls_id = match cls_val {
                            Value::Obj(cid) if matches!(self.heap.get(cid), Some(Obj::Class(c)) if c.entity_meta.is_some()) => cid,
                            _ => return Err("database.from(EntityClass) expects a class marked with @Entity or @Table.".to_string()),
                        };
                        let qb_id = self.alloc_checked(Obj::QueryBuilder(QueryBuilderObj {
                            entity_class_id: cls_id,
                            select_cols: Vec::new(),
                            wheres: Vec::new(),
                            raw_wheres: Vec::new(),
                            in_clauses: Vec::new(),
                            group_by: Vec::new(),
                            having: None,
                            order_by: Vec::new(),
                            limit: None,
                            offset: None,
                            with_deleted: false,
                        }));
                        self.stack.truncate(recv_pos);
                        self.stack.push(Value::Obj(qb_id));
                        return Ok(());
                    }
                    let res = db::call_database(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Mongo) => {
                    let res = self.invoke_mongo(method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::MongoCollection(col)) => {
                    let res = self.invoke_mongo_col(&col, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Cache) => {
                    let res = self.invoke_cache(method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Storage) => {
                    let res = self.invoke_storage(method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Messages) => {
                    let res = self.invoke_messages(method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Cron) => {
                    if method == "schedule" && args.len() == 2 {
                        let expr = args[0].display(&self.heap);
                        if let Value::Obj(fid) = args[1] {
                            if let Some(Obj::Closure(c)) = self.heap.get(fid) {
                                cron::register_cron(expr, Rc::clone(&c.function));
                            }
                        }
                    }
                    self.stack.truncate(recv_pos);
                    self.stack.push(Value::Bool(true));
                    return Ok(());
                }
                Some(Obj::WebClient) => {
                    let res = http_client::call_web(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Settings) => {
                    let res = if method == "get" && !args.is_empty() {
                        let k = args[0].display(&self.heap);
                        match crate::config::get(&k) {
                            Some(v) => self.heap.alloc_string(v),
                            None => args.get(1).copied().unwrap_or(Value::Null),
                        }
                    } else {
                        Value::Null
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Log) => {
                    let msg = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                    let meta = args.get(1).copied();
                    log::write_log(method, &self.heap, &msg, meta);
                    self.stack.truncate(recv_pos);
                    self.stack.push(Value::Null);
                    return Ok(());
                }
                Some(Obj::Security) => {
                    let res = auth::call_security(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Assert) => {
                    self.invoke_assert(method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(Value::Bool(true));
                    return Ok(());
                }
                Some(Obj::Fs) => {
                    let res = stdlib::call_fs(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Time) => {
                    let res = stdlib::call_time(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Math) => {
                    let res = stdlib::call_math(&self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::BigDecimalNs) => {
                    let res = stdlib::call_big_decimal_ns(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::BigDecimal(bd)) => {
                    let res = stdlib::call_big_decimal_method(&mut self.heap, &bd, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Encode) => {
                    let res = stdlib::call_encode(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Hash) => {
                    let res = stdlib::call_hash(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::File) => {
                    let res = stdlib::call_file(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Path) => {
                    let res = stdlib::call_path(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Nosql) => {
                    let res = match method {
                        "connect" => {
                            let url = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                            crate::nosql::connect(&url)?;
                            Value::Bool(true)
                        }
                        "collection" => {
                            let name = args
                                .first()
                                .map(|v| v.display(&self.heap))
                                .ok_or("nosql.collection(name) expects 1 name.")?;
                            let cid = self.alloc_checked(Obj::NosqlCollection(name));
                            Value::Obj(cid)
                        }
                        _ => return Err(format!("Unknown nosql method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::NosqlCollection(col)) => {
                    let res = crate::nosql::collection_call(&mut self.heap, &col, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Migrate) => {
                    let res = match method {
                        "runOnStartup" => {
                            crate::migrate::run_on_startup()?;
                            Value::Bool(true)
                        }
                        _ => return Err(format!("Unknown migrate method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Resources) => {
                    let res = crate::resources::call_resources(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Template) => {
                    let res = crate::resources::call_template(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::I18n) => {
                    let res = crate::resources::call_i18n(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Features) => {
                    let res = match method {
                        "isEnabled" => {
                            let flag = args
                                .first()
                                .map(|v| v.display(&self.heap))
                                .ok_or("features.isEnabled(flagName, [context]) expects a flag name.")?;
                            Value::Bool(is_feature_enabled(&flag))
                        }
                        _ => return Err(format!("Unknown features method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::OidcClient(client)) => {
                    let res = auth::call_oidc_client(&mut self.heap, &client, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Workflow) => {
                    let res = crate::workflow::call_workflow(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Mock(mid)) => {
                    let res = crate::test_runner::invoke_mock(&mut self.heap, mid, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::MockWhen(mid, target_m)) => {
                    let res = crate::test_runner::invoke_mock_when(
                        &mut self.heap,
                        mid,
                        &target_m,
                        method,
                        &args,
                    )?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::MapNs(ordered)) => {
                    let mut entries = Vec::new();
                    if method == "of" {
                        if let Some(Value::Obj(rid)) = args.first() {
                            if let Some(Obj::Record(m)) = self.heap.get(*rid).cloned() {
                                for (k, v) in m {
                                    entries.push((self.heap.alloc_string(k), v));
                                }
                            }
                        }
                    } else if method != "new" {
                        return Err(format!("Unknown map method '{}'. Use map.new() or map.of(...).", method));
                    }
                    let cid = self.alloc_checked(Obj::MapColl(MapCollObj { ordered, entries }));
                    self.stack.truncate(recv_pos);
                    self.stack.push(Value::Obj(cid));
                    return Ok(());
                }
                Some(Obj::SetNs) => {
                    let mut items = Vec::new();
                    if method == "of" {
                        if let Some(Value::Obj(lid)) = args.first() {
                            if let Some(Obj::List(l)) = self.heap.get(*lid).cloned() {
                                for v in l {
                                    if !items.iter().any(|ex| self.values_equal(*ex, v)) {
                                        items.push(v);
                                    }
                                }
                            }
                        }
                    } else if method != "new" {
                        return Err(format!("Unknown set method '{}'. Use set.new() or set.of([...]).", method));
                    }
                    let cid = self.alloc_checked(Obj::SetColl(items));
                    self.stack.truncate(recv_pos);
                    self.stack.push(Value::Obj(cid));
                    return Ok(());
                }
                Some(Obj::QueueNs) => {
                    let mut items = std::collections::VecDeque::new();
                    if method == "of" {
                        if let Some(Value::Obj(lid)) = args.first() {
                            if let Some(Obj::List(l)) = self.heap.get(*lid) {
                                items.extend(l.iter().copied());
                            }
                        }
                    } else if method != "new" {
                        return Err(format!("Unknown queue method '{}'. Use queue.new() or queue.of([...]).", method));
                    }
                    let cid = self.alloc_checked(Obj::QueueColl(items));
                    self.stack.truncate(recv_pos);
                    self.stack.push(Value::Obj(cid));
                    return Ok(());
                }
                Some(Obj::StackNs) => {
                    let mut items = Vec::new();
                    if method == "of" {
                        if let Some(Value::Obj(lid)) = args.first() {
                            if let Some(Obj::List(l)) = self.heap.get(*lid) {
                                items.extend(l.iter().copied());
                            }
                        }
                    } else if method != "new" {
                        return Err(format!("Unknown stack method '{}'. Use stack.new() or stack.of([...]).", method));
                    }
                    let cid = self.alloc_checked(Obj::StackColl(items));
                    self.stack.truncate(recv_pos);
                    self.stack.push(Value::Obj(cid));
                    return Ok(());
                }
                Some(Obj::PriorityQueueNs) => {
                    if method != "new" {
                        return Err(format!("Unknown priorityQueue method '{}'. Use priorityQueue.new().", method));
                    }
                    let is_max = args
                        .first()
                        .map(|v| v.display(&self.heap).eq_ignore_ascii_case("max"))
                        .unwrap_or(false);
                    let cid = self.alloc_checked(Obj::PriorityQueueColl(PriorityQueueObj {
                        is_max,
                        items: Vec::new(),
                    }));
                    self.stack.truncate(recv_pos);
                    self.stack.push(Value::Obj(cid));
                    return Ok(());
                }
                Some(Obj::MapColl(mut m)) => {
                    let res = match method {
                        "set" => {
                            if args.len() != 2 {
                                return Err("map.set(key, value) expects 2 inputs.".to_string());
                            }
                            if let Some(pos) = m.entries.iter().position(|(k, _)| self.values_equal(*k, args[0])) {
                                m.entries[pos].1 = args[1];
                            } else {
                                m.entries.push((args[0], args[1]));
                            }
                            if let Some(Obj::MapColl(slot)) = self.heap.get_mut(id) {
                                *slot = m;
                            }
                            receiver
                        }
                        "get" => {
                            let k = *args.first().ok_or("map.get(key, [default]) expects a key.")?;
                            m.entries
                                .iter()
                                .find(|(ek, _)| self.values_equal(*ek, k))
                                .map(|(_, ev)| *ev)
                                .unwrap_or_else(|| args.get(1).copied().unwrap_or(Value::Null))
                        }
                        "has" => {
                            let k = *args.first().ok_or("map.has(key) expects a key.")?;
                            Value::Bool(m.entries.iter().any(|(ek, _)| self.values_equal(*ek, k)))
                        }
                        "remove" => {
                            let k = *args.first().ok_or("map.remove(key) expects a key.")?;
                            let res = if let Some(pos) = m.entries.iter().position(|(ek, _)| self.values_equal(*ek, k)) {
                                m.entries.remove(pos);
                                true
                            } else {
                                false
                            };
                            if let Some(Obj::MapColl(slot)) = self.heap.get_mut(id) {
                                *slot = m;
                            }
                            Value::Bool(res)
                        }
                        "keys" => self.heap.alloc_list(m.entries.iter().map(|(k, _)| *k).collect()),
                        "values" => self.heap.alloc_list(m.entries.iter().map(|(_, v)| *v).collect()),
                        "entries" => {
                            let pairs: Vec<Value> = m
                                .entries
                                .iter()
                                .map(|(k, v)| self.heap.alloc_list(vec![*k, *v]))
                                .collect();
                            self.heap.alloc_list(pairs)
                        }
                        "size" => Value::Int(m.entries.len() as i64),
                        _ => return Err(format!("Unknown map method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::SetColl(mut items)) => {
                    let res = match method {
                        "add" => {
                            let v = *args.first().ok_or("set.add(value) expects 1 input.")?;
                            if !items.iter().any(|ex| self.values_equal(*ex, v)) {
                                items.push(v);
                            }
                            if let Some(Obj::SetColl(slot)) = self.heap.get_mut(id) {
                                *slot = items;
                            }
                            receiver
                        }
                        "has" => {
                            let v = *args.first().ok_or("set.has(value) expects 1 input.")?;
                            Value::Bool(items.iter().any(|ex| self.values_equal(*ex, v)))
                        }
                        "remove" => {
                            let v = *args.first().ok_or("set.remove(value) expects 1 input.")?;
                            let removed = if let Some(pos) = items.iter().position(|ex| self.values_equal(*ex, v)) {
                                items.remove(pos);
                                true
                            } else {
                                false
                            };
                            if let Some(Obj::SetColl(slot)) = self.heap.get_mut(id) {
                                *slot = items;
                            }
                            Value::Bool(removed)
                        }
                        "union" | "intersect" | "difference" => {
                            let other = match args.first() {
                                Some(Value::Obj(oid)) => match self.heap.get(*oid) {
                                    Some(Obj::SetColl(o)) => o.clone(),
                                    _ => return Err(format!("set.{}(other) expects another set.", method)),
                                },
                                _ => return Err(format!("set.{}(other) expects another set.", method)),
                            };
                            let mut out = Vec::new();
                            match method {
                                "union" => {
                                    out.extend(items);
                                    for v in other {
                                        if !out.iter().any(|ex| self.values_equal(*ex, v)) {
                                            out.push(v);
                                        }
                                    }
                                }
                                "intersect" => {
                                    for v in items {
                                        if other.iter().any(|o| self.values_equal(*o, v)) {
                                            out.push(v);
                                        }
                                    }
                                }
                                _ => {
                                    for v in items {
                                        if !other.iter().any(|o| self.values_equal(*o, v)) {
                                            out.push(v);
                                        }
                                    }
                                }
                            }
                            Value::Obj(self.alloc_checked(Obj::SetColl(out)))
                        }
                        "toList" => self.heap.alloc_list(items),
                        "size" => Value::Int(items.len() as i64),
                        _ => return Err(format!("Unknown set method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::QueueColl(mut q)) => {
                    let res = match method {
                        "enqueue" => {
                            let v = *args.first().ok_or("queue.enqueue(val) expects 1 input.")?;
                            q.push_back(v);
                            if let Some(Obj::QueueColl(slot)) = self.heap.get_mut(id) {
                                *slot = q;
                            }
                            receiver
                        }
                        "dequeue" => {
                            let v = q.pop_front().unwrap_or(Value::Null);
                            if let Some(Obj::QueueColl(slot)) = self.heap.get_mut(id) {
                                *slot = q;
                            }
                            v
                        }
                        "peek" => q.front().copied().unwrap_or(Value::Null),
                        "isEmpty" => Value::Bool(q.is_empty()),
                        "size" => Value::Int(q.len() as i64),
                        _ => return Err(format!("Unknown queue method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::StackColl(mut st)) => {
                    let res = match method {
                        "push" => {
                            let v = *args.first().ok_or("stack.push(val) expects 1 input.")?;
                            st.push(v);
                            if let Some(Obj::StackColl(slot)) = self.heap.get_mut(id) {
                                *slot = st;
                            }
                            receiver
                        }
                        "pop" => {
                            let v = st.pop().unwrap_or(Value::Null);
                            if let Some(Obj::StackColl(slot)) = self.heap.get_mut(id) {
                                *slot = st;
                            }
                            v
                        }
                        "peek" => st.last().copied().unwrap_or(Value::Null),
                        "isEmpty" => Value::Bool(st.is_empty()),
                        "size" => Value::Int(st.len() as i64),
                        _ => return Err(format!("Unknown stack method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::PriorityQueueColl(mut pq)) => {
                    let res = match method {
                        "push" => {
                            if args.len() != 2 {
                                return Err("priorityQueue.push(item, priority) expects 2 inputs.".to_string());
                            }
                            let prio = match args[1] {
                                Value::Int(i) => i as f64,
                                Value::Float(f) => f,
                                _ => return Err("priority must be a number or decimal.".to_string()),
                            };
                            pq.items.push((prio, args[0]));
                            if let Some(Obj::PriorityQueueColl(slot)) = self.heap.get_mut(id) {
                                *slot = pq;
                            }
                            receiver
                        }
                        "pop" => {
                            if pq.items.is_empty() {
                                Value::Null
                            } else {
                                let mut best_idx = 0usize;
                                for i in 1..pq.items.len() {
                                    let better = if pq.is_max {
                                        pq.items[i].0 > pq.items[best_idx].0
                                    } else {
                                        pq.items[i].0 < pq.items[best_idx].0
                                    };
                                    if better {
                                        best_idx = i;
                                    }
                                }
                                let (_, val) = pq.items.remove(best_idx);
                                if let Some(Obj::PriorityQueueColl(slot)) = self.heap.get_mut(id) {
                                    *slot = pq;
                                }
                                val
                            }
                        }
                        "peek" => {
                            if pq.items.is_empty() {
                                Value::Null
                            } else {
                                let mut best_idx = 0usize;
                                for i in 1..pq.items.len() {
                                    let better = if pq.is_max {
                                        pq.items[i].0 > pq.items[best_idx].0
                                    } else {
                                        pq.items[i].0 < pq.items[best_idx].0
                                    };
                                    if better {
                                        best_idx = i;
                                    }
                                }
                                pq.items[best_idx].1
                            }
                        }
                        "size" => Value::Int(pq.items.len() as i64),
                        "isEmpty" => Value::Bool(pq.items.is_empty()),
                        _ => return Err(format!("Unknown priorityQueue method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Strings) => {
                    let res = stdlib::call_strings(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Pattern) => {
                    let res = stdlib::call_pattern(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Report) => {
                    let res = crate::report::call_report(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Job) => {
                    let res = self.invoke_job(method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Mail) => {
                    let res = stdlib::call_mail(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Notify) => {
                    let res = stdlib::call_notify(&mut self.heap, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Repository(repo)) => {
                    if let Some(&mid) = repo.custom_methods.get(method) {
                        self.stack[recv_pos] = Value::Obj(id);
                        return self.call_closure_id(mid, argc);
                    }
                    let res = self.invoke_repository(&repo, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Uuid) => {
                    let res = match method {
                        "new" => self.heap.alloc_string(generate_uuid_v4()),
                        "isValid" => {
                            let s = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                            Value::Bool(is_valid_uuid(&s))
                        }
                        _ => return Err(format!("Unknown uuid method '{}'.", method)),
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::QueryBuilder(qb)) => {
                    let res = self.invoke_query_builder(id, qb, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::DateNs) => {
                    let res = stdlib::call_datetime_ns(&mut self.heap, DateTimeKind::Date, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::DateTimeNs) => {
                    let res = stdlib::call_datetime_ns(&mut self.heap, DateTimeKind::DateTime, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::ZonedDateTimeNs) => {
                    let res = stdlib::call_datetime_ns(&mut self.heap, DateTimeKind::ZonedDateTime, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::InstantNs) => {
                    let res = stdlib::call_datetime_ns(&mut self.heap, DateTimeKind::Instant, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::YearNs) => {
                    let res = stdlib::call_datetime_ns(&mut self.heap, DateTimeKind::Year, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::YearMonthNs) => {
                    let res = stdlib::call_datetime_ns(&mut self.heap, DateTimeKind::YearMonth, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::MonthDayNs) => {
                    let res = stdlib::call_datetime_ns(&mut self.heap, DateTimeKind::MonthDay, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::DateTimeVal(dt)) => {
                    let res = stdlib::call_datetime_method(&mut self.heap, &dt, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Mapper(mapper)) => {
                    let res = self.invoke_mapper(&mapper, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Channel(cid)) => {
                    let res = self.invoke_channel(cid, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::String(s)) => {
                    let res = match self.invoke_string_method(s, method, &args) {
                        Ok(r) => r,
                        Err(err) => {
                            if let Some(&ext_id) = self.extensions.get(&("text".to_string(), method.to_string())) {
                                self.stack[recv_pos] = receiver;
                                return self.call_closure_id(ext_id, argc);
                            }
                            return Err(err);
                        }
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::ListNs) => {
                    if method == "combine" && args.len() == 2 {
                        let mut combined = match args[0] {
                            Value::Obj(aid) => match self.heap.get(aid) {
                                Some(Obj::List(v)) => v.clone(),
                                _ => return Err("list.combine(a, b) expects two lists.".to_string()),
                            },
                            _ => return Err("list.combine(a, b) expects two lists.".to_string()),
                        };
                        match args[1] {
                            Value::Obj(bid) => match self.heap.get(bid) {
                                Some(Obj::List(v)) => combined.extend(v.iter().copied()),
                                _ => return Err("list.combine(a, b) expects two lists.".to_string()),
                            },
                            _ => return Err("list.combine(a, b) expects two lists.".to_string()),
                        }
                        let lid = self.alloc_checked(Obj::List(combined));
                        self.stack.truncate(recv_pos);
                        self.stack.push(Value::Obj(lid));
                        return Ok(());
                    }
                    return Err(format!("Unknown list method '{}'.", method));
                }
                Some(Obj::ChannelNs) => {
                    if method == "new" {
                        let cap = match args.first() {
                            Some(Value::Int(n)) if *n > 0 => Some(*n as usize),
                            _ => None,
                        };
                        let ch = crate::object::ChannelObj {
                            inner: std::sync::Arc::new((
                                std::sync::Mutex::new(crate::object::ChannelState {
                                    queue: std::collections::VecDeque::new(),
                                    capacity: cap,
                                    closed: false,
                                }),
                                std::sync::Condvar::new(),
                            )),
                        };
                        let cid = self.alloc_checked(Obj::MsgChannel(ch));
                        self.stack.truncate(recv_pos);
                        self.stack.push(Value::Obj(cid));
                        return Ok(());
                    }
                    return Err(format!("Unknown channel method '{}'.", method));
                }
                Some(Obj::MsgChannel(ch)) => {
                    let res = self.invoke_msg_channel(ch, method, &args)?;
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::PluginNs) => {
                    if method == "load" && args.len() == 1 {
                        let path = args[0].display(&self.heap);
                        let handle = crate::plugin::load_plugin(&path)?;
                        let pid = self.alloc_checked(Obj::Plugin(handle));
                        self.stack.truncate(recv_pos);
                        self.stack.push(Value::Obj(pid));
                        return Ok(());
                    }
                    return Err("plugin.load(path) expects 1 .wasm file path.".to_string());
                }
                Some(Obj::Plugin(handle)) => {
                    if method == "call" && (args.len() == 1 || args.len() == 2) {
                        let fn_name = args[0].display(&self.heap);
                        let call_args: Vec<Value> = match args.get(1) {
                            Some(Value::Obj(lid)) => match self.heap.get(*lid) {
                                Some(Obj::List(v)) => v.clone(),
                                _ => return Err("plugin.call(fnName, argsList) expects a list of arguments.".to_string()),
                            },
                            Some(_) => return Err("plugin.call(fnName, argsList) expects a list of arguments.".to_string()),
                            None => Vec::new(),
                        };
                        let res = crate::plugin::call_plugin(&handle, &fn_name, &call_args, &mut self.heap)?;
                        self.stack.truncate(recv_pos);
                        self.stack.push(res);
                        return Ok(());
                    }
                    return Err("plugin.call(fnName, [args]) expects 1 or 2 inputs.".to_string());
                }
                Some(Obj::List(items)) => {
                    let res = match self.invoke_list_method(id, items, method, &args) {
                        Ok(r) => r,
                        Err(err) => {
                            if let Some(&ext_id) = self.extensions.get(&("list".to_string(), method.to_string())) {
                                self.stack[recv_pos] = receiver;
                                return self.call_closure_id(ext_id, argc);
                            }
                            return Err(err);
                        }
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Record(map)) => {
                    let res = match self.invoke_record_method(id, map, method, &args) {
                        Ok(r) => r,
                        Err(err) => {
                            if let Some(&ext_id) = self.extensions.get(&("record".to_string(), method.to_string())) {
                                self.stack[recv_pos] = receiver;
                                return self.call_closure_id(ext_id, argc);
                            }
                            return Err(err);
                        }
                    };
                    self.stack.truncate(recv_pos);
                    self.stack.push(res);
                    return Ok(());
                }
                Some(Obj::Class(cls)) => {
                    if method == "builder" && cls.has_builder && argc == 0 {
                        let bid = self.alloc_checked(Obj::Builder(BuilderObj {
                            class_id: id,
                            values: HashMap::new(),
                        }));
                        self.stack.truncate(recv_pos);
                        self.stack.push(Value::Obj(bid));
                        return Ok(());
                    }
                    if let Some(&mid) = cls.static_methods.get(method) {
                        return self.call_closure_id(mid, argc);
                    }
                    return Err(format!("Class '{}' has no static method '{}'.", cls.name, method));
                }
                Some(Obj::Builder(mut b)) => {
                    if method == "build" && argc == 0 {
                        let inst_id = self.alloc_checked(Obj::Instance(InstanceObj {
                            class: b.class_id,
                            fields: b.values.clone(),
                        }));
                        self.validate_instance(b.class_id, inst_id)?;
                        self.stack.truncate(recv_pos);
                        self.stack.push(Value::Obj(inst_id));
                        return Ok(());
                    }
                    let val = args.first().copied().unwrap_or(Value::Null);
                    b.values.insert(method.to_string(), val);
                    if let Some(Obj::Builder(slot)) = self.heap.get_mut(id) {
                        *slot = b;
                    }
                    self.stack.truncate(recv_pos);
                    self.stack.push(receiver);
                    return Ok(());
                }
                Some(Obj::Instance(inst)) => {
                    if let Some(mid) = self.find_method(inst.class, method) {
                        return self.call_closure_id(mid, argc);
                    }
                    if let Some(&field_val) = inst.fields.get(method) {
                        self.stack[recv_pos] = field_val;
                        return self.do_call(argc);
                    }
                    if method == "toText" && argc == 0 {
                        let s = self.heap.alloc_string(receiver.display(&self.heap));
                        self.stack.truncate(recv_pos);
                        self.stack.push(s);
                        return Ok(());
                    }
                    if (method == "toDto" || method == "fromDto" || method == "toEntity") && argc == 1 {
                        let target_cls_id = match args[0] {
                            Value::Obj(cid) if matches!(self.heap.get(cid), Some(Obj::Class(_))) => cid,
                            _ => return Err(format!("{}(TargetClass) expects a DTO or Entity class.", method)),
                        };
                        let new_inst_id = self.alloc_checked(Obj::Instance(InstanceObj {
                            class: target_cls_id,
                            fields: inst.fields.clone(),
                        }));
                        self.validate_instance(target_cls_id, new_inst_id)?;
                        self.stack.truncate(recv_pos);
                        self.stack.push(Value::Obj(new_inst_id));
                        return Ok(());
                    }
                    return Err(format!("This object has no method '{}'.", method));
                }
                _ => {}
            }
        }
        if argc == 0 {
            if let Some(res) = self.try_value_conversion(receiver, method)? {
                self.stack.truncate(recv_pos);
                self.stack.push(res);
                return Ok(());
            }
        }
        let ext_type = match receiver {
            Value::Int(_) => Some("number"),
            Value::Float(_) => Some("decimal"),
            Value::Bool(_) => Some("yesno"),
            Value::Obj(oid) => match self.heap.get(oid) {
                Some(Obj::String(_)) => Some("text"),
                Some(Obj::List(_)) => Some("list"),
                Some(Obj::Record(_)) => Some("record"),
                _ => None,
            },
            Value::Null => None,
        };
        if let Some(tname) = ext_type {
            if let Some(&ext_id) = self.extensions.get(&(tname.to_string(), method.to_string())) {
                self.stack[recv_pos] = receiver;
                return self.call_closure_id(ext_id, argc);
            }
        }
        Err(format!("Cannot call method '{}' on this value.", method))
    }

    fn try_value_conversion(&mut self, val: Value, method: &str) -> Result<Option<Value>, String> {
        match method {
            "toText" => Ok(Some(self.heap.alloc_string(val.display(&self.heap)))),
            "toNumber" => Ok(Some(native_int(&mut self.heap, &[val])?)),
            "toDecimal" => Ok(Some(native_float(&mut self.heap, &[val])?)),
            "toYesNo" => Ok(Some(native_bool(&mut self.heap, &[val])?)),
            _ => Ok(None),
        }
    }

    fn invoke_server(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        match method {
            "use" => {
                let mw = *args.first().ok_or("server.use(fn) expects 1 function.")?;
                self.middlewares.push(mw);
                Ok(Value::Null)
            }
            "onError" => {
                let eh = *args.first().ok_or("server.onError(fn) expects 1 function.")?;
                self.error_handler = Some(eh);
                Ok(Value::Null)
            }
            "cors" => {
                if let Some(Value::Obj(id)) = args.first() {
                    if let Some(Obj::Record(m)) = self.heap.get(*id) {
                        if let Some(Value::Obj(oid)) = m.get("origins") {
                            if let Some(Obj::List(items)) = self.heap.get(*oid) {
                                self.cors_config.origins =
                                    items.iter().map(|v| v.display(&self.heap)).collect();
                            }
                        } else if let Some(ov) = m.get("origins") {
                            self.cors_config.origins = vec![ov.display(&self.heap)];
                        }
                        if let Some(mv) = m.get("methods") {
                            self.cors_config.methods = mv.display(&self.heap);
                        }
                        if let Some(hv) = m.get("headers") {
                            self.cors_config.headers = hv.display(&self.heap);
                        }
                        if let Some(Value::Bool(cred)) = m.get("credentials") {
                            self.cors_config.credentials = *cred;
                        }
                    }
                }
                Ok(Value::Null)
            }
            "rateLimit" => {
                if args.len() != 2 {
                    return Err("server.rateLimit(maxRequests, windowSeconds) expects 2 numbers.".to_string());
                }
                let max_r = match args[0] {
                    Value::Int(i) => i.max(1) as u64,
                    _ => return Err("maxRequests must be a whole number.".to_string()),
                };
                let win = match args[1] {
                    Value::Int(i) => i.max(1) as u64,
                    _ => return Err("windowSeconds must be a whole number.".to_string()),
                };
                self.rate_limit = Some((max_r, win));
                Ok(Value::Null)
            }
            "static" => {
                if args.len() != 2 {
                    return Err("server.static(urlPrefix, folderPath) expects 2 text inputs.".to_string());
                }
                let prefix = args[0].display(&self.heap);
                let folder = args[1].display(&self.heap);
                self.static_dirs.push((prefix, folder));
                Ok(Value::Null)
            }
            "idempotent" => {
                self.idempotent_enabled = true;
                Ok(Value::Null)
            }
            "listen" => {
                let port = match args.first() {
                    Some(Value::Int(p)) => *p as u16,
                    _ => return Err("server.listen(port) expects a port number (example: 8080).".to_string()),
                };
                if self.test_mode {
                    println!("[server] Test mode active: skipping server.listen({}).", port);
                    return Ok(Value::Null);
                }
                cron::start_registered_jobs(false);
                let routes_meta: Vec<(String, String)> = self
                    .routes
                    .iter()
                    .map(|r| (r.method.clone(), r.path.clone()))
                    .collect();
                let ws_paths: Vec<String> = self.ws_routes.iter().map(|w| w.0.clone()).collect();
                let static_dirs = self.static_dirs.clone();
                let rl = self.rate_limit;
                let cors = self.cors_config.clone();
                http_runtime::start_server(port, routes_meta, ws_paths, static_dirs, rl, cors, |req| {
                    self.dispatch_http_request(req)
                })?;
                Ok(Value::Null)
            }
            _ => Err(format!("Unknown server method '{}'.", method)),
        }
    }

    fn dispatch_http_request(&mut self, mut req: ParsedRequest) -> VmResponse {
        let trace_id = req
            .headers
            .get("x-trace-id")
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| req.id.clone());
        log::set_trace_id(Some(trace_id));

        let idemp_cache_key = if self.idempotent_enabled
            && matches!(req.method.as_str(), "POST" | "PUT" | "PATCH")
        {
            req.headers
                .get("idempotency-key")
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
                .map(|k| format!("__idemp:{}:{}:{}", req.method, req.path, k))
        } else {
            None
        };

        if let Some(ref ikey) = idemp_cache_key {
            if let Ok(Some(raw)) = cache::get(ikey) {
                if let Ok(Value::Obj(id)) = json::parse_json(&mut self.heap, &raw) {
                    if let Some(Obj::Record(m)) = self.heap.get(id) {
                        let status = match m.get("status") {
                            Some(Value::Int(s)) => *s as u16,
                            _ => 200,
                        };
                        let content_type = m
                            .get("contentType")
                            .map(|v| v.display(&self.heap))
                            .unwrap_or_else(|| "application/json".to_string());
                        let body = m
                            .get("body")
                            .map(|v| v.display(&self.heap).into_bytes())
                            .unwrap_or_default();
                        return VmResponse {
                            status,
                            content_type,
                            headers: HashMap::new(),
                            body,
                        };
                    }
                }
            }
        }

        let mut matched_handler: Option<Value> = None;
        let mut route_raw = false;
        let mut route_msg: Option<String> = None;
        for r in &self.routes {
            if r.method == req.method {
                if let Some(params) = http_runtime::match_route(&r.path, &req.path) {
                    req.params = params;
                    matched_handler = Some(r.handler);
                    route_raw = r.raw_response;
                    route_msg = r.custom_message.clone();
                    break;
                }
            }
        }

        let req_val = self.build_req_record(&req);

        for mw in self.middlewares.clone() {
            match self.call_handler(mw, vec![req_val]) {
                Ok(Value::Null) => {}
                Ok(resp_val) => return self.extract_vm_response(resp_val),
                Err(e) => return self.handle_http_error(&e, &req.id, req_val),
            }
        }

        let resp = match matched_handler {
            Some(handler) => match self.call_handler(handler, vec![req_val]) {
                Ok(resp_val) => {
                    if route_raw || self.is_explicit_xiao_resp(resp_val) {
                        self.extract_vm_response(resp_val)
                    } else {
                        self.wrap_auto_envelope(resp_val, route_msg.as_deref())
                    }
                }
                Err(e) => self.handle_http_error(&e, &req.id, req_val),
            },
            None => VmResponse {
                status: 404,
                content_type: "application/json".to_string(),
                headers: HashMap::new(),
                body: format!(
                    "{{\"status\":\"error\",\"message\":\"Route not found\",\"data\":null,\"error\":{{\"code\":\"NOT_FOUND\",\"reqId\":{},\"details\":[]}}}}",
                    json::escape_json(&req.id)
                ).into_bytes(),
            },
        };

        if let Some(ref ikey) = idemp_cache_key {
            if resp.status < 500 {
                let mut rec = HashMap::new();
                rec.insert("status".to_string(), Value::Int(resp.status as i64));
                rec.insert("contentType".to_string(), self.heap.alloc_string(&resp.content_type));
                rec.insert(
                    "body".to_string(),
                    self.heap.alloc_string(String::from_utf8_lossy(&resp.body).as_ref()),
                );
                let rec_val = self.heap.alloc_record(rec);
                let serialized = json::to_json(&self.heap, &rec_val);
                let _ = cache::set(ikey, &serialized, Some(86400));
            }
        }

        log::set_trace_id(None);
        resp
    }

    fn handle_http_error(&mut self, err_msg: &str, req_id: &str, req_val: Value) -> VmResponse {
        log::write_log("error", &self.heap, err_msg, None);
        let kind = classify_error_kind(err_msg);

        if let Some(eh) = self.error_handler {
            let mut err_rec = HashMap::new();
            err_rec.insert("message".to_string(), self.heap.alloc_string(err_msg));
            err_rec.insert("kind".to_string(), self.heap.alloc_string(kind));
            err_rec.insert("type".to_string(), self.heap.alloc_string(kind));
            let err_val = self.heap.alloc_record(err_rec);
            if let Ok(resp_val) = self.call_handler(eh, vec![err_val, req_val]) {
                return self.extract_vm_response(resp_val);
            }
        }

        let public_msg = if env::get("APP_ENV").as_deref() == Some("production") {
            "Internal server error"
        } else {
            err_msg
        };
        let status = match kind {
            "AuthError" => 401,
            "ForbiddenError" => 403,
            "ConflictError" => 409,
            "RateLimitError" => 429,
            "TimeoutError" => 504,
            "CircuitOpenError" => 503,
            "NotFoundError" => 404,
            "ValidationError" | "JsonError" => 400,
            _ => 500,
        };
        let code_upper = match kind {
            "AuthError" => "UNAUTHORIZED",
            "ForbiddenError" => "FORBIDDEN",
            "ConflictError" => "CONFLICT",
            "RateLimitError" => "RATE_LIMITED",
            "TimeoutError" => "TIMEOUT",
            "CircuitOpenError" => "CIRCUIT_OPEN",
            "NotFoundError" => "NOT_FOUND",
            "ValidationError" => "VALIDATION_ERROR",
            "JsonError" => "JSON_ERROR",
            _ => "INTERNAL_ERROR",
        };
        VmResponse {
            status,
            content_type: "application/json".to_string(),
            headers: HashMap::new(),
            body: format!(
                "{{\"status\":\"error\",\"message\":{},\"data\":null,\"error\":{{\"code\":{},\"reqId\":{},\"details\":[]}}}}",
                json::escape_json(public_msg),
                json::escape_json(code_upper),
                json::escape_json(req_id)
            ).into_bytes(),
        }
    }

    fn build_req_record(&mut self, req: &ParsedRequest) -> Value {
        let mut rec = HashMap::new();
        rec.insert("id".to_string(), self.heap.alloc_string(&req.id));
        rec.insert("method".to_string(), self.heap.alloc_string(&req.method));
        rec.insert("path".to_string(), self.heap.alloc_string(&req.path));
        rec.insert("body".to_string(), self.heap.alloc_string(&req.body));

        let mut qm = HashMap::new();
        for (k, v) in &req.query {
            qm.insert(k.clone(), self.heap.alloc_string(v));
        }
        rec.insert("query".to_string(), self.heap.alloc_record(qm));

        let mut pm = HashMap::new();
        for (k, v) in &req.params {
            pm.insert(k.clone(), self.heap.alloc_string(v));
        }
        rec.insert("params".to_string(), self.heap.alloc_record(pm));

        let mut hm = HashMap::new();
        for (k, v) in &req.headers {
            hm.insert(k.clone(), self.heap.alloc_string(v));
        }
        rec.insert("headers".to_string(), self.heap.alloc_record(hm));

        let mut fm = HashMap::new();
        for (k, v) in &req.fields {
            fm.insert(k.clone(), self.heap.alloc_string(v));
        }
        rec.insert("fields".to_string(), self.heap.alloc_record(fm));

        let mut file_list = Vec::new();
        for f in &req.files {
            let mut frec = HashMap::new();
            frec.insert("field".to_string(), self.heap.alloc_string(&f.field));
            frec.insert("filename".to_string(), self.heap.alloc_string(&f.filename));
            frec.insert(
                "contentType".to_string(),
                self.heap.alloc_string(&f.content_type),
            );
            frec.insert("size".to_string(), Value::Int(f.size as i64));
            frec.insert("bytes".to_string(), self.heap.alloc_string(&f.bytes));
            file_list.push(self.heap.alloc_record(frec));
        }
        rec.insert("files".to_string(), self.heap.alloc_list(file_list));

        self.heap.alloc_record(rec)
    }

    fn extract_vm_response(&self, val: Value) -> VmResponse {
        if let Value::Obj(id) = val {
            if let Some(Obj::Record(m)) = self.heap.get(id) {
                if matches!(m.get("__xiao_resp"), Some(Value::Bool(true))) {
                    let status = match m.get("status") {
                        Some(Value::Int(s)) => *s as u16,
                        _ => 200,
                    };
                    let content_type = m
                        .get("contentType")
                        .map(|v| v.display(&self.heap))
                        .unwrap_or_else(|| "application/json".to_string());
                    let mut headers = HashMap::new();
                    if let Some(Value::Obj(hid)) = m.get("headers") {
                        if let Some(Obj::Record(hm)) = self.heap.get(*hid) {
                            for (k, v) in hm {
                                headers.insert(k.clone(), v.display(&self.heap));
                            }
                        }
                    }
                    let body = if let Some(Value::Obj(bid)) = m.get("bodyBytes") {
                        if let Some(Obj::Bytes(bytes)) = self.heap.get(*bid) {
                            bytes.clone()
                        } else {
                            m.get("body")
                                .map(|v| v.display(&self.heap).into_bytes())
                                .unwrap_or_default()
                        }
                    } else {
                        m.get("body")
                            .map(|v| v.display(&self.heap).into_bytes())
                            .unwrap_or_default()
                    };
                    return VmResponse {
                        status,
                        content_type,
                        headers,
                        body,
                    };
                }
            }
        }
        VmResponse {
            status: 200,
            content_type: "application/json".to_string(),
            headers: HashMap::new(),
            body: json::to_json(&self.heap, &val).into_bytes(),
        }
    }

    fn invoke_cache(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        match method {
            "connect" => {
                let url = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                cache::connect(&url)?;
                Ok(Value::Bool(true))
            }
            "set" => {
                if args.len() < 2 {
                    return Err("cache.set(key, value, [ttlSeconds]) expects at least 2 inputs.".to_string());
                }
                let k = args[0].display(&self.heap);
                let v = json::to_json(&self.heap, &args[1]);
                let ttl = args.get(2).and_then(|t| match t {
                    Value::Int(i) if *i > 0 => Some(*i as u64),
                    _ => None,
                });
                cache::set(&k, &v, ttl)?;
                Ok(Value::Bool(true))
            }
            "get" => {
                let k = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                match cache::get(&k)? {
                    Some(raw) => Ok(json::parse_json(&mut self.heap, &raw).unwrap_or_else(|_| self.heap.alloc_string(raw))),
                    None => Ok(Value::Null),
                }
            }
            "del" => {
                let k = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                Ok(Value::Bool(cache::del(&k)?))
            }
            "exists" => {
                let k = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                Ok(Value::Bool(cache::exists(&k)?))
            }
            "ttl" => {
                let k = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                Ok(Value::Int(cache::ttl(&k)?))
            }
            "expire" => {
                if args.len() != 2 {
                    return Err("cache.expire(key, seconds) expects 2 inputs.".to_string());
                }
                let k = args[0].display(&self.heap);
                let secs = match args[1] {
                    Value::Int(i) if i >= 0 => i as u64,
                    _ => return Err("cache.expire seconds must be a non-negative whole number.".to_string()),
                };
                Ok(Value::Bool(cache::expire(&k, secs)?))
            }
            "incr" => {
                let k = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                Ok(Value::Int(cache::incr_by(&k, 1)?))
            }
            "decr" => {
                let k = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                Ok(Value::Int(cache::incr_by(&k, -1)?))
            }
            "setField" => {
                if args.len() != 3 {
                    return Err("cache.setField(hashKey, field, val) expects 3 inputs.".to_string());
                }
                let hk = args[0].display(&self.heap);
                let field = args[1].display(&self.heap);
                let val = json::to_json(&self.heap, &args[2]);
                Ok(Value::Bool(cache::set_field(&hk, &field, &val)?))
            }
            "getField" => {
                if args.len() != 2 {
                    return Err("cache.getField(hashKey, field) expects 2 inputs.".to_string());
                }
                let hk = args[0].display(&self.heap);
                let field = args[1].display(&self.heap);
                match cache::get_field(&hk, &field)? {
                    Some(raw) => Ok(json::parse_json(&mut self.heap, &raw)
                        .unwrap_or_else(|_| self.heap.alloc_string(raw))),
                    None => Ok(Value::Null),
                }
            }
            "delField" => {
                if args.len() != 2 {
                    return Err("cache.delField(hashKey, field) expects 2 inputs.".to_string());
                }
                let hk = args[0].display(&self.heap);
                let field = args[1].display(&self.heap);
                Ok(Value::Bool(cache::del_field(&hk, &field)?))
            }
            "lock" => {
                if args.len() != 3 {
                    return Err("cache.lock(key, ttlDuration, function) expects 3 inputs.".to_string());
                }
                let key = args[0].display(&self.heap);
                let ttl_ms = match args[1] {
                    Value::Int(s) => (s.max(1) as u64).saturating_mul(1000),
                    Value::Float(f) => ((f.max(0.001)) * 1000.0) as u64,
                    _ => return Err("cache.lock ttlDuration must be a duration or number.".to_string()),
                };
                let fn_val = args[2];
                cache::acquire_lock(&key, ttl_ms)?;
                let res = self.call_handler(fn_val, vec![]);
                cache::release_lock(&key);
                res
            }
            _ => Err(format!("Unknown cache method '{}'.", method)),
        }
    }

    fn invoke_storage(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        match method {
            "config" => {
                if let Some(Value::Obj(id)) = args.first() {
                    if let Some(Obj::Record(m)) = self.heap.get(*id) {
                        let ep = m.get("endpoint").map(|v| v.display(&self.heap)).unwrap_or_default();
                        let b = m.get("bucket").map(|v| v.display(&self.heap)).unwrap_or_default();
                        let ak = m.get("accessKey").map(|v| v.display(&self.heap)).unwrap_or_default();
                        let sk = m.get("secretKey").map(|v| v.display(&self.heap)).unwrap_or_default();
                        storage::configure(&ep, &b, &ak, &sk);
                    }
                }
                Ok(Value::Bool(true))
            }
            "upload" => {
                let key = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let data = args.get(1).map(|v| v.display(&self.heap)).unwrap_or_default();
                let ct = args
                    .get(2)
                    .map(|v| v.display(&self.heap))
                    .unwrap_or_else(|| "application/octet-stream".to_string());
                let url = storage::upload(&key, &data, &ct)?;
                Ok(self.heap.alloc_string(url))
            }
            "download" => {
                let key = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                match storage::download(&key)? {
                    Some((data, ct)) => {
                        let mut rec = HashMap::new();
                        rec.insert("data".to_string(), self.heap.alloc_string(data));
                        rec.insert("contentType".to_string(), self.heap.alloc_string(ct));
                        Ok(self.heap.alloc_record(rec))
                    }
                    None => Ok(Value::Null),
                }
            }
            "delete" => {
                let key = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                Ok(Value::Bool(storage::delete(&key)?))
            }
            _ => Err(format!("Unknown storage method '{}'.", method)),
        }
    }

    fn invoke_messages(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        match method {
            "connect" => {
                let url = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                mq::connect(&url)?;
                Ok(Value::Bool(true))
            }
            "publish" => {
                let topic = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let payload = args
                    .get(1)
                    .map(|v| json::to_json(&self.heap, v))
                    .unwrap_or_else(|| "{}".to_string());
                let id = mq::publish(&topic, &payload)?;
                Ok(Value::Int(id as i64))
            }
            "subscribe" => {
                let topic = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let handler = *args.get(1).ok_or("messages.subscribe(topic, handler) expects 2 inputs.")?;
                for msg in mq::drain_pending(&topic) {
                    let payload_val = json::parse_json(&mut self.heap, &msg.payload)
                        .unwrap_or_else(|_| self.heap.alloc_string(msg.payload));
                    let mut mrec = HashMap::new();
                    mrec.insert("id".to_string(), Value::Int(msg.id as i64));
                    mrec.insert("topic".to_string(), self.heap.alloc_string(&msg.topic));
                    mrec.insert("payload".to_string(), payload_val);
                    if let Some(tid) = msg.trace_id {
                        mrec.insert("traceId".to_string(), self.heap.alloc_string(tid));
                    }
                    let val = self.heap.alloc_record(mrec);
                    let _ = self.call_handler(handler, vec![val])?;
                }
                Ok(Value::Bool(true))
            }
            "done" => {
                let topic = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let id = match args.get(1) {
                    Some(Value::Int(i)) => *i as usize,
                    _ => return Err("messages.done(topic, messageId) expects a numeric ID.".to_string()),
                };
                Ok(Value::Bool(mq::mark_done(&topic, id)?))
            }
            _ => Err(format!("Unknown messages method '{}'.", method)),
        }
    }

    fn invoke_mongo(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        match method {
            "connect" => Ok(Value::Bool(true)),
            "collection" => {
                let name = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let id = self.alloc_checked(Obj::MongoCollection(name));
                Ok(Value::Obj(id))
            }
            _ => Err(format!("Unknown mongo method '{}'.", method)),
        }
    }

    fn invoke_mongo_col(&mut self, _col: &str, method: &str, _args: &[Value]) -> Result<Value, String> {
        #[cfg(not(feature = "mongo"))]
        {
            match method {
                "find" => Ok(self.heap.alloc_list(Vec::new())),
                "insertOne" | "updateOne" | "deleteOne" => Ok(Value::Bool(true)),
                _ => Err(format!("Unknown mongo collection method '{}'.", method)),
            }
        }
        #[cfg(feature = "mongo")]
        {
            let _ = method;
            Ok(Value::Bool(true))
        }
    }

    fn invoke_assert(&mut self, method: &str, args: &[Value]) -> Result<(), String> {
        match method {
            "equal" => {
                if args.len() != 2 {
                    return Err("assert.equal(actual, expected) expects 2 inputs.".to_string());
                }
                if !self.values_equal(args[0], args[1]) {
                    return Err(format!(
                        "Expected '{}', but got '{}'.",
                        args[1].display(&self.heap),
                        args[0].display(&self.heap)
                    ));
                }
                Ok(())
            }
            "true" => {
                if args.len() != 1 {
                    return Err("assert.true(condition) expects 1 input.".to_string());
                }
                if !args[0].is_truthy(&self.heap) {
                    return Err("Expected condition to be true, but it was false.".to_string());
                }
                Ok(())
            }
            _ => Err(format!("Unknown assert method '{}'.", method)),
        }
    }

    fn invoke_channel(&mut self, cid: usize, method: &str, args: &[Value]) -> Result<Value, String> {
        let store = CHANNELS.get_or_init(|| Mutex::new(HashMap::new()));
        match method {
            "send" => {
                let v = match args.first().copied().unwrap_or(Value::Null) {
                    Value::Null => ValueForChan::Null,
                    Value::Bool(b) => ValueForChan::Bool(b),
                    Value::Int(i) => ValueForChan::Int(i),
                    Value::Float(f) => ValueForChan::Float(f),
                    other => ValueForChan::Str(other.display(&self.heap)),
                };
                if let Ok(map) = store.lock() {
                    if let Some((tx, _)) = map.get(&cid) {
                        let _ = tx.send(v);
                    }
                }
                Ok(Value::Bool(true))
            }
            "recv" => {
                let rx_arc = store
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&cid).map(|(_, rx)| Arc::clone(rx)));
                if let Some(rx) = rx_arc {
                    if let Ok(guard) = rx.lock() {
                        if let Ok(v) = guard.recv() {
                            return Ok(match v {
                                ValueForChan::Null => Value::Null,
                                ValueForChan::Bool(b) => Value::Bool(b),
                                ValueForChan::Int(i) => Value::Int(i),
                                ValueForChan::Float(f) => Value::Float(f),
                                ValueForChan::Str(s) => self.heap.alloc_string(s),
                            });
                        }
                    }
                }
                Ok(Value::Null)
            }
            _ => Err(format!("Unknown channel method '{}'.", method)),
        }
    }

    fn invoke_string_method(
        &mut self,
        s: String,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        match method {
            "length" => Ok(Value::Int(s.chars().count() as i64)),
            "isEmpty" => Ok(Value::Bool(s.is_empty())),
            "isBlank" => Ok(Value::Bool(s.trim().is_empty())),
            "trim" => Ok(self.heap.alloc_string(s.trim())),
            "toLower" => Ok(self.heap.alloc_string(s.to_lowercase())),
            "toUpper" => Ok(self.heap.alloc_string(s.to_uppercase())),
            "contains" => Ok(Value::Bool(
                s.contains(&args.first().map(|v| v.display(&self.heap)).unwrap_or_default()),
            )),
            "startsWith" => Ok(Value::Bool(
                s.starts_with(&args.first().map(|v| v.display(&self.heap)).unwrap_or_default()),
            )),
            "endsWith" => Ok(Value::Bool(
                s.ends_with(&args.first().map(|v| v.display(&self.heap)).unwrap_or_default()),
            )),
            "replace" => {
                if args.len() != 2 {
                    return Err("text.replace(from, to) expects 2 inputs.".to_string());
                }
                Ok(self.heap.alloc_string(
                    s.replace(&args[0].display(&self.heap), &args[1].display(&self.heap)),
                ))
            }
            "split" => {
                let sep = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let parts: Vec<Value> = s.split(&sep).map(|p| self.heap.alloc_string(p)).collect();
                Ok(self.heap.alloc_list(parts))
            }
            "substring" => {
                if args.is_empty() || args.len() > 2 {
                    return Err("text.substring(start, [end]) expects 1 or 2 numbers.".to_string());
                }
                let chars: Vec<char> = s.chars().collect();
                let len = chars.len() as isize;
                let start = match args[0] {
                    Value::Int(i) => (i as isize).max(0).min(len) as usize,
                    _ => return Err("substring start must be a whole number.".to_string()),
                };
                let end = if args.len() == 2 {
                    match args[1] {
                        Value::Int(i) => (i as isize).max(0).min(len) as usize,
                        _ => return Err("substring end must be a whole number.".to_string()),
                    }
                } else {
                    len as usize
                };
                let out: String = if start <= end {
                    chars[start..end].iter().collect()
                } else {
                    String::new()
                };
                Ok(self.heap.alloc_string(out))
            }
            "indexOf" => {
                if args.len() != 1 {
                    return Err("text.indexOf(sub) expects 1 input.".to_string());
                }
                let sub = args[0].display(&self.heap);
                let idx = match s.find(&sub) {
                    Some(byte_idx) => s[..byte_idx].chars().count() as i64,
                    None => -1,
                };
                Ok(Value::Int(idx))
            }
            "matches" => {
                if args.len() != 1 {
                    return Err("text.matches(regexText) expects 1 input.".to_string());
                }
                let pat = args[0].display(&self.heap);
                let re = regex::Regex::new(&pat)
                    .map_err(|e| format!("Invalid regex pattern '{}': {}", pat, e))?;
                Ok(Value::Bool(re.is_match(&s)))
            }
            "findAll" => {
                if args.len() != 1 {
                    return Err("text.findAll(regexText) expects 1 input.".to_string());
                }
                let pat = args[0].display(&self.heap);
                let re = regex::Regex::new(&pat)
                    .map_err(|e| format!("Invalid regex pattern '{}': {}", pat, e))?;
                let matches: Vec<Value> = re
                    .find_iter(&s)
                    .map(|m| self.heap.alloc_string(m.as_str()))
                    .collect();
                Ok(self.heap.alloc_list(matches))
            }
            "replacePattern" => {
                if args.len() != 2 {
                    return Err("text.replacePattern(regexText, replacement) expects 2 inputs.".to_string());
                }
                let pat = args[0].display(&self.heap);
                let repl = args[1].display(&self.heap);
                let re = regex::Regex::new(&pat)
                    .map_err(|e| format!("Invalid regex pattern '{}': {}", pat, e))?;
                Ok(self.heap.alloc_string(re.replace_all(&s, repl.as_str()).to_string()))
            }
            "toText" => Ok(self.heap.alloc_string(s)),
            "toNumber" => {
                let v = self.heap.alloc_string(s);
                native_int(&mut self.heap, &[v])
            }
            "toDecimal" => {
                let v = self.heap.alloc_string(s);
                native_float(&mut self.heap, &[v])
            }
            "toYesNo" => {
                let v = self.heap.alloc_string(s);
                native_bool(&mut self.heap, &[v])
            }
            _ => Err(format!("Unknown text method '{}'.", method)),
        }
    }

    fn invoke_list_method(
        &mut self,
        list_id: ObjId,
        items: Vec<Value>,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        match method {
            "length" => Ok(Value::Int(items.len() as i64)),
            "isEmpty" => Ok(Value::Bool(items.is_empty())),
            "push" => {
                if args.len() != 1 {
                    return Err("list.push(item) expects 1 input.".to_string());
                }
                if let Some(Obj::List(v)) = self.heap.get_mut(list_id) {
                    v.push(args[0]);
                    return Ok(Value::Int(v.len() as i64));
                }
                Ok(Value::Null)
            }
            "pop" => {
                if let Some(Obj::List(v)) = self.heap.get_mut(list_id) {
                    return Ok(v.pop().unwrap_or(Value::Null));
                }
                Ok(Value::Null)
            }
            "join" => {
                let sep = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let parts: Vec<String> = items.iter().map(|v| v.display(&self.heap)).collect();
                Ok(self.heap.alloc_string(parts.join(&sep)))
            }
            "contains" => {
                if args.len() != 1 {
                    return Err("list.contains(item) expects 1 input.".to_string());
                }
                let found = items.iter().any(|it| self.values_equal(*it, args[0]));
                Ok(Value::Bool(found))
            }
            "map" => {
                if args.len() != 1 {
                    return Err("list.map(fn) expects 1 function.".to_string());
                }
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.call_handler(args[0], vec![item])?);
                }
                Ok(Value::Obj(self.alloc_checked(Obj::List(out))))
            }
            "filter" => {
                if args.len() != 1 {
                    return Err("list.filter(fn) expects 1 function.".to_string());
                }
                let mut out = Vec::new();
                for item in items {
                    if self.call_handler(args[0], vec![item])?.is_truthy(&self.heap) {
                        out.push(item);
                    }
                }
                Ok(Value::Obj(self.alloc_checked(Obj::List(out))))
            }
            "find" => {
                if args.len() != 1 {
                    return Err("list.find(fn) expects 1 function.".to_string());
                }
                for item in items {
                    if self.call_handler(args[0], vec![item])?.is_truthy(&self.heap) {
                        return Ok(item);
                    }
                }
                Ok(Value::Null)
            }
            "each" => {
                if args.len() != 1 {
                    return Err("list.each(fn) expects 1 function.".to_string());
                }
                for item in items {
                    self.call_handler(args[0], vec![item])?;
                }
                Ok(Value::Null)
            }
            "reduce" => {
                if args.len() != 2 {
                    return Err("list.reduce(fn, startValue) expects 2 inputs.".to_string());
                }
                let mut acc = args[1];
                for item in items {
                    acc = self.call_handler(args[0], vec![acc, item])?;
                }
                Ok(acc)
            }
            "any" => {
                if args.len() != 1 {
                    return Err("list.any(fn) expects 1 function.".to_string());
                }
                for item in items {
                    if self.call_handler(args[0], vec![item])?.is_truthy(&self.heap) {
                        return Ok(Value::Bool(true));
                    }
                }
                Ok(Value::Bool(false))
            }
            "all" => {
                if args.len() != 1 {
                    return Err("list.all(fn) expects 1 function.".to_string());
                }
                for item in items {
                    if !self.call_handler(args[0], vec![item])?.is_truthy(&self.heap) {
                        return Ok(Value::Bool(false));
                    }
                }
                Ok(Value::Bool(true))
            }
            "reverse" => {
                let mut out = items;
                out.reverse();
                Ok(Value::Obj(self.alloc_checked(Obj::List(out))))
            }
            "sort" => {
                let mut out = items;
                let heap_ref = &self.heap;
                out.sort_by(|a, b| match (a, b) {
                    (Value::Int(x), Value::Int(y)) => x.cmp(y),
                    (Value::Float(x), Value::Float(y)) => {
                        x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
                    }
                    (Value::Int(x), Value::Float(y)) => {
                        (*x as f64).partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
                    }
                    (Value::Float(x), Value::Int(y)) => {
                        x.partial_cmp(&(*y as f64)).unwrap_or(std::cmp::Ordering::Equal)
                    }
                    _ => a.display(heap_ref).cmp(&b.display(heap_ref)),
                });
                Ok(Value::Obj(self.alloc_checked(Obj::List(out))))
            }
            "slice" => {
                if args.is_empty() || args.len() > 2 {
                    return Err("list.slice(start, [end]) expects 1 or 2 numbers.".to_string());
                }
                let len = items.len() as isize;
                let start_raw = match args[0] {
                    Value::Int(i) => i as isize,
                    _ => return Err("slice start must be a whole number.".to_string()),
                };
                let end_raw = if args.len() == 2 {
                    match args[1] {
                        Value::Int(i) => i as isize,
                        _ => return Err("slice end must be a whole number.".to_string()),
                    }
                } else {
                    len
                };
                let s = if start_raw < 0 { (len + start_raw).max(0) } else { start_raw.min(len) } as usize;
                let e = if end_raw < 0 { (len + end_raw).max(0) } else { end_raw.min(len) } as usize;
                let out = if s <= e { items[s..e].to_vec() } else { Vec::new() };
                Ok(Value::Obj(self.alloc_checked(Obj::List(out))))
            }
            "toDtoList" => {
                let target_cls_id = match args.first() {
                    Some(Value::Obj(cid)) if matches!(self.heap.get(*cid), Some(Obj::Class(_))) => *cid,
                    _ => return Err("toDtoList(TargetDto) expects a DTO or Entity class.".to_string()),
                };
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let fields = match item {
                        Value::Obj(iid) => match self.heap.get(iid) {
                            Some(Obj::Instance(inst)) => inst.fields.clone(),
                            Some(Obj::Record(rec)) => rec.clone(),
                            _ => HashMap::new(),
                        },
                        _ => HashMap::new(),
                    };
                    let new_id = self.alloc_checked(Obj::Instance(InstanceObj {
                        class: target_cls_id,
                        fields,
                    }));
                    self.validate_instance(target_cls_id, new_id)?;
                    out.push(Value::Obj(new_id));
                }
                Ok(Value::Obj(self.alloc_checked(Obj::List(out))))
            }
            "first" => Ok(items.first().copied().unwrap_or(Value::Null)),
            "last" => Ok(items.last().copied().unwrap_or(Value::Null)),
            "fromEnd" => {
                let offset = match args.first() {
                    Some(Value::Int(i)) if *i >= 0 => *i as usize,
                    _ => return Err("list.fromEnd(n) expects a non-negative number.".to_string()),
                };
                if offset >= items.len() {
                    Ok(Value::Null)
                } else {
                    Ok(items[items.len() - 1 - offset])
                }
            }
            "where" => self.invoke_list_method(list_id, items, "filter", args),
            "transform" => self.invoke_list_method(list_id, items, "map", args),
            "merge" => {
                if args.len() != 1 {
                    return Err("list.merge(otherList) expects 1 list.".to_string());
                }
                let mut merged = items;
                match args[0] {
                    Value::Obj(oid) => match self.heap.get(oid) {
                        Some(Obj::List(other)) => merged.extend(other.iter().copied()),
                        _ => return Err("list.merge(otherList) expects a list.".to_string()),
                    },
                    _ => return Err("list.merge(otherList) expects a list.".to_string()),
                }
                Ok(Value::Obj(self.alloc_checked(Obj::List(merged))))
            }
            _ => Err(format!("Unknown list method '{}'.", method)),
        }
    }

    fn invoke_record_method(
        &mut self,
        rec_id: ObjId,
        map: HashMap<String, Value>,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        match method {
            "length" => Ok(Value::Int(map.len() as i64)),
            "isEmpty" => Ok(Value::Bool(map.is_empty())),
            "has" => {
                if args.len() != 1 {
                    return Err("record.has(key) expects 1 input.".to_string());
                }
                Ok(Value::Bool(map.contains_key(&args[0].display(&self.heap))))
            }
            "keys" => {
                let mut keys: Vec<String> = map.keys().cloned().collect();
                keys.sort();
                let vals: Vec<Value> = keys.into_iter().map(|k| self.heap.alloc_string(k)).collect();
                Ok(Value::Obj(self.alloc_checked(Obj::List(vals))))
            }
            "values" => {
                let mut keys: Vec<String> = map.keys().cloned().collect();
                keys.sort();
                let vals: Vec<Value> = keys.into_iter().map(|k| map[&k]).collect();
                Ok(Value::Obj(self.alloc_checked(Obj::List(vals))))
            }
            "entries" => {
                let mut keys: Vec<String> = map.keys().cloned().collect();
                keys.sort();
                let mut pairs = Vec::with_capacity(keys.len());
                for k in keys {
                    let v = map[&k];
                    let kv = self.heap.alloc_string(k);
                    pairs.push(self.heap.alloc_list(vec![kv, v]));
                }
                Ok(Value::Obj(self.alloc_checked(Obj::List(pairs))))
            }
            "remove" => {
                if args.len() != 1 {
                    return Err("record.remove(key) expects 1 input.".to_string());
                }
                let key = args[0].display(&self.heap);
                let removed = if let Some(Obj::Record(m)) = self.heap.get_mut(rec_id) {
                    m.remove(&key).unwrap_or(Value::Null)
                } else {
                    Value::Null
                };
                Ok(removed)
            }
            "with" => {
                if args.len() != 1 {
                    return Err("record.with(patch) expects 1 record.".to_string());
                }
                let mut cloned = map;
                match args[0] {
                    Value::Obj(pid) => match self.heap.get(pid) {
                        Some(Obj::Record(patch)) => {
                            for (k, v) in patch {
                                cloned.insert(k.clone(), *v);
                            }
                        }
                        _ => return Err("record.with(patch) expects a record.".to_string()),
                    },
                    _ => return Err("record.with(patch) expects a record.".to_string()),
                }
                Ok(Value::Obj(self.alloc_checked(Obj::Record(cloned))))
            }
            _ => Err(format!("Unknown record method '{}'.", method)),
        }
    }

    fn invoke_msg_channel(
        &mut self,
        ch: crate::object::ChannelObj,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        use crate::object::ChannelMsg;
        let (lock, cvar) = &*ch.inner;
        match method {
            "send" => {
                if args.len() != 1 {
                    return Err("channel.send(value) expects 1 value.".to_string());
                }
                let msg = match args[0] {
                    Value::Null => ChannelMsg::Null,
                    Value::Bool(b) => ChannelMsg::Bool(b),
                    Value::Int(i) => ChannelMsg::Int(i),
                    Value::Float(f) => ChannelMsg::Float(f),
                    Value::Obj(id) => match self.heap.get(id) {
                        Some(Obj::String(s)) => ChannelMsg::Str(s.clone()),
                        _ => ChannelMsg::Json(crate::json::to_json(&self.heap, &args[0])),
                    },
                };
                let mut state = lock.lock().map_err(|_| "Channel lock poisoned.".to_string())?;
                if state.closed {
                    return Err("Cannot send to a closed channel.".to_string());
                }
                if let Some(cap) = state.capacity {
                    while state.queue.len() >= cap && !state.closed {
                        state = cvar.wait(state).map_err(|_| "Channel wait failed.".to_string())?;
                    }
                    if state.closed {
                        return Err("Cannot send to a closed channel.".to_string());
                    }
                }
                state.queue.push_back(msg);
                cvar.notify_all();
                Ok(Value::Bool(true))
            }
            "receive" => {
                let mut state = lock.lock().map_err(|_| "Channel lock poisoned.".to_string())?;
                while state.queue.is_empty() && !state.closed {
                    state = cvar.wait(state).map_err(|_| "Channel wait failed.".to_string())?;
                }
                let item = state.queue.pop_front();
                cvar.notify_all();
                drop(state);
                Ok(match item {
                    None => Value::Null,
                    Some(ChannelMsg::Null) => Value::Null,
                    Some(ChannelMsg::Bool(b)) => Value::Bool(b),
                    Some(ChannelMsg::Int(i)) => Value::Int(i),
                    Some(ChannelMsg::Float(f)) => Value::Float(f),
                    Some(ChannelMsg::Str(s)) => self.heap.alloc_string(s),
                    Some(ChannelMsg::Json(j)) => crate::json::parse_json(&mut self.heap, &j).unwrap_or(Value::Null),
                })
            }
            "receiveWithin" => {
                let secs = match args.first() {
                    Some(Value::Int(i)) => (*i).max(0) as f64,
                    Some(Value::Float(f)) => (*f).max(0.0),
                    _ => return Err("channel.receiveWithin(duration) expects a duration.".to_string()),
                };
                let dur = std::time::Duration::from_secs_f64(secs);
                let mut state = lock.lock().map_err(|_| "Channel lock poisoned.".to_string())?;
                if state.queue.is_empty() && !state.closed {
                    let (new_state, _) = cvar
                        .wait_timeout(state, dur)
                        .map_err(|_| "Channel wait failed.".to_string())?;
                    state = new_state;
                }
                let item = state.queue.pop_front();
                cvar.notify_all();
                drop(state);
                Ok(match item {
                    None => Value::Null,
                    Some(ChannelMsg::Null) => Value::Null,
                    Some(ChannelMsg::Bool(b)) => Value::Bool(b),
                    Some(ChannelMsg::Int(i)) => Value::Int(i),
                    Some(ChannelMsg::Float(f)) => Value::Float(f),
                    Some(ChannelMsg::Str(s)) => self.heap.alloc_string(s),
                    Some(ChannelMsg::Json(j)) => crate::json::parse_json(&mut self.heap, &j).unwrap_or(Value::Null),
                })
            }
            "close" => {
                let mut state = lock.lock().map_err(|_| "Channel lock poisoned.".to_string())?;
                state.closed = true;
                cvar.notify_all();
                Ok(Value::Null)
            }
            _ => Err(format!("Unknown channel method '{}'.", method)),
        }
    }

    fn import_module(&mut self, rel_path: &str, names: &[String]) -> Result<(), String> {
        let resolved = crate::pkg::resolve_import_path(rel_path);
        let canonical = Path::new(&resolved)
            .canonicalize()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| resolved.clone());
        if self.loaded_modules.contains(&canonical) {
            return Ok(());
        }
        self.loaded_modules.insert(canonical);
        let src = std::fs::read_to_string(&resolved)
            .map_err(|e| format!("Could not import '{}': {}", rel_path, e))?;
        let mut lex = Lexer::new(&src);
        let toks = lex.tokenize()?;
        let mut par = Parser::new(toks);
        let ast = par.parse()?;
        TypeChecker::check(&ast)?;
        let fn_data = Compiler::compile(&ast)?;
        let mut sub_vm = VM::new(rel_path);
        sub_vm.interpret(fn_data)?;
        for name in names {
            if let Some(val) = sub_vm.exports.get(name).or_else(|| sub_vm.globals.get(name)) {
                let cloned = clone_simple_value(&sub_vm.heap, &mut self.heap, *val);
                self.globals.insert(name.clone(), cloned);
            } else {
                return Err(format!("Module '{}' does not export '{}'.", rel_path, name));
            }
        }
        Ok(())
    }

    fn build_decorated_fn(
        &mut self,
        inner: Value,
        dec_name: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        let kind = match dec_name {
            "Transactional" => DecoratorKind::Transactional,
            "Auth" => DecoratorKind::Auth,
            "Cacheable" => {
                let key = args[0].display(&self.heap);
                let ttl_secs = match args[1] {
                    Value::Int(s) => s.max(1) as u64,
                    Value::Float(f) => f.max(1.0) as u64,
                    _ => return Err("@Cacheable duration must be a number or duration.".to_string()),
                };
                DecoratorKind::Cacheable { key, ttl_secs }
            }
            "CacheEvict" => DecoratorKind::CacheEvict {
                key: args[0].display(&self.heap),
            },
            "Retry" => {
                let attempts = match args[0] {
                    Value::Int(a) => a.max(1) as usize,
                    _ => return Err("@Retry attempts must be a whole number.".to_string()),
                };
                let delay_ms = match args[1] {
                    Value::Int(s) => (s.max(0) as u64).saturating_mul(1000),
                    Value::Float(f) => (f.max(0.0) * 1000.0) as u64,
                    _ => return Err("@Retry delayDuration must be a duration.".to_string()),
                };
                DecoratorKind::Retry { attempts, delay_ms }
            }
            "Role" => DecoratorKind::Role {
                role: args[0].display(&self.heap),
            },
            "RateLimit" => {
                let max_requests = match args[0] {
                    Value::Int(m) => m.max(1) as u64,
                    _ => return Err("@RateLimit maxRequests must be a whole number.".to_string()),
                };
                let window_secs = match args[1] {
                    Value::Int(s) => s.max(1) as u64,
                    Value::Float(f) => f.max(1.0) as u64,
                    _ => return Err("@RateLimit windowDuration must be a duration.".to_string()),
                };
                let id = NEXT_RATE_LIMIT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                DecoratorKind::RateLimit {
                    route_key: format!("route-{}", id),
                    max_requests,
                    window_secs,
                }
            }
            "Timeout" => {
                let timeout_ms = match args[0] {
                    Value::Int(s) => (s.max(1) as u64).saturating_mul(1000),
                    Value::Float(f) => (f.max(0.001) * 1000.0) as u64,
                    _ => return Err("@Timeout duration must be a duration.".to_string()),
                };
                DecoratorKind::Timeout { timeout_ms }
            }
            "Valid" => DecoratorKind::Valid {
                class_name: args[0].display(&self.heap),
            },
            "BindParams" => {
                let raw = args[0].display(&self.heap);
                let mut specs = Vec::new();
                for line in raw.lines() {
                    let p: Vec<&str> = line.split('\t').collect();
                    if p.len() < 5 {
                        continue;
                    }
                    let def_expr = if p[2].is_empty() { None } else { Some(p[2].to_string()) };
                    let kind = match p[3] {
                        "Path" => ParamBindKind::Path(p[4].to_string()),
                        "Query" => ParamBindKind::Query(p[4].to_string()),
                        "Header" => ParamBindKind::Header(p[4].to_string()),
                        "Bearer" => ParamBindKind::Bearer,
                        "Body" => ParamBindKind::Body {
                            validate: p[4] == "1",
                        },
                        _ => ParamBindKind::Req,
                    };
                    specs.push(ParamBindSpec {
                        name: p[0].to_string(),
                        type_name: p[1].to_string(),
                        default_expr: def_expr,
                        kind,
                    });
                }
                DecoratorKind::BindParams { specs }
            }
            "CircuitBreaker" => {
                let failure_threshold = match args[0] {
                    Value::Int(n) => n.max(1) as usize,
                    _ => return Err("@CircuitBreaker failureThreshold must be a whole number.".to_string()),
                };
                let cooldown_ms = match args[1] {
                    Value::Int(s) => (s.max(1) as u64).saturating_mul(1000),
                    Value::Float(f) => (f.max(0.001) * 1000.0) as u64,
                    _ => return Err("@CircuitBreaker cooldownDuration must be a duration.".to_string()),
                };
                let id = NEXT_CB_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                DecoratorKind::CircuitBreaker {
                    key: format!("cb-{}", id),
                    failure_threshold,
                    cooldown_ms,
                }
            }
            "FeatureFlag" => DecoratorKind::FeatureFlag {
                flag: args[0].display(&self.heap),
            },
            "Audited" => DecoratorKind::Audited,
            _ => return Err(format!("Unknown decorator '@{}'.", dec_name)),
        };
        let id = self.alloc_checked(Obj::DecoratedFn(DecoratedFnObj { inner, kind }));
        Ok(Value::Obj(id))
    }

    fn verify_req_jwt(&mut self, args: &[Value]) -> Result<HashMap<String, Value>, String> {
        let auth_header = args
            .first()
            .and_then(|v| match v {
                Value::Obj(id) => match self.heap.get(*id) {
                    Some(Obj::Record(req)) => req.get("headers").copied(),
                    _ => None,
                },
                _ => None,
            })
            .and_then(|hv| match hv {
                Value::Obj(hid) => match self.heap.get(hid) {
                    Some(Obj::Record(hm)) => hm.get("authorization").map(|v| v.display(&self.heap)),
                    _ => None,
                },
                _ => None,
            })
            .unwrap_or_default();

        let token = auth_header
            .strip_prefix("Bearer ")
            .or_else(|| auth_header.strip_prefix("bearer "))
            .unwrap_or(auth_header.as_str())
            .trim();
        if token.is_empty() {
            return Err("AuthError: Unauthorized (missing Authorization Bearer token).".to_string());
        }
        let secret = env::get("JWT_SECRET").unwrap_or_else(|| "dev-secret".to_string());
        let claims_val = auth::verify_jwt(&mut self.heap, token, &secret)
            .map_err(|e| format!("AuthError: Unauthorized ({})", e))?;
        match claims_val {
            Value::Obj(cid) => match self.heap.get(cid) {
                Some(Obj::Record(m)) => Ok(m.clone()),
                _ => Err("AuthError: Unauthorized (invalid JWT claims).".to_string()),
            },
            _ => Err("AuthError: Unauthorized (invalid JWT claims).".to_string()),
        }
    }

    fn call_decorated_fn(&mut self, df: &DecoratedFnObj, args: &[Value]) -> Result<Value, String> {
        match &df.kind {
            DecoratorKind::Transactional => {
                db::call_database(&mut self.heap, "begin", &[])?;
                match self.call_handler(df.inner, args.to_vec()) {
                    Ok(v) => {
                        db::call_database(&mut self.heap, "commit", &[])?;
                        Ok(v)
                    }
                    Err(e) => {
                        let _ = db::call_database(&mut self.heap, "rollback", &[]);
                        Err(e)
                    }
                }
            }
            DecoratorKind::Cacheable { key, ttl_secs } => {
                if let Ok(Some(raw)) = cache::get(key) {
                    return Ok(json::parse_json(&mut self.heap, &raw)
                        .unwrap_or_else(|_| self.heap.alloc_string(raw)));
                }
                let res = self.call_handler(df.inner, args.to_vec())?;
                let serialized = json::to_json(&self.heap, &res);
                let _ = cache::set(key, &serialized, Some(*ttl_secs));
                Ok(res)
            }
            DecoratorKind::CacheEvict { key } => {
                let res = self.call_handler(df.inner, args.to_vec())?;
                let _ = cache::del(key);
                Ok(res)
            }
            DecoratorKind::Retry { attempts, delay_ms } => {
                let mut last_err = String::new();
                for attempt in 0..*attempts {
                    match self.call_handler(df.inner, args.to_vec()) {
                        Ok(v) => return Ok(v),
                        Err(e) => {
                            last_err = e;
                            if attempt + 1 < *attempts && *delay_ms > 0 {
                                std::thread::sleep(std::time::Duration::from_millis(*delay_ms));
                            }
                        }
                    }
                }
                Err(last_err)
            }
            DecoratorKind::Auth => {
                let _ = self.verify_req_jwt(args)?;
                self.call_handler(df.inner, args.to_vec())
            }
            DecoratorKind::Role { role } => {
                let claims = self.verify_req_jwt(args)?;
                let actual_role = claims.get("role").map(|v| v.display(&self.heap)).unwrap_or_default();
                if actual_role != *role {
                    return Err(format!(
                        "ForbiddenError: Role '{}' is required to access this route.",
                        role
                    ));
                }
                self.call_handler(df.inner, args.to_vec())
            }
            DecoratorKind::RateLimit {
                route_key,
                max_requests,
                window_secs,
            } => {
                let limiters = ROUTE_LIMITERS.get_or_init(|| Mutex::new(HashMap::new()));
                if let Ok(mut map) = limiters.lock() {
                    let now = std::time::Instant::now();
                    let entry = map.entry(route_key.clone()).or_insert((0, now));
                    if now.duration_since(entry.1).as_secs() >= *window_secs {
                        *entry = (1, now);
                    } else {
                        entry.0 += 1;
                        if entry.0 > *max_requests {
                            return Err("RateLimitError: Too Many Requests for this route.".to_string());
                        }
                    }
                }
                self.call_handler(df.inner, args.to_vec())
            }
            DecoratorKind::Timeout { timeout_ms } => {
                if let SendValue::Closure(sc) = self.to_send_value(df.inner) {
                    let send_args: Vec<SendValue> =
                        args.iter().map(|a| self.to_send_value(*a)).collect();
                    let globals = self.snapshot_user_globals();
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(Self::run_send_closure_in_worker(sc, send_args, globals));
                    });
                    match rx.recv_timeout(std::time::Duration::from_millis(*timeout_ms)) {
                        Ok(Ok(sv)) => Ok(self.from_send_value(sv)),
                        Ok(Err(e)) => Err(e),
                        Err(_) => Err(format!(
                            "TimeoutError: Execution exceeded {}ms.",
                            timeout_ms
                        )),
                    }
                } else {
                    let started = std::time::Instant::now();
                    let res = self.call_handler(df.inner, args.to_vec())?;
                    if started.elapsed().as_millis() as u64 > *timeout_ms {
                        return Err(format!(
                            "TimeoutError: Execution exceeded {}ms.",
                            timeout_ms
                        ));
                    }
                    Ok(res)
                }
            }
            DecoratorKind::Valid { class_name } => {
                let rules_map = match self.globals.get(class_name).copied() {
                    Some(Value::Obj(cid)) => match self.heap.get(cid) {
                        Some(Obj::Class(c)) => c.field_rules.clone(),
                        _ => return Err(format!("ValidationError: '{}' is not a class.", class_name)),
                    },
                    _ => return Err(format!("ValidationError: Unknown DTO class '{}'.", class_name)),
                };
                let (is_http_req, data_map) = match args.first().copied() {
                    Some(Value::Obj(rid)) => match self.heap.get(rid).cloned() {
                        Some(Obj::Record(req_rec))
                            if req_rec.contains_key("method") && req_rec.contains_key("body") =>
                        {
                            let raw_body = req_rec
                                .get("body")
                                .map(|v| v.display(&self.heap))
                                .unwrap_or_default();
                            if raw_body.trim().is_empty() {
                                (true, HashMap::new())
                            } else {
                                match json::parse_json(&mut self.heap, &raw_body) {
                                    Ok(Value::Obj(pid)) => match self.heap.get(pid) {
                                        Some(Obj::Record(m)) => (true, m.clone()),
                                        _ => (true, HashMap::new()),
                                    },
                                    Ok(_) => (true, HashMap::new()),
                                    Err(e) => return Err(format!("JsonError: {}", e)),
                                }
                            }
                        }
                        Some(Obj::Record(m)) => (false, m),
                        Some(Obj::Instance(inst)) => (false, inst.fields),
                        _ => (false, HashMap::new()),
                    },
                    _ => (false, HashMap::new()),
                };
                let errors = validate::validate_record_against_rules(&self.heap, &data_map, &rules_map)?;
                if !errors.is_empty() {
                    if is_http_req {
                        let mut err_body = HashMap::new();
                        err_body.insert(
                            "error".to_string(),
                            self.heap.alloc_string("Validation failed"),
                        );
                        let err_vals: Vec<Value> =
                            errors.into_iter().map(|e| self.heap.alloc_string(e)).collect();
                        err_body.insert("details".to_string(), self.heap.alloc_list(err_vals));
                        let err_rec_val = self.heap.alloc_record(err_body);
                        let body_json = json::to_json(&self.heap, &err_rec_val);
                        let mut resp = HashMap::new();
                        resp.insert("__xiao_resp".to_string(), Value::Bool(true));
                        resp.insert("status".to_string(), Value::Int(400));
                        resp.insert(
                            "contentType".to_string(),
                            self.heap.alloc_string("application/json"),
                        );
                        resp.insert("body".to_string(), self.heap.alloc_string(body_json));
                        return Ok(self.heap.alloc_record(resp));
                    }
                    return Err(format!("ValidationError: {}", errors.join("; ")));
                }
                self.call_handler(df.inner, args.to_vec())
            }
            DecoratorKind::BindParams { specs } => {
                let req_val = args.first().copied().unwrap_or(Value::Null);
                let mut bound_args = Vec::with_capacity(specs.len());
                for spec in specs {
                    match &spec.kind {
                        ParamBindKind::Req => bound_args.push(req_val),
                        ParamBindKind::Path(key) => {
                            let raw = self.read_req_nested(req_val, "params", key).unwrap_or_default();
                            let val = match spec.type_name.as_str() {
                                "number" => match raw.trim().parse::<i64>() {
                                    Ok(n) => Value::Int(n),
                                    Err(_) => {
                                        return Ok(self.build_error_envelope_resp(
                                            400,
                                            &format!("Path variable \"{}\" must be a valid number", key),
                                            "VALIDATION_ERROR",
                                            vec![(
                                                key.clone(),
                                                format!("Path variable \"{}\" must be a valid number", key),
                                            )],
                                        ));
                                    }
                                },
                                "uuid" => {
                                    if !is_valid_uuid(&raw) {
                                        return Ok(self.build_error_envelope_resp(
                                            400,
                                            &format!("Path variable \"{}\" must be a valid UUID", key),
                                            "VALIDATION_ERROR",
                                            vec![(
                                                key.clone(),
                                                format!("Path variable \"{}\" must be a valid UUID", key),
                                            )],
                                        ));
                                    }
                                    self.heap.alloc_string(raw)
                                }
                                "text" | "" => self.heap.alloc_string(raw),
                                other_type => {
                                    // Check if `other_type` is an enum record on globals
                                    let enum_vals: Option<Vec<String>> = match self.globals.get(other_type) {
                                        Some(Value::Obj(eid)) => match self.heap.get(*eid) {
                                            Some(Obj::Record(m)) => {
                                                Some(m.values().map(|v| v.display(&self.heap)).collect())
                                            }
                                            _ => None,
                                        },
                                        _ => None,
                                    };
                                    if let Some(allowed) = enum_vals {
                                        if !allowed.iter().any(|a| a == &raw) {
                                            return Ok(self.build_error_envelope_resp(
                                                400,
                                                &format!(
                                                    "Path variable \"{}\" must be one of: {}",
                                                    key,
                                                    allowed.join(", ")
                                                ),
                                                "VALIDATION_ERROR",
                                                vec![(
                                                    key.clone(),
                                                    format!(
                                                        "Path variable \"{}\" must be one of: {}",
                                                        key,
                                                        allowed.join(", ")
                                                    ),
                                                )],
                                            ));
                                        }
                                    }
                                    self.heap.alloc_string(raw)
                                }
                            };
                            bound_args.push(val);
                        }
                        ParamBindKind::Query(key) => {
                            let raw_opt = self.read_req_nested(req_val, "query", key);
                            let val = match raw_opt {
                                Some(s) if !s.is_empty() => match spec.type_name.as_str() {
                                    "number" => s.trim().parse::<i64>().map(Value::Int).unwrap_or(Value::Null),
                                    _ => self.heap.alloc_string(s),
                                },
                                _ => self.eval_bind_default(spec.default_expr.as_deref()),
                            };
                            bound_args.push(val);
                        }
                        ParamBindKind::Header(key) => {
                            let raw_opt = self.read_req_nested(req_val, "headers", &key.to_lowercase());
                            let val = match raw_opt {
                                Some(s) => self.heap.alloc_string(s),
                                None => self.eval_bind_default(spec.default_expr.as_deref()),
                            };
                            bound_args.push(val);
                        }
                        ParamBindKind::Bearer => {
                            let auth = self
                                .read_req_nested(req_val, "headers", "authorization")
                                .unwrap_or_default();
                            let token = auth
                                .strip_prefix("Bearer ")
                                .or_else(|| auth.strip_prefix("bearer "))
                                .unwrap_or("")
                                .trim();
                            if token.is_empty() {
                                return Ok(self.build_error_envelope_resp(
                                    401,
                                    "Missing or malformed Bearer token",
                                    "UNAUTHORIZED",
                                    vec![("authorization".to_string(), "Expected Authorization: Bearer <token>".to_string())],
                                ));
                            }
                            bound_args.push(self.heap.alloc_string(token));
                        }
                        ParamBindKind::Body { validate: do_val } => {
                            let raw_body = self.read_req_str(req_val, "body").unwrap_or_default();
                            let parsed = if raw_body.trim().is_empty() {
                                self.heap.alloc_record(HashMap::new())
                            } else {
                                match json::parse_json(&mut self.heap, &raw_body) {
                                    Ok(v) => v,
                                    Err(e) => {
                                        return Ok(self.build_error_envelope_resp(
                                            400,
                                            "Invalid JSON body",
                                            "JSON_ERROR",
                                            vec![("body".to_string(), e)],
                                        ));
                                    }
                                }
                            };
                            let data_map = match parsed {
                                Value::Obj(pid) => match self.heap.get(pid) {
                                    Some(Obj::Record(m)) => m.clone(),
                                    _ => HashMap::new(),
                                },
                                _ => HashMap::new(),
                            };
                            if !spec.type_name.is_empty() {
                                if let Some(Value::Obj(cid)) = self.globals.get(&spec.type_name).copied() {
                                    if let Some(Obj::Class(c)) = self.heap.get(cid).cloned() {
                                        let mut mapped_fields = data_map.clone();
                                        if let Some(ref jm) = c.json_meta {
                                            for ig in &jm.ignore {
                                                mapped_fields.remove(ig);
                                            }
                                            for (field_name, json_key) in &jm.names {
                                                if let Some(v) = data_map.get(json_key) {
                                                    mapped_fields.insert(field_name.clone(), *v);
                                                }
                                            }
                                            if jm.style.as_deref() == Some("snake_case") {
                                                let mut normalized = HashMap::new();
                                                for (k, v) in &mapped_fields {
                                                    let camel = snake_to_camel(k);
                                                    normalized.insert(camel, *v);
                                                }
                                                for (k, v) in mapped_fields {
                                                    normalized.entry(k).or_insert(v);
                                                }
                                                mapped_fields = normalized;
                                            }
                                            for (field_name, _fmt) in &jm.date_formats {
                                                if let Some(v) = mapped_fields.get(field_name).copied() {
                                                    if let Value::Obj(sid) = v {
                                                        if let Some(Obj::String(s)) = self.heap.get(sid).cloned() {
                                                            if let Ok(dt) = stdlib::parse_datetime_with_kind(DateTimeKind::Date, &s) {
                                                                let dt_id = self.alloc_checked(Obj::DateTimeVal(dt));
                                                                mapped_fields.insert(field_name.clone(), Value::Obj(dt_id));
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if *do_val && !c.field_rules.is_empty() {
                                            let errs = validate::validate_record_against_rules(
                                                &self.heap,
                                                &mapped_fields,
                                                &c.field_rules,
                                            )?;
                                            if !errs.is_empty() {
                                                let details = errs
                                                    .into_iter()
                                                    .map(|msg| {
                                                        let f = msg
                                                            .split('\'')
                                                            .nth(1)
                                                            .unwrap_or("body")
                                                            .to_string();
                                                        (f, msg)
                                                    })
                                                    .collect();
                                                return Ok(self.build_error_envelope_resp(
                                                    400,
                                                    "Validation failed",
                                                    "VALIDATION_ERROR",
                                                    details,
                                                ));
                                            }
                                        }
                                        let dto_id = self.alloc_checked(Obj::Instance(InstanceObj {
                                            class: cid,
                                            fields: mapped_fields,
                                        }));
                                        bound_args.push(Value::Obj(dto_id));
                                        continue;
                                    }
                                }
                            }
                            bound_args.push(parsed);
                        }
                    }
                }
                self.call_handler(df.inner, bound_args)
            }
            DecoratorKind::CircuitBreaker {
                key,
                failure_threshold,
                cooldown_ms,
            } => {
                let cbs = CIRCUIT_BREAKERS.get_or_init(|| Mutex::new(HashMap::new()));
                {
                    let mut map = cbs.lock().map_err(|_| "Circuit breaker lock error.".to_string())?;
                    let state = map.entry(key.clone()).or_default();
                    if let Some(until) = state.open_until {
                        if std::time::Instant::now() < until {
                            return Err("CircuitOpenError: Circuit breaker is OPEN (503).".to_string());
                        }
                        state.open_until = None;
                        state.half_open = true;
                    }
                }
                match self.call_handler(df.inner, args.to_vec()) {
                    Ok(v) => {
                        if let Ok(mut map) = cbs.lock() {
                            if let Some(state) = map.get_mut(key) {
                                state.failures = 0;
                                state.open_until = None;
                                state.half_open = false;
                            }
                        }
                        Ok(v)
                    }
                    Err(e) => {
                        if let Ok(mut map) = cbs.lock() {
                            let state = map.entry(key.clone()).or_default();
                            if state.half_open {
                                state.half_open = false;
                                state.open_until = Some(
                                    std::time::Instant::now()
                                        + std::time::Duration::from_millis(*cooldown_ms),
                                );
                            } else {
                                state.failures += 1;
                                if state.failures >= *failure_threshold {
                                    state.open_until = Some(
                                        std::time::Instant::now()
                                            + std::time::Duration::from_millis(*cooldown_ms),
                                    );
                                }
                            }
                        }
                        Err(e)
                    }
                }
            }
            DecoratorKind::FeatureFlag { flag } => {
                if !is_feature_enabled(flag) {
                    return Err(format!("NotFoundError: Feature '{}' is disabled.", flag));
                }
                self.call_handler(df.inner, args.to_vec())
            }
            DecoratorKind::Audited => {
                let actor = self
                    .verify_req_jwt(args)
                    .ok()
                    .and_then(|c| c.get("sub").or_else(|| c.get("email")).map(|v| v.display(&self.heap)))
                    .unwrap_or_else(|| "system".to_string());
                let res = self.call_handler(df.inner, args.to_vec())?;
                let res_json = crate::audit::serialize_masked(&self.heap, &res);
                crate::audit::record_audit(
                    &mut self.heap,
                    "route",
                    "",
                    "INVOKE",
                    &actor,
                    None,
                    Some(&res_json),
                );
                Ok(res)
            }
        }
    }

    fn read_req_str(&self, req_val: Value, field: &str) -> Option<String> {
        if let Value::Obj(id) = req_val {
            if let Some(Obj::Record(m)) = self.heap.get(id) {
                return m.get(field).map(|v| v.display(&self.heap));
            }
        }
        None
    }

    fn read_req_nested(&self, req_val: Value, outer: &str, inner: &str) -> Option<String> {
        if let Value::Obj(id) = req_val {
            if let Some(Obj::Record(m)) = self.heap.get(id) {
                if let Some(Value::Obj(nid)) = m.get(outer) {
                    if let Some(Obj::Record(nm)) = self.heap.get(*nid) {
                        return nm.get(inner).map(|v| v.display(&self.heap));
                    }
                }
            }
        }
        None
    }

    fn eval_bind_default(&mut self, def: Option<&str>) -> Value {
        match def {
            Some(s) if s.starts_with("S:") => self.heap.alloc_string(&s[2..]),
            Some(s) if s.starts_with("I:") => s[2..].parse::<i64>().map(Value::Int).unwrap_or(Value::Null),
            Some(s) if s.starts_with("F:") => s[2..].parse::<f64>().map(Value::Float).unwrap_or(Value::Null),
            Some(s) if s.starts_with("B:") => Value::Bool(&s[2..] == "true"),
            _ => Value::Null,
        }
    }

    fn build_error_envelope_resp(
        &mut self,
        status: i64,
        message: &str,
        code: &str,
        details: Vec<(String, String)>,
    ) -> Value {
        let mut detail_vals = Vec::with_capacity(details.len());
        for (field, issue) in details {
            let mut d = HashMap::new();
            d.insert("field".to_string(), self.heap.alloc_string(field));
            d.insert("issue".to_string(), self.heap.alloc_string(issue));
            detail_vals.push(self.heap.alloc_record(d));
        }
        let mut err_obj = HashMap::new();
        err_obj.insert("code".to_string(), self.heap.alloc_string(code));
        err_obj.insert("details".to_string(), self.heap.alloc_list(detail_vals));

        let mut env = HashMap::new();
        env.insert("status".to_string(), self.heap.alloc_string("error"));
        env.insert("message".to_string(), self.heap.alloc_string(message));
        env.insert("data".to_string(), Value::Null);
        env.insert("error".to_string(), self.heap.alloc_record(err_obj));
        let env_val = self.heap.alloc_record(env);
        let body_json = json::to_json(&self.heap, &env_val);

        let mut resp = HashMap::new();
        resp.insert("__xiao_resp".to_string(), Value::Bool(true));
        resp.insert("status".to_string(), Value::Int(status));
        resp.insert("contentType".to_string(), self.heap.alloc_string("application/json"));
        resp.insert("body".to_string(), self.heap.alloc_string(body_json));
        self.heap.alloc_record(resp)
    }

    fn is_explicit_xiao_resp(&self, val: Value) -> bool {
        if let Value::Obj(id) = val {
            if let Some(Obj::Record(m)) = self.heap.get(id) {
                return matches!(m.get("__xiao_resp"), Some(Value::Bool(true)));
            }
        }
        false
    }

    fn wrap_auto_envelope(&self, val: Value, custom_msg: Option<&str>) -> VmResponse {
        let body_json = match val {
            Value::Null => {
                let msg = custom_msg.unwrap_or("Data deleted");
                format!(
                    "{{\"status\":\"success\",\"message\":{},\"data\":null,\"error\":null}}",
                    json::escape_json(msg)
                )
            }
            Value::Obj(id) => match self.heap.get(id) {
                Some(Obj::Record(m)) if m.contains_key("data") && m.contains_key("meta") => {
                    let msg = custom_msg.unwrap_or("List retrieved");
                    let data_j = json::to_json(&self.heap, &m["data"]);
                    let meta_j = json::to_json(&self.heap, &m["meta"]);
                    format!(
                        "{{\"status\":\"success\",\"message\":{},\"data\":{},\"meta\":{},\"error\":null}}",
                        json::escape_json(msg),
                        data_j,
                        meta_j
                    )
                }
                Some(Obj::List(_)) => {
                    let msg = custom_msg.unwrap_or("List retrieved");
                    format!(
                        "{{\"status\":\"success\",\"message\":{},\"data\":{},\"error\":null}}",
                        json::escape_json(msg),
                        json::to_json(&self.heap, &val)
                    )
                }
                _ => {
                    let msg = custom_msg.unwrap_or("Data retrieved");
                    format!(
                        "{{\"status\":\"success\",\"message\":{},\"data\":{},\"error\":null}}",
                        json::escape_json(msg),
                        json::to_json(&self.heap, &val)
                    )
                }
            },
            _ => {
                let msg = custom_msg.unwrap_or("Data retrieved");
                format!(
                    "{{\"status\":\"success\",\"message\":{},\"data\":{},\"error\":null}}",
                    json::escape_json(msg),
                    json::to_json(&self.heap, &val)
                )
            }
        };
        VmResponse {
            status: 200,
            content_type: "application/json".to_string(),
            headers: HashMap::new(),
            body: body_json.into_bytes(),
        }
    }

    fn repo_entity_meta(&self, repo: &RepositoryObj) -> Result<EntityMeta, String> {
        match self.heap.get(repo.entity_class_id) {
            Some(Obj::Class(c)) => c.entity_meta.clone().ok_or_else(|| {
                format!(
                    "Class '{}' used by repository '{}' is not marked with @Entity or @Table.",
                    c.name, repo.name
                )
            }),
            _ => Err(format!("Repository '{}' has invalid entity class.", repo.name)),
        }
    }

    fn repo_resolve_column(&self, meta: &EntityMeta, field_or_col: &str) -> Result<String, String> {
        if let Some(f) = meta
            .fields
            .iter()
            .find(|f| f.field_name == field_or_col || f.column_name == field_or_col)
        {
            return Ok(f.column_name.clone());
        }
        Err(format!(
            "ValidationError: Unknown field or column '{}' on table '{}'.",
            field_or_col, meta.table_name
        ))
    }

    fn repo_id_field<'a>(&self, meta: &'a EntityMeta) -> Result<&'a EntityFieldMeta, String> {
        meta.fields
            .iter()
            .find(|f| f.is_id)
            .ok_or_else(|| format!("Entity table '{}' has no @Id field.", meta.table_name))
    }

    fn repo_build_where(
        &self,
        meta: &EntityMeta,
        filter_val: Option<Value>,
    ) -> Result<(String, Vec<Value>), String> {
        let mut clauses: Vec<String> = Vec::new();
        let mut params: Vec<Value> = Vec::new();
        if meta.soft_delete {
            clauses.push("deleted_at IS NULL".to_string());
        }
        if let Some(Value::Obj(fid)) = filter_val {
            if let Some(Obj::Record(map)) = self.heap.get(fid).cloned() {
                let mut keys: Vec<String> = map.keys().cloned().collect();
                keys.sort();
                for k in keys {
                    let col = self.repo_resolve_column(meta, &k)?;
                    let v = map[&k];
                    if matches!(v, Value::Null) {
                        clauses.push(format!("{} IS NULL", col));
                    } else {
                        params.push(v);
                        clauses.push(format!("{} = ?{}", col, params.len()));
                    }
                }
            }
        }
        if clauses.is_empty() {
            Ok((String::new(), params))
        } else {
            Ok((format!(" WHERE {}", clauses.join(" AND ")), params))
        }
    }

    fn repo_row_to_instance(&mut self, cls_id: ObjId, meta: &EntityMeta, row_val: Value) -> Value {
        let mut inst_fields = HashMap::new();
        if let Value::Obj(rid) = row_val {
            if let Some(Obj::Record(row_map)) = self.heap.get(rid).cloned() {
                for f in &meta.fields {
                    if let Some(v) = row_map.get(&f.column_name) {
                        inst_fields.insert(f.field_name.clone(), *v);
                    } else if let Some(v) = row_map.get(&f.field_name) {
                        inst_fields.insert(f.field_name.clone(), *v);
                    } else {
                        inst_fields.insert(f.field_name.clone(), Value::Null);
                    }
                }
            }
        }
        let iid = self.alloc_checked(Obj::Instance(InstanceObj {
            class: cls_id,
            fields: inst_fields,
        }));
        Value::Obj(iid)
    }

    fn repo_query_entities(
        &mut self,
        cls_id: ObjId,
        meta: &EntityMeta,
        sql: &str,
        params: Vec<Value>,
    ) -> Result<Vec<Value>, String> {
        let sql_val = self.heap.alloc_string(sql);
        let params_list = self.heap.alloc_list(params);
        let rows_val = db::call_database(&mut self.heap, "query", &[sql_val, params_list])?;
        let rows = match rows_val {
            Value::Obj(id) => match self.heap.get(id) {
                Some(Obj::List(items)) => items.clone(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            out.push(self.repo_row_to_instance(cls_id, meta, r));
        }
        Ok(out)
    }

    fn repo_save_one(
        &mut self,
        cls_id: ObjId,
        meta: &EntityMeta,
        entity_val: Value,
    ) -> Result<Value, String> {
        let mut fields_map = match entity_val {
            Value::Obj(id) => match self.heap.get(id) {
                Some(Obj::Instance(inst)) => inst.fields.clone(),
                Some(Obj::Record(rec)) => rec.clone(),
                _ => return Err("repository.save(entity) expects an entity instance or record.".to_string()),
            },
            _ => return Err("repository.save(entity) expects an entity instance or record.".to_string()),
        };

        let now_str = db::now_iso_utc();
        for f in &meta.fields {
            if f.is_created_at && matches!(fields_map.get(&f.field_name), None | Some(Value::Null)) {
                fields_map.insert(f.field_name.clone(), self.heap.alloc_string(&now_str));
            }
            if f.is_updated_at {
                fields_map.insert(f.field_name.clone(), self.heap.alloc_string(&now_str));
            }
        }

        // Enforce validation rules before persisting
        if let Some(Obj::Class(c)) = self.heap.get(cls_id) {
            if !c.field_rules.is_empty() {
                let errors = validate::validate_record_against_rules(&self.heap, &fields_map, &c.field_rules)?;
                if !errors.is_empty() {
                    return Err(format!("ValidationError: {}", errors.join("; ")));
                }
            }
        }

        let id_field = self.repo_id_field(meta)?.clone();
        let mut id_val = fields_map.get(&id_field.field_name).copied().unwrap_or(Value::Null);
        if id_field.is_generated_uuid && matches!(id_val, Value::Null) {
            let generated = self.heap.alloc_string(generate_uuid_v4());
            fields_map.insert(id_field.field_name.clone(), generated);
            id_val = generated;
        }

        let is_insert = matches!(id_val, Value::Null)
            || (id_field.is_generated_uuid && !self.repo_exists_pk(meta, &id_field, id_val)?);
        let old_json_opt = if !is_insert && meta.audited {
            let sql = format!(
                "SELECT * FROM {} WHERE {} = ?1 LIMIT 1",
                meta.table_name, id_field.column_name
            );
            self.repo_query_entities(cls_id, meta, &sql, vec![id_val])
                .ok()
                .and_then(|v| v.into_iter().next())
                .map(|old_ent| crate::audit::serialize_masked(&self.heap, &old_ent))
        } else {
            None
        };

        if is_insert {
            let mut cols = Vec::new();
            let mut placeholders = Vec::new();
            let mut params = Vec::new();
            for f in &meta.fields {
                if f.is_id && f.is_auto_inc {
                    continue;
                }
                if !f.creatable && !f.is_id && !f.is_created_at {
                    continue;
                }
                cols.push(f.column_name.clone());
                params.push(fields_map.get(&f.field_name).copied().unwrap_or(Value::Null));
                placeholders.push(format!("?{}", params.len()));
            }
            let sql = format!(
                "INSERT INTO {} ({}) VALUES ({})",
                meta.table_name,
                cols.join(", "),
                placeholders.join(", ")
            );
            let sql_val = self.heap.alloc_string(sql);
            let p_val = self.heap.alloc_list(params);
            db::call_database(&mut self.heap, "execute", &[sql_val, p_val])?;
            if id_field.is_auto_inc {
                let new_id = db::last_insert_rowid()?;
                fields_map.insert(id_field.field_name.clone(), Value::Int(new_id));
            }
        } else {
            let mut sets = Vec::new();
            let mut params = Vec::new();
            for f in &meta.fields {
                if f.is_id || !f.updatable {
                    continue;
                }
                params.push(fields_map.get(&f.field_name).copied().unwrap_or(Value::Null));
                sets.push(format!("{} = ?{}", f.column_name, params.len()));
            }
            params.push(id_val);
            let sql = format!(
                "UPDATE {} SET {} WHERE {} = ?{}",
                meta.table_name,
                sets.join(", "),
                id_field.column_name,
                params.len()
            );
            let sql_val = self.heap.alloc_string(sql);
            let p_val = self.heap.alloc_list(params);
            db::call_database(&mut self.heap, "execute", &[sql_val, p_val])?;
        }

        let saved_val = if let Value::Obj(id) = entity_val {
            if let Some(Obj::Instance(inst)) = self.heap.get_mut(id) {
                inst.fields = fields_map;
                entity_val
            } else {
                let iid = self.alloc_checked(Obj::Instance(InstanceObj {
                    class: cls_id,
                    fields: fields_map,
                }));
                Value::Obj(iid)
            }
        } else {
            let iid = self.alloc_checked(Obj::Instance(InstanceObj {
                class: cls_id,
                fields: fields_map,
            }));
            Value::Obj(iid)
        };

        if meta.audited {
            let rec_id = match saved_val {
                Value::Obj(sid) => match self.heap.get(sid) {
                    Some(Obj::Instance(inst)) => inst
                        .fields
                        .get(&id_field.field_name)
                        .map(|v| v.display(&self.heap))
                        .unwrap_or_default(),
                    _ => String::new(),
                },
                _ => String::new(),
            };
            let new_json = crate::audit::serialize_masked(&self.heap, &saved_val);
            let action = if is_insert { "CREATE" } else { "UPDATE" };
            crate::audit::record_audit(
                &mut self.heap,
                &meta.table_name,
                &rec_id,
                action,
                "system",
                old_json_opt.as_deref(),
                Some(&new_json),
            );
        }
        Ok(saved_val)
    }

    fn repo_delete_by_ids(&mut self, meta: &EntityMeta, ids: &[Value]) -> Result<i64, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let id_field = self.repo_id_field(meta)?;
        let mut params = Vec::new();
        let mut ph = Vec::new();
        let sql = if meta.soft_delete {
            let now_val = self.heap.alloc_string(db::now_iso_utc());
            params.push(now_val);
            for v in ids {
                params.push(*v);
                ph.push(format!("?{}", params.len()));
            }
            format!(
                "UPDATE {} SET deleted_at = ?1 WHERE {} IN ({}) AND deleted_at IS NULL",
                meta.table_name,
                id_field.column_name,
                ph.join(", ")
            )
        } else {
            for v in ids {
                params.push(*v);
                ph.push(format!("?{}", params.len()));
            }
            format!(
                "DELETE FROM {} WHERE {} IN ({})",
                meta.table_name,
                id_field.column_name,
                ph.join(", ")
            )
        };
        let sql_val = self.heap.alloc_string(sql);
        let p_val = self.heap.alloc_list(params);
        let changed = db::call_database(&mut self.heap, "execute", &[sql_val, p_val])?;
        if meta.audited {
            for idv in ids {
                let rid_str = idv.display(&self.heap);
                crate::audit::record_audit(
                    &mut self.heap,
                    &meta.table_name,
                    &rid_str,
                    "DELETE",
                    "system",
                    None,
                    None,
                );
            }
        }
        match changed {
            Value::Int(n) => Ok(n),
            _ => Ok(0),
        }
    }

    fn invoke_repository(
        &mut self,
        repo: &RepositoryObj,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        let meta = self.repo_entity_meta(repo)?;
        let cls_id = repo.entity_class_id;

        match method {
            "findAll" => {
                let (where_sql, params) = self.repo_build_where(&meta, None)?;
                let sql = format!("SELECT * FROM {}{}", meta.table_name, where_sql);
                let items = self.repo_query_entities(cls_id, &meta, &sql, params)?;
                Ok(self.heap.alloc_list(items))
            }
            "findById" => {
                let id_val = *args.first().ok_or("findById(id) expects 1 input.")?;
                let id_field = self.repo_id_field(&meta)?;
                let soft_clause = if meta.soft_delete {
                    " AND deleted_at IS NULL"
                } else {
                    ""
                };
                let sql = format!(
                    "SELECT * FROM {} WHERE {} = ?1{} LIMIT 1",
                    meta.table_name, id_field.column_name, soft_clause
                );
                let items = self.repo_query_entities(cls_id, &meta, &sql, vec![id_val])?;
                Ok(items.into_iter().next().unwrap_or(Value::Null))
            }
            "findWhere" => {
                let (where_sql, params) = self.repo_build_where(&meta, args.first().copied())?;
                let sql = format!("SELECT * FROM {}{}", meta.table_name, where_sql);
                let items = self.repo_query_entities(cls_id, &meta, &sql, params)?;
                Ok(self.heap.alloc_list(items))
            }
            "findFirst" => {
                let (where_sql, params) = self.repo_build_where(&meta, args.first().copied())?;
                let sql = format!("SELECT * FROM {}{} LIMIT 1", meta.table_name, where_sql);
                let items = self.repo_query_entities(cls_id, &meta, &sql, params)?;
                Ok(items.into_iter().next().unwrap_or(Value::Null))
            }
            "save" => {
                let entity = *args.first().ok_or("save(entity) expects 1 entity.")?;
                self.repo_save_one(cls_id, &meta, entity)
            }
            "saveAll" => {
                let list = match args.first() {
                    Some(Value::Obj(id)) => match self.heap.get(*id) {
                        Some(Obj::List(items)) => items.clone(),
                        _ => return Err("saveAll(entities) expects a list of entities.".to_string()),
                    },
                    _ => return Err("saveAll(entities) expects a list of entities.".to_string()),
                };
                db::call_database(&mut self.heap, "begin", &[])?;
                let mut saved = Vec::with_capacity(list.len());
                for item in list {
                    match self.repo_save_one(cls_id, &meta, item) {
                        Ok(s) => saved.push(s),
                        Err(e) => {
                            let _ = db::call_database(&mut self.heap, "rollback", &[]);
                            return Err(e);
                        }
                    }
                }
                db::call_database(&mut self.heap, "commit", &[])?;
                Ok(self.heap.alloc_list(saved))
            }
            "findAllById" => {
                let ids = match args.first() {
                    Some(Value::Obj(id)) => match self.heap.get(*id) {
                        Some(Obj::List(items)) => items.clone(),
                        _ => return Err("findAllById(ids) expects a list of IDs.".to_string()),
                    },
                    _ => return Err("findAllById(ids) expects a list of IDs.".to_string()),
                };
                if ids.is_empty() {
                    return Ok(self.heap.alloc_list(Vec::new()));
                }
                let id_field = self.repo_id_field(&meta)?;
                let mut ph = Vec::with_capacity(ids.len());
                for i in 1..=ids.len() {
                    ph.push(format!("?{}", i));
                }
                let soft_clause = if meta.soft_delete {
                    " AND deleted_at IS NULL"
                } else {
                    ""
                };
                let sql = format!(
                    "SELECT * FROM {} WHERE {} IN ({}){}",
                    meta.table_name,
                    id_field.column_name,
                    ph.join(", "),
                    soft_clause
                );
                let items = self.repo_query_entities(cls_id, &meta, &sql, ids)?;
                Ok(self.heap.alloc_list(items))
            }
            "deleteById" => {
                let id_val = *args.first().ok_or("deleteById(id) expects 1 input.")?;
                let changed = self.repo_delete_by_ids(&meta, &[id_val])?;
                Ok(Value::Bool(changed > 0))
            }
            "deleteAllById" => {
                let ids = match args.first() {
                    Some(Value::Obj(id)) => match self.heap.get(*id) {
                        Some(Obj::List(items)) => items.clone(),
                        _ => return Err("deleteAllById(ids) expects a list of IDs.".to_string()),
                    },
                    _ => return Err("deleteAllById(ids) expects a list of IDs.".to_string()),
                };
                db::call_database(&mut self.heap, "begin", &[])?;
                let changed = match self.repo_delete_by_ids(&meta, &ids) {
                    Ok(n) => n,
                    Err(e) => {
                        let _ = db::call_database(&mut self.heap, "rollback", &[]);
                        return Err(e);
                    }
                };
                db::call_database(&mut self.heap, "commit", &[])?;
                Ok(Value::Int(changed))
            }
            "deleteAll" => {
                let entities = match args.first() {
                    Some(Value::Obj(id)) => match self.heap.get(*id) {
                        Some(Obj::List(items)) => items.clone(),
                        _ => return Err("deleteAll(entities) expects a list of entities.".to_string()),
                    },
                    _ => return Err("deleteAll(entities) expects a list of entities.".to_string()),
                };
                let id_field = self.repo_id_field(&meta)?;
                let mut ids = Vec::new();
                for ent in entities {
                    if let Value::Obj(eid) = ent {
                        let id_v = match self.heap.get(eid) {
                            Some(Obj::Instance(inst)) => inst.fields.get(&id_field.field_name).copied(),
                            Some(Obj::Record(rec)) => rec.get(&id_field.field_name).copied(),
                            _ => None,
                        };
                        if let Some(v) = id_v {
                            if !matches!(v, Value::Null) {
                                ids.push(v);
                            }
                        }
                    }
                }
                db::call_database(&mut self.heap, "begin", &[])?;
                let changed = match self.repo_delete_by_ids(&meta, &ids) {
                    Ok(n) => n,
                    Err(e) => {
                        let _ = db::call_database(&mut self.heap, "rollback", &[]);
                        return Err(e);
                    }
                };
                db::call_database(&mut self.heap, "commit", &[])?;
                Ok(Value::Int(changed))
            }
            "count" => {
                let (where_sql, params) = self.repo_build_where(&meta, args.first().copied())?;
                let sql = format!("SELECT COUNT(*) AS cnt FROM {}{}", meta.table_name, where_sql);
                let sql_val = self.heap.alloc_string(sql);
                let p_val = self.heap.alloc_list(params);
                let rows_val = db::call_database(&mut self.heap, "query", &[sql_val, p_val])?;
                let cnt = match rows_val {
                    Value::Obj(id) => match self.heap.get(id) {
                        Some(Obj::List(items)) => items
                            .first()
                            .and_then(|rv| match rv {
                                Value::Obj(rid) => match self.heap.get(*rid) {
                                    Some(Obj::Record(rm)) => rm.get("cnt").copied(),
                                    _ => None,
                                },
                                _ => None,
                            })
                            .unwrap_or(Value::Int(0)),
                        _ => Value::Int(0),
                    },
                    _ => Value::Int(0),
                };
                Ok(cnt)
            }
            "existsById" => {
                let id_val = *args.first().ok_or("existsById(id) expects 1 input.")?;
                let id_field = self.repo_id_field(&meta)?;
                let soft_clause = if meta.soft_delete {
                    " AND deleted_at IS NULL"
                } else {
                    ""
                };
                let sql = format!(
                    "SELECT 1 AS ok FROM {} WHERE {} = ?1{} LIMIT 1",
                    meta.table_name, id_field.column_name, soft_clause
                );
                let sql_val = self.heap.alloc_string(sql);
                let p_val = self.heap.alloc_list(vec![id_val]);
                let rows_val = db::call_database(&mut self.heap, "query", &[sql_val, p_val])?;
                let exists = match rows_val {
                    Value::Obj(id) => matches!(self.heap.get(id), Some(Obj::List(l)) if !l.is_empty()),
                    _ => false,
                };
                Ok(Value::Bool(exists))
            }
            "existsWhere" => {
                let (where_sql, params) = self.repo_build_where(&meta, args.first().copied())?;
                let sql = format!("SELECT 1 AS ok FROM {}{} LIMIT 1", meta.table_name, where_sql);
                let sql_val = self.heap.alloc_string(sql);
                let p_val = self.heap.alloc_list(params);
                let rows_val = db::call_database(&mut self.heap, "query", &[sql_val, p_val])?;
                let exists = match rows_val {
                    Value::Obj(id) => matches!(self.heap.get(id), Some(Obj::List(l)) if !l.is_empty()),
                    _ => false,
                };
                Ok(Value::Bool(exists))
            }
            "upsert" => {
                if args.len() != 2 {
                    return Err("upsert(entity, uniqueFieldsList) expects 2 inputs.".to_string());
                }
                let entity = args[0];
                let unique_fields: Vec<String> = match args[1] {
                    Value::Obj(id) => match self.heap.get(id) {
                        Some(Obj::List(items)) => items.iter().map(|v| v.display(&self.heap)).collect(),
                        _ => return Err("upsert second input must be a list of field names.".to_string()),
                    },
                    _ => return Err("upsert second input must be a list of field names.".to_string()),
                };
                let ent_fields = match entity {
                    Value::Obj(id) => match self.heap.get(id) {
                        Some(Obj::Instance(inst)) => inst.fields.clone(),
                        Some(Obj::Record(rec)) => rec.clone(),
                        _ => return Err("upsert first input must be an entity or record.".to_string()),
                    },
                    _ => return Err("upsert first input must be an entity or record.".to_string()),
                };
                let mut filter = HashMap::new();
                for uf in &unique_fields {
                    let v = ent_fields.get(uf).copied().unwrap_or(Value::Null);
                    filter.insert(uf.clone(), v);
                }
                let filter_val = self.heap.alloc_record(filter);
                let (where_sql, params) = self.repo_build_where(&meta, Some(filter_val))?;
                let sql = format!("SELECT * FROM {}{} LIMIT 1", meta.table_name, where_sql);
                let existing = self.repo_query_entities(cls_id, &meta, &sql, params)?;
                if let Some(Value::Obj(ex_id)) = existing.into_iter().next() {
                    let id_field = self.repo_id_field(&meta)?;
                    let ex_id_val = match self.heap.get(ex_id) {
                        Some(Obj::Instance(inst)) => inst.fields.get(&id_field.field_name).copied().unwrap_or(Value::Null),
                        _ => Value::Null,
                    };
                    if let Value::Obj(eid) = entity {
                        if let Some(Obj::Instance(inst)) = self.heap.get_mut(eid) {
                            inst.fields.insert(id_field.field_name.clone(), ex_id_val);
                        } else if let Some(Obj::Record(rec)) = self.heap.get_mut(eid) {
                            rec.insert(id_field.field_name.clone(), ex_id_val);
                        }
                    }
                }
                self.repo_save_one(cls_id, &meta, entity)
            }
            "findPage" => {
                if args.len() < 2 {
                    return Err("findPage(page, limit, [options]) expects at least 2 inputs.".to_string());
                }
                let page = match args[0] {
                    Value::Int(p) => p.max(1),
                    _ => return Err("findPage page must be a whole number.".to_string()),
                };
                let limit = match args[1] {
                    Value::Int(l) => l.clamp(1, 100),
                    _ => return Err("findPage limit must be a whole number.".to_string()),
                };

                let mut where_opt: Option<Value> = None;
                let mut order_sql = String::new();
                if let Some(Value::Obj(oid)) = args.get(2) {
                    if let Some(Obj::Record(opts)) = self.heap.get(*oid).cloned() {
                        where_opt = opts.get("where").copied();
                        if let Some(sb) = opts.get("sortBy") {
                            let col = self.repo_resolve_column(&meta, &sb.display(&self.heap))?;
                            let dir = match opts
                                .get("order")
                                .map(|v| v.display(&self.heap).to_ascii_uppercase())
                                .as_deref()
                            {
                                Some("DESC") => "DESC",
                                _ => "ASC",
                            };
                            order_sql = format!(" ORDER BY {} {}", col, dir);
                        }
                    }
                }

                let (where_sql, mut params) = self.repo_build_where(&meta, where_opt)?;
                let count_sql = format!("SELECT COUNT(*) AS cnt FROM {}{}", meta.table_name, where_sql);
                let count_sql_v = self.heap.alloc_string(count_sql);
                let count_p_v = self.heap.alloc_list(params.clone());
                let count_rows = db::call_database(&mut self.heap, "query", &[count_sql_v, count_p_v])?;
                let total = match count_rows {
                    Value::Obj(id) => match self.heap.get(id) {
                        Some(Obj::List(items)) => items
                            .first()
                            .and_then(|rv| match rv {
                                Value::Obj(rid) => match self.heap.get(*rid) {
                                    Some(Obj::Record(rm)) => match rm.get("cnt") {
                                        Some(Value::Int(n)) => Some(*n),
                                        _ => None,
                                    },
                                    _ => None,
                                },
                                _ => None,
                            })
                            .unwrap_or(0),
                        _ => 0,
                    },
                    _ => 0,
                };

                let total_pages = if total == 0 { 1 } else { (total + limit - 1) / limit };
                let offset = (page - 1) * limit;
                params.push(Value::Int(limit));
                let lim_idx = params.len();
                params.push(Value::Int(offset));
                let off_idx = params.len();

                let data_sql = format!(
                    "SELECT * FROM {}{}{} LIMIT ?{} OFFSET ?{}",
                    meta.table_name, where_sql, order_sql, lim_idx, off_idx
                );
                let data_items = self.repo_query_entities(cls_id, &meta, &data_sql, params)?;

                let mut meta_rec = HashMap::new();
                meta_rec.insert("page".to_string(), Value::Int(page));
                meta_rec.insert("limit".to_string(), Value::Int(limit));
                meta_rec.insert("total".to_string(), Value::Int(total));
                meta_rec.insert("totalPages".to_string(), Value::Int(total_pages));
                meta_rec.insert("hasNext".to_string(), Value::Bool(page < total_pages));
                meta_rec.insert("hasPrev".to_string(), Value::Bool(page > 1));

                let mut out = HashMap::new();
                out.insert("data".to_string(), self.heap.alloc_list(data_items));
                out.insert("meta".to_string(), self.heap.alloc_record(meta_rec));
                Ok(self.heap.alloc_record(out))
            }
            _ => Err(format!("Unknown repository method '{}'.", method)),
        }
    }

    fn repo_exists_pk(
        &mut self,
        meta: &EntityMeta,
        id_field: &EntityFieldMeta,
        id_val: Value,
    ) -> Result<bool, String> {
        let sql = format!(
            "SELECT 1 AS ok FROM {} WHERE {} = ?1 LIMIT 1",
            meta.table_name, id_field.column_name
        );
        let sql_v = self.heap.alloc_string(sql);
        let p_v = self.heap.alloc_list(vec![id_val]);
        let rows = db::call_database(&mut self.heap, "query", &[sql_v, p_v])?;
        Ok(matches!(rows, Value::Obj(id) if matches!(self.heap.get(id), Some(Obj::List(l)) if !l.is_empty())))
    }

    fn invoke_query_builder(
        &mut self,
        qb_id: ObjId,
        mut qb: QueryBuilderObj,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        let meta = match self.heap.get(qb.entity_class_id) {
            Some(Obj::Class(c)) => c.entity_meta.clone().ok_or("Invalid entity in query builder.")?,
            _ => return Err("Invalid entity in query builder.".to_string()),
        };
        let allowed_op = |op: &str| -> Result<String, String> {
            match op.trim().to_ascii_uppercase().as_str() {
                "=" | "!=" | "<>" | "<" | "<=" | ">" | ">=" | "LIKE" | "ILIKE" => {
                    Ok(op.trim().to_ascii_uppercase())
                }
                _ => Err(format!("ValidationError: Unsupported SQL operator '{}'.", op)),
            }
        };

        match method {
            "select" => {
                if let Some(Value::Obj(lid)) = args.first() {
                    if let Some(Obj::List(items)) = self.heap.get(*lid) {
                        for it in items {
                            let col = self.repo_resolve_column(&meta, &it.display(&self.heap))?;
                            qb.select_cols.push(col);
                        }
                    }
                }
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "where" | "orWhere" => {
                let conj = if method == "orWhere" { "OR" } else { "AND" }.to_string();
                let (field, op, val) = if args.len() == 2 {
                    (args[0].display(&self.heap), "=".to_string(), args[1])
                } else if args.len() >= 3 {
                    (
                        args[0].display(&self.heap),
                        allowed_op(&args[1].display(&self.heap))?,
                        args[2],
                    )
                } else {
                    return Err(format!("{}(field, op, value) expects 2 or 3 inputs.", method));
                };
                let col = self.repo_resolve_column(&meta, &field)?;
                qb.wheres.push((conj, col, op, val));
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "in" | "notIn" => {
                if args.len() != 2 {
                    return Err(format!("{}(field, list) expects 2 inputs.", method));
                }
                let col = self.repo_resolve_column(&meta, &args[0].display(&self.heap))?;
                let list = match args[1] {
                    Value::Obj(lid) => match self.heap.get(lid) {
                        Some(Obj::List(items)) => items.clone(),
                        _ => return Err("Second input must be a list.".to_string()),
                    },
                    _ => return Err("Second input must be a list.".to_string()),
                };
                qb.in_clauses
                    .push(("AND".to_string(), col, method == "notIn", list));
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "isNull" | "isNotNull" => {
                let field = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let col = self.repo_resolve_column(&meta, &field)?;
                let frag = if method == "isNull" {
                    format!("{} IS NULL", col)
                } else {
                    format!("{} IS NOT NULL", col)
                };
                qb.raw_wheres.push(("AND".to_string(), frag));
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "like" => {
                if args.len() != 2 {
                    return Err("like(field, pattern) expects 2 inputs.".to_string());
                }
                let col = self.repo_resolve_column(&meta, &args[0].display(&self.heap))?;
                qb.wheres
                    .push(("AND".to_string(), col, "LIKE".to_string(), args[1]));
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "groupBy" => {
                let field = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let col = self.repo_resolve_column(&meta, &field)?;
                qb.group_by.push(col);
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "having" => {
                if args.len() != 3 {
                    return Err("having(fieldOrCount, op, value) expects 3 inputs.".to_string());
                }
                let target_raw = args[0].display(&self.heap);
                let target_sql = if target_raw.eq_ignore_ascii_case("count") {
                    "COUNT(*)".to_string()
                } else {
                    self.repo_resolve_column(&meta, &target_raw)?
                };
                let op = allowed_op(&args[1].display(&self.heap))?;
                qb.having = Some((target_sql, op, args[2]));
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "orderBy" => {
                let field = args.first().map(|v| v.display(&self.heap)).unwrap_or_default();
                let col = self.repo_resolve_column(&meta, &field)?;
                let dir = match args
                    .get(1)
                    .map(|v| v.display(&self.heap).to_ascii_uppercase())
                    .as_deref()
                {
                    Some("DESC") => "DESC",
                    _ => "ASC",
                };
                qb.order_by.push((col, dir.to_string()));
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "limit" => {
                if let Some(Value::Int(n)) = args.first() {
                    qb.limit = Some((*n).max(0));
                }
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "offset" => {
                if let Some(Value::Int(n)) = args.first() {
                    qb.offset = Some((*n).max(0));
                }
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "withDeleted" => {
                qb.with_deleted = true;
                if let Some(Obj::QueryBuilder(slot)) = self.heap.get_mut(qb_id) {
                    *slot = qb;
                }
                Ok(Value::Obj(qb_id))
            }
            "all" | "first" | "count" | "delete" | "update" => {
                let mut params: Vec<Value> = Vec::new();
                let mut where_parts: Vec<(String, String)> = Vec::new();
                if meta.soft_delete && !qb.with_deleted {
                    where_parts.push(("AND".to_string(), "deleted_at IS NULL".to_string()));
                }
                for (conj, col, op, val) in &qb.wheres {
                    params.push(*val);
                    where_parts.push((conj.clone(), format!("{} {} ?{}", col, op, params.len())));
                }
                for (conj, frag) in &qb.raw_wheres {
                    where_parts.push((conj.clone(), frag.clone()));
                }
                for (conj, col, neg, vals) in &qb.in_clauses {
                    if vals.is_empty() {
                        where_parts.push((
                            conj.clone(),
                            if *neg { "1=1" } else { "1=0" }.to_string(),
                        ));
                    } else {
                        let mut ph = Vec::new();
                        for v in vals {
                            params.push(*v);
                            ph.push(format!("?{}", params.len()));
                        }
                        let kw = if *neg { "NOT IN" } else { "IN" };
                        where_parts.push((conj.clone(), format!("{} {} ({})", col, kw, ph.join(", "))));
                    }
                }
                let where_sql = if where_parts.is_empty() {
                    String::new()
                } else {
                    let mut s = String::from(" WHERE ");
                    for (i, (conj, clause)) in where_parts.iter().enumerate() {
                        if i > 0 {
                            s.push(' ');
                            s.push_str(conj);
                            s.push(' ');
                        }
                        s.push_str(clause);
                    }
                    s
                };

                match method {
                    "count" => {
                        let sql = format!("SELECT COUNT(*) AS cnt FROM {}{}", meta.table_name, where_sql);
                        let sv = self.heap.alloc_string(sql);
                        let pv = self.heap.alloc_list(params);
                        let rows = db::call_database(&mut self.heap, "query", &[sv, pv])?;
                        let cnt = match rows {
                            Value::Obj(id) => match self.heap.get(id) {
                                Some(Obj::List(items)) => items
                                    .first()
                                    .and_then(|rv| match rv {
                                        Value::Obj(rid) => match self.heap.get(*rid) {
                                            Some(Obj::Record(rm)) => rm.get("cnt").copied(),
                                            _ => None,
                                        },
                                        _ => None,
                                    })
                                    .unwrap_or(Value::Int(0)),
                                _ => Value::Int(0),
                            },
                            _ => Value::Int(0),
                        };
                        Ok(cnt)
                    }
                    "delete" => {
                        let sql = if meta.soft_delete && !qb.with_deleted {
                            let now_v = self.heap.alloc_string(db::now_iso_utc());
                            params.push(now_v);
                            format!(
                                "UPDATE {} SET deleted_at = ?{}{}",
                                meta.table_name,
                                params.len(),
                                where_sql
                            )
                        } else {
                            format!("DELETE FROM {}{}", meta.table_name, where_sql)
                        };
                        let sv = self.heap.alloc_string(sql);
                        let pv = self.heap.alloc_list(params);
                        db::call_database(&mut self.heap, "execute", &[sv, pv])
                    }
                    "update" => {
                        let upd_map = match args.first() {
                            Some(Value::Obj(uid)) => match self.heap.get(*uid) {
                                Some(Obj::Record(m)) => m.clone(),
                                _ => return Err("update(record) expects a record of fields.".to_string()),
                            },
                            _ => return Err("update(record) expects a record of fields.".to_string()),
                        };
                        let mut sets = Vec::new();
                        let mut set_params = Vec::new();
                        let mut keys: Vec<String> = upd_map.keys().cloned().collect();
                        keys.sort();
                        for k in keys {
                            let col = self.repo_resolve_column(&meta, &k)?;
                            if meta.fields.iter().any(|f| f.column_name == col && !f.updatable) {
                                continue;
                            }
                            set_params.push(upd_map[&k]);
                            sets.push(format!("{} = ?{}", col, set_params.len()));
                        }
                        if sets.is_empty() {
                            return Ok(Value::Int(0));
                        }
                        // Shift where param indices by set_params.len()
                        let mut shifted_where = where_sql.clone();
                        for idx in (1..=params.len()).rev() {
                            shifted_where = shifted_where.replace(
                                &format!("?{}", idx),
                                &format!("?{}", idx + set_params.len()),
                            );
                        }
                        set_params.extend(params);
                        let sql = format!("UPDATE {} SET {}{}", meta.table_name, sets.join(", "), shifted_where);
                        let sv = self.heap.alloc_string(sql);
                        let pv = self.heap.alloc_list(set_params);
                        db::call_database(&mut self.heap, "execute", &[sv, pv])
                    }
                    _ => {
                        let select_part = if qb.select_cols.is_empty() {
                            "*".to_string()
                        } else if !qb.group_by.is_empty() {
                            format!("{}, COUNT(*) AS count", qb.select_cols.join(", "))
                        } else {
                            qb.select_cols.join(", ")
                        };
                        let mut sql = format!("SELECT {} FROM {}{}", select_part, meta.table_name, where_sql);
                        if !qb.group_by.is_empty() {
                            sql.push_str(&format!(" GROUP BY {}", qb.group_by.join(", ")));
                        }
                        if let Some((htarget, hop, hval)) = &qb.having {
                            params.push(*hval);
                            sql.push_str(&format!(" HAVING {} {} ?{}", htarget, hop, params.len()));
                        }
                        if !qb.order_by.is_empty() {
                            let obs: Vec<String> = qb
                                .order_by
                                .iter()
                                .map(|(c, d)| format!("{} {}", c, d))
                                .collect();
                            sql.push_str(&format!(" ORDER BY {}", obs.join(", ")));
                        }
                        let lim = if method == "first" { Some(1) } else { qb.limit };
                        if let Some(l) = lim {
                            sql.push_str(&format!(" LIMIT {}", l));
                        }
                        if let Some(off) = qb.offset {
                            sql.push_str(&format!(" OFFSET {}", off));
                        }
                        let sv = self.heap.alloc_string(sql);
                        let pv = self.heap.alloc_list(params);
                        let rows_val = db::call_database(&mut self.heap, "query", &[sv, pv])?;
                        if !qb.select_cols.is_empty() || !qb.group_by.is_empty() {
                            if method == "first" {
                                if let Value::Obj(id) = rows_val {
                                    if let Some(Obj::List(items)) = self.heap.get(id) {
                                        return Ok(items.first().copied().unwrap_or(Value::Null));
                                    }
                                }
                                return Ok(Value::Null);
                            }
                            return Ok(rows_val);
                        }
                        let rows = match rows_val {
                            Value::Obj(id) => match self.heap.get(id) {
                                Some(Obj::List(items)) => items.clone(),
                                _ => Vec::new(),
                            },
                            _ => Vec::new(),
                        };
                        let mut out = Vec::with_capacity(rows.len());
                        for r in rows {
                            out.push(self.repo_row_to_instance(qb.entity_class_id, &meta, r));
                        }
                        if method == "first" {
                            Ok(out.into_iter().next().unwrap_or(Value::Null))
                        } else {
                            Ok(self.heap.alloc_list(out))
                        }
                    }
                }
            }
            _ => Err(format!("Unknown query builder method '{}'.", method)),
        }
    }

    fn invoke_mapper(
        &mut self,
        mapper: &MapperObj,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        match method {
            "map" | "toDto" => {
                let src = *args
                    .first()
                    .ok_or_else(|| format!("{}.{}(source) expects 1 input.", mapper.name, method))?;
                let target_cls_id = match self.globals.get(&mapper.target_type).copied() {
                    Some(Value::Obj(cid)) if matches!(self.heap.get(cid), Some(Obj::Class(_))) => cid,
                    _ => return Err(format!("Mapper target '{}' is not a class or dto.", mapper.target_type)),
                };
                let mut fields = match src {
                    Value::Obj(sid) => match self.heap.get(sid) {
                        Some(Obj::Instance(inst)) => inst.fields.clone(),
                        Some(Obj::Record(rec)) => rec.clone(),
                        _ => HashMap::new(),
                    },
                    _ => HashMap::new(),
                };
                for ig in &mapper.ignores {
                    fields.remove(ig);
                }
                for (target_field, fn_val) in &mapper.field_fns {
                    let computed = self.call_handler(*fn_val, vec![src])?;
                    fields.insert(target_field.clone(), computed);
                }
                let out_id = self.alloc_checked(Obj::Instance(InstanceObj {
                    class: target_cls_id,
                    fields,
                }));
                self.validate_instance(target_cls_id, out_id)?;
                Ok(Value::Obj(out_id))
            }
            "mapList" => {
                let list = match args.first() {
                    Some(Value::Obj(lid)) => match self.heap.get(*lid) {
                        Some(Obj::List(items)) => items.clone(),
                        _ => return Err(format!("{}.mapList(list) expects a list.", mapper.name)),
                    },
                    _ => return Err(format!("{}.mapList(list) expects a list.", mapper.name)),
                };
                let mut out = Vec::with_capacity(list.len());
                for item in list {
                    out.push(self.invoke_mapper(mapper, "map", &[item])?);
                }
                Ok(self.heap.alloc_list(out))
            }
            _ => Err(format!("Unknown mapper method '{}'.", method)),
        }
    }

    fn validate_instance(&self, cls_id: ObjId, inst_id: ObjId) -> Result<(), String> {
        let rules = match self.heap.get(cls_id) {
            Some(Obj::Class(c)) => c.field_rules.clone(),
            _ => return Ok(()),
        };
        if rules.is_empty() {
            return Ok(());
        }
        let fields = match self.heap.get(inst_id) {
            Some(Obj::Instance(inst)) => inst.fields.clone(),
            _ => return Ok(()),
        };
        let errors = validate::validate_record_against_rules(&self.heap, &fields, &rules)?;
        if !errors.is_empty() {
            return Err(format!("ValidationError: {}", errors.join("; ")));
        }
        Ok(())
    }

    fn spawn_background_task(&self, task_val: Value) -> Result<(), String> {
        let fn_data = match task_val {
            Value::Obj(id) => match self.heap.get(id) {
                Some(Obj::Closure(c)) => Rc::clone(&c.function),
                _ => return Err("spawn expects a function.".to_string()),
            },
            _ => return Err("spawn expects a function.".to_string()),
        };
        let mut bg_vm = VM::new("<spawn>");
        let _ = bg_vm.interpret(fn_data);
        Ok(())
    }

    fn fn_to_send(&self, f: &FunctionData) -> SendFunction {
        let constants = f
            .chunk
            .constants
            .iter()
            .map(|c| match c {
                ConstantValue::Int(i) => SendConstant::Int(*i),
                ConstantValue::Float(fl) => SendConstant::Float(*fl),
                ConstantValue::String(s) => SendConstant::String(s.clone()),
                ConstantValue::Function(sub) => SendConstant::Function(self.fn_to_send(sub)),
            })
            .collect();
        SendFunction {
            name: f.name.clone(),
            min_arity: f.min_arity,
            arity: f.arity,
            upvalues: f.upvalues.clone(),
            code: f.chunk.code.clone(),
            lines: f.chunk.lines.clone(),
            constants,
        }
    }

    fn fn_from_send(sf: SendFunction) -> Rc<FunctionData> {
        let constants = sf
            .constants
            .into_iter()
            .map(|c| match c {
                SendConstant::Int(i) => ConstantValue::Int(i),
                SendConstant::Float(fl) => ConstantValue::Float(fl),
                SendConstant::String(s) => ConstantValue::String(s),
                SendConstant::Function(sub) => ConstantValue::Function(Self::fn_from_send(sub)),
            })
            .collect();
        Rc::new(FunctionData {
            name: sf.name,
            min_arity: sf.min_arity,
            arity: sf.arity,
            is_variadic: false,
            upvalues: sf.upvalues,
            chunk: crate::chunk::Chunk {
                code: sf.code,
                constants,
                lines: sf.lines,
                ic_slots: Vec::new(),
            },
        })
    }

    fn to_send_value(&self, val: Value) -> SendValue {
        match val {
            Value::Null => SendValue::Null,
            Value::Bool(b) => SendValue::Bool(b),
            Value::Int(i) => SendValue::Int(i),
            Value::Float(f) => SendValue::Float(f),
            Value::Obj(id) => match self.heap.get(id) {
                Some(Obj::String(s)) => SendValue::String(s.clone()),
                Some(Obj::Secret(s)) => SendValue::Secret(s.clone()),
                Some(Obj::List(items)) => {
                    SendValue::List(items.iter().map(|v| self.to_send_value(*v)).collect())
                }
                Some(Obj::Record(m)) => SendValue::Record(
                    m.iter()
                        .map(|(k, v)| (k.clone(), self.to_send_value(*v)))
                        .collect(),
                ),
                Some(Obj::Closure(c)) => {
                    let upvalues = c
                        .upvalues
                        .iter()
                        .map(|uv_id| match self.heap.get(*uv_id) {
                            Some(Obj::Upvalue(uv)) => {
                                let v = uv.closed.unwrap_or_else(|| {
                                    self.stack.get(uv.location).copied().unwrap_or(Value::Null)
                                });
                                self.to_send_value(v)
                            }
                            _ => SendValue::Null,
                        })
                        .collect();
                    SendValue::Closure(SendClosure {
                        function: self.fn_to_send(&c.function),
                        upvalues,
                    })
                }
                Some(Obj::MsgChannel(ch)) => SendValue::MsgChannel(ch.clone()),
                _ => SendValue::String(val.display(&self.heap)),
            },
        }
    }

    fn from_send_value(&mut self, sv: SendValue) -> Value {
        match sv {
            SendValue::Null => Value::Null,
            SendValue::Bool(b) => Value::Bool(b),
            SendValue::Int(i) => Value::Int(i),
            SendValue::Float(f) => Value::Float(f),
            SendValue::String(s) => self.heap.alloc_string(s),
            SendValue::Secret(s) => {
                let id = self.alloc_checked(Obj::Secret(s));
                Value::Obj(id)
            }
            SendValue::List(items) => {
                let vals = items.into_iter().map(|v| self.from_send_value(v)).collect();
                self.heap.alloc_list(vals)
            }
            SendValue::Record(m) => {
                let mut map = HashMap::new();
                for (k, v) in m {
                    map.insert(k, self.from_send_value(v));
                }
                self.heap.alloc_record(map)
            }
            SendValue::Closure(sc) => {
                let function = Self::fn_from_send(sc.function);
                let mut upvalues = Vec::with_capacity(sc.upvalues.len());
                for uv_sv in sc.upvalues {
                    let v = self.from_send_value(uv_sv);
                    let uv_id = self.alloc_checked(Obj::Upvalue(UpvalueObj {
                        location: 0,
                        closed: Some(v),
                    }));
                    upvalues.push(uv_id);
                }
                let cid = self.alloc_checked(Obj::Closure(ClosureObj { function, upvalues }));
                Value::Obj(cid)
            }
            SendValue::MsgChannel(ch) => {
                let id = self.alloc_checked(Obj::MsgChannel(ch));
                Value::Obj(id)
            }
        }
    }

    fn snapshot_user_globals(&self) -> Vec<(String, SendValue)> {
        self.globals
            .iter()
            .filter_map(|(k, v)| match v {
                Value::Obj(id) => match self.heap.get(*id) {
                    Some(
                        Obj::NativeFn(_)
                        | Obj::Server
                        | Obj::Database
                        | Obj::Mongo
                        | Obj::Cache
                        | Obj::Storage
                        | Obj::Messages
                        | Obj::Cron
                        | Obj::WebClient
                        | Obj::Settings
                        | Obj::Log
                        | Obj::Security
                        | Obj::Assert
                        | Obj::Fs
                        | Obj::Time
                        | Obj::Math
                        | Obj::Strings
                        | Obj::Pattern
                        | Obj::Report
                        | Obj::Job
                        | Obj::Mail
                        | Obj::Notify
                        | Obj::Uuid
                        | Obj::QueryBuilder(_)
                        | Obj::Repository(_)
                        | Obj::Builder(_)
                        | Obj::DateNs
                        | Obj::DateTimeNs
                        | Obj::ZonedDateTimeNs
                        | Obj::InstantNs
                        | Obj::YearNs
                        | Obj::YearMonthNs
                        | Obj::MonthDayNs
                        | Obj::Mapper(_)
                        | Obj::BigDecimalNs
                        | Obj::Encode
                        | Obj::Hash
                        | Obj::File
                        | Obj::Path
                        | Obj::Nosql
                        | Obj::NosqlCollection(_)
                        | Obj::Migrate
                        | Obj::Resources
                        | Obj::Template
                        | Obj::I18n
                        | Obj::Features
                        | Obj::OidcClient(_)
                        | Obj::Workflow
                        | Obj::Mock(_)
                        | Obj::MockWhen(_, _)
                        | Obj::MapNs(_)
                        | Obj::SetNs
                        | Obj::QueueNs
                        | Obj::StackNs
                        | Obj::PriorityQueueNs
                        | Obj::ChannelNs
                        | Obj::ListNs
                        | Obj::PluginNs,
                    ) => None,
                    _ => Some((k.clone(), self.to_send_value(*v))),
                },
                _ => Some((k.clone(), self.to_send_value(*v))),
            })
            .collect()
    }

    fn run_send_closure_in_worker(
        closure: SendClosure,
        args: Vec<SendValue>,
        globals: Vec<(String, SendValue)>,
    ) -> Result<SendValue, String> {
        let mut bg_vm = VM::new("<background>");
        for (k, v) in globals {
            let val = bg_vm.from_send_value(v);
            bg_vm.globals.insert(k, val);
        }
        let fn_val = bg_vm.from_send_value(SendValue::Closure(closure));
        let arg_vals: Vec<Value> = args.into_iter().map(|a| bg_vm.from_send_value(a)).collect();
        let res = bg_vm.call_handler(fn_val, arg_vals)?;
        Ok(bg_vm.to_send_value(res))
    }

    fn spawn_background_closure(&mut self, fn_val: Value) -> Result<Value, String> {
        let send_closure = match self.to_send_value(fn_val) {
            SendValue::Closure(sc) => sc,
            _ => return Err("background expects a block { ... } or function() { ... }.".to_string()),
        };
        let globals = self.snapshot_user_globals();
        let tid = NEXT_TASK_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let handle = std::thread::spawn(move || {
            Self::run_send_closure_in_worker(send_closure, Vec::new(), globals)
        });
        let store = TASKS.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut map) = store.lock() {
            map.insert(tid, Arc::new(Mutex::new(Some(handle))));
        }
        let obj_id = self.alloc_checked(Obj::Task(tid));
        Ok(Value::Obj(obj_id))
    }

    fn wait_for_task_value(&mut self, task_val: Value) -> Result<Value, String> {
        let tid = match task_val {
            Value::Obj(id) => match self.heap.get(id) {
                Some(Obj::Task(t)) => *t,
                _ => return Err("wait for expects a background task.".to_string()),
            },
            _ => return Err("wait for expects a background task.".to_string()),
        };
        let entry = {
            let store = TASKS.get_or_init(|| Mutex::new(HashMap::new()));
            store.lock().ok().and_then(|map| map.get(&tid).cloned())
        };
        let handle_arc = entry.ok_or_else(|| format!("Background task #{} was already awaited or not found.", tid))?;
        let handle_opt = handle_arc
            .lock()
            .map_err(|_| "Task lock error.".to_string())?
            .take();
        let handle = handle_opt
            .ok_or_else(|| format!("Background task #{} was already awaited.", tid))?;
        let res = handle
            .join()
            .map_err(|_| "RuntimeError: Background task panicked.".to_string())??;
        Ok(self.from_send_value(res))
    }

    fn invoke_job(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        match method {
            "handle" => {
                if args.len() != 2 {
                    return Err("job.handle(jobName, function) expects 2 inputs.".to_string());
                }
                let job_name = args[0].display(&self.heap);
                let sc = match self.to_send_value(args[1]) {
                    SendValue::Closure(sc) => sc,
                    _ => return Err("job.handle second input must be a function(payload).".to_string()),
                };
                let store = JOB_HANDLERS.get_or_init(|| Mutex::new(HashMap::new()));
                if let Ok(mut map) = store.lock() {
                    map.insert(job_name, sc);
                }
                Ok(Value::Bool(true))
            }
            "enqueue" => {
                if args.len() < 2 {
                    return Err("job.enqueue(jobName, payload, [options]) expects at least 2 inputs.".to_string());
                }
                let job_name = args[0].display(&self.heap);
                let payload = self.to_send_value(args[1]);
                let mut retries: usize = 0;
                let mut delay_secs: f64 = 0.0;
                if let Some(Value::Obj(oid)) = args.get(2) {
                    if let Some(Obj::Record(m)) = self.heap.get(*oid) {
                        if let Some(Value::Int(r)) = m.get("retries") {
                            retries = (*r).max(0) as usize;
                        }
                        if let Some(Value::Int(d)) = m.get("delay") {
                            delay_secs = (*d).max(0) as f64;
                        } else if let Some(Value::Float(d)) = m.get("delay") {
                            delay_secs = d.max(0.0);
                        }
                    }
                }
                let globals = self.snapshot_user_globals();
                std::thread::spawn(move || {
                    if delay_secs > 0.0 {
                        std::thread::sleep(std::time::Duration::from_secs_f64(delay_secs));
                    }
                    let mut last_err = String::new();
                    for attempt in 0..=retries {
                        let handler_opt = {
                            let store = JOB_HANDLERS.get_or_init(|| Mutex::new(HashMap::new()));
                            store.lock().ok().and_then(|m| m.get(&job_name).cloned())
                        };
                        let res = match handler_opt {
                            Some(sc) => Self::run_send_closure_in_worker(
                                sc,
                                vec![payload.clone()],
                                globals.clone(),
                            ),
                            None => Err(format!("No job.handle registered for '{}'.", job_name)),
                        };
                        match res {
                            Ok(_) => return,
                            Err(e) => {
                                last_err = e.clone();
                                let tmp_vm = VM::new("<job>");
                                let msg = format!(
                                    "Job '{}' attempt {}/{} failed: {}",
                                    job_name,
                                    attempt + 1,
                                    retries + 1,
                                    e
                                );
                                log::write_log("ERROR", &tmp_vm.heap, &msg, None);
                                if attempt < retries {
                                    let backoff_ms = 50u64.saturating_mul(1u64 << attempt.min(5));
                                    std::thread::sleep(std::time::Duration::from_millis(backoff_ms));
                                }
                            }
                        }
                    }
                    let dl = DEAD_LETTERS.get_or_init(|| Mutex::new(Vec::new()));
                    if let Ok(mut list) = dl.lock() {
                        list.push(DeadLetter {
                            job: job_name,
                            payload,
                            error: last_err,
                            attempts: retries + 1,
                        });
                    }
                });
                Ok(Value::Bool(true))
            }
            "deadLetters" => {
                let items: Vec<DeadLetter> = {
                    let dl = DEAD_LETTERS.get_or_init(|| Mutex::new(Vec::new()));
                    dl.lock().map(|v| v.clone()).unwrap_or_default()
                };
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let mut rec = HashMap::new();
                    rec.insert("job".to_string(), self.heap.alloc_string(item.job));
                    rec.insert("payload".to_string(), self.from_send_value(item.payload));
                    rec.insert("error".to_string(), self.heap.alloc_string(item.error));
                    rec.insert("attempts".to_string(), Value::Int(item.attempts as i64));
                    out.push(self.heap.alloc_record(rec));
                }
                Ok(self.heap.alloc_list(out))
            }
            _ => Err(format!("Unknown job method '{}'.", method)),
        }
    }

    fn values_equal(&self, a: Value, b: Value) -> bool {
        match (a, b) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Int(x), Value::Int(y)) => x == y,
            (Value::Float(x), Value::Float(y)) => x == y,
            (Value::Int(x), Value::Float(y)) => (x as f64) == y,
            (Value::Float(x), Value::Int(y)) => x == (y as f64),
            (Value::Obj(id1), Value::Obj(id2)) => {
                if id1 == id2 {
                    return true;
                }
                match (self.heap.get(id1), self.heap.get(id2)) {
                    (Some(Obj::String(s1)), Some(Obj::String(s2))) => s1 == s2,
                    (Some(Obj::Secret(s1)), Some(Obj::Secret(s2))) => s1 == s2,
                    (Some(Obj::Secret(s1)), Some(Obj::String(s2))) => s1 == s2,
                    (Some(Obj::String(s1)), Some(Obj::Secret(s2))) => s1 == s2,
                    (Some(Obj::DateTimeVal(a)), Some(Obj::DateTimeVal(b))) => a == b,
                    (Some(Obj::BigDecimal(a)), Some(Obj::BigDecimal(b))) => {
                        stdlib::big_decimal_cmp(a, b) == std::cmp::Ordering::Equal
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn op_add(&mut self) -> Result<Option<Value>, String> {
        let b = self.pop_stack()?;
        let a = self.pop_stack()?;
        match (a, b) {
            (Value::Int(x), Value::Int(y)) => self.stack.push(Value::Int(x + y)),
            (Value::Float(x), Value::Float(y)) => self.stack.push(Value::Float(x + y)),
            (Value::Int(x), Value::Float(y)) => self.stack.push(Value::Float(x as f64 + y)),
            (Value::Float(x), Value::Int(y)) => self.stack.push(Value::Float(x + y as f64)),
            (Value::Obj(id1), Value::Obj(id2))
                if matches!(self.heap.get(id1), Some(Obj::BigDecimal(_)))
                    && matches!(self.heap.get(id2), Some(Obj::BigDecimal(_))) =>
            {
                let (a_bd, b_bd) = match (self.heap.get(id1), self.heap.get(id2)) {
                    (Some(Obj::BigDecimal(x)), Some(Obj::BigDecimal(y))) => (x.clone(), y.clone()),
                    _ => unreachable!(),
                };
                let sum = stdlib::big_decimal_add(&a_bd, &b_bd);
                let sid = self.alloc_checked(Obj::BigDecimal(sum));
                self.stack.push(Value::Obj(sid));
            }
            (Value::Obj(id), _) if matches!(self.heap.get(id), Some(Obj::String(_))) => {
                let s = format!("{}{}", a.display(&self.heap), b.display(&self.heap));
                let v = self.heap.alloc_string(s);
                self.stack.push(v);
            }
            (_, Value::Obj(id)) if matches!(self.heap.get(id), Some(Obj::String(_))) => {
                let s = format!("{}{}", a.display(&self.heap), b.display(&self.heap));
                let v = self.heap.alloc_string(s);
                self.stack.push(v);
            }
            _ => return Err("You can only '+' two numbers or text values.".to_string()),
        }
        Ok(None)
    }

    fn op_sub(&mut self) -> Result<Option<Value>, String> {
        let b = self.pop_stack()?;
        let a = self.pop_stack()?;
        match (a, b) {
            (Value::Int(x), Value::Int(y)) => self.stack.push(Value::Int(x - y)),
            (Value::Float(x), Value::Float(y)) => self.stack.push(Value::Float(x - y)),
            (Value::Int(x), Value::Float(y)) => self.stack.push(Value::Float(x as f64 - y)),
            (Value::Float(x), Value::Int(y)) => self.stack.push(Value::Float(x - y as f64)),
            (Value::Obj(id1), Value::Obj(id2))
                if matches!(self.heap.get(id1), Some(Obj::BigDecimal(_)))
                    && matches!(self.heap.get(id2), Some(Obj::BigDecimal(_))) =>
            {
                let (a_bd, b_bd) = match (self.heap.get(id1), self.heap.get(id2)) {
                    (Some(Obj::BigDecimal(x)), Some(Obj::BigDecimal(y))) => (x.clone(), y.clone()),
                    _ => unreachable!(),
                };
                let res = stdlib::big_decimal_sub(&a_bd, &b_bd);
                let sid = self.alloc_checked(Obj::BigDecimal(res));
                self.stack.push(Value::Obj(sid));
            }
            _ => return Err("Subtraction requires numbers, decimals, or bigDecimals.".to_string()),
        }
        Ok(None)
    }

    fn op_mul(&mut self) -> Result<Option<Value>, String> {
        let b = self.pop_stack()?;
        let a = self.pop_stack()?;
        match (a, b) {
            (Value::Int(x), Value::Int(y)) => self.stack.push(Value::Int(x * y)),
            (Value::Float(x), Value::Float(y)) => self.stack.push(Value::Float(x * y)),
            (Value::Int(x), Value::Float(y)) => self.stack.push(Value::Float(x as f64 * y)),
            (Value::Float(x), Value::Int(y)) => self.stack.push(Value::Float(x * y as f64)),
            (Value::Obj(id1), Value::Obj(id2))
                if matches!(self.heap.get(id1), Some(Obj::BigDecimal(_)))
                    && matches!(self.heap.get(id2), Some(Obj::BigDecimal(_))) =>
            {
                let (a_bd, b_bd) = match (self.heap.get(id1), self.heap.get(id2)) {
                    (Some(Obj::BigDecimal(x)), Some(Obj::BigDecimal(y))) => (x.clone(), y.clone()),
                    _ => unreachable!(),
                };
                let res = stdlib::big_decimal_mul(&a_bd, &b_bd);
                let sid = self.alloc_checked(Obj::BigDecimal(res));
                self.stack.push(Value::Obj(sid));
            }
            _ => return Err("Multiplication requires numbers, decimals, or bigDecimals.".to_string()),
        }
        Ok(None)
    }

    fn op_div(&mut self) -> Result<Option<Value>, String> {
        let b = self.pop_stack()?;
        let a = self.pop_stack()?;
        match (a, b) {
            (Value::Int(_), Value::Int(0)) => return Err("Cannot divide by zero.".to_string()),
            (Value::Int(x), Value::Int(y)) => self.stack.push(Value::Int(x / y)),
            (Value::Float(_), Value::Float(y)) if y == 0.0 => return Err("Cannot divide by zero.".to_string()),
            (Value::Float(x), Value::Float(y)) => self.stack.push(Value::Float(x / y)),
            (Value::Int(_), Value::Float(y)) if y == 0.0 => return Err("Cannot divide by zero.".to_string()),
            (Value::Int(x), Value::Float(y)) => self.stack.push(Value::Float(x as f64 / y)),
            (Value::Float(_), Value::Int(0)) => return Err("Cannot divide by zero.".to_string()),
            (Value::Float(x), Value::Int(y)) => self.stack.push(Value::Float(x / y as f64)),
            (Value::Obj(id1), Value::Obj(id2))
                if matches!(self.heap.get(id1), Some(Obj::BigDecimal(_)))
                    && matches!(self.heap.get(id2), Some(Obj::BigDecimal(_))) =>
            {
                let (a_bd, b_bd) = match (self.heap.get(id1), self.heap.get(id2)) {
                    (Some(Obj::BigDecimal(x)), Some(Obj::BigDecimal(y))) => (x.clone(), y.clone()),
                    _ => unreachable!(),
                };
                let res = stdlib::big_decimal_div(&a_bd, &b_bd)?;
                let sid = self.alloc_checked(Obj::BigDecimal(res));
                self.stack.push(Value::Obj(sid));
            }
            _ => return Err("Division requires numbers, decimals, or bigDecimals.".to_string()),
        }
        Ok(None)
    }

    fn op_mod(&mut self) -> Result<Option<Value>, String> {
        let b = self.pop_stack()?;
        let a = self.pop_stack()?;
        match (a, b) {
            (Value::Int(_), Value::Int(0)) => return Err("Cannot divide by zero.".to_string()),
            (Value::Int(x), Value::Int(y)) => self.stack.push(Value::Int(x % y)),
            _ => return Err("Modulo '%' requires whole numbers.".to_string()),
        }
        Ok(None)
    }

    fn op_cmp_ord(
        &mut self,
        target: std::cmp::Ordering,
        allow_eq: bool,
    ) -> Result<Option<Value>, String> {
        let b = self.pop_stack()?;
        let a = self.pop_stack()?;
        let ord = match (a, b) {
            (Value::Int(x), Value::Int(y)) => Some(x.cmp(&y)),
            (Value::Float(x), Value::Float(y)) => x.partial_cmp(&y),
            (Value::Int(x), Value::Float(y)) => (x as f64).partial_cmp(&y),
            (Value::Float(x), Value::Int(y)) => x.partial_cmp(&(y as f64)),
            (Value::Obj(id1), Value::Obj(id2))
                if matches!(self.heap.get(id1), Some(Obj::BigDecimal(_)))
                    && matches!(self.heap.get(id2), Some(Obj::BigDecimal(_))) =>
            {
                match (self.heap.get(id1), self.heap.get(id2)) {
                    (Some(Obj::BigDecimal(x)), Some(Obj::BigDecimal(y))) => {
                        Some(stdlib::big_decimal_cmp(x, y))
                    }
                    _ => None,
                }
            }
            _ => return Err("Comparison operators require numbers, decimals, or bigDecimals.".to_string()),
        };
        let res = match ord {
            Some(o) => o == target || (allow_eq && o == std::cmp::Ordering::Equal),
            None => false,
        };
        self.stack.push(Value::Bool(res));
        Ok(None)
    }
}

fn snake_to_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut upper_next = false;
    for ch in s.chars() {
        if ch == '_' {
            upper_next = true;
        } else if upper_next {
            for uc in ch.to_uppercase() {
                out.push(uc);
            }
            upper_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn generate_uuid_v4() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = NEXT_UUID_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut s1 = nanos ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    s1 ^= s1 >> 30;
    s1 = s1.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    s1 ^= s1 >> 27;
    s1 = s1.wrapping_mul(0x94D0_49BB_1331_11EB);
    s1 ^= s1 >> 31;

    let mut s2 = (nanos.wrapping_add(0x517C_C1B7_2722_0A95)) ^ seq;
    s2 ^= s2 >> 30;
    s2 = s2.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    s2 ^= s2 >> 27;
    s2 = s2.wrapping_mul(0x94D0_49BB_1331_11EB);
    s2 ^= s2 >> 31;

    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&s1.to_be_bytes());
    bytes[8..].copy_from_slice(&s2.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0F) | 0x40; // version 4
    bytes[8] = (bytes[8] & 0x3F) | 0x80; // variant 1

    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

fn is_valid_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.trim().split('-').collect();
    if parts.len() != 5 {
        return false;
    }
    let expected = [8, 4, 4, 4, 12];
    parts
        .iter()
        .zip(expected.iter())
        .all(|(p, &len)| p.len() == len && p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn is_feature_enabled(flag: &str) -> bool {
    let prop_key = format!("feature.{}", flag.trim());
    let env_key = format!(
        "FEATURE_{}",
        flag.trim().to_ascii_uppercase().replace('-', "_").replace('.', "_")
    );
    let val = crate::config::get(&env_key)
        .or_else(|| crate::config::get(&prop_key))
        .unwrap_or_default();
    matches!(val.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
}

fn classify_error_kind(msg: &str) -> &'static str {
    let lower = msg.to_lowercase();
    if lower.contains("circuitopenerror") {
        "CircuitOpenError"
    } else if lower.contains("notfounderror") {
        "NotFoundError"
    } else if lower.contains("forbiddenerror") {
        "ForbiddenError"
    } else if lower.contains("ratelimiterror") {
        "RateLimitError"
    } else if lower.contains("timeouterror") {
        "TimeoutError"
    } else if lower.contains("conflicterror") {
        "ConflictError"
    } else if lower.contains("accesserror") || lower.contains("is private") || lower.contains("is protected") {
        "AccessError"
    } else if lower.contains("database")
        || lower.contains("sql")
        || lower.contains("postgresql")
        || lower.contains("mysql")
        || lower.contains("oracle")
        || lower.contains("transaction")
    {
        "DatabaseError"
    } else if lower.contains("json") || lower.contains("fromjson") {
        "JsonError"
    } else if lower.contains("validation") || lower.contains("validate(") {
        "ValidationError"
    } else if lower.contains("token")
        || lower.contains("jwt")
        || lower.contains("unauthorized")
        || lower.contains("security.")
        || lower.contains("rs256")
    {
        "AuthError"
    } else if lower.contains("web.") || lower.contains("http") || lower.contains("server") {
        "HttpError"
    } else {
        "RuntimeError"
    }
}

fn clone_simple_value(src: &GcHeap, dst: &mut GcHeap, val: Value) -> Value {
    match val {
        Value::Obj(id) => match src.get(id) {
            Some(Obj::String(s)) => dst.alloc_string(s),
            Some(Obj::List(items)) => {
                let c = items.iter().map(|v| clone_simple_value(src, dst, *v)).collect();
                dst.alloc_list(c)
            }
            Some(Obj::Record(m)) => {
                let mut nm = HashMap::new();
                for (k, v) in m {
                    nm.insert(k.clone(), clone_simple_value(src, dst, *v));
                }
                dst.alloc_record(nm)
            }
            Some(Obj::Closure(c)) => {
                let cid = dst.alloc(Obj::Closure(ClosureObj {
                    function: Rc::clone(&c.function),
                    upvalues: Vec::new(),
                }));
                Value::Obj(cid)
            }
            Some(Obj::Class(c)) => {
                let mut methods = HashMap::new();
                for (k, mid) in &c.methods {
                    if let Value::Obj(new_mid) = clone_simple_value(src, dst, Value::Obj(*mid)) {
                        methods.insert(k.clone(), new_mid);
                    }
                }
                let mut static_methods = HashMap::new();
                for (k, mid) in &c.static_methods {
                    if let Value::Obj(new_mid) = clone_simple_value(src, dst, Value::Obj(*mid)) {
                        static_methods.insert(k.clone(), new_mid);
                    }
                }
                let cid = dst.alloc(Obj::Class(ClassObj {
                    name: c.name.clone(),
                    superclass: None,
                    methods,
                    static_methods,
                    static_fields: HashMap::new(),
                    field_rules: c.field_rules.clone(),
                    has_builder: c.has_builder,
                    entity_meta: c.entity_meta.clone(),
                    json_meta: c.json_meta.clone(),
                }));
                Value::Obj(cid)
            }
            _ => Value::Null,
        },
        other => other,
    }
}

fn native_json(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    if args.is_empty() || args.len() > 2 {
        return Err("toJson(value, [statusCode]) expects 1 or 2 inputs.".to_string());
    }
    let status = if args.len() == 2 {
        match args[1] {
            Value::Int(s) => s,
            _ => return Err("toJson() status code must be a whole number.".to_string()),
        }
    } else {
        200
    };
    let serialized = json::to_json(heap, &args[0]);
    if args.len() == 1 {
        return Ok(heap.alloc_string(serialized));
    }
    let mut map = HashMap::new();
    map.insert("__xiao_resp".to_string(), Value::Bool(true));
    map.insert("status".to_string(), Value::Int(status));
    map.insert("contentType".to_string(), heap.alloc_string("application/json"));
    map.insert("body".to_string(), heap.alloc_string(serialized));
    Ok(heap.alloc_record(map))
}

fn native_text(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    if args.is_empty() || args.len() > 2 {
        return Err("textResponse(body, [statusCode]) expects 1 or 2 inputs.".to_string());
    }
    let status = if args.len() == 2 {
        match args[1] {
            Value::Int(s) => s,
            _ => return Err("textResponse() status code must be a whole number.".to_string()),
        }
    } else {
        200
    };
    let body = args[0].display(heap);
    let mut map = HashMap::new();
    map.insert("__xiao_resp".to_string(), Value::Bool(true));
    map.insert("status".to_string(), Value::Int(status));
    map.insert(
        "contentType".to_string(),
        heap.alloc_string("text/plain; charset=utf-8"),
    );
    map.insert("body".to_string(), heap.alloc_string(body));
    Ok(heap.alloc_record(map))
}

fn native_parse_json(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let s = match args[0] {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(st)) => st.clone(),
            _ => return Err("fromJson(text) expects a text input.".to_string()),
        },
        _ => return Err("fromJson(text) expects a text input.".to_string()),
    };
    json::parse_json(heap, &s)
}

fn native_len(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let n = match args[0] {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(s)) => s.chars().count() as i64,
            Some(Obj::List(l)) => l.len() as i64,
            Some(Obj::Record(m)) => m.len() as i64,
            _ => return Err("length() expects text, a list, or a record.".to_string()),
        },
        _ => return Err("length() expects text, a list, or a record.".to_string()),
    };
    Ok(Value::Int(n))
}

fn native_push(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    match args[0] {
        Value::Obj(id) => match heap.get_mut(id) {
            Some(Obj::List(v)) => {
                v.push(args[1]);
                Ok(Value::Int(v.len() as i64))
            }
            _ => Err("push(list, item) expects a list as the first input.".to_string()),
        },
        _ => Err("push(list, item) expects a list as the first input.".to_string()),
    }
}

fn native_pop(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    match args[0] {
        Value::Obj(id) => match heap.get_mut(id) {
            Some(Obj::List(v)) => Ok(v.pop().unwrap_or(Value::Null)),
            _ => Err("pop(list) expects a list.".to_string()),
        },
        _ => Err("pop(list) expects a list.".to_string()),
    }
}

fn native_str(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let s = args[0].display(heap);
    Ok(heap.alloc_string(s))
}

fn native_secret(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let s = match args[0] {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::Secret(sec)) => sec.clone(),
            _ => args[0].display(heap),
        },
        _ => args[0].display(heap),
    };
    Ok(Value::Obj(heap.alloc(Obj::Secret(s))))
}

fn native_int(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    match args[0] {
        Value::Int(i) => Ok(Value::Int(i)),
        Value::Float(f) => Ok(Value::Int(f as i64)),
        Value::Bool(b) => Ok(Value::Int(if b { 1 } else { 0 })),
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(s)) => s
                .trim()
                .parse::<i64>()
                .map(Value::Int)
                .map_err(|_| format!("toNumber() could not convert '{}' to a whole number.", s)),
            _ => Err("toNumber() cannot convert this value.".to_string()),
        },
        _ => Err("toNumber() cannot convert null.".to_string()),
    }
}

fn native_float(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    match args[0] {
        Value::Float(f) => Ok(Value::Float(f)),
        Value::Int(i) => Ok(Value::Float(i as f64)),
        Value::Bool(b) => Ok(Value::Float(if b { 1.0 } else { 0.0 })),
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(s)) => s
                .trim()
                .parse::<f64>()
                .map(Value::Float)
                .map_err(|_| format!("toDecimal() could not convert '{}' to a decimal.", s)),
            _ => Err("toDecimal() cannot convert this value.".to_string()),
        },
        _ => Err("toDecimal() cannot convert null.".to_string()),
    }
}

fn native_bool(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    match args[0] {
        Value::Bool(b) => Ok(Value::Bool(b)),
        Value::Int(i) => Ok(Value::Bool(i != 0)),
        Value::Float(f) => Ok(Value::Bool(f != 0.0 && !f.is_nan())),
        Value::Null => Ok(Value::Bool(false)),
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(s)) => match s.trim().to_lowercase().as_str() {
                "true" | "yes" | "1" => Ok(Value::Bool(true)),
                "false" | "no" | "0" | "" => Ok(Value::Bool(false)),
                _ => Err(format!(
                    "toYesNo() could not convert '{}' to yesno (expected true/false/yes/no/1/0).",
                    s
                )),
            },
            _ => Ok(Value::Bool(args[0].is_truthy(heap))),
        },
    }
}

fn native_typeof(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let t = match args[0] {
        Value::Null => "null".to_string(),
        Value::Bool(_) => "yesno".to_string(),
        Value::Int(_) => "number".to_string(),
        Value::Float(_) => "decimal".to_string(),
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(_)) => "text".to_string(),
            Some(Obj::List(_)) => "list".to_string(),
            Some(Obj::Record(_)) => "record".to_string(),
            Some(Obj::Closure(_) | Obj::NativeFn(_) | Obj::BoundMethod(_)) => {
                "function".to_string()
            }
            Some(Obj::Class(_)) => "class".to_string(),
            Some(Obj::Instance(inst)) => match heap.get(inst.class) {
                Some(Obj::Class(cls)) => cls.name.clone(),
                _ => "instance".to_string(),
            },
            _ => "object".to_string(),
        },
    };
    Ok(heap.alloc_string(t))
}

fn native_is_empty(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let empty = match args[0] {
        Value::Null => true,
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(s)) => s.is_empty(),
            Some(Obj::List(l)) => l.is_empty(),
            Some(Obj::Record(m)) => m.is_empty(),
            _ => false,
        },
        _ => false,
    };
    Ok(Value::Bool(empty))
}

fn native_range(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let (start, end) = match args.len() {
        1 => match args[0] {
            Value::Int(e) => (0i64, e),
            _ => return Err("range(end) expects a whole number.".to_string()),
        },
        2 => match (args[0], args[1]) {
            (Value::Int(s), Value::Int(e)) => (s, e),
            _ => return Err("range(start, end) expects two whole numbers.".to_string()),
        },
        n => return Err(format!("range() expects 1 or 2 inputs, got {}.", n)),
    };
    let mut items = Vec::new();
    let mut i = start;
    while i < end {
        items.push(Value::Int(i));
        i += 1;
    }
    Ok(heap.alloc_list(items))
}

fn native_input(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    use std::io::Write;
    if let Some(prompt) = args.first() {
        print!("{}", prompt.display(heap));
        let _ = std::io::stdout().flush();
    }
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| format!("input() failed: {}", e))?;
    let trimmed = line.trim_end_matches(&['\r', '\n'][..]).to_string();
    Ok(heap.alloc_string(trimmed))
}

fn native_ok(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let mut map = HashMap::new();
    map.insert("__xiao_result".to_string(), Value::Bool(true));
    map.insert("ok".to_string(), Value::Bool(true));
    map.insert("value".to_string(), args[0]);
    Ok(heap.alloc_record(map))
}

fn native_err(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let mut map = HashMap::new();
    map.insert("__xiao_result".to_string(), Value::Bool(true));
    map.insert("ok".to_string(), Value::Bool(false));
    map.insert("value".to_string(), args[0]);
    Ok(heap.alloc_record(map))
}

fn native_chan_stub(_heap: &mut GcHeap, _args: &[Value]) -> Result<Value, String> {
    Ok(Value::Null)
}

fn native_test_stub(_heap: &mut GcHeap, _args: &[Value]) -> Result<Value, String> {
    Ok(Value::Null)
}

fn native_assert_eq_stub(_heap: &mut GcHeap, _args: &[Value]) -> Result<Value, String> {
    Ok(Value::Bool(true))
}

fn native_assert_true_stub(_heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    if matches!(args[0], Value::Bool(true)) {
        Ok(Value::Bool(true))
    } else {
        Err("Assertion failed: expected true.".to_string())
    }
}

fn native_step(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    let name = args[0].display(heap);
    let mut rec = HashMap::new();
    rec.insert("name".to_string(), heap.alloc_string(name));
    Ok(heap.alloc_record(rec))
}
