use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::{
    AssignTarget, BinaryOp, Expr, MatchPattern, Param, Stmt, UnaryOp,
};
use crate::chunk::{Chunk, ConstantValue, FunctionData, OpCode, UpvalueDesc};
use crate::lexer::Lexer;
use crate::parser::Parser;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FnKind {
    Script,
    Function,
    Method,
    Initializer,
}

#[derive(Debug, Clone)]
struct Local {
    name: String,
    depth: Option<usize>,
    is_const: bool,
    is_captured: bool,
}

struct LoopContext {
    scope_depth: usize,
    continue_jumps: Vec<usize>,
    break_jumps: Vec<usize>,
}

struct CompilerState {
    name: String,
    arity: usize,
    kind: FnKind,
    chunk: Chunk,
    locals: Vec<Local>,
    upvalues: Vec<UpvalueDesc>,
    scope_depth: usize,
}

impl CompilerState {
    fn new(name: String, arity: usize, kind: FnKind) -> Self {
        let mut locals = Vec::new();
        let slot0_name = if kind == FnKind::Method || kind == FnKind::Initializer {
            "this".to_string()
        } else {
            String::new()
        };
        locals.push(Local {
            name: slot0_name,
            depth: Some(0),
            is_const: true,
            is_captured: false,
        });
        Self {
            name,
            arity,
            kind,
            chunk: Chunk::new(),
            locals,
            upvalues: Vec::new(),
            scope_depth: 0,
        }
    }
}

pub struct Compiler {
    states: Vec<CompilerState>,
    global_consts: HashSet<String>,
    in_class_has_super: Vec<bool>,
    fn_param_names: HashMap<String, Vec<String>>,
    loop_stack: Vec<LoopContext>,
}

impl Compiler {
    pub fn compile(stmts: &[Stmt]) -> Result<Rc<FunctionData>, String> {
        let mut compiler = Self {
            states: vec![CompilerState::new("<script>".to_string(), 0, FnKind::Script)],
            global_consts: HashSet::new(),
            in_class_has_super: Vec::new(),
            fn_param_names: HashMap::new(),
            loop_stack: Vec::new(),
        };

        for stmt in stmts {
            compiler.compile_stmt(stmt)?;
        }

        compiler.emit(OpCode::Null, 0);
        compiler.emit(OpCode::Return, 0);

        let top = compiler.states.pop().unwrap();
        Ok(Rc::new(FunctionData {
            name: top.name,
            min_arity: top.arity,
            arity: top.arity,
            is_variadic: false,
            upvalues: top.upvalues,
            chunk: top.chunk,
        }))
    }

    fn current(&mut self) -> &mut CompilerState {
        self.states.last_mut().unwrap()
    }

    fn emit(&mut self, op: OpCode, line: usize) -> usize {
        self.current().chunk.write(op, line)
    }

    fn add_constant(&mut self, val: ConstantValue) -> usize {
        self.current().chunk.add_constant(val)
    }

    fn add_string_const(&mut self, s: &str) -> usize {
        self.add_constant(ConstantValue::String(s.to_string()))
    }

    fn begin_scope(&mut self) {
        self.current().scope_depth += 1;
    }

    fn end_scope(&mut self, line: usize) {
        let depth = self.current().scope_depth;
        self.current().scope_depth -= 1;
        while let Some(local) = self.current().locals.last() {
            if local.depth.map_or(false, |d| d >= depth) {
                let captured = local.is_captured;
                self.current().locals.pop();
                if captured {
                    self.emit(OpCode::CloseUpvalue, line);
                } else {
                    self.emit(OpCode::Pop, line);
                }
            } else {
                break;
            }
        }
    }

    fn emit_pop_locals_to_depth(&mut self, target_depth: usize, line: usize) {
        let pops: Vec<bool> = self
            .current()
            .locals
            .iter()
            .rev()
            .take_while(|l| l.depth.map_or(false, |d| d > target_depth))
            .map(|l| l.is_captured)
            .collect();
        for captured in pops {
            if captured {
                self.emit(OpCode::CloseUpvalue, line);
            } else {
                self.emit(OpCode::Pop, line);
            }
        }
    }

    fn declare_local(&mut self, name: &str, is_const: bool, line: usize) -> Result<(), String> {
        let depth = self.current().scope_depth;
        for local in self.current().locals.iter().rev() {
            if local.depth.map_or(false, |d| d < depth) {
                break;
            }
            if local.name == name {
                return Err(format!(
                    "On line {}: '{}' is already defined in this block.",
                    line, name
                ));
            }
        }
        self.current().locals.push(Local {
            name: name.to_string(),
            depth: None,
            is_const,
            is_captured: false,
        });
        Ok(())
    }

    fn mark_initialized(&mut self) {
        let depth = self.current().scope_depth;
        if let Some(last) = self.current().locals.last_mut() {
            last.depth = Some(depth);
        }
    }

    fn resolve_local(state: &CompilerState, name: &str) -> Option<(usize, bool)> {
        for (i, local) in state.locals.iter().enumerate().rev() {
            if local.name == name {
                return Some((i, local.is_const));
            }
        }
        None
    }

    fn resolve_upvalue(&mut self, state_idx: usize, name: &str) -> Option<(usize, bool)> {
        if state_idx == 0 {
            return None;
        }
        if let Some((local_slot, is_const)) = Self::resolve_local(&self.states[state_idx - 1], name)
        {
            self.states[state_idx - 1].locals[local_slot].is_captured = true;
            let uv = self.add_upvalue(state_idx, local_slot, true);
            return Some((uv, is_const));
        }
        if let Some((up_slot, is_const)) = self.resolve_upvalue(state_idx - 1, name) {
            let uv = self.add_upvalue(state_idx, up_slot, false);
            return Some((uv, is_const));
        }
        None
    }

    fn add_upvalue(&mut self, state_idx: usize, index: usize, is_local: bool) -> usize {
        let ups = &mut self.states[state_idx].upvalues;
        for (i, uv) in ups.iter().enumerate() {
            if uv.index == index && uv.is_local == is_local {
                return i;
            }
        }
        ups.push(UpvalueDesc { index, is_local });
        ups.len() - 1
    }

    fn emit_jump(&mut self, op: OpCode, line: usize) -> usize {
        self.emit(op, line)
    }

    fn patch_jump(&mut self, jump_idx: usize) {
        let target = self.current().chunk.code.len();
        match &mut self.current().chunk.code[jump_idx] {
            OpCode::Jump(t) | OpCode::JumpIfFalse(t) | OpCode::TryBegin(t) => *t = target,
            _ => unreachable!("patch_jump called on non-jump opcode"),
        }
    }

