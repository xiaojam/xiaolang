use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpCode {
    Constant(usize),
    Null,
    True,
    False,
    GetLocal(usize),
    SetLocal(usize),
    GetGlobal(usize),
    SetGlobal(usize),
    DefineGlobal(usize),
    GetUpvalue(usize),
    SetUpvalue(usize),
    CloseUpvalue,
    GetProperty(usize),
    GetPropertyIC(usize, usize),
    SetProperty(usize),
    GetSuper(usize),
    Class(usize),
    Inherit,
    Method(usize),
    StaticMethod(usize),
    AddFieldRule(usize, usize),
    EnableBuilder,
    SetEntityMeta(usize),
    SetJsonMeta(usize),
    DefineRepository(usize, usize),
    RepoMethod(usize),
    DefineMapper(usize, usize),
    MapperRule(usize),
    MapperIgnore(usize),
    Make(u8),
    BuildList(usize),
    BuildRecord(usize),
    IndexGet,
    IndexSet,
    Jump(usize),
    JumpIfFalse(usize),
    Loop(usize),
    Call(u8),
    Invoke(usize, u8),
    Closure(usize),
    RegisterRoute(usize, usize),
    RegisterRouteMeta(usize, usize, bool, usize),
    RegisterWsRoute(usize),
    RegisterCron(usize),
    ImportModule(Vec<usize>, usize),
    ExportSymbol(usize),
    SpawnTask,
    BackgroundTask,
    Sleep,
    WaitFor(bool),
    PushCleanup,
    RegisterExtension(usize, usize),
    WrapDecorator(usize, u8),
    Return,
    Show,
    Pop,
    Dup,
    UnwrapResult,
    IsType(usize),
    Contains,
    TryBegin(usize),
    TryEnd,
    Throw,
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    AddInt,
    SubInt,
    MulInt,
    LessInt,
    IncLocalAndJump(usize, i64, usize),
    Negate,
    Not,
    Equal,
    NotEqual,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
}

/// Monomorphic inline cache slot for property / method lookups.
#[derive(Debug, Clone, Copy, Default)]
pub struct InlineCacheSlot {
    pub class_id: usize,
    pub is_method: bool,
    pub valid: bool,
}

#[derive(Debug, Clone)]
pub enum ConstantValue {
    Int(i64),
    Float(f64),
    String(String),
    Function(Rc<FunctionData>),
}

#[derive(Debug, Clone)]
pub struct UpvalueDesc {
    pub index: usize,
    pub is_local: bool,
}

#[derive(Debug, Clone)]
pub struct Chunk {
    pub code: Vec<OpCode>,
    pub constants: Vec<ConstantValue>,
    pub lines: Vec<usize>,
    pub ic_slots: Vec<InlineCacheSlot>,
}

impl Chunk {
    pub fn new() -> Self {
        Self {
            code: Vec::new(),
            constants: Vec::new(),
            lines: Vec::new(),
            ic_slots: Vec::new(),
        }
    }

    #[inline]
    pub fn write(&mut self, op: OpCode, line: usize) -> usize {
        self.code.push(op);
        self.lines.push(line);
        self.code.len() - 1
    }

    #[inline]
    pub fn add_constant(&mut self, value: ConstantValue) -> usize {
        self.constants.push(value);
        self.constants.len() - 1
    }

    #[inline]
    pub fn alloc_ic_slot(&mut self) -> usize {
        self.ic_slots.push(InlineCacheSlot::default());
        self.ic_slots.len() - 1
    }

    /// Computes a fast FNV-1a 64-bit hash of source code for `.jamc` cache invalidation.
    pub fn source_hash(source: &str) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for &b in source.as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    /// Serializes a compiled `Chunk` to a compact `.jamc` binary format.
    pub fn serialize_jamc(&self, src_hash: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(b"JAMC0001");
        out.extend_from_slice(&src_hash.to_le_bytes());
        self.write_chunk_body(&mut out);
        out
    }

    pub fn deserialize_jamc(bytes: &[u8], expected_hash: u64) -> Option<Self> {
        if bytes.len() < 16 || &bytes[0..8] != b"JAMC0001" {
            return None;
        }
        let stored_hash = u64::from_le_bytes(bytes[8..16].try_into().ok()?);
        if stored_hash != expected_hash {
            return None;
        }
        let mut pos = 16;
        Self::read_chunk_body(bytes, &mut pos)
    }

