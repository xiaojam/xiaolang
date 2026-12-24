use std::collections::HashMap;
use std::rc::Rc;

use crate::chunk::FunctionData;
use crate::gc::GcHeap;

pub type ObjId = usize;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Obj(ObjId),
}

impl Value {
    pub fn is_truthy(&self, heap: &GcHeap) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0 && !f.is_nan(),
            Value::Obj(id) => match heap.get(*id) {
                Some(Obj::String(s)) => !s.is_empty(),
                Some(Obj::List(l)) => !l.is_empty(),
                Some(Obj::Record(m)) => !m.is_empty(),
                _ => true,
            },
        }
    }

    pub fn display(&self, heap: &GcHeap) -> String {
        match self {
            Value::Null => "null".to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => {
                if f.fract() == 0.0 {
                    format!("{:.1}", f)
                } else {
                    f.to_string()
                }
            }
            Value::Obj(id) => match heap.get(*id) {
                Some(Obj::String(s)) => s.clone(),
                Some(Obj::Secret(_)) => "***".to_string(),
                Some(Obj::List(items)) => {
                    let parts: Vec<String> = items.iter().map(|v| v.display(heap)).collect();
                    format!("[{}]", parts.join(", "))
                }
                Some(Obj::Record(map)) => {
                    let mut keys: Vec<&String> = map.keys().collect();
                    keys.sort();
                    let parts: Vec<String> = keys
                        .into_iter()
                        .map(|k| format!("{}: {}", k, map[k].display(heap)))
                        .collect();
                    format!("{{ {} }}", parts.join(", "))
                }
                Some(Obj::Closure(c)) => format!("<function {}>", c.function.name),
                Some(Obj::NativeFn(n)) => format!("<built-in function {}>", n.name),
                Some(Obj::Class(c)) => format!("<class {}>", c.name),
                Some(Obj::Instance(inst)) => {
                    let cname = match heap.get(inst.class) {
                        Some(Obj::Class(c)) => c.name.as_str(),
                        _ => "Object",
                    };
                    format!("<{} instance>", cname)
                }
                Some(Obj::BoundMethod(_)) => "<bound method>".to_string(),
                Some(Obj::Upvalue(_)) => "<upvalue>".to_string(),
                Some(Obj::Server) => "<server>".to_string(),
                Some(Obj::Database) => "<database>".to_string(),
                Some(Obj::Mongo) => "<mongo>".to_string(),
                Some(Obj::MongoCollection(c)) => format!("<mongo collection {}>", c),
                Some(Obj::Cache) => "<cache>".to_string(),
                Some(Obj::Storage) => "<storage>".to_string(),
                Some(Obj::Messages) => "<messages>".to_string(),
                Some(Obj::Cron) => "<cron>".to_string(),
                Some(Obj::WebClient) => "<web>".to_string(),
                Some(Obj::WsConn(id)) => format!("<live connection #{}>", id),
                Some(Obj::Channel(id)) => format!("<channel #{}>", id),
                Some(Obj::Settings) => "<settings>".to_string(),
                Some(Obj::Log) => "<log>".to_string(),
                Some(Obj::Security) => "<security>".to_string(),
                Some(Obj::Assert) => "<assert>".to_string(),
                Some(Obj::Fs) => "<fs>".to_string(),
                Some(Obj::Time) => "<time>".to_string(),
                Some(Obj::Math) => "<math>".to_string(),
                Some(Obj::Strings) => "<strings>".to_string(),
                Some(Obj::Pattern) => "<pattern>".to_string(),
                Some(Obj::Report) => "<report>".to_string(),
                Some(Obj::Bytes(b)) => format!("<bytes: {} bytes>", b.len()),
                Some(Obj::Task(tid)) => format!("<task #{}>", tid),
                Some(Obj::Job) => "<job>".to_string(),
                Some(Obj::Mail) => "<mail>".to_string(),
                Some(Obj::Notify) => "<notify>".to_string(),
                Some(Obj::DecoratedFn(_)) => "<decorated function>".to_string(),
                Some(Obj::Builder(_)) => "<builder>".to_string(),
                Some(Obj::Repository(r)) => format!("<repository {}>", r.name),
                Some(Obj::Uuid) => "<uuid>".to_string(),
                Some(Obj::QueryBuilder(_)) => "<query builder>".to_string(),
                Some(Obj::DateTimeVal(dt)) => dt.to_iso(),
                Some(Obj::DateNs) => "<date>".to_string(),
                Some(Obj::DateTimeNs) => "<dateTime>".to_string(),
                Some(Obj::ZonedDateTimeNs) => "<zonedDateTime>".to_string(),
                Some(Obj::InstantNs) => "<instant>".to_string(),
                Some(Obj::YearNs) => "<year>".to_string(),
                Some(Obj::YearMonthNs) => "<yearMonth>".to_string(),
                Some(Obj::MonthDayNs) => "<monthDay>".to_string(),
                Some(Obj::Mapper(m)) => format!("<mapper {}>", m.name),
                Some(Obj::BigDecimal(bd)) => bd.to_string_exact(),
                Some(Obj::BigDecimalNs) => "<bigDecimal>".to_string(),
                Some(Obj::Encode) => "<encode>".to_string(),
                Some(Obj::Hash) => "<hash>".to_string(),
                Some(Obj::File) => "<file>".to_string(),
                Some(Obj::Path) => "<path>".to_string(),
                Some(Obj::Nosql) => "<nosql>".to_string(),
                Some(Obj::NosqlCollection(c)) => format!("<nosql.collection({})>", c),
                Some(Obj::Migrate) => "<migrate>".to_string(),
                Some(Obj::Resources) => "<resources>".to_string(),
                Some(Obj::Template) => "<template>".to_string(),
                Some(Obj::I18n) => "<i18n>".to_string(),
                Some(Obj::Features) => "<features>".to_string(),
                Some(Obj::OidcClient(o)) => format!("<oidc {}>", o.issuer),
                Some(Obj::Workflow) => "<workflow>".to_string(),
                Some(Obj::Mock(id)) => format!("<mock #{}>", id),
                Some(Obj::MockWhen(id, m)) => format!("<mock #{}.when({})>", id, m),
                Some(Obj::MapNs(_)) => "<map>".to_string(),
                Some(Obj::SetNs) => "<set>".to_string(),
                Some(Obj::QueueNs) => "<queue>".to_string(),
                Some(Obj::StackNs) => "<stack>".to_string(),
                Some(Obj::PriorityQueueNs) => "<priorityQueue>".to_string(),
                Some(Obj::MapColl(m)) => format!("<map ({} entries)>", m.entries.len()),
                Some(Obj::SetColl(s)) => format!("<set ({} items)>", s.len()),
                Some(Obj::QueueColl(q)) => format!("<queue ({} items)>", q.len()),
                Some(Obj::StackColl(s)) => format!("<stack ({} items)>", s.len()),
                Some(Obj::PriorityQueueColl(pq)) => format!("<priorityQueue ({} items)>", pq.items.len()),
                Some(Obj::ChannelNs) => "<channel>".to_string(),
                Some(Obj::MsgChannel(_)) => "<channel instance>".to_string(),
                Some(Obj::OverloadedFn(ids)) => format!("<overloaded function ({} variants)>", ids.len()),
                Some(Obj::ListNs) => "<list>".to_string(),
                Some(Obj::PluginNs) => "<plugin>".to_string(),
                Some(Obj::Plugin(p)) => format!("<plugin {}>", p.path),
                None => "<freed>".to_string(),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClosureObj {
    pub function: Rc<FunctionData>,
    pub upvalues: Vec<ObjId>,
}

#[derive(Debug, Clone)]
pub struct UpvalueObj {
    pub location: usize,
    pub closed: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct ClassObj {
    pub name: String,
    pub superclass: Option<ObjId>,
    pub methods: HashMap<String, ObjId>,
    pub static_methods: HashMap<String, ObjId>,
    pub static_fields: HashMap<String, Value>,
    pub field_rules: HashMap<String, Vec<String>>,
    pub has_builder: bool,
    pub entity_meta: Option<EntityMeta>,
    pub json_meta: Option<JsonClassMeta>,
}

#[derive(Debug, Clone, Default)]
pub struct JsonClassMeta {
    pub style: Option<String>,
    pub names: HashMap<String, String>,
    pub ignore: Vec<String>,
    pub date_formats: HashMap<String, String>,
}

impl JsonClassMeta {
    pub fn to_wire(&self) -> String {
        let mut lines = Vec::new();
        if let Some(ref st) = self.style {
            lines.push(format!("S\t{}", st));
        }
        for (k, v) in &self.names {
            lines.push(format!("N\t{}\t{}", k, v));
        }
        for ig in &self.ignore {
            lines.push(format!("I\t{}", ig));
        }
        for (k, v) in &self.date_formats {
            lines.push(format!("D\t{}\t{}", k, v));
        }
        lines.join("\n")
    }

    pub fn from_wire(raw: &str) -> Self {
        let mut meta = JsonClassMeta::default();
        for line in raw.lines() {
            let p: Vec<&str> = line.split('\t').collect();
            match p.first().copied() {
                Some("S") if p.len() >= 2 => meta.style = Some(p[1].to_string()),
                Some("N") if p.len() >= 3 => {
                    meta.names.insert(p[1].to_string(), p[2].to_string());
                }
                Some("I") if p.len() >= 2 => meta.ignore.push(p[1].to_string()),
                Some("D") if p.len() >= 3 => {
                    meta.date_formats.insert(p[1].to_string(), p[2].to_string());
                }
                _ => {}
            }
        }
        meta
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateTimeKind {
    Date,
    Time,
    DateTime,
    ZonedDateTime,
    Instant,
    Year,
    YearMonth,
    MonthDay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTimeVal {
    pub kind: DateTimeKind,
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub offset_secs: i32,
    pub zone_name: String,
}

impl DateTimeVal {
    pub fn to_iso(&self) -> String {
        match self.kind {
            DateTimeKind::Date => format!("{:04}-{:02}-{:02}", self.year, self.month, self.day),
            DateTimeKind::Time => format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second),
            DateTimeKind::DateTime => format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                self.year, self.month, self.day, self.hour, self.minute, self.second
            ),
            DateTimeKind::Instant => format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                self.year, self.month, self.day, self.hour, self.minute, self.second
            ),
            DateTimeKind::ZonedDateTime => {
                let off = if self.offset_secs == 0 {
                    "Z".to_string()
                } else {
                    let sign = if self.offset_secs >= 0 { '+' } else { '-' };
                    let abs = self.offset_secs.abs();
                    format!("{}{:02}:{:02}", sign, abs / 3600, (abs % 3600) / 60)
                };
                if self.zone_name.is_empty() {
                    format!(
                        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}",
                        self.year, self.month, self.day, self.hour, self.minute, self.second, off
                    )
                } else {
                    format!(
                        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}[{}]",
                        self.year,
                        self.month,
                        self.day,
                        self.hour,
                        self.minute,
                        self.second,
                        off,
                        self.zone_name
                    )
                }
            }
            DateTimeKind::Year => format!("{:04}", self.year),
            DateTimeKind::YearMonth => format!("{:04}-{:02}", self.year, self.month),
            DateTimeKind::MonthDay => format!("{:02}-{:02}", self.month, self.day),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BigDecimalVal {
    pub coeff: i128,
    pub scale: u32,
}

impl BigDecimalVal {
    pub fn to_string_exact(&self) -> String {
        if self.scale == 0 {
            return self.coeff.to_string();
        }
        let neg = self.coeff < 0;
        let abs = self.coeff.unsigned_abs().to_string();
        let sc = self.scale as usize;
        let s = if abs.len() <= sc {
            format!("0.{}{}", "0".repeat(sc - abs.len()), abs)
        } else {
            let split = abs.len() - sc;
            format!("{}.{}", &abs[..split], &abs[split..])
        };
        if neg {
            format!("-{}", s)
        } else {
            s
        }
    }
}

#[derive(Debug, Clone)]
pub struct MapCollObj {
    pub ordered: bool,
    pub entries: Vec<(Value, Value)>,
}

#[derive(Debug, Clone)]
pub struct PriorityQueueObj {
    pub is_max: bool,
    pub items: Vec<(f64, Value)>,
}

#[derive(Debug, Clone)]
pub struct OidcClientObj {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Clone)]
pub struct MapperObj {
    pub name: String,
    pub target_type: String,
    pub field_fns: HashMap<String, Value>,
    pub ignores: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct EntityFieldMeta {
    pub field_name: String,
    pub column_name: String,
    pub sql_type: String,
    pub is_id: bool,
    pub is_auto_inc: bool,
    pub is_generated_uuid: bool,
    pub is_unique: bool,
    pub is_index: bool,
    pub is_created_at: bool,
    pub is_updated_at: bool,
    pub creatable: bool,
    pub updatable: bool,
    pub nullable: bool,
}

#[derive(Debug, Clone)]
pub struct EntityRelationMeta {
    pub kind: String,
    pub field_name: String,
    pub target_entity: String,
    pub key_or_table: String,
}

#[derive(Debug, Clone)]
pub struct EntityMeta {
    pub table_name: String,
    pub soft_delete: bool,
    pub audited: bool,
    pub fields: Vec<EntityFieldMeta>,
    pub relations: Vec<EntityRelationMeta>,
}

impl EntityMeta {
    pub fn to_wire(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "T\t{}\t{}\t{}",
            self.table_name,
            if self.soft_delete { "1" } else { "0" },
            if self.audited { "1" } else { "0" }
        ));
        for f in &self.fields {
            lines.push(format!(
                "F\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                f.field_name,
                f.column_name,
                f.sql_type,
                if f.is_id { 1 } else { 0 },
                if f.is_auto_inc { 1 } else { 0 },
                if f.is_generated_uuid { 1 } else { 0 },
                if f.is_unique { 1 } else { 0 },
                if f.is_index { 1 } else { 0 },
                if f.is_created_at { 1 } else { 0 },
                if f.is_updated_at { 1 } else { 0 },
                if f.creatable { 1 } else { 0 },
                if f.updatable { 1 } else { 0 },
                if f.nullable { 1 } else { 0 },
            ));
        }
        for r in &self.relations {
            lines.push(format!(
                "R\t{}\t{}\t{}\t{}",
                r.kind, r.field_name, r.target_entity, r.key_or_table
            ));
        }
        lines.join("\n")
    }

    pub fn from_wire(raw: &str) -> Self {
        let mut table_name = String::new();
        let mut soft_delete = false;
        let mut audited = false;
        let mut fields = Vec::new();
        let mut relations = Vec::new();
        for line in raw.lines() {
            let p: Vec<&str> = line.split('\t').collect();
            match p.first().copied() {
                Some("T") if p.len() >= 3 => {
                    table_name = p[1].to_string();
                    soft_delete = p[2] == "1";
                    audited = p.get(3).copied() == Some("1");
                }
                Some("F") if p.len() >= 14 => {
                    fields.push(EntityFieldMeta {
                        field_name: p[1].to_string(),
                        column_name: p[2].to_string(),
                        sql_type: p[3].to_string(),
                        is_id: p[4] == "1",
                        is_auto_inc: p[5] == "1",
                        is_generated_uuid: p[6] == "1",
                        is_unique: p[7] == "1",
                        is_index: p[8] == "1",
                        is_created_at: p[9] == "1",
                        is_updated_at: p[10] == "1",
                        creatable: p[11] == "1",
                        updatable: p[12] == "1",
                        nullable: p[13] == "1",
                    });
                }
                Some("R") if p.len() >= 5 => {
                    relations.push(EntityRelationMeta {
                        kind: p[1].to_string(),
                        field_name: p[2].to_string(),
                        target_entity: p[3].to_string(),
                        key_or_table: p[4].to_string(),
                    });
                }
                _ => {}
            }
        }
        EntityMeta {
            table_name,
            soft_delete,
            audited,
            fields,
            relations,
        }
    }
}

#[derive(Debug, Clone)]
pub struct QueryBuilderObj {
    pub entity_class_id: ObjId,
    pub select_cols: Vec<String>,
    pub wheres: Vec<(String, String, String, Value)>,
    pub raw_wheres: Vec<(String, String)>,
    pub in_clauses: Vec<(String, String, bool, Vec<Value>)>,
    pub group_by: Vec<String>,
    pub having: Option<(String, String, Value)>,
    pub order_by: Vec<(String, String)>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub with_deleted: bool,
}

#[derive(Debug, Clone)]
pub struct RepositoryObj {
    pub name: String,
    pub entity_class_id: ObjId,
    pub custom_methods: HashMap<String, ObjId>,
}

#[derive(Debug, Clone)]
pub struct BuilderObj {
    pub class_id: ObjId,
    pub values: HashMap<String, Value>,
}

#[derive(Debug, Clone)]
pub struct InstanceObj {
    pub class: ObjId,
    pub fields: HashMap<String, Value>,
}

#[derive(Debug, Clone)]
pub struct BoundMethodObj {
    pub receiver: Value,
    pub method: ObjId,
}

pub type NativeFnPtr = fn(&mut GcHeap, &[Value]) -> Result<Value, String>;

#[derive(Clone)]
pub struct NativeFnObj {
    pub name: String,
    pub arity: Option<usize>,
    pub func: NativeFnPtr,
}

impl std::fmt::Debug for NativeFnObj {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<built-in function {}>", self.name)
    }
}

#[derive(Debug, Clone)]
pub enum DecoratorKind {
    Transactional,
    Cacheable { key: String, ttl_secs: u64 },
    CacheEvict { key: String },
    Retry { attempts: usize, delay_ms: u64 },
    Auth,
    Role { role: String },
    RateLimit { route_key: String, max_requests: u64, window_secs: u64 },
    Timeout { timeout_ms: u64 },
    Valid { class_name: String },
    BindParams { specs: Vec<ParamBindSpec> },
    CircuitBreaker { key: String, failure_threshold: usize, cooldown_ms: u64 },
    FeatureFlag { flag: String },
    Audited,
}

#[derive(Debug, Clone)]
pub struct ParamBindSpec {
    pub name: String,
    pub type_name: String,
    pub default_expr: Option<String>,
    pub kind: ParamBindKind,
}

#[derive(Debug, Clone)]
pub enum ParamBindKind {
    Req,
    Path(String),
    Query(String),
    Header(String),
    Bearer,
    Body { validate: bool },
}

#[derive(Debug, Clone)]
pub struct DecoratedFnObj {
    pub inner: Value,
    pub kind: DecoratorKind,
}

#[derive(Debug, Clone)]
pub enum Obj {
    String(String),
    Secret(String),
    List(Vec<Value>),
    Record(HashMap<String, Value>),
    Closure(ClosureObj),
    Upvalue(UpvalueObj),
    Class(ClassObj),
    Instance(InstanceObj),
    BoundMethod(BoundMethodObj),
    NativeFn(NativeFnObj),
    Server,
    Database,
    Mongo,
    MongoCollection(String),
    Cache,
    Storage,
    Messages,
    Cron,
    WebClient,
    WsConn(usize),
    Channel(usize),
    Settings,
    Log,
    Security,
    Assert,
    Fs,
    Time,
    Math,
    Strings,
    Pattern,
    Report,
    Bytes(Vec<u8>),
    Task(usize),
    Job,
    Mail,
    Notify,
    DecoratedFn(DecoratedFnObj),
    Builder(BuilderObj),
    Repository(RepositoryObj),
    Uuid,
    QueryBuilder(QueryBuilderObj),
    DateTimeVal(DateTimeVal),
    DateNs,
    DateTimeNs,
    ZonedDateTimeNs,
    InstantNs,
    YearNs,
    YearMonthNs,
    MonthDayNs,
    Mapper(MapperObj),
    BigDecimal(BigDecimalVal),
    BigDecimalNs,
    Encode,
    Hash,
    File,
    Path,
    Nosql,
    NosqlCollection(String),
    Migrate,
    Resources,
    Template,
    I18n,
    Features,
    OidcClient(OidcClientObj),
    Workflow,
    Mock(usize),
    MockWhen(usize, String),
    MapNs(bool),
    SetNs,
    QueueNs,
    StackNs,
    PriorityQueueNs,
    MapColl(MapCollObj),
    SetColl(Vec<Value>),
    QueueColl(std::collections::VecDeque<Value>),
    StackColl(Vec<Value>),
    PriorityQueueColl(PriorityQueueObj),
    ChannelNs,
    MsgChannel(ChannelObj),
    OverloadedFn(Vec<ObjId>),
    ListNs,
    PluginNs,
    Plugin(crate::plugin::PluginHandle),
}

#[derive(Debug, Clone)]
pub enum ChannelMsg {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Json(String),
}

#[derive(Debug, Default)]
pub struct ChannelState {
    pub queue: std::collections::VecDeque<ChannelMsg>,
    pub capacity: Option<usize>,
    pub closed: bool,
}

#[derive(Debug, Clone)]
pub struct ChannelObj {
    pub inner: std::sync::Arc<(std::sync::Mutex<ChannelState>, std::sync::Condvar)>,
}

/// Compact 8-byte NaN-boxed representation for CPU L1/L2 cache density.
/// IEEE-754 quiet NaN space (`0x7FF8_...`) encodes Null, Bool, 48-bit Int, and ObjId
/// without heap allocation, while regular `f64` values are stored unboxed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct NanValue(pub u64);

impl NanValue {
    const QNAN: u64 = 0x7FF8_0000_0000_0000;
    const TAG_MASK: u64 = 0xFFFF_0000_0000_0000;
    const PAYLOAD_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;

    const TAG_NULL: u64 = Self::QNAN | 0x0001_0000_0000_0000;
    const TAG_BOOL: u64 = Self::QNAN | 0x0002_0000_0000_0000;
    const TAG_INT: u64 = Self::QNAN | 0x0003_0000_0000_0000;
    const TAG_OBJ: u64 = Self::QNAN | 0x0004_0000_0000_0000;

    #[inline(always)]
    pub fn from_value(val: Value) -> Option<Self> {
        match val {
            Value::Null => Some(Self(Self::TAG_NULL)),
            Value::Bool(b) => Some(Self(Self::TAG_BOOL | (b as u64))),
            Value::Int(i) => {
                // Fits in signed 48-bit integer range
                if i >= -(1_i64 << 47) && i < (1_i64 << 47) {
                    Some(Self(Self::TAG_INT | ((i as u64) & Self::PAYLOAD_MASK)))
                } else {
                    None
                }
            }
            Value::Float(f) => {
                let bits = f.to_bits();
                if (bits & Self::QNAN) == Self::QNAN {
                    Some(Self(Self::QNAN))
                } else {
                    Some(Self(bits))
                }
            }
            Value::Obj(id) => {
                if (id as u64) <= Self::PAYLOAD_MASK {
                    Some(Self(Self::TAG_OBJ | (id as u64)))
                } else {
                    None
                }
            }
        }
    }

    #[inline(always)]
    pub fn to_value(self) -> Value {
        let tag = self.0 & Self::TAG_MASK;
        if tag == Self::TAG_NULL {
            Value::Null
        } else if tag == Self::TAG_BOOL {
            Value::Bool((self.0 & 1) != 0)
        } else if tag == Self::TAG_INT {
            let raw = (self.0 & Self::PAYLOAD_MASK) as i64;
            // Sign-extend 48-bit integer
            let signed = (raw << 16) >> 16;
            Value::Int(signed)
        } else if tag == Self::TAG_OBJ {
            Value::Obj((self.0 & Self::PAYLOAD_MASK) as usize)
        } else {
            Value::Float(f64::from_bits(self.0))
        }
    }
}

impl Value {
    #[inline(always)]
    pub fn as_int(self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(i),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn as_float(self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(f),
            Value::Int(i) => Some(i as f64),
            _ => None,
        }
    }
}