    fn compile_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::VarDecl {
                name,
                is_const,
                initializer,
                span,
                ..
            } => {
                let line = span.line;
                if self.current().scope_depth > 0 {
                    self.declare_local(name, *is_const, line)?;
                } else if *is_const {
                    self.global_consts.insert(name.clone());
                }

                if let Some(init) = initializer {
                    self.compile_expr(init)?;
                } else {
                    self.emit(OpCode::Null, line);
                }

                if self.current().scope_depth > 0 {
                    self.mark_initialized();
                } else {
                    let name_c = self.add_string_const(name);
                    self.emit(OpCode::DefineGlobal(name_c), line);
                }
            }
            Stmt::DestructureRecord {
                names,
                is_const,
                initializer,
                span,
            } => {
                let line = span.line;
                self.begin_scope();
                self.declare_local("__destr_rec", true, line)?;
                self.compile_expr(initializer)?;
                self.mark_initialized();
                for name in names {
                    if self.current().scope_depth > 1 {
                        self.declare_local(name, *is_const, line)?;
                        self.emit_get_var("__destr_rec", line);
                        let kc = self.add_string_const(name);
                        self.emit(OpCode::GetProperty(kc), line);
                        self.mark_initialized();
                    } else {
                        if *is_const {
                            self.global_consts.insert(name.clone());
                        }
                        self.emit_get_var("__destr_rec", line);
                        let kc = self.add_string_const(name);
                        self.emit(OpCode::GetProperty(kc), line);
                        let nc = self.add_string_const(name);
                        self.emit(OpCode::DefineGlobal(nc), line);
                    }
                }
                self.end_scope(line);
            }
            Stmt::DestructureList {
                names,
                is_const,
                initializer,
                span,
            } => {
                let line = span.line;
                self.begin_scope();
                self.declare_local("__destr_list", true, line)?;
                self.compile_expr(initializer)?;
                self.mark_initialized();
                for (idx, name) in names.iter().enumerate() {
                    if self.current().scope_depth > 1 {
                        self.declare_local(name, *is_const, line)?;
                        self.emit_get_var("__destr_list", line);
                        let ic = self.add_constant(ConstantValue::Int(idx as i64));
                        self.emit(OpCode::Constant(ic), line);
                        self.emit(OpCode::IndexGet, line);
                        self.mark_initialized();
                    } else {
                        if *is_const {
                            self.global_consts.insert(name.clone());
                        }
                        self.emit_get_var("__destr_list", line);
                        let ic = self.add_constant(ConstantValue::Int(idx as i64));
                        self.emit(OpCode::Constant(ic), line);
                        self.emit(OpCode::IndexGet, line);
                        let nc = self.add_string_const(name);
                        self.emit(OpCode::DefineGlobal(nc), line);
                    }
                }
                self.end_scope(line);
            }
            Stmt::InterfaceDecl { .. } => {}
            Stmt::Enum {
                name,
                variants,
                span,
            } => {
                let line = span.line;
                if self.current().scope_depth > 0 {
                    self.declare_local(name, true, line)?;
                } else {
                    self.global_consts.insert(name.clone());
                }
                for v in variants {
                    let kc = self.add_string_const(v);
                    self.emit(OpCode::Constant(kc), line);
                    let vc = self.add_string_const(v);
                    self.emit(OpCode::Constant(vc), line);
                }
                self.emit(OpCode::BuildRecord(variants.len()), line);
                if self.current().scope_depth > 0 {
                    self.mark_initialized();
                } else {
                    let nc = self.add_string_const(name);
                    self.emit(OpCode::DefineGlobal(nc), line);
                }
            }
            Stmt::FnDecl(f) => {
                let line = f.span.line;
                self.fn_param_names.insert(
                    f.name.clone(),
                    f.params.iter().map(|p| p.name.clone()).collect(),
                );
                if self.current().scope_depth > 0 {
                    self.declare_local(&f.name, false, line)?;
                    self.mark_initialized();
                }
                self.compile_function(&f.name, &f.params, &f.body, FnKind::Function, line)?;
                for dec in f.decorators.iter().rev() {
                    if dec.name == "Valid" {
                        let cls_name = if dec.args.len() == 1 {
                            match &dec.args[0] {
                                Expr::Ident(n, _) | Expr::String(n, _) => n.clone(),
                                _ => {
                                    return Err(format!(
                                        "On line {}: @Valid(DtoClass) expects a class name.",
                                        dec.span.line
                                    ))
                                }
                            }
                        } else if dec.args.is_empty() {
                            f.params
                                .first()
                                .and_then(|p| p.type_ann.as_ref())
                                .map(|t| t.name.clone())
                                .ok_or_else(|| {
                                    format!(
                                        "On line {}: @Valid requires a DTO class, like @Valid(UserDto).",
                                        dec.span.line
                                    )
                                })?
                        } else {
                            return Err(format!(
                                "On line {}: @Valid expects 0 or 1 input.",
                                dec.span.line
                            ));
                        };
                        let cls_expr = Expr::String(cls_name, dec.span);
                        self.compile_expr(&cls_expr)?;
                        let d_c = self.add_string_const("Valid");
                        self.emit(OpCode::WrapDecorator(d_c, 1), dec.span.line);
                        continue;
                    }
                    let expected_args = match dec.name.as_str() {
                        "Transactional" | "Auth" | "Audited" => Some(0usize),
                        "CacheEvict" | "Role" | "Timeout" | "FeatureFlag" => Some(1usize),
                        "Cacheable" | "Retry" | "RateLimit" | "CircuitBreaker" => Some(2usize),
                        _ => None,
                    };
                    if let Some(expected) = expected_args {
                        if dec.args.len() != expected {
                            return Err(format!(
                                "On line {}: @{} expects {} input(s), but got {}.",
                                dec.span.line,
                                dec.name,
                                expected,
                                dec.args.len()
                            ));
                        }
                        for arg in &dec.args {
                            self.compile_expr(arg)?;
                        }
                        let d_c = self.add_string_const(&dec.name);
                        self.emit(OpCode::WrapDecorator(d_c, dec.args.len() as u8), dec.span.line);
                    }
                }
                if f.params.iter().any(|p| !p.decorators.is_empty()) {
                    let mut spec_lines = Vec::new();
                    for p in &f.params {
                        let ty_name = p
                            .type_ann
                            .as_ref()
                            .map(|t| t.name.clone())
                            .unwrap_or_default();
                        let def_str = match &p.default_value {
                            Some(Expr::String(s, _)) => format!("S:{}", s),
                            Some(Expr::Int(i, _)) => format!("I:{}", i),
                            Some(Expr::Float(fl, _)) => format!("F:{}", fl),
                            Some(Expr::Bool(b, _)) => format!("B:{}", b),
                            Some(Expr::Null(_)) => "N".to_string(),
                            _ => String::new(),
                        };
                        let mut kind_tag = "Req".to_string();
                        let mut kind_arg = String::new();
                        let mut has_body = false;
                        let mut has_valid = false;
                        for pd in &p.decorators {
                            match pd.name.as_str() {
                                "PathVariable" | "Path" => {
                                    kind_tag = "Path".to_string();
                                    kind_arg = pd
                                        .args
                                        .first()
                                        .and_then(|e| match e {
                                            Expr::String(s, _) => Some(s.clone()),
                                            _ => None,
                                        })
                                        .unwrap_or_else(|| p.name.clone());
                                }
                                "Param" | "Query" => {
                                    kind_tag = "Query".to_string();
                                    kind_arg = pd
                                        .args
                                        .first()
                                        .and_then(|e| match e {
                                            Expr::String(s, _) => Some(s.clone()),
                                            _ => None,
                                        })
                                        .unwrap_or_else(|| p.name.clone());
                                }
                                "Header" => {
                                    kind_tag = "Header".to_string();
                                    kind_arg = pd
                                        .args
                                        .first()
                                        .and_then(|e| match e {
                                            Expr::String(s, _) => Some(s.clone()),
                                            _ => None,
                                        })
                                        .unwrap_or_else(|| p.name.clone());
                                }
                                "Bearer" => {
                                    kind_tag = "Bearer".to_string();
                                }
                                "Body" => {
                                    has_body = true;
                                }
                                "Valid" => {
                                    has_valid = true;
                                }
                                other => {
                                    return Err(format!(
                                        "On line {}: Unknown parameter annotation '@{}'.",
                                        pd.span.line, other
                                    ));
                                }
                            }
                        }
                        if has_body || has_valid {
                            kind_tag = "Body".to_string();
                            kind_arg = if has_valid { "1".to_string() } else { "0".to_string() };
                        }
                        spec_lines.push(format!(
                            "{}\t{}\t{}\t{}\t{}",
                            p.name, ty_name, def_str, kind_tag, kind_arg
                        ));
                    }
                    let spec_expr = Expr::String(spec_lines.join("\n"), f.span);
                    self.compile_expr(&spec_expr)?;
                    let d_c = self.add_string_const("BindParams");
                    self.emit(OpCode::WrapDecorator(d_c, 1), line);
                }
                if self.current().scope_depth == 0 {
                    let name_c = self.add_string_const(&f.name);
                    self.emit(OpCode::DefineGlobal(name_c), line);
                }

                for dec in &f.decorators {
                    if matches!(
                        dec.name.as_str(),
                        "Get" | "Create" | "Post" | "Update" | "Put" | "Delete"
                    ) {
                        if dec.args.len() != 1 {
                            return Err(format!(
                                "On line {}: @{} needs 1 route path, like @{}(\"/users\").",
                                dec.span.line, dec.name, dec.name
                            ));
                        }
                        let path = match &dec.args[0] {
                            Expr::String(s, _) => s.clone(),
                            _ => {
                                return Err(format!(
                                    "On line {}: @{} path must be text in quotes.",
                                    dec.span.line, dec.name
                                ))
                            }
                        };
                        for seg in path.trim_matches('/').split('/') {
                            if let Some(colon_name) = seg.strip_prefix(':') {
                                if !colon_name.is_empty() {
                                    return Err(format!(
                                        "On line {}: Route path uses \":{}\", which is not supported. Use \"{{{}}}\" instead and bind it with @PathVariable.",
                                        dec.span.line, colon_name, colon_name
                                    ));
                                }
                            }
                        }

                        // Cross-check {var} placeholders against @PathVariable / @Path bindings
                        let mut url_vars: Vec<String> = Vec::new();
                        for seg in path.trim_matches('/').split('/') {
                            if seg.starts_with('{') && seg.ends_with('}') && seg.len() > 2 {
                                url_vars.push(seg[1..seg.len() - 1].to_string());
                            }
                        }
                        let mut bound_path_vars: Vec<String> = Vec::new();
                        for p in &f.params {
                            for pd in &p.decorators {
                                if pd.name == "PathVariable" || pd.name == "Path" {
                                    let bound = pd
                                        .args
                                        .first()
                                        .and_then(|e| match e {
                                            Expr::String(s, _) => Some(s.clone()),
                                            _ => None,
                                        })
                                        .unwrap_or_else(|| p.name.clone());
                                    bound_path_vars.push(bound);
                                }
                            }
                        }
                        let raw_req_handler = f.params.len() == 1
                            && f.params[0].decorators.is_empty()
                            && f.params[0].name == "req";
                        if !raw_req_handler {
                            for uv in &url_vars {
                                if !bound_path_vars.iter().any(|bv| bv == uv) {
                                    return Err(format!(
                                        "On line {}: Route \"{}\" has path variable \"{{{}}}\", which has no matching @PathVariable(\"{}\") parameter.",
                                        dec.span.line, path, uv, uv
                                    ));
                                }
                            }
                        }
                        for bv in &bound_path_vars {
                            if !url_vars.iter().any(|uv| uv == bv) {
                                return Err(format!(
                                    "On line {}: @PathVariable(\"{}\") does not match any {{{}}} placeholder in route \"{}\".",
                                    dec.span.line, bv, bv, path
                                ));
                            }
                        }
                        let http_method = match dec.name.as_str() {
                            "Get" => "GET",
                            "Create" | "Post" => "POST",
                            "Update" | "Put" => "PUT",
                            "Delete" => "DELETE",
                            _ => unreachable!(),
                        };
                        let version_prefix = f
                            .decorators
                            .iter()
                            .find(|d| d.name == "Version")
                            .and_then(|d| d.args.first())
                            .and_then(|e| match e {
                                Expr::String(s, _) => Some(s.clone()),
                                _ => None,
                            })
                            .map(|v| {
                                let norm = if v.starts_with('v') { v } else { format!("v{}", v) };
                                format!("/api/{}", norm)
                            });
                        let full_path = if let Some(vp) = version_prefix {
                            if path.starts_with('/') {
                                format!("{}{}", vp, path)
                            } else {
                                format!("{}/{}", vp, path)
                            }
                        } else {
                            path
                        };
                        let is_raw = f.decorators.iter().any(|d| d.name == "RawResponse");
                        let custom_msg = f
                            .decorators
                            .iter()
                            .find(|d| d.name == "Message")
                            .and_then(|d| d.args.first())
                            .and_then(|e| match e {
                                Expr::String(s, _) => Some(s.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        self.emit_get_var(&f.name, line);
                        let m_c = self.add_string_const(http_method);
                        let p_c = self.add_string_const(&full_path);
                        let msg_c = self.add_string_const(&custom_msg);
                        self.emit(OpCode::RegisterRouteMeta(m_c, p_c, is_raw, msg_c), line);
                    } else if dec.name == "Live" || dec.name == "Ws" {
                        if dec.args.len() != 1 {
                            return Err(format!(
                                "On line {}: @{} needs 1 path, like @Live(\"/chat\").",
                                dec.span.line, dec.name
                            ));
                        }
                        let path = match &dec.args[0] {
                            Expr::String(s, _) => s.clone(),
                            _ => {
                                return Err(format!(
                                    "On line {}: @{} path must be text in quotes.",
                                    dec.span.line, dec.name
                                ))
                            }
                        };
                        self.emit_get_var(&f.name, line);
                        let p_c = self.add_string_const(&path);
                        self.emit(OpCode::RegisterWsRoute(p_c), line);
                    } else if dec.name == "Schedule" || dec.name == "Cron" {
                        if dec.args.len() != 1 {
                            return Err(format!(
                                "On line {}: @{} needs 1 schedule expression, like @Schedule(\"* * * * *\").",
                                dec.span.line, dec.name
                            ));
                        }
                        let expr = match &dec.args[0] {
                            Expr::String(s, _) => s.clone(),
                            _ => {
                                return Err(format!(
                                    "On line {}: @{} schedule expression must be text in quotes.",
                                    dec.span.line, dec.name
                                ))
                            }
                        };
                        self.emit_get_var(&f.name, line);
                        let e_c = self.add_string_const(&expr);
                        self.emit(OpCode::RegisterCron(e_c), line);
                    } else if matches!(
                        dec.name.as_str(),
                        "Summary"
                            | "Tag"
                            | "Transactional"
                            | "Cacheable"
                            | "CacheEvict"
                            | "Retry"
                            | "Auth"
                            | "Role"
                            | "RateLimit"
                            | "Timeout"
                            | "Valid"
                            | "Message"
                            | "RawResponse"
                            | "CircuitBreaker"
                            | "FeatureFlag"
                            | "Version"
                            | "Audited"
                    ) {
                        // Handled via metadata or WrapDecorator above
                    } else {
                        return Err(format!(
                            "On line {}: Unknown decorator '@{}'.",
                            dec.span.line, dec.name
                        ));
                    }
                }
            }
            Stmt::ClassDecl {
                name,
                superclass,
                fields,
                methods,
                decorators,
                field_validations,
                entity_meta,
                json_meta,
                span,
                ..
            } => {
                let line = span.line;
                let name_c = self.add_string_const(name);
                if self.current().scope_depth > 0 {
                    self.declare_local(name, false, line)?;
                    self.mark_initialized();
                }
                self.emit(OpCode::Class(name_c), line);
                if self.current().scope_depth == 0 {
                    let g_c = self.add_string_const(name);
                    self.emit(OpCode::DefineGlobal(g_c), line);
                }

                let has_super = superclass.is_some();
                if let Some(super_name) = superclass {
                    self.emit_get_var(super_name, line);
                    self.emit_get_var(name, line);
                    self.emit(OpCode::Inherit, line);
                    self.begin_scope();
                    self.declare_local("super", true, line)?;
                    self.emit_get_var(super_name, line);
                    self.mark_initialized();
                }

                self.emit_get_var(name, line);
                self.in_class_has_super.push(has_super);

                for (fname, rules) in field_validations {
                    let fc = self.add_string_const(fname);
                    let rc = self.add_string_const(&rules.join("|"));
                    self.emit(OpCode::AddFieldRule(fc, rc), line);
                }
                if decorators.iter().any(|d| d.name == "Builder") {
                    self.emit(OpCode::EnableBuilder, line);
                }
                if let Some(em) = entity_meta {
                    let em_c = self.add_string_const(&em.to_wire());
                    self.emit(OpCode::SetEntityMeta(em_c), line);
                }
                if let Some(jm) = json_meta {
                    let jm_c = self.add_string_const(&jm.to_wire());
                    self.emit(OpCode::SetJsonMeta(jm_c), line);
                }

                let has_init = methods.iter().any(|(_, _, _, m)| m.name == "init");
                let instance_fields: Vec<_> =
                    fields.iter().filter(|(_, is_shared, ..)| !*is_shared).collect();
                let shared_fields: Vec<_> =
                    fields.iter().filter(|(_, is_shared, ..)| *is_shared).collect();

                for (_, _, _, fname, _, fdef) in shared_fields {
                    self.emit_get_var(name, line);
                    if let Some(def) = fdef {
                        self.compile_expr(def)?;
                    } else {
                        self.emit(OpCode::Null, line);
                    }
                    let fc = self.add_string_const(fname);
                    self.emit(OpCode::SetProperty(fc), line);
                    self.emit(OpCode::Pop, line);
                }

                if !has_init && !instance_fields.is_empty() {
                    let mut init_stmts = Vec::new();
                    for (_, _, _, fname, _, fdef) in &instance_fields {
                        let val_expr = fdef.clone().unwrap_or(Expr::Null(*span));
                        init_stmts.push(Stmt::ExprStmt {
                            expr: Expr::Assign {
                                target: AssignTarget::Property(
                                    Box::new(Expr::This(*span)),
                                    fname.clone(),
                                ),
                                value: Box::new(val_expr),
                                span: *span,
                            },
                            span: *span,
                        });
                    }
                    self.compile_function("init", &[], &init_stmts, FnKind::Initializer, line)?;
                    let mc = self.add_string_const("init");
                    self.emit(OpCode::Method(mc), line);
                }

                for (_, is_static, _, method) in methods {
                    let kind = if *is_static {
                        FnKind::Function
                    } else if method.name == "init" {
                        FnKind::Initializer
                    } else {
                        FnKind::Method
                    };
                    if method.name == "init" && !instance_fields.is_empty() {
                        let mut full_body = Vec::new();
                        for (_, _, _, fname, _, fdef) in &instance_fields {
                            let val_expr = fdef.clone().unwrap_or(Expr::Null(*span));
                            full_body.push(Stmt::ExprStmt {
                                expr: Expr::Assign {
                                    target: AssignTarget::Property(
                                        Box::new(Expr::This(*span)),
                                        fname.clone(),
                                    ),
                                    value: Box::new(val_expr),
                                    span: *span,
                                },
                                span: *span,
                            });
                        }
                        full_body.extend(method.body.clone());
                        self.compile_function(
                            &method.name,
                            &method.params,
                            &full_body,
                            kind,
                            method.span.line,
                        )?;
                    } else {
                        self.compile_function(
                            &method.name,
                            &method.params,
                            &method.body,
                            kind,
                            method.span.line,
                        )?;
                    }
                    let mc = self.add_string_const(&method.name);
                    if *is_static {
                        self.emit(OpCode::StaticMethod(mc), method.span.line);
                    } else {
                        self.emit(OpCode::Method(mc), method.span.line);
                    }
                }
                self.in_class_has_super.pop();
                self.emit(OpCode::Pop, line);

                if has_super {
                    self.end_scope(line);
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => {
                let line = span.line;
                if let Some(ConstFold::Bool(always)) = Self::fold_const_expr(cond) {
                    if always {
                        self.begin_scope();
                        for s in then_branch {
                            self.compile_stmt(s)?;
                        }
                        self.end_scope(line);
                    } else if let Some(eb) = else_branch {
                        self.begin_scope();
                        for s in eb {
                            self.compile_stmt(s)?;
                        }
                        self.end_scope(line);
                    }
                    return Ok(());
                }
                self.compile_expr(cond)?;
                let then_jump = self.emit_jump(OpCode::JumpIfFalse(0), line);
                self.emit(OpCode::Pop, line);

                self.begin_scope();
                for s in then_branch {
                    self.compile_stmt(s)?;
                }
                self.end_scope(line);

                let else_jump = self.emit_jump(OpCode::Jump(0), line);
                self.patch_jump(then_jump);
                self.emit(OpCode::Pop, line);

                if let Some(eb) = else_branch {
                    self.begin_scope();
                    for s in eb {
                        self.compile_stmt(s)?;
                    }
                    self.end_scope(line);
                }
                self.patch_jump(else_jump);
            }
            Stmt::While { cond, body, span } => {
                let line = span.line;
                let loop_start = self.current().chunk.code.len();
                self.compile_expr(cond)?;
                let exit_jump = self.emit_jump(OpCode::JumpIfFalse(0), line);
                self.emit(OpCode::Pop, line);

                let loop_scope_depth = self.current().scope_depth;
                self.loop_stack.push(LoopContext {
                    scope_depth: loop_scope_depth,
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });

                self.begin_scope();
                for s in body {
                    self.compile_stmt(s)?;
                }
                self.end_scope(line);

                let loop_ctx = self.loop_stack.pop().unwrap();
                for cj in loop_ctx.continue_jumps {
                    self.patch_jump(cj);
                }

                self.emit(OpCode::Loop(loop_start), line);
                self.patch_jump(exit_jump);
                self.emit(OpCode::Pop, line);

                for bj in loop_ctx.break_jumps {
                    self.patch_jump(bj);
                }
            }
            Stmt::For {
                init,
                cond,
                incr,
                body,
                span,
            } => {
                let line = span.line;
                self.begin_scope();
                if let Some(init_stmt) = init {
                    self.compile_stmt(init_stmt)?;
                }
                let loop_start = self.current().chunk.code.len();
                let exit_jump = if let Some(c) = cond {
                    self.compile_expr(c)?;
                    let j = self.emit_jump(OpCode::JumpIfFalse(0), line);
                    self.emit(OpCode::Pop, line);
                    Some(j)
                } else {
                    None
                };

                let loop_scope_depth = self.current().scope_depth;
                self.loop_stack.push(LoopContext {
                    scope_depth: loop_scope_depth,
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });

                self.begin_scope();
                for s in body {
                    self.compile_stmt(s)?;
                }
                self.end_scope(line);

                let loop_ctx = self.loop_stack.pop().unwrap();
                for cj in loop_ctx.continue_jumps {
                    self.patch_jump(cj);
                }

                if let Some(inc) = incr {
                    self.compile_expr(inc)?;
                    self.emit(OpCode::Pop, line);
                }
                self.emit(OpCode::Loop(loop_start), line);

                if let Some(ej) = exit_jump {
                    self.patch_jump(ej);
                    self.emit(OpCode::Pop, line);
                }
                for bj in loop_ctx.break_jumps {
                    self.patch_jump(bj);
                }
                self.end_scope(line);
            }
            Stmt::ForIn {
                var_name,
                iterable,
                body,
                span,
            } => {
                let line = span.line;
                let s = *span;
                self.begin_scope();

                self.declare_local("__iter", true, line)?;
                self.compile_expr(iterable)?;
                self.mark_initialized();

                self.declare_local("__idx", false, line)?;
                self.compile_expr(&Expr::Int(0, s))?;
                self.mark_initialized();

                let loop_start = self.current().chunk.code.len();

                self.emit_get_var("__idx", line);
                self.emit_get_var("length", line);
                self.emit_get_var("__iter", line);
                self.emit(OpCode::Call(1), line);
                self.emit(OpCode::Less, line);

                let exit_jump = self.emit_jump(OpCode::JumpIfFalse(0), line);
                self.emit(OpCode::Pop, line);

                let loop_scope_depth = self.current().scope_depth;
                self.loop_stack.push(LoopContext {
                    scope_depth: loop_scope_depth,
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });

                self.begin_scope();
                self.declare_local(var_name, false, line)?;
                self.emit_get_var("__iter", line);
                self.emit_get_var("__idx", line);
                self.emit(OpCode::IndexGet, line);
                self.mark_initialized();

                for st in body {
                    self.compile_stmt(st)?;
                }
                self.end_scope(line);

                let loop_ctx = self.loop_stack.pop().unwrap();
                for cj in loop_ctx.continue_jumps {
                    self.patch_jump(cj);
                }

                self.emit_get_var("__idx", line);
                let one_c = self.add_constant(ConstantValue::Int(1));
                self.emit(OpCode::Constant(one_c), line);
                self.emit(OpCode::Add, line);
                let (idx_slot, _) = Self::resolve_local(self.current(), "__idx").unwrap();
                self.emit(OpCode::SetLocal(idx_slot), line);
                self.emit(OpCode::Pop, line);

                self.emit(OpCode::Loop(loop_start), line);
                self.patch_jump(exit_jump);
                self.emit(OpCode::Pop, line);

                for bj in loop_ctx.break_jumps {
                    self.patch_jump(bj);
                }

                self.end_scope(line);
            }
            Stmt::ForRange {
                var_name,
                start,
                end,
                body,
                span,
            } => {
                let line = span.line;
                self.begin_scope();

                self.declare_local("__range_end", true, line)?;
                self.compile_expr(end)?;
                self.mark_initialized();

                self.declare_local(var_name, false, line)?;
                self.compile_expr(start)?;
                self.mark_initialized();

                let loop_start = self.current().chunk.code.len();

                self.emit_get_var(var_name, line);
                self.emit_get_var("__range_end", line);
                self.emit(OpCode::LessEqual, line);

                let exit_jump = self.emit_jump(OpCode::JumpIfFalse(0), line);
                self.emit(OpCode::Pop, line);

                let loop_scope_depth = self.current().scope_depth;
                self.loop_stack.push(LoopContext {
                    scope_depth: loop_scope_depth,
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });

                self.begin_scope();
                for st in body {
                    self.compile_stmt(st)?;
                }
                self.end_scope(line);

                let loop_ctx = self.loop_stack.pop().unwrap();
                for cj in loop_ctx.continue_jumps {
                    self.patch_jump(cj);
                }

                let (var_slot, _) = Self::resolve_local(self.current(), var_name).unwrap();
                self.emit(OpCode::IncLocalAndJump(var_slot, 1, loop_start), line);
                self.patch_jump(exit_jump);
                self.emit(OpCode::Pop, line);

                for bj in loop_ctx.break_jumps {
                    self.patch_jump(bj);
                }

                self.end_scope(line);
            }
            Stmt::Repeat { count, body, span } => {
                let line = span.line;
                let s = *span;
                self.begin_scope();

                self.declare_local("__rep_end", true, line)?;
                self.compile_expr(count)?;
                self.mark_initialized();

                self.declare_local("__rep_idx", false, line)?;
                self.compile_expr(&Expr::Int(0, s))?;
                self.mark_initialized();

                let loop_start = self.current().chunk.code.len();

                self.emit_get_var("__rep_idx", line);
                self.emit_get_var("__rep_end", line);
                self.emit(OpCode::Less, line);

                let exit_jump = self.emit_jump(OpCode::JumpIfFalse(0), line);
                self.emit(OpCode::Pop, line);

                let loop_scope_depth = self.current().scope_depth;
                self.loop_stack.push(LoopContext {
                    scope_depth: loop_scope_depth,
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });

                self.begin_scope();
                for st in body {
                    self.compile_stmt(st)?;
                }
                self.end_scope(line);

                let loop_ctx = self.loop_stack.pop().unwrap();
                for cj in loop_ctx.continue_jumps {
                    self.patch_jump(cj);
                }

                self.emit_get_var("__rep_idx", line);
                let one_c = self.add_constant(ConstantValue::Int(1));
                self.emit(OpCode::Constant(one_c), line);
                self.emit(OpCode::Add, line);
                let (idx_slot, _) = Self::resolve_local(self.current(), "__rep_idx").unwrap();
                self.emit(OpCode::SetLocal(idx_slot), line);
                self.emit(OpCode::Pop, line);

                self.emit(OpCode::Loop(loop_start), line);
                self.patch_jump(exit_jump);
                self.emit(OpCode::Pop, line);

                for bj in loop_ctx.break_jumps {
                    self.patch_jump(bj);
                }

                self.end_scope(line);
            }
            Stmt::Break(span) => {
                let target_depth = self
                    .loop_stack
                    .last()
                    .ok_or_else(|| {
                        format!(
                            "On line {}: 'break' can only be used inside a loop.",
                            span.line
                        )
                    })?
                    .scope_depth;
                self.emit_pop_locals_to_depth(target_depth, span.line);
                let j = self.emit_jump(OpCode::Jump(0), span.line);
                self.loop_stack.last_mut().unwrap().break_jumps.push(j);
            }
            Stmt::Continue(span) => {
                let target_depth = self
                    .loop_stack
                    .last()
                    .ok_or_else(|| {
                        format!(
                            "On line {}: 'continue' can only be used inside a loop.",
                            span.line
                        )
                    })?
                    .scope_depth;
                self.emit_pop_locals_to_depth(target_depth, span.line);
                let j = self.emit_jump(OpCode::Jump(0), span.line);
                self.loop_stack.last_mut().unwrap().continue_jumps.push(j);
            }
            Stmt::Match { value, arms, span } => {
                let line = span.line;
                self.begin_scope();
                self.declare_local("__match_val", true, line)?;
                self.compile_expr(value)?;
                self.mark_initialized();

                let mut end_jumps = Vec::new();
                for arm in arms {
                    match &arm.pattern {
                        MatchPattern::Wildcard => {
                            if let Some(guard) = &arm.guard {
                                self.compile_expr(guard)?;
                                let skip = self.emit_jump(OpCode::JumpIfFalse(0), arm.span.line);
                                self.emit(OpCode::Pop, arm.span.line);
                                self.begin_scope();
                                for s in &arm.body {
                                    self.compile_stmt(s)?;
                                }
                                self.end_scope(arm.span.line);
                                end_jumps.push(self.emit_jump(OpCode::Jump(0), arm.span.line));
                                self.patch_jump(skip);
                                self.emit(OpCode::Pop, arm.span.line);
                            } else {
                                self.begin_scope();
                                for s in &arm.body {
                                    self.compile_stmt(s)?;
                                }
                                self.end_scope(arm.span.line);
                                end_jumps.push(self.emit_jump(OpCode::Jump(0), arm.span.line));
                            }
                        }
                        MatchPattern::Binding(bind_name) => {
                            self.begin_scope();
                            self.declare_local(bind_name, false, arm.span.line)?;
                            self.emit_get_var("__match_val", arm.span.line);
                            self.mark_initialized();
                            if let Some(guard) = &arm.guard {
                                self.compile_expr(guard)?;
                                let skip = self.emit_jump(OpCode::JumpIfFalse(0), arm.span.line);
                                self.emit(OpCode::Pop, arm.span.line);
                                for s in &arm.body {
                                    self.compile_stmt(s)?;
                                }
                                self.end_scope(arm.span.line);
                                end_jumps.push(self.emit_jump(OpCode::Jump(0), arm.span.line));
                                self.patch_jump(skip);
                                self.emit(OpCode::Pop, arm.span.line);
                                self.emit(OpCode::Pop, arm.span.line);
                            } else {
                                for s in &arm.body {
                                    self.compile_stmt(s)?;
                                }
                                self.end_scope(arm.span.line);
                                end_jumps.push(self.emit_jump(OpCode::Jump(0), arm.span.line));
                            }
                        }
                        MatchPattern::Literal(lit) => {
                            self.emit_get_var("__match_val", arm.span.line);
                            self.compile_expr(lit)?;
                            self.emit(OpCode::Equal, arm.span.line);
                            let skip = self.emit_jump(OpCode::JumpIfFalse(0), arm.span.line);
                            self.emit(OpCode::Pop, arm.span.line);
                            if let Some(guard) = &arm.guard {
                                self.compile_expr(guard)?;
                                let skip_g = self.emit_jump(OpCode::JumpIfFalse(0), arm.span.line);
                                self.emit(OpCode::Pop, arm.span.line);
                                self.begin_scope();
                                for s in &arm.body {
                                    self.compile_stmt(s)?;
                                }
                                self.end_scope(arm.span.line);
                                end_jumps.push(self.emit_jump(OpCode::Jump(0), arm.span.line));
                                self.patch_jump(skip_g);
                                self.emit(OpCode::Pop, arm.span.line);
                                let done_g = self.emit_jump(OpCode::Jump(0), arm.span.line);
                                self.patch_jump(skip);
                                self.emit(OpCode::Pop, arm.span.line);
                                self.patch_jump(done_g);
                            } else {
                                self.begin_scope();
                                for s in &arm.body {
                                    self.compile_stmt(s)?;
                                }
                                self.end_scope(arm.span.line);
                                end_jumps.push(self.emit_jump(OpCode::Jump(0), arm.span.line));
                                self.patch_jump(skip);
                                self.emit(OpCode::Pop, arm.span.line);
                            }
                        }
                        MatchPattern::Ok(bind_name) | MatchPattern::Err(bind_name) => {
                            let want_ok = matches!(arm.pattern, MatchPattern::Ok(_));
                            self.emit_get_var("__match_val", arm.span.line);
                            let ok_c = self.add_string_const("ok");
                            self.emit(OpCode::GetProperty(ok_c), arm.span.line);
                            if !want_ok {
                                self.emit(OpCode::Not, arm.span.line);
                            }
                            let skip = self.emit_jump(OpCode::JumpIfFalse(0), arm.span.line);
                            self.emit(OpCode::Pop, arm.span.line);

                            self.begin_scope();
                            self.declare_local(bind_name, false, arm.span.line)?;
                            self.emit_get_var("__match_val", arm.span.line);
                            let val_c = self.add_string_const("value");
                            self.emit(OpCode::GetProperty(val_c), arm.span.line);
                            self.mark_initialized();
                            for s in &arm.body {
                                self.compile_stmt(s)?;
                            }
                            self.end_scope(arm.span.line);
                            end_jumps.push(self.emit_jump(OpCode::Jump(0), arm.span.line));
                            self.patch_jump(skip);
                            self.emit(OpCode::Pop, arm.span.line);
                        }
                    }
                }
                for j in end_jumps {
                    self.patch_jump(j);
                }
                self.end_scope(line);
            }
            Stmt::Return { value, span } => {
                let line = span.line;
                if self.current().kind == FnKind::Initializer {
                    if value.is_some() {
                        return Err(format!(
                            "On line {}: You cannot return a value from 'create()'; it automatically returns 'this'.",
                            line
                        ));
                    }
                    self.emit(OpCode::GetLocal(0), line);
                    self.emit(OpCode::Return, line);
                } else {
                    if let Some(v) = value {
                        self.compile_expr(v)?;
                    } else {
                        self.emit(OpCode::Null, line);
                    }
                    self.emit(OpCode::Return, line);
                }
            }
            Stmt::Show { value, span } => {
                self.compile_expr(value)?;
                self.emit(OpCode::Show, span.line);
            }
            Stmt::TryCatch {
                try_body,
                catches,
                finally_body,
                span,
            } => {
                let line = span.line;
                let try_begin = self.emit_jump(OpCode::TryBegin(0), line);
                self.begin_scope();
                for s in try_body {
                    self.compile_stmt(s)?;
                }
                self.end_scope(line);
                self.emit(OpCode::TryEnd, line);
                let skip_catch = self.emit_jump(OpCode::Jump(0), line);

                self.patch_jump(try_begin);
                self.begin_scope();
                self.declare_local("__caught_err", true, line)?;
                self.mark_initialized();

                let mut end_jumps = Vec::new();
                let mut has_catch_all = false;

                for c in catches {
                    if let Some(ref etype) = c.error_type {
                        self.emit_get_var("__caught_err", c.span.line);
                        let kc = self.add_string_const("kind");
                        self.emit(OpCode::GetProperty(kc), c.span.line);
                        let tc = self.add_string_const(etype);
                        self.emit(OpCode::Constant(tc), c.span.line);
                        self.emit(OpCode::Equal, c.span.line);
                        let skip_arm = self.emit_jump(OpCode::JumpIfFalse(0), c.span.line);
                        self.emit(OpCode::Pop, c.span.line);

                        self.begin_scope();
                        self.declare_local(&c.var_name, false, c.span.line)?;
                        self.emit_get_var("__caught_err", c.span.line);
                        self.mark_initialized();
                        for s in &c.body {
                            self.compile_stmt(s)?;
                        }
                        self.end_scope(c.span.line);
                        end_jumps.push(self.emit_jump(OpCode::Jump(0), c.span.line));

                        self.patch_jump(skip_arm);
                        self.emit(OpCode::Pop, c.span.line);
                    } else {
                        has_catch_all = true;
                        self.begin_scope();
                        self.declare_local(&c.var_name, false, c.span.line)?;
                        self.emit_get_var("__caught_err", c.span.line);
                        self.mark_initialized();
                        for s in &c.body {
                            self.compile_stmt(s)?;
                        }
                        self.end_scope(c.span.line);
                        end_jumps.push(self.emit_jump(OpCode::Jump(0), c.span.line));
                        break;
                    }
                }

                if !has_catch_all {
                    self.emit_get_var("__caught_err", line);
                    self.emit(OpCode::Throw, line);
                }

                for j in end_jumps {
                    self.patch_jump(j);
                }
                self.end_scope(line);

                self.patch_jump(skip_catch);
                if !finally_body.is_empty() {
                    self.begin_scope();
                    for s in finally_body {
                        self.compile_stmt(s)?;
                    }
                    self.end_scope(line);
                }
            }
            Stmt::Throw { value, span } => {
                self.compile_expr(value)?;
                self.emit(OpCode::Throw, span.line);
            }
            Stmt::Import { names, path, span } => {
                let mut name_consts = Vec::with_capacity(names.len());
                for n in names {
                    name_consts.push(self.add_string_const(n));
                }
                let path_c = self.add_string_const(path);
                self.emit(OpCode::ImportModule(name_consts, path_c), span.line);
            }
            Stmt::Export { stmt, span } => {
                self.compile_stmt(stmt)?;
                let export_name = match stmt.as_ref() {
                    Stmt::VarDecl { name, .. } => name.clone(),
                    Stmt::FnDecl(f) => f.name.clone(),
                    Stmt::ClassDecl { name, .. } => name.clone(),
                    Stmt::InterfaceDecl { name, .. } => name.clone(),
                    Stmt::Enum { name, .. } => name.clone(),
                    _ => {
                        return Err(format!(
                            "On line {}: This statement cannot be exported.",
                            span.line
                        ))
                    }
                };
                let nc = self.add_string_const(&export_name);
                self.emit(OpCode::ExportSymbol(nc), span.line);
            }
            Stmt::Spawn { body, span } => {
                self.compile_function("<spawn>", &[], body, FnKind::Function, span.line)?;
                self.emit(OpCode::SpawnTask, span.line);
            }
            Stmt::Sleep { duration, span } => {
                self.compile_expr(duration)?;
                self.emit(OpCode::Sleep, span.line);
            }
            Stmt::RepositoryDecl {
                name,
                entity_name,
                methods,
                span,
            } => {
                let line = span.line;
                let r_c = self.add_string_const(name);
                let e_c = self.add_string_const(entity_name);
                self.emit(OpCode::DefineRepository(r_c, e_c), line);
                for m in methods {
                    self.compile_function(&m.name, &m.params, &m.body, FnKind::Function, m.span.line)?;
                    let mc = self.add_string_const(&m.name);
                    self.emit(OpCode::RepoMethod(mc), m.span.line);
                }
                self.emit(OpCode::Pop, line);
            }
            Stmt::MapperDecl {
                name,
                target_type,
                mappings,
                ignores,
                span,
                ..
            } => {
                let line = span.line;
                let n_c = self.add_string_const(name);
                let t_c = self.add_string_const(target_type);
                self.emit(OpCode::DefineMapper(n_c, t_c), line);
                for (field, expr) in mappings {
                    let param = Param {
                        name: "source".to_string(),
                        is_variadic: false,
                        type_ann: None,
                        default_value: None,
                        decorators: Vec::new(),
                    };
                    let body = vec![Stmt::Return {
                        value: Some(expr.clone()),
                        span: *span,
                    }];
                    self.compile_function(&format!("<map:{}>", field), &[param], &body, FnKind::Function, line)?;
                    let fc = self.add_string_const(field);
                    self.emit(OpCode::MapperRule(fc), line);
                }
                for ig in ignores {
                    let ic = self.add_string_const(ig);
                    self.emit(OpCode::MapperIgnore(ic), line);
                }
                self.emit(OpCode::Pop, line);
            }
            Stmt::Block { stmts, span } => {
                self.begin_scope();
                for s in stmts {
                    self.compile_stmt(s)?;
                }
                self.end_scope(span.line);
            }
            Stmt::ExprStmt { expr, span } => {
                self.compile_expr(expr)?;
                self.emit(OpCode::Pop, span.line);
            }
            Stmt::Cleanup { body, span } => {
                self.compile_function("<cleanup>", &[], body, FnKind::Function, span.line)?;
                self.emit(OpCode::PushCleanup, span.line);
            }
            Stmt::TypeAlias { .. } => {}
            Stmt::Extend {
                target_type,
                methods,
                span,
            } => {
                let line = span.line;
                let t_c = self.add_string_const(target_type);
                for m in methods {
                    self.compile_function(&m.name, &m.params, &m.body, FnKind::Method, m.span.line)?;
                    let m_c = self.add_string_const(&m.name);
                    self.emit(OpCode::RegisterExtension(t_c, m_c), line);
                }
            }
        }
        Ok(())
    }

    fn compile_function(
        &mut self,
        name: &str,
        params: &[Param],
        body: &[Stmt],
        kind: FnKind,
        line: usize,
    ) -> Result<(), String> {
        let is_variadic = params.last().map(|p| p.is_variadic).unwrap_or(false);
        let min_arity = params
            .iter()
            .filter(|p| !p.is_variadic && p.default_value.is_none())
            .count();
        self.states.push(CompilerState::new(
            name.to_string(),
            params.len(),
            kind,
        ));
        self.begin_scope();

        for p in params {
            self.declare_local(&p.name, false, line)?;
            self.mark_initialized();
        }
        for p in params {
            if let Some(ref def_expr) = p.default_value {
                self.emit_get_var(&p.name, line);
                self.emit(OpCode::Null, line);
                self.emit(OpCode::Equal, line);
                let skip = self.emit_jump(OpCode::JumpIfFalse(0), line);
                self.emit(OpCode::Pop, line);
                self.compile_expr(def_expr)?;
                let (slot, _) = Self::resolve_local(self.current(), &p.name).unwrap();
                self.emit(OpCode::SetLocal(slot), line);
                self.emit(OpCode::Pop, line);
                let done = self.emit_jump(OpCode::Jump(0), line);
                self.patch_jump(skip);
                self.emit(OpCode::Pop, line);
                self.patch_jump(done);
            }
        }

        for s in body {
            self.compile_stmt(s)?;
        }

        if kind == FnKind::Initializer {
            self.emit(OpCode::GetLocal(0), line);
        } else {
            self.emit(OpCode::Null, line);
        }
        self.emit(OpCode::Return, line);

        let finished = self.states.pop().unwrap();
        let fn_data = Rc::new(FunctionData {
            name: finished.name,
            min_arity,
            arity: finished.arity,
            is_variadic,
            upvalues: finished.upvalues,
            chunk: finished.chunk,
        });
        let fn_c = self.add_constant(ConstantValue::Function(fn_data));
        self.emit(OpCode::Closure(fn_c), line);
        Ok(())
    }

    fn emit_get_var(&mut self, name: &str, line: usize) {
        let idx = self.states.len() - 1;
        if let Some((slot, _)) = Self::resolve_local(&self.states[idx], name) {
            self.emit(OpCode::GetLocal(slot), line);
        } else if let Some((uv, _)) = self.resolve_upvalue(idx, name) {
            self.emit(OpCode::GetUpvalue(uv), line);
        } else {
            let name_c = self.add_string_const(name);
            self.emit(OpCode::GetGlobal(name_c), line);
        }
    }

    fn emit_set_var(&mut self, name: &str, line: usize) -> Result<(), String> {
        let idx = self.states.len() - 1;
        if let Some((slot, is_const)) = Self::resolve_local(&self.states[idx], name) {
            if is_const {
                return Err(format!(
                    "On line {}: '{}' is a 'fixed' constant and cannot be changed.",
                    line, name
                ));
            }
            self.emit(OpCode::SetLocal(slot), line);
        } else if let Some((uv, is_const)) = self.resolve_upvalue(idx, name) {
            if is_const {
                return Err(format!(
                    "On line {}: '{}' is a 'fixed' constant and cannot be changed.",
                    line, name
                ));
            }
            self.emit(OpCode::SetUpvalue(uv), line);
        } else {
            if self.global_consts.contains(name) {
                return Err(format!(
                    "On line {}: '{}' is a 'fixed' constant and cannot be changed.",
                    line, name
                ));
            }
            let name_c = self.add_string_const(name);
            self.emit(OpCode::SetGlobal(name_c), line);
        }
        Ok(())
    }

    fn compile_interpolated_string(&mut self, raw: &str, line: usize) -> Result<(), String> {
        if !raw.contains("${") {
            let c = self.add_string_const(raw);
            self.emit(OpCode::Constant(c), line);
            return Ok(());
        }

        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        let mut parts: Vec<(bool, String)> = Vec::new();
        let mut literal = String::new();

        while i < chars.len() {
            if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '$' {
                literal.push('$');
                i += 2;
            } else if chars[i] == '$' && i + 1 < chars.len() && chars[i + 1] == '{' {
                if !literal.is_empty() {
                    parts.push((false, std::mem::take(&mut literal)));
                }
                i += 2;
                let mut expr_src = String::new();
                let mut depth = 1usize;
                while i < chars.len() && depth > 0 {
                    if chars[i] == '{' {
                        depth += 1;
                    } else if chars[i] == '}' {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    expr_src.push(chars[i]);
                    i += 1;
                }
                if depth != 0 {
                    return Err(format!(
                        "On line {}: Unclosed '${{...}}' inside text interpolation.",
                        line
                    ));
                }
                parts.push((true, expr_src));
            } else {
                literal.push(chars[i]);
                i += 1;
            }
        }
        if !literal.is_empty() {
            parts.push((false, literal));
        }
        if parts.is_empty() {
            let c = self.add_string_const("");
            self.emit(OpCode::Constant(c), line);
            return Ok(());
        }

        for (idx, (is_expr, content)) in parts.into_iter().enumerate() {
            if is_expr {
                let mut lex = Lexer::new(&content);
                let toks = lex.tokenize()?;
                let mut par = Parser::new(toks);
                let inner_expr = par.parse_expression()?;
                self.emit_get_var("toText", line);
                self.compile_expr(&inner_expr)?;
                self.emit(OpCode::Call(1), line);
            } else {
                let c = self.add_string_const(&content);
                self.emit(OpCode::Constant(c), line);
            }
            if idx > 0 {
                self.emit(OpCode::Add, line);
            }
        }
        Ok(())
    }

    fn compile_expr(&mut self, expr: &Expr) -> Result<(), String> {
        match expr {
            Expr::Int(v, span) => {
                let c = self.add_constant(ConstantValue::Int(*v));
                self.emit(OpCode::Constant(c), span.line);
            }
            Expr::Float(v, span) => {
                let c = self.add_constant(ConstantValue::Float(*v));
                self.emit(OpCode::Constant(c), span.line);
            }
            Expr::Bool(true, span) => {
                self.emit(OpCode::True, span.line);
            }
            Expr::Bool(false, span) => {
                self.emit(OpCode::False, span.line);
            }
            Expr::Null(span) => {
                self.emit(OpCode::Null, span.line);
            }
            Expr::String(s, span) => {
                self.compile_interpolated_string(s, span.line)?;
            }
            Expr::Ident(name, span) => {
                self.emit_get_var(name, span.line);
            }
            Expr::This(span) => {
                self.emit_get_var("this", span.line);
            }
            Expr::Super(method, span) => {
                if !self.in_class_has_super.last().copied().unwrap_or(false) {
                    return Err(format!(
                        "On line {}: 'super' can only be used inside a subclass.",
                        span.line
                    ));
                }
                self.emit_get_var("this", span.line);
                self.emit_get_var("super", span.line);
                let mc = self.add_string_const(method);
                self.emit(OpCode::GetSuper(mc), span.line);
            }
            Expr::Unary { op, right, span } => {
                if let Some(folded) = Self::fold_unary(*op, right) {
                    self.emit_const_fold(folded, span.line);
                    return Ok(());
                }
                self.compile_expr(right)?;
                match op {
                    UnaryOp::Neg => self.emit(OpCode::Negate, span.line),
                    UnaryOp::Not => self.emit(OpCode::Not, span.line),
                };
            }
            Expr::Binary {
                left,
                op: BinaryOp::And,
                right,
                span,
            } => {
                self.compile_expr(left)?;
                let end_jump = self.emit_jump(OpCode::JumpIfFalse(0), span.line);
                self.emit(OpCode::Pop, span.line);
                self.compile_expr(right)?;
                self.patch_jump(end_jump);
            }
            Expr::Binary {
                left,
                op: BinaryOp::Or,
                right,
                span,
            } => {
                self.compile_expr(left)?;
                let else_jump = self.emit_jump(OpCode::JumpIfFalse(0), span.line);
                let end_jump = self.emit_jump(OpCode::Jump(0), span.line);
                self.patch_jump(else_jump);
                self.emit(OpCode::Pop, span.line);
                self.compile_expr(right)?;
                self.patch_jump(end_jump);
            }
            Expr::Binary {
                left,
                op: BinaryOp::NullishCoalesce,
                right,
                span,
            } => {
                self.compile_expr(left)?;
                self.emit(OpCode::Dup, span.line);
                self.emit(OpCode::Null, span.line);
                self.emit(OpCode::Equal, span.line);
                let end_jump = self.emit_jump(OpCode::JumpIfFalse(0), span.line);
                self.emit(OpCode::Pop, span.line);
                self.emit(OpCode::Pop, span.line);
                let skip_pop = self.emit_jump(OpCode::Jump(0), span.line);
                self.patch_jump(end_jump);
                self.emit(OpCode::Pop, span.line);
                let done_jump = self.emit_jump(OpCode::Jump(0), span.line);
                self.patch_jump(skip_pop);
                self.compile_expr(right)?;
                self.patch_jump(done_jump);
            }
            Expr::Binary {
                left,
                op,
                right,
                span,
            } => {
                if let Some(folded) = Self::fold_binary(left, *op, right) {
                    self.emit_const_fold(folded, span.line);
                    return Ok(());
                }
                self.compile_expr(left)?;
                self.compile_expr(right)?;
                let maybe_int_hint = matches!(left.as_ref(), Expr::Int(_, _))
                    || matches!(right.as_ref(), Expr::Int(_, _));
                let opcode = match op {
                    BinaryOp::Add if maybe_int_hint => OpCode::AddInt,
                    BinaryOp::Sub if maybe_int_hint => OpCode::SubInt,
                    BinaryOp::Mul if maybe_int_hint => OpCode::MulInt,
                    BinaryOp::Lt if maybe_int_hint => OpCode::LessInt,
                    BinaryOp::Add => OpCode::Add,
                    BinaryOp::Sub => OpCode::Subtract,
                    BinaryOp::Mul => OpCode::Multiply,
                    BinaryOp::Div => OpCode::Divide,
                    BinaryOp::Mod => OpCode::Modulo,
                    BinaryOp::Eq => OpCode::Equal,
                    BinaryOp::Neq => OpCode::NotEqual,
                    BinaryOp::Lt => OpCode::Less,
                    BinaryOp::Le => OpCode::LessEqual,
                    BinaryOp::Gt => OpCode::Greater,
                    BinaryOp::Ge => OpCode::GreaterEqual,
                    BinaryOp::In => OpCode::Contains,
                    BinaryOp::And | BinaryOp::Or | BinaryOp::NullishCoalesce => unreachable!(),
                };
                self.emit(opcode, span.line);
            }
            Expr::Assign {
                target,
                value,
                span,
            } => {
                let line = span.line;
                match target {
                    AssignTarget::Var(name) => {
                        self.compile_expr(value)?;
                        self.emit_set_var(name, line)?;
                    }
                    AssignTarget::Property(obj, prop) => {
                        self.compile_expr(obj)?;
                        self.compile_expr(value)?;
                        let pc = self.add_string_const(prop);
                        self.emit(OpCode::SetProperty(pc), line);
                    }
                    AssignTarget::Index(obj, idx) => {
                        self.compile_expr(obj)?;
                        self.compile_expr(idx)?;
                        self.compile_expr(value)?;
                        self.emit(OpCode::IndexSet, line);
                    }
                }
            }
            Expr::Get { object, name, span } => {
                self.compile_expr(object)?;
                let pc = self.add_string_const(name);
                let ic = self.current().chunk.alloc_ic_slot();
                self.emit(OpCode::GetPropertyIC(pc, ic), span.line);
            }
            Expr::OptionalGet { object, name, span } => {
                self.compile_expr(object)?;
                self.emit(OpCode::Dup, span.line);
                self.emit(OpCode::Null, span.line);
                self.emit(OpCode::Equal, span.line);
                let not_null_jump = self.emit_jump(OpCode::JumpIfFalse(0), span.line);
                self.emit(OpCode::Pop, span.line);
                let end_jump = self.emit_jump(OpCode::Jump(0), span.line);
                self.patch_jump(not_null_jump);
                self.emit(OpCode::Pop, span.line);
                let pc = self.add_string_const(name);
                self.emit(OpCode::GetProperty(pc), span.line);
                self.patch_jump(end_jump);
            }
            Expr::TryProp { expr, span } => {
                self.compile_expr(expr)?;
                self.emit(OpCode::UnwrapResult, span.line);
            }
            Expr::Is {
                expr,
                type_name,
                negated,
                span,
            } => {
                self.compile_expr(expr)?;
                let tc = self.add_string_const(type_name);
                self.emit(OpCode::IsType(tc), span.line);
                if *negated {
                    self.emit(OpCode::Not, span.line);
                }
            }
            Expr::Call { callee, args, span } => {
                if args.len() > u8::MAX as usize {
                    return Err(format!("On line {}: Too many arguments in call.", span.line));
                }
                if let Expr::Get { object, name, .. } = callee.as_ref() {
                    self.compile_expr(object)?;
                    for a in args {
                        self.compile_expr(&a.value)?;
                    }
                    let mc = self.add_string_const(name);
                    self.emit(OpCode::Invoke(mc, args.len() as u8), span.line);
                } else {
                    self.compile_expr(callee)?;
                    let ordered: Vec<Expr> = if let Expr::Ident(fn_name, _) = callee.as_ref() {
                        if args.iter().any(|a| a.name.is_some()) {
                            if let Some(pnames) = self.fn_param_names.get(fn_name).cloned() {
                                let mut slots = vec![Expr::Null(*span); pnames.len()];
                                for (idx, a) in args.iter().enumerate() {
                                    if let Some(ref aname) = a.name {
                                        if let Some(pos) = pnames.iter().position(|p| p == aname) {
                                            slots[pos] = a.value.clone();
                                        } else {
                                            return Err(format!(
                                                "On line {}: Function '{}' has no parameter named '{}'.",
                                                span.line, fn_name, aname
                                            ));
                                        }
                                    } else if idx < slots.len() {
                                        slots[idx] = a.value.clone();
                                    }
                                }
                                slots
                            } else {
                                args.iter().map(|a| a.value.clone()).collect()
                            }
                        } else {
                            args.iter().map(|a| a.value.clone()).collect()
                        }
                    } else {
                        args.iter().map(|a| a.value.clone()).collect()
                    };
                    let argc = ordered.len() as u8;
                    for a in &ordered {
                        self.compile_expr(a)?;
                    }
                    self.emit(OpCode::Call(argc), span.line);
                }
            }
            Expr::Make {
                class_name,
                args,
                span,
            } => {
                if args.len() > u8::MAX as usize {
                    return Err(format!("On line {}: Too many arguments in 'make'.", span.line));
                }
                self.emit_get_var(class_name, span.line);
                for a in args {
                    self.compile_expr(&a.value)?;
                }
                self.emit(OpCode::Make(args.len() as u8), span.line);
            }
            Expr::FnExpr {
                params, body, span, ..
            } => {
                self.compile_function("<anonymous>", params, body, FnKind::Function, span.line)?;
            }
            Expr::List { elements, span } => {
                for el in elements {
                    self.compile_expr(el)?;
                }
                self.emit(OpCode::BuildList(elements.len()), span.line);
            }
            Expr::Record { entries, span } => {
                for (k, v) in entries {
                    let kc = self.add_string_const(k);
                    self.emit(OpCode::Constant(kc), span.line);
                    self.compile_expr(v)?;
                }
                self.emit(OpCode::BuildRecord(entries.len()), span.line);
            }
            Expr::Index {
                object,
                index,
                span,
            } => {
                self.compile_expr(object)?;
                self.compile_expr(index)?;
                self.emit(OpCode::IndexGet, span.line);
            }
            Expr::Background { body, span } => {
                self.compile_function("<background>", &[], body, FnKind::Function, span.line)?;
                self.emit(OpCode::BackgroundTask, span.line);
            }
            Expr::BackgroundFn { func, span } => {
                self.compile_expr(func)?;
                self.emit(OpCode::BackgroundTask, span.line);
            }
            Expr::WaitFor { target, all, span } => {
                self.compile_expr(target)?;
                self.emit(OpCode::WaitFor(*all), span.line);
            }
            Expr::Match { value, arms, span } => {
                let line = span.line;
                self.begin_scope();
                self.declare_local("__match_res", false, line)?;
                self.emit(OpCode::Null, line);
                self.mark_initialized();
                let res_slot = self.current().locals.len() - 1;

                self.declare_local("__match_val", true, line)?;
                self.compile_expr(value)?;
                self.mark_initialized();

                let mut end_jumps = Vec::new();
                for (pattern, arm_expr) in arms {
                    match pattern {
                        MatchPattern::Wildcard => {
                            self.compile_expr(arm_expr)?;
                            self.emit(OpCode::SetLocal(res_slot), line);
                            self.emit(OpCode::Pop, line);
                            end_jumps.push(self.emit_jump(OpCode::Jump(0), line));
                        }
                        MatchPattern::Literal(lit) => {
                            self.emit_get_var("__match_val", line);
                            self.compile_expr(lit)?;
                            self.emit(OpCode::Equal, line);
                            let skip = self.emit_jump(OpCode::JumpIfFalse(0), line);
                            self.emit(OpCode::Pop, line);
                            self.compile_expr(arm_expr)?;
                            self.emit(OpCode::SetLocal(res_slot), line);
                            self.emit(OpCode::Pop, line);
                            end_jumps.push(self.emit_jump(OpCode::Jump(0), line));
                            self.patch_jump(skip);
                            self.emit(OpCode::Pop, line);
                        }
                        MatchPattern::Ok(b) => {
                            self.emit_get_var("__match_val", line);
                            let ok_c = self.add_string_const("ok");
                            self.emit(OpCode::GetProperty(ok_c), line);
                            let skip = self.emit_jump(OpCode::JumpIfFalse(0), line);
                            self.emit(OpCode::Pop, line);
                            self.begin_scope();
                            self.declare_local(b, true, line)?;
                            self.emit_get_var("__match_val", line);
                            let vc = self.add_string_const("value");
                            self.emit(OpCode::GetProperty(vc), line);
                            self.mark_initialized();
                            self.compile_expr(arm_expr)?;
                            self.emit(OpCode::SetLocal(res_slot), line);
                            self.emit(OpCode::Pop, line);
                            self.end_scope(line);
                            end_jumps.push(self.emit_jump(OpCode::Jump(0), line));
                            self.patch_jump(skip);
                            self.emit(OpCode::Pop, line);
                        }
                        MatchPattern::Err(b) => {
                            self.emit_get_var("__match_val", line);
                            let ok_c = self.add_string_const("ok");
                            self.emit(OpCode::GetProperty(ok_c), line);
                            self.emit(OpCode::Not, line);
                            let skip = self.emit_jump(OpCode::JumpIfFalse(0), line);
                            self.emit(OpCode::Pop, line);
                            self.begin_scope();
                            self.declare_local(b, true, line)?;
                            self.emit_get_var("__match_val", line);
                            let ec = self.add_string_const("error");
                            self.emit(OpCode::GetProperty(ec), line);
                            self.mark_initialized();
                            self.compile_expr(arm_expr)?;
                            self.emit(OpCode::SetLocal(res_slot), line);
                            self.emit(OpCode::Pop, line);
                            self.end_scope(line);
                            end_jumps.push(self.emit_jump(OpCode::Jump(0), line));
                            self.patch_jump(skip);
                            self.emit(OpCode::Pop, line);
                        }
                        MatchPattern::Binding(b) => {
                            self.begin_scope();
                            self.declare_local(b, true, line)?;
                            self.emit_get_var("__match_val", line);
                            self.mark_initialized();
                            self.compile_expr(arm_expr)?;
                            self.emit(OpCode::SetLocal(res_slot), line);
                            self.emit(OpCode::Pop, line);
                            self.end_scope(line);
                            end_jumps.push(self.emit_jump(OpCode::Jump(0), line));
                        }
                    }
                }
                for j in end_jumps {
                    self.patch_jump(j);
                }
                self.emit(OpCode::Pop, line);
                let cur = self.current();
                cur.locals.pop();
                cur.locals.pop();
                cur.scope_depth -= 1;
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                span,
            } => {
                let line = span.line;
                self.compile_expr(cond)?;
                let else_jump = self.emit_jump(OpCode::JumpIfFalse(0), line);
                self.emit(OpCode::Pop, line);
                self.compile_expr(then_expr)?;
                let end_jump = self.emit_jump(OpCode::Jump(0), line);
                self.patch_jump(else_jump);
                self.emit(OpCode::Pop, line);
                self.compile_expr(else_expr)?;
                self.patch_jump(end_jump);
            }
        }
        Ok(())
    }

    fn emit_const_fold(&mut self, val: ConstFold, line: usize) {
        match val {
            ConstFold::Int(i) => {
                let c = self.add_constant(ConstantValue::Int(i));
                self.emit(OpCode::Constant(c), line);
            }
            ConstFold::Float(f) => {
                let c = self.add_constant(ConstantValue::Float(f));
                self.emit(OpCode::Constant(c), line);
            }
            ConstFold::Bool(true) => {
                self.emit(OpCode::True, line);
            }
            ConstFold::Bool(false) => {
                self.emit(OpCode::False, line);
            }
            ConstFold::String(s) => {
                let c = self.add_constant(ConstantValue::String(s));
                self.emit(OpCode::Constant(c), line);
            }
        }
    }

    fn fold_const_expr(expr: &Expr) -> Option<ConstFold> {
        match expr {
            Expr::Int(i, _) => Some(ConstFold::Int(*i)),
            Expr::Float(f, _) => Some(ConstFold::Float(*f)),
            Expr::Bool(b, _) => Some(ConstFold::Bool(*b)),
            Expr::String(s, _) => Some(ConstFold::String(s.clone())),
            Expr::Unary { op, right, .. } => Self::fold_unary(*op, right),
            Expr::Binary { left, op, right, .. } => Self::fold_binary(left, *op, right),
            _ => None,
        }
    }

    fn fold_unary(op: UnaryOp, right: &Expr) -> Option<ConstFold> {
        let v = Self::fold_const_expr(right)?;
        match (op, v) {
            (UnaryOp::Neg, ConstFold::Int(i)) => i.checked_neg().map(ConstFold::Int),
            (UnaryOp::Neg, ConstFold::Float(f)) => Some(ConstFold::Float(-f)),
            (UnaryOp::Not, ConstFold::Bool(b)) => Some(ConstFold::Bool(!b)),
            _ => None,
        }
    }

    fn fold_binary(left: &Expr, op: BinaryOp, right: &Expr) -> Option<ConstFold> {
        let lv = Self::fold_const_expr(left)?;
        let rv = Self::fold_const_expr(right)?;
        match (lv, op, rv) {
            (ConstFold::Int(a), BinaryOp::Add, ConstFold::Int(b)) => a.checked_add(b).map(ConstFold::Int),
            (ConstFold::Int(a), BinaryOp::Sub, ConstFold::Int(b)) => a.checked_sub(b).map(ConstFold::Int),
            (ConstFold::Int(a), BinaryOp::Mul, ConstFold::Int(b)) => a.checked_mul(b).map(ConstFold::Int),
            (ConstFold::Int(a), BinaryOp::Div, ConstFold::Int(b)) if b != 0 => Some(ConstFold::Int(a / b)),
            (ConstFold::Int(a), BinaryOp::Mod, ConstFold::Int(b)) if b != 0 => Some(ConstFold::Int(a % b)),
            (ConstFold::Int(a), BinaryOp::Lt, ConstFold::Int(b)) => Some(ConstFold::Bool(a < b)),
            (ConstFold::Int(a), BinaryOp::Le, ConstFold::Int(b)) => Some(ConstFold::Bool(a <= b)),
            (ConstFold::Int(a), BinaryOp::Gt, ConstFold::Int(b)) => Some(ConstFold::Bool(a > b)),
            (ConstFold::Int(a), BinaryOp::Ge, ConstFold::Int(b)) => Some(ConstFold::Bool(a >= b)),
            (ConstFold::Int(a), BinaryOp::Eq, ConstFold::Int(b)) => Some(ConstFold::Bool(a == b)),
            (ConstFold::Int(a), BinaryOp::Neq, ConstFold::Int(b)) => Some(ConstFold::Bool(a != b)),
            (ConstFold::Float(a), BinaryOp::Add, ConstFold::Float(b)) => Some(ConstFold::Float(a + b)),
            (ConstFold::Float(a), BinaryOp::Sub, ConstFold::Float(b)) => Some(ConstFold::Float(a - b)),
            (ConstFold::Float(a), BinaryOp::Mul, ConstFold::Float(b)) => Some(ConstFold::Float(a * b)),
            (ConstFold::Float(a), BinaryOp::Div, ConstFold::Float(b)) if b != 0.0 => Some(ConstFold::Float(a / b)),
            (ConstFold::String(a), BinaryOp::Add, ConstFold::String(b)) => Some(ConstFold::String(a + &b)),
            (ConstFold::Bool(a), BinaryOp::And, ConstFold::Bool(b)) => Some(ConstFold::Bool(a && b)),
            (ConstFold::Bool(a), BinaryOp::Or, ConstFold::Bool(b)) => Some(ConstFold::Bool(a || b)),
            (ConstFold::Bool(a), BinaryOp::Eq, ConstFold::Bool(b)) => Some(ConstFold::Bool(a == b)),
            (ConstFold::Bool(a), BinaryOp::Neq, ConstFold::Bool(b)) => Some(ConstFold::Bool(a != b)),
            _ => None,
        }
    }
}

enum ConstFold {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
}