    fn write_chunk_body(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&(self.constants.len() as u32).to_le_bytes());
        for c in &self.constants {
            match c {
                ConstantValue::Int(i) => {
                    out.push(0);
                    out.extend_from_slice(&i.to_le_bytes());
                }
                ConstantValue::Float(f) => {
                    out.push(1);
                    out.extend_from_slice(&f.to_le_bytes());
                }
                ConstantValue::String(s) => {
                    out.push(2);
                    let sb = s.as_bytes();
                    out.extend_from_slice(&(sb.len() as u32).to_le_bytes());
                    out.extend_from_slice(sb);
                }
                ConstantValue::Function(fn_data) => {
                    out.push(3);
                    let nb = fn_data.name.as_bytes();
                    out.extend_from_slice(&(nb.len() as u32).to_le_bytes());
                    out.extend_from_slice(nb);
                    out.extend_from_slice(&(fn_data.min_arity as u32).to_le_bytes());
                    out.extend_from_slice(&(fn_data.arity as u32).to_le_bytes());
                    out.push(fn_data.is_variadic as u8);
                    out.extend_from_slice(&(fn_data.upvalues.len() as u32).to_le_bytes());
                    for uv in &fn_data.upvalues {
                        out.extend_from_slice(&(uv.index as u32).to_le_bytes());
                        out.push(uv.is_local as u8);
                    }
                    fn_data.chunk.write_chunk_body(out);
                }
            }
        }
        out.extend_from_slice(&(self.ic_slots.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.code.len() as u32).to_le_bytes());
        for (idx, op) in self.code.iter().enumerate() {
            let line = self.lines.get(idx).copied().unwrap_or(0) as u32;
            out.extend_from_slice(&line.to_le_bytes());
            write_opcode(out, op);
        }
    }

    fn read_chunk_body(bytes: &[u8], pos: &mut usize) -> Option<Self> {
        let c_len = read_u32(bytes, pos)? as usize;
        let mut constants = Vec::with_capacity(c_len);
        for _ in 0..c_len {
            let tag = read_u8(bytes, pos)?;
            match tag {
                0 => constants.push(ConstantValue::Int(read_i64(bytes, pos)?)),
                1 => constants.push(ConstantValue::Float(read_f64(bytes, pos)?)),
                2 => constants.push(ConstantValue::String(read_str(bytes, pos)?)),
                3 => {
                    let name = read_str(bytes, pos)?;
                    let min_arity = read_u32(bytes, pos)? as usize;
                    let arity = read_u32(bytes, pos)? as usize;
                    let is_variadic = read_u8(bytes, pos)? != 0;
                    let uv_len = read_u32(bytes, pos)? as usize;
                    let mut upvalues = Vec::with_capacity(uv_len);
                    for _ in 0..uv_len {
                        let index = read_u32(bytes, pos)? as usize;
                        let is_local = read_u8(bytes, pos)? != 0;
                        upvalues.push(UpvalueDesc { index, is_local });
                    }
                    let chunk = Self::read_chunk_body(bytes, pos)?;
                    constants.push(ConstantValue::Function(Rc::new(FunctionData {
                        name,
                        min_arity,
                        arity,
                        is_variadic,
                        upvalues,
                        chunk,
                    })));
                }
                _ => return None,
            }
        }
        let ic_len = read_u32(bytes, pos)? as usize;
        let code_len = read_u32(bytes, pos)? as usize;
        let mut code = Vec::with_capacity(code_len);
        let mut lines = Vec::with_capacity(code_len);
        for _ in 0..code_len {
            lines.push(read_u32(bytes, pos)? as usize);
            code.push(read_opcode(bytes, pos)?);
        }
        Some(Self {
            code,
            constants,
            lines,
            ic_slots: vec![InlineCacheSlot::default(); ic_len],
        })
    }
}

fn write_opcode(out: &mut Vec<u8>, op: &OpCode) {
    match *op {
        OpCode::Constant(a) => { out.push(1); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::Null => out.push(2),
        OpCode::True => out.push(3),
        OpCode::False => out.push(4),
        OpCode::GetLocal(a) => { out.push(5); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::SetLocal(a) => { out.push(6); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::GetGlobal(a) => { out.push(7); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::SetGlobal(a) => { out.push(8); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::DefineGlobal(a) => { out.push(9); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::GetUpvalue(a) => { out.push(10); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::SetUpvalue(a) => { out.push(11); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::CloseUpvalue => out.push(12),
        OpCode::GetProperty(a) => { out.push(13); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::GetPropertyIC(a, b) => {
            out.push(14);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.extend_from_slice(&(b as u32).to_le_bytes());
        }
        OpCode::SetProperty(a) => { out.push(15); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::GetSuper(a) => { out.push(16); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::Class(a) => { out.push(17); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::Inherit => out.push(18),
        OpCode::Method(a) => { out.push(19); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::StaticMethod(a) => { out.push(20); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::AddFieldRule(a, b) => {
            out.push(21);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.extend_from_slice(&(b as u32).to_le_bytes());
        }
        OpCode::EnableBuilder => out.push(22),
        OpCode::SetEntityMeta(a) => { out.push(23); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::SetJsonMeta(a) => { out.push(24); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::DefineRepository(a, b) => {
            out.push(25);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.extend_from_slice(&(b as u32).to_le_bytes());
        }
        OpCode::RepoMethod(a) => { out.push(26); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::DefineMapper(a, b) => {
            out.push(27);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.extend_from_slice(&(b as u32).to_le_bytes());
        }
        OpCode::MapperRule(a) => { out.push(28); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::MapperIgnore(a) => { out.push(29); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::Make(a) => { out.push(30); out.push(a); }
        OpCode::BuildList(a) => { out.push(31); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::BuildRecord(a) => { out.push(32); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::IndexGet => out.push(33),
        OpCode::IndexSet => out.push(34),
        OpCode::Jump(a) => { out.push(35); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::JumpIfFalse(a) => { out.push(36); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::Loop(a) => { out.push(37); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::Call(a) => { out.push(38); out.push(a); }
        OpCode::Invoke(a, b) => {
            out.push(39);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.push(b);
        }
        OpCode::Closure(a) => { out.push(40); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::RegisterRoute(a, b) => {
            out.push(41);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.extend_from_slice(&(b as u32).to_le_bytes());
        }
        OpCode::RegisterRouteMeta(a, b, c, d) => {
            out.push(42);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.extend_from_slice(&(b as u32).to_le_bytes());
            out.push(c as u8);
            out.extend_from_slice(&(d as u32).to_le_bytes());
        }
        OpCode::RegisterWsRoute(a) => { out.push(43); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::RegisterCron(a) => { out.push(44); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::ImportModule(ref v, b) => {
            out.push(45);
            out.extend_from_slice(&(v.len() as u32).to_le_bytes());
            for item in v {
                out.extend_from_slice(&(*item as u32).to_le_bytes());
            }
            out.extend_from_slice(&(b as u32).to_le_bytes());
        }
        OpCode::ExportSymbol(a) => { out.push(46); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::SpawnTask => out.push(47),
        OpCode::BackgroundTask => out.push(48),
        OpCode::Sleep => out.push(49),
        OpCode::WaitFor(a) => { out.push(50); out.push(a as u8); }
        OpCode::WrapDecorator(a, b) => {
            out.push(51);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.push(b);
        }
        OpCode::Return => out.push(52),
        OpCode::Show => out.push(53),
        OpCode::Pop => out.push(54),
        OpCode::Dup => out.push(55),
        OpCode::UnwrapResult => out.push(56),
        OpCode::IsType(a) => { out.push(57); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::Contains => out.push(58),
        OpCode::TryBegin(a) => { out.push(59); out.extend_from_slice(&(a as u32).to_le_bytes()); }
        OpCode::TryEnd => out.push(60),
        OpCode::Throw => out.push(61),
        OpCode::Add => out.push(62),
        OpCode::Subtract => out.push(63),
        OpCode::Multiply => out.push(64),
        OpCode::Divide => out.push(65),
        OpCode::Modulo => out.push(66),
        OpCode::AddInt => out.push(67),
        OpCode::SubInt => out.push(68),
        OpCode::MulInt => out.push(69),
        OpCode::LessInt => out.push(70),
        OpCode::IncLocalAndJump(slot, step, target) => {
            out.push(71);
            out.extend_from_slice(&(slot as u32).to_le_bytes());
            out.extend_from_slice(&step.to_le_bytes());
            out.extend_from_slice(&(target as u32).to_le_bytes());
        }
        OpCode::Negate => out.push(72),
        OpCode::Not => out.push(73),
        OpCode::Equal => out.push(74),
        OpCode::NotEqual => out.push(75),
        OpCode::Greater => out.push(76),
        OpCode::GreaterEqual => out.push(77),
        OpCode::Less => out.push(78),
        OpCode::LessEqual => out.push(79),
        OpCode::PushCleanup => out.push(80),
        OpCode::RegisterExtension(a, b) => {
            out.push(81);
            out.extend_from_slice(&(a as u32).to_le_bytes());
            out.extend_from_slice(&(b as u32).to_le_bytes());
        }
    }
}

fn read_opcode(bytes: &[u8], pos: &mut usize) -> Option<OpCode> {
    let tag = read_u8(bytes, pos)?;
    Some(match tag {
        1 => OpCode::Constant(read_u32(bytes, pos)? as usize),
        2 => OpCode::Null,
        3 => OpCode::True,
        4 => OpCode::False,
        5 => OpCode::GetLocal(read_u32(bytes, pos)? as usize),
        6 => OpCode::SetLocal(read_u32(bytes, pos)? as usize),
        7 => OpCode::GetGlobal(read_u32(bytes, pos)? as usize),
        8 => OpCode::SetGlobal(read_u32(bytes, pos)? as usize),
        9 => OpCode::DefineGlobal(read_u32(bytes, pos)? as usize),
        10 => OpCode::GetUpvalue(read_u32(bytes, pos)? as usize),
        11 => OpCode::SetUpvalue(read_u32(bytes, pos)? as usize),
        12 => OpCode::CloseUpvalue,
        13 => OpCode::GetProperty(read_u32(bytes, pos)? as usize),
        14 => OpCode::GetPropertyIC(read_u32(bytes, pos)? as usize, read_u32(bytes, pos)? as usize),
        15 => OpCode::SetProperty(read_u32(bytes, pos)? as usize),
        16 => OpCode::GetSuper(read_u32(bytes, pos)? as usize),
        17 => OpCode::Class(read_u32(bytes, pos)? as usize),
        18 => OpCode::Inherit,
        19 => OpCode::Method(read_u32(bytes, pos)? as usize),
        20 => OpCode::StaticMethod(read_u32(bytes, pos)? as usize),
        21 => OpCode::AddFieldRule(read_u32(bytes, pos)? as usize, read_u32(bytes, pos)? as usize),
        22 => OpCode::EnableBuilder,
        23 => OpCode::SetEntityMeta(read_u32(bytes, pos)? as usize),
        24 => OpCode::SetJsonMeta(read_u32(bytes, pos)? as usize),
        25 => OpCode::DefineRepository(read_u32(bytes, pos)? as usize, read_u32(bytes, pos)? as usize),
        26 => OpCode::RepoMethod(read_u32(bytes, pos)? as usize),
        27 => OpCode::DefineMapper(read_u32(bytes, pos)? as usize, read_u32(bytes, pos)? as usize),
        28 => OpCode::MapperRule(read_u32(bytes, pos)? as usize),
        29 => OpCode::MapperIgnore(read_u32(bytes, pos)? as usize),
        30 => OpCode::Make(read_u8(bytes, pos)?),
        31 => OpCode::BuildList(read_u32(bytes, pos)? as usize),
        32 => OpCode::BuildRecord(read_u32(bytes, pos)? as usize),
        33 => OpCode::IndexGet,
        34 => OpCode::IndexSet,
        35 => OpCode::Jump(read_u32(bytes, pos)? as usize),
        36 => OpCode::JumpIfFalse(read_u32(bytes, pos)? as usize),
        37 => OpCode::Loop(read_u32(bytes, pos)? as usize),
        38 => OpCode::Call(read_u8(bytes, pos)?),
        39 => OpCode::Invoke(read_u32(bytes, pos)? as usize, read_u8(bytes, pos)?),
        40 => OpCode::Closure(read_u32(bytes, pos)? as usize),
        41 => OpCode::RegisterRoute(read_u32(bytes, pos)? as usize, read_u32(bytes, pos)? as usize),
        42 => OpCode::RegisterRouteMeta(
            read_u32(bytes, pos)? as usize,
            read_u32(bytes, pos)? as usize,
            read_u8(bytes, pos)? != 0,
            read_u32(bytes, pos)? as usize,
        ),
        43 => OpCode::RegisterWsRoute(read_u32(bytes, pos)? as usize),
        44 => OpCode::RegisterCron(read_u32(bytes, pos)? as usize),
        45 => {
            let len = read_u32(bytes, pos)? as usize;
            let mut v = Vec::with_capacity(len);
            for _ in 0..len {
                v.push(read_u32(bytes, pos)? as usize);
            }
            OpCode::ImportModule(v, read_u32(bytes, pos)? as usize)
        }
        46 => OpCode::ExportSymbol(read_u32(bytes, pos)? as usize),
        47 => OpCode::SpawnTask,
        48 => OpCode::BackgroundTask,
        49 => OpCode::Sleep,
        50 => OpCode::WaitFor(read_u8(bytes, pos)? != 0),
        51 => OpCode::WrapDecorator(read_u32(bytes, pos)? as usize, read_u8(bytes, pos)?),
        52 => OpCode::Return,
        53 => OpCode::Show,
        54 => OpCode::Pop,
        55 => OpCode::Dup,
        56 => OpCode::UnwrapResult,
        57 => OpCode::IsType(read_u32(bytes, pos)? as usize),
        58 => OpCode::Contains,
        59 => OpCode::TryBegin(read_u32(bytes, pos)? as usize),
        60 => OpCode::TryEnd,
        61 => OpCode::Throw,
        62 => OpCode::Add,
        63 => OpCode::Subtract,
        64 => OpCode::Multiply,
        65 => OpCode::Divide,
        66 => OpCode::Modulo,
        67 => OpCode::AddInt,
        68 => OpCode::SubInt,
        69 => OpCode::MulInt,
        70 => OpCode::LessInt,
        71 => OpCode::IncLocalAndJump(
            read_u32(bytes, pos)? as usize,
            read_i64(bytes, pos)?,
            read_u32(bytes, pos)? as usize,
        ),
        72 => OpCode::Negate,
        73 => OpCode::Not,
        74 => OpCode::Equal,
        75 => OpCode::NotEqual,
        76 => OpCode::Greater,
        77 => OpCode::GreaterEqual,
        78 => OpCode::Less,
        79 => OpCode::LessEqual,
        80 => OpCode::PushCleanup,
        81 => OpCode::RegisterExtension(read_u32(bytes, pos)? as usize, read_u32(bytes, pos)? as usize),
        _ => return None,
    })
}

fn read_u8(b: &[u8], p: &mut usize) -> Option<u8> {
    let v = *b.get(*p)?;
    *p += 1;
    Some(v)
}

fn read_u32(b: &[u8], p: &mut usize) -> Option<u32> {
    let slice: [u8; 4] = b.get(*p..*p + 4)?.try_into().ok()?;
    *p += 4;
    Some(u32::from_le_bytes(slice))
}

fn read_i64(b: &[u8], p: &mut usize) -> Option<i64> {
    let slice: [u8; 8] = b.get(*p..*p + 8)?.try_into().ok()?;
    *p += 8;
    Some(i64::from_le_bytes(slice))
}

fn read_f64(b: &[u8], p: &mut usize) -> Option<f64> {
    let slice: [u8; 8] = b.get(*p..*p + 8)?.try_into().ok()?;
    *p += 8;
    Some(f64::from_le_bytes(slice))
}

fn read_str(b: &[u8], p: &mut usize) -> Option<String> {
    let len = read_u32(b, p)? as usize;
    let slice = b.get(*p..*p + len)?;
    *p += len;
    Some(String::from_utf8_lossy(slice).to_string())
}

#[derive(Debug, Clone)]
pub struct FunctionData {
    pub name: String,
    pub min_arity: usize,
    pub arity: usize,
    pub is_variadic: bool,
    pub upvalues: Vec<UpvalueDesc>,
    pub chunk: Chunk,
}
