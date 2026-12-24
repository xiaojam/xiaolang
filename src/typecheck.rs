use std::collections::{HashMap, HashSet};

use crate::ast::{
    AssignTarget, BinaryOp, Expr, MatchPattern, Stmt, TypeAnnotation, UnaryOp, Visibility,
};
use crate::token::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Ty {
    Any,
    Number,
    Decimal,
    YesNo,
    Text,
    Secret,
    List,
    Record,
    Null,
    Class(String),
    Nullable(Box<Ty>),
    Union(Vec<Ty>),
}

impl Ty {
    fn from_annotation(
        ann: &TypeAnnotation,
        generic_params: &HashSet<String>,
        span: Span,
    ) -> Result<Self, String> {
        Self::from_annotation_with_aliases(ann, generic_params, &HashMap::new(), span)
    }

    fn from_annotation_with_aliases(
        ann: &TypeAnnotation,
        generic_params: &HashSet<String>,
        aliases: &HashMap<String, Ty>,
        span: Span,
    ) -> Result<Self, String> {
        if generic_params.contains(&ann.name) {
            return Ok(Ty::Any);
        }
        if ann.name == "anyOf" {
            let mut members = Vec::with_capacity(ann.type_args.len());
            for ta in &ann.type_args {
                members.push(Self::from_annotation_with_aliases(ta, generic_params, aliases, span)?);
            }
            let u = Ty::Union(members);
            return if ann.nullable {
                Ok(Ty::Nullable(Box::new(u)))
            } else {
                Ok(u)
            };
        }
        if let Some(aliased) = aliases.get(&ann.name) {
            return if ann.nullable {
                Ok(Ty::Nullable(Box::new(aliased.clone())))
            } else {
                Ok(aliased.clone())
            };
        }
        let base = match ann.name.as_str() {
            "number" => Ty::Number,
            "decimal" => Ty::Decimal,
            "yesno" => Ty::YesNo,
            "text" => Ty::Text,
            "secret" => Ty::Secret,
            "list" | "List" => Ty::List,
            "record" | "Record" => Ty::Record,
            "any" | "Result" => Ty::Any,
            "int" => {
                return Err(format!(
                    "On line {} (column {}): Xiaolang uses 'number' instead of 'int' (example: set age: number = 25).",
                    span.line, span.col
                ))
            }
            "float" => {
                return Err(format!(
                    "On line {} (column {}): Xiaolang uses 'decimal' instead of 'float' (example: set price: decimal = 9.99).",
                    span.line, span.col
                ))
            }
            "bool" | "boolean" => {
                return Err(format!(
                    "On line {} (column {}): Xiaolang uses 'yesno' instead of '{}' (example: set active: yesno = true).",
                    span.line, span.col, ann.name
                ))
            }
            "string" | "str" => {
                return Err(format!(
                    "On line {} (column {}): Xiaolang uses 'text' instead of '{}' (example: set name: text = \"Budi\").",
                    span.line, span.col, ann.name
                ))
            }
            "map" | "dict" => {
                return Err(format!(
                    "On line {} (column {}): Xiaolang uses 'record' instead of '{}' (example: set user: record = {{ name: \"Budi\" }}).",
                    span.line, span.col, ann.name
                ))
            }
            other => Ty::Class(other.to_string()),
        };
        if ann.nullable {
            Ok(Ty::Nullable(Box::new(base)))
        } else {
            Ok(base)
        }
    }

    fn is_assignable_from(&self, src: &Ty) -> bool {
        if *self == Ty::Any || *src == Ty::Any {
            return true;
        }
        match (self, src) {
            (Ty::Union(opts), other) => opts.iter().any(|o| o.is_assignable_from(other)),
            (other, Ty::Union(opts)) => opts.iter().any(|o| other.is_assignable_from(o)),
            (Ty::Nullable(_), Ty::Null) => true,
            (Ty::Nullable(inner), other) => inner.is_assignable_from(other),
            (Ty::Decimal, Ty::Number) => true,
            (Ty::Secret, Ty::Text) => true,
            (a, b) => a == b,
        }
    }

    fn display(&self) -> String {
        match self {
            Ty::Any => "any".to_string(),
            Ty::Number => "number".to_string(),
            Ty::Decimal => "decimal".to_string(),
            Ty::YesNo => "yesno".to_string(),
            Ty::Text => "text".to_string(),
            Ty::Secret => "secret".to_string(),
            Ty::List => "list".to_string(),
            Ty::Record => "record".to_string(),
            Ty::Null => "null".to_string(),
            Ty::Class(c) => c.clone(),
            Ty::Nullable(inner) => format!("{}?", inner.display()),
            Ty::Union(opts) => {
                let parts: Vec<String> = opts.iter().map(|t| t.display()).collect();
                format!("anyOf({})", parts.join(", "))
            }
        }
    }
}

#[derive(Debug, Clone)]
struct VarInfo {
    ty: Ty,
    is_const: bool,
}

#[derive(Debug, Clone)]
struct FnSig {
    min_params: usize,
    params: Vec<Ty>,
    is_variadic: bool,
    ret: Ty,
}

pub struct TypeChecker {
    scopes: Vec<HashMap<String, VarInfo>>,
    functions: HashMap<String, Vec<FnSig>>,
    aliases: HashMap<String, Ty>,
    interfaces: HashMap<String, Vec<(String, usize)>>,
    enums: HashMap<String, HashSet<String>>,
    abstract_classes: HashSet<String>,
    class_methods: HashMap<String, HashMap<String, usize>>,
    class_parents: HashMap<String, Option<String>>,
    class_privates: HashMap<String, HashSet<String>>,
    class_protected: HashMap<String, HashSet<String>>,
    class_fixed_fields: HashMap<String, HashSet<String>>,
    generic_scopes: Vec<HashSet<String>>,
    current_class: Option<String>,
    in_initializer: bool,
    return_stack: Vec<Ty>,
}

impl TypeChecker {
    pub fn check(stmts: &[Stmt]) -> Result<(), String> {
        let mut tc = Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            aliases: HashMap::new(),
            interfaces: HashMap::new(),
            enums: HashMap::new(),
            abstract_classes: HashSet::new(),
            class_methods: HashMap::new(),
            class_parents: HashMap::new(),
            class_privates: HashMap::new(),
            class_protected: HashMap::new(),
            class_fixed_fields: HashMap::new(),
            generic_scopes: vec![HashSet::new()],
            current_class: None,
            in_initializer: false,
            return_stack: Vec::new(),
        };
        tc.seed_builtins();
        for s in stmts {
            tc.check_stmt(s)?;
        }
        Ok(())
    }

    fn seed_builtins(&mut self) {
        let builtins = [
            "server", "database", "mongo", "cache", "storage", "messages", "cron", "web",
            "settings", "log", "security", "assert", "fs", "time", "math", "strings", "pattern",
            "report", "job", "mail", "notify", "uuid",
            "date", "dateTime", "zonedDateTime", "instant", "year", "yearMonth", "monthDay",
            "bigDecimal", "encode", "hash", "file", "path",
            "nosql", "migrate", "resources", "template", "i18n", "features", "workflow",
            "map", "orderedMap", "set", "queue", "stack", "priorityQueue", "channel", "plugin",
        ];
        for b in builtins {
            self.scopes[0].insert(
                b.to_string(),
                VarInfo {
                    ty: Ty::Any,
                    is_const: true,
                },
            );
        }

        let mut add_fn = |name: &str, min_params: usize, params: Vec<Ty>, ret: Ty| {
            self.functions
                .entry(name.to_string())
                .or_default()
                .push(FnSig {
                    min_params,
                    params,
                    is_variadic: false,
                    ret,
                });
        };
        add_fn("length", 1, vec![Ty::Any], Ty::Number);
        add_fn("push", 2, vec![Ty::List, Ty::Any], Ty::Number);
        add_fn("pop", 1, vec![Ty::List], Ty::Any);
        add_fn("toText", 1, vec![Ty::Any], Ty::Text);
        add_fn("secret", 1, vec![Ty::Any], Ty::Secret);
        add_fn("toNumber", 1, vec![Ty::Any], Ty::Number);
        add_fn("toDecimal", 1, vec![Ty::Any], Ty::Decimal);
        add_fn("toYesNo", 1, vec![Ty::Any], Ty::YesNo);
        add_fn("typeOf", 1, vec![Ty::Any], Ty::Text);
        add_fn("isEmpty", 1, vec![Ty::Any], Ty::YesNo);
        add_fn("range", 1, vec![Ty::Number, Ty::Number], Ty::List);
        add_fn("paginate", 3, vec![Ty::List, Ty::Number, Ty::Number], Ty::Record);
        add_fn("parsePageParams", 1, vec![Ty::Record], Ty::Record);
        add_fn("input", 0, vec![Ty::Any], Ty::Text);
        add_fn("toJson", 1, vec![Ty::Any, Ty::Number], Ty::Record);
        add_fn("fromJson", 1, vec![Ty::Text], Ty::Any);
        add_fn("textResponse", 1, vec![Ty::Any, Ty::Number], Ty::Record);
        add_fn("validate", 2, vec![Ty::Record, Ty::Record], Ty::Record);
        add_fn("Ok", 1, vec![Ty::Any], Ty::Any);
        add_fn("Err", 1, vec![Ty::Any], Ty::Any);
        add_fn("chan", 0, vec![], Ty::Any);
        add_fn("test", 2, vec![Ty::Text, Ty::Any], Ty::Any);
    }

    fn current_generics(&self) -> HashSet<String> {
        let mut all = HashSet::new();
        for g in &self.generic_scopes {
            all.extend(g.iter().cloned());
        }
        all
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn define_var(&mut self, name: &str, ty: Ty, is_const: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), VarInfo { ty, is_const });
        }
    }

    fn lookup_var(&self, name: &str) -> Option<&VarInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return Some(info);
            }
        }
        None
    }

    fn is_subclass_of(&self, sub: Option<&str>, target: &str) -> bool {
        let mut cur = sub.map(|s| s.to_string());
        while let Some(c) = cur {
            if c == target {
                return true;
            }
            cur = self.class_parents.get(&c).and_then(|p| p.clone());
        }
        false
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::VarDecl {
                name,
                is_const,
                type_ann,
                initializer,
                span,
            } => {
                let g = self.current_generics();
                let init_ty = match initializer {
                    Some(e) => self.check_expr(e)?,
                    None => Ty::Null,
                };
                let declared_ty = match type_ann {
                    Some(ann) => {
                        let t = Ty::from_annotation_with_aliases(ann, &g, &self.aliases, *span)?;
                        if initializer.is_some() && !t.is_assignable_from(&init_ty) {
                            return Err(format!(
                                "On line {} (column {}): '{}' is typed as '{}', so it cannot hold a '{}' value.",
                                span.line, span.col, name, t.display(), init_ty.display()
                            ));
                        }
                        t
                    }
                    None => {
                        if init_ty == Ty::Null {
                            Ty::Any
                        } else {
                            init_ty
                        }
                    }
                };
                self.define_var(name, declared_ty, *is_const);
            }
            Stmt::DestructureRecord {
                names,
                is_const,
                initializer,
                ..
            } => {
                self.check_expr(initializer)?;
                for n in names {
                    self.define_var(n, Ty::Any, *is_const);
                }
            }
            Stmt::DestructureList {
                names,
                is_const,
                initializer,
                ..
            } => {
                self.check_expr(initializer)?;
                for n in names {
                    self.define_var(n, Ty::Any, *is_const);
                }
            }
            Stmt::InterfaceDecl { name, methods, .. } => {
                let sigs: Vec<(String, usize)> = methods
                    .iter()
                    .map(|m| (m.name.clone(), m.params.len()))
                    .collect();
                self.interfaces.insert(name.clone(), sigs);
                self.define_var(name, Ty::Any, true);
            }
            Stmt::Enum { name, variants, .. } => {
                let set: HashSet<String> = variants.iter().cloned().collect();
                self.enums.insert(name.clone(), set);
                self.define_var(name, Ty::Class(name.clone()), true);
            }
            Stmt::ClassDecl {
                is_abstract,
                name,
                type_params,
                superclass,
                implements,
                fields,
                methods,
                span,
                ..
            } => {
                if *is_abstract {
                    self.abstract_classes.insert(name.clone());
                }
                self.define_var(name, Ty::Class(name.clone()), true);
                self.generic_scopes.push(type_params.iter().cloned().collect());
                let g = self.current_generics();

                let mut method_map = HashMap::new();
                let mut parent_methods = HashSet::new();
                let mut privates = HashSet::new();
                let mut protecteds = HashSet::new();
                let mut fixed_fields = HashSet::new();

                if let Some(sup) = superclass {
                    if let Some(sup_methods) = self.class_methods.get(sup) {
                        for (k, v) in sup_methods {
                            method_map.insert(k.clone(), *v);
                            parent_methods.insert(k.clone());
                        }
                    }
                    if let Some(sup_prot) = self.class_protected.get(sup) {
                        for p in sup_prot {
                            protecteds.insert(p.clone());
                        }
                    }
                }

                for (vis, _is_shared, is_fixed, fname, fann, fdef) in fields {
                    if *vis == Visibility::Private {
                        privates.insert(fname.clone());
                    } else if *vis == Visibility::Protected {
                        protecteds.insert(fname.clone());
                    }
                    if *is_fixed {
                        fixed_fields.insert(fname.clone());
                    }
                    if let Some(ann) = fann {
                        let _ = Ty::from_annotation(ann, &g, *span)?;
                    }
                    if let Some(def) = fdef {
                        self.check_expr(def)?;
                    }
                }

                for iface_name in implements {
                    if let Some(req) = self.interfaces.get(iface_name) {
                        for (mname, _) in req {
                            parent_methods.insert(mname.clone());
                        }
                    }
                }

                for (vis, _is_shared, is_override, m) in methods {
                    if *is_override && !parent_methods.contains(&m.name) {
                        return Err(format!(
                            "On line {}: Method '{}' in class '{}' is marked 'override', but no parent class or interface defines '{}'.",
                            m.span.line, m.name, name, m.name
                        ));
                    }
                    if *vis == Visibility::Private {
                        privates.insert(m.name.clone());
                    } else if *vis == Visibility::Protected {
                        protecteds.insert(m.name.clone());
                    }
                    method_map.insert(m.name.clone(), m.params.len());
                }

                for iface_name in implements {
                    let req_methods = self.interfaces.get(iface_name).cloned().ok_or_else(|| {
                        format!(
                            "On line {} (column {}): I could not find an interface named '{}'.",
                            span.line, span.col, iface_name
                        )
                    })?;
                    for (mname, arity) in req_methods {
                        match method_map.get(&mname) {
                            Some(actual) if *actual == arity => {}
                            Some(actual) => {
                                return Err(format!(
                                    "On line {} (column {}): Class '{}' implements '{}', so method '{}' needs {} inputs (found {}).",
                                    span.line, span.col, name, iface_name, mname, arity, actual
                                ));
                            }
                            None => {
                                return Err(format!(
                                    "On line {} (column {}): Class '{}' implements '{}', so it must define function '{}'.",
                                    span.line, span.col, name, iface_name, mname
                                ));
                            }
                        }
                    }
                }

                self.class_methods.insert(name.clone(), method_map);
                self.class_parents.insert(name.clone(), superclass.clone());
                self.class_privates.insert(name.clone(), privates);
                self.class_protected.insert(name.clone(), protecteds);
                self.class_fixed_fields.insert(name.clone(), fixed_fields);

                let prev_class = self.current_class.take();
                self.current_class = Some(name.clone());
                for (_, _, _, m) in methods {
                    let prev_init = self.in_initializer;
                    self.in_initializer = m.name == "init";
                    self.check_fn(m)?;
                    self.in_initializer = prev_init;
                }
                self.current_class = prev_class;
                self.generic_scopes.pop();
            }
            Stmt::FnDecl(f) => {
                self.check_fn(f)?;
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.check_expr(cond)?;
                self.push_scope();
                for s in then_branch {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
                if let Some(eb) = else_branch {
                    self.push_scope();
                    for s in eb {
                        self.check_stmt(s)?;
                    }
                    self.pop_scope();
                }
            }
            Stmt::While { cond, body, .. } => {
                self.check_expr(cond)?;
                self.push_scope();
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
            }
            Stmt::For {
                init,
                cond,
                incr,
                body,
                ..
            } => {
                self.push_scope();
                if let Some(i) = init {
                    self.check_stmt(i)?;
                }
                if let Some(c) = cond {
                    self.check_expr(c)?;
                }
                if let Some(inc) = incr {
                    self.check_expr(inc)?;
                }
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
            }
            Stmt::ForIn {
                var_name,
                iterable,
                body,
                ..
            } => {
                self.check_expr(iterable)?;
                self.push_scope();
                self.define_var(var_name, Ty::Any, false);
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
            }
            Stmt::ForRange {
                var_name,
                start,
                end,
                body,
                ..
            } => {
                self.check_expr(start)?;
                self.check_expr(end)?;
                self.push_scope();
                self.define_var(var_name, Ty::Number, false);
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
            }
            Stmt::Repeat { count, body, .. } => {
                self.check_expr(count)?;
                self.push_scope();
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
            }
            Stmt::Break(_) | Stmt::Continue(_) => {}
            Stmt::Match { value, arms, span } => {
                let val_ty = self.check_expr(value)?;
                let mut has_wildcard = false;
                let mut covered_variants: HashSet<String> = HashSet::new();
                for arm in arms {
                    self.push_scope();
                    match &arm.pattern {
                        MatchPattern::Ok(b) | MatchPattern::Err(b) => {
                            self.define_var(b, Ty::Any, false);
                        }
                        MatchPattern::Binding(b) => {
                            self.define_var(b, val_ty.clone(), false);
                            if arm.guard.is_none() {
                                has_wildcard = true;
                            }
                        }
                        MatchPattern::Literal(e) => {
                            self.check_expr(e)?;
                            if let Expr::Get { name, .. } = e {
                                covered_variants.insert(name.clone());
                            }
                        }
                        MatchPattern::Wildcard => {
                            if arm.guard.is_none() {
                                has_wildcard = true;
                            }
                        }
                    }
                    if let Some(g) = &arm.guard {
                        self.check_expr(g)?;
                    }
                    for s in &arm.body {
                        self.check_stmt(s)?;
                    }
                    self.pop_scope();
                }
                if !has_wildcard {
                    if let Ty::Class(enum_name) = val_ty {
                        if let Some(all_variants) = self.enums.get(&enum_name) {
                            let mut missing: Vec<String> = all_variants
                                .difference(&covered_variants)
                                .cloned()
                                .collect();
                            if !missing.is_empty() {
                                missing.sort();
                                return Err(format!(
                                    "On line {}: match on enum '{}' is not exhaustive. Missing variants: {}. Add them or add an 'else => ...' branch.",
                                    span.line,
                                    enum_name,
                                    missing.join(", ")
                                ));
                            }
                        }
                    }
                }
            }
            Stmt::Return { value, span } => {
                let actual = match value {
                    Some(v) => self.check_expr(v)?,
                    None => Ty::Null,
                };
                if let Some(expected) = self.return_stack.last() {
                    if *expected != Ty::Any && !expected.is_assignable_from(&actual) {
                        return Err(format!(
                            "On line {} (column {}): This function promises to return '{}', but returned '{}'.",
                            span.line, span.col, expected.display(), actual.display()
                        ));
                    }
                }
            }
            Stmt::Show { value, .. } | Stmt::Throw { value, .. } | Stmt::ExprStmt { expr: value, .. } => {
                self.check_expr(value)?;
            }
            Stmt::TryCatch {
                try_body,
                catches,
                finally_body,
                ..
            } => {
                self.push_scope();
                for s in try_body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
                for c in catches {
                    self.push_scope();
                    self.define_var(&c.var_name, Ty::Record, false);
                    for s in &c.body {
                        self.check_stmt(s)?;
                    }
                    self.pop_scope();
                }
                if !finally_body.is_empty() {
                    self.push_scope();
                    for s in finally_body {
                        self.check_stmt(s)?;
                    }
                    self.pop_scope();
                }
            }
            Stmt::Import { names, .. } => {
                for n in names {
                    self.define_var(n, Ty::Any, true);
                }
            }
            Stmt::Export { stmt, .. } => {
                self.check_stmt(stmt)?;
            }
            Stmt::Spawn { body, .. } | Stmt::Block { stmts: body, .. } => {
                self.push_scope();
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
            }
            Stmt::Sleep { duration, .. } => {
                self.check_expr(duration)?;
            }
            Stmt::MapperDecl { name, .. } => {
                self.define_var(name, Ty::Any, true);
            }
            Stmt::RepositoryDecl { name, methods, .. } => {
                self.define_var(name, Ty::Any, true);
                for m in methods {
                    self.push_scope();
                    for p in &m.params {
                        self.define_var(&p.name, Ty::Any, false);
                    }
                    for s in &m.body {
                        self.check_stmt(s)?;
                    }
                    self.pop_scope();
                }
            }
            Stmt::Cleanup { body, .. } => {
                self.push_scope();
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
            }
            Stmt::TypeAlias { name, target, span } => {
                let g = self.current_generics();
                let ty = Ty::from_annotation_with_aliases(target, &g, &self.aliases, *span)?;
                self.aliases.insert(name.clone(), ty);
            }
            Stmt::Extend { methods, .. } => {
                for m in methods {
                    self.push_scope();
                    self.define_var("this", Ty::Any, true);
                    for p in &m.params {
                        self.define_var(&p.name, Ty::Any, false);
                    }
                    for s in &m.body {
                        self.check_stmt(s)?;
                    }
                    self.pop_scope();
                }
            }
        }
        Ok(())
    }

    fn check_fn(&mut self, f: &crate::ast::FnDecl) -> Result<(), String> {
        self.generic_scopes.push(f.type_params.iter().cloned().collect());
        let g = self.current_generics();
        let mut param_tys = Vec::with_capacity(f.params.len());
        let mut min_params = 0;
        let mut is_variadic = false;
        for (idx, p) in f.params.iter().enumerate() {
            if p.is_variadic {
                if idx + 1 != f.params.len() {
                    return Err(format!(
                        "On line {}: 'many {}' must be the last parameter in function '{}'.",
                        f.span.line, p.name, f.name
                    ));
                }
                is_variadic = true;
            } else if p.default_value.is_none() {
                min_params += 1;
            }
            let ty = match &p.type_ann {
                Some(ann) => {
                    if p.is_variadic {
                        Ty::List
                    } else {
                        Ty::from_annotation_with_aliases(ann, &g, &self.aliases, f.span)?
                    }
                }
                None => {
                    if p.is_variadic {
                        Ty::List
                    } else {
                        Ty::Any
                    }
                }
            };
            param_tys.push(ty);
        }
        let ret_ty = match &f.return_type {
            Some(ann) => Ty::from_annotation_with_aliases(ann, &g, &self.aliases, f.span)?,
            None => Ty::Any,
        };
        if self.current_class.is_none() {
            let has_param_bindings = f.params.iter().any(|p| !p.decorators.is_empty());
            let sig = if has_param_bindings {
                FnSig {
                    min_params: 1,
                    params: vec![Ty::Record],
                    is_variadic: false,
                    ret: ret_ty.clone(),
                }
            } else {
                FnSig {
                    min_params,
                    params: param_tys.clone(),
                    is_variadic,
                    ret: ret_ty.clone(),
                }
            };
            self.functions
                .entry(f.name.clone())
                .or_default()
                .push(sig);
            self.define_var(&f.name, Ty::Any, true);
        }

        self.push_scope();
        for (p, ty) in f.params.iter().zip(param_tys.into_iter()) {
            self.define_var(&p.name, ty, false);
        }
        self.return_stack.push(ret_ty);
        for s in &f.body {
            self.check_stmt(s)?;
        }
        self.return_stack.pop();
        self.pop_scope();
        self.generic_scopes.pop();
        Ok(())
    }

    fn check_expr(&mut self, expr: &Expr) -> Result<Ty, String> {
        match expr {
            Expr::Int(_, _) => Ok(Ty::Number),
            Expr::Float(_, _) => Ok(Ty::Decimal),
            Expr::Bool(_, _) => Ok(Ty::YesNo),
            Expr::String(_, _) => Ok(Ty::Text),
            Expr::Null(_) => Ok(Ty::Null),
            Expr::This(_) => Ok(self
                .current_class
                .as_ref()
                .map(|c| Ty::Class(c.clone()))
                .unwrap_or(Ty::Any)),
            Expr::Super(_, _) => Ok(Ty::Any),
            Expr::Ident(name, _) => Ok(self
                .lookup_var(name)
                .map(|v| v.ty.clone())
                .unwrap_or(Ty::Any)),
            Expr::Unary { op, right, .. } => {
                let r = self.check_expr(right)?;
                match op {
                    UnaryOp::Not => Ok(Ty::YesNo),
                    UnaryOp::Neg => Ok(r),
                }
            }
            Expr::Binary {
                left, op, right, ..
            } => {
                let l = self.check_expr(left)?;
                let r = self.check_expr(right)?;
                match op {
                    BinaryOp::Eq
                    | BinaryOp::Neq
                    | BinaryOp::Lt
                    | BinaryOp::Le
                    | BinaryOp::Gt
                    | BinaryOp::Ge
                    | BinaryOp::And
                    | BinaryOp::Or
                    | BinaryOp::In => Ok(Ty::YesNo),
                    BinaryOp::NullishCoalesce => match l {
                        Ty::Nullable(_) | Ty::Null => Ok(r),
                        _ => Ok(l),
                    },
                    BinaryOp::Add => {
                        if l == Ty::Text || r == Ty::Text {
                            Ok(Ty::Text)
                        } else if l == Ty::Decimal || r == Ty::Decimal {
                            Ok(Ty::Decimal)
                        } else if l == Ty::Number && r == Ty::Number {
                            Ok(Ty::Number)
                        } else {
                            Ok(Ty::Any)
                        }
                    }
                    BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div => {
                        if l == Ty::Decimal || r == Ty::Decimal {
                            Ok(Ty::Decimal)
                        } else if l == Ty::Number && r == Ty::Number {
                            Ok(Ty::Number)
                        } else {
                            Ok(Ty::Any)
                        }
                    }
                    BinaryOp::Mod => Ok(Ty::Number),
                }
            }
            Expr::Assign {
                target,
                value,
                span,
            } => {
                let val_ty = self.check_expr(value)?;
                if let AssignTarget::Var(name) = target {
                    if let Some(info) = self.lookup_var(name).cloned() {
                        if info.is_const {
                            return Err(format!(
                                "On line {} (column {}): '{}' was declared with 'fixed', so it cannot be changed. Use 'set' instead if you want to update it.",
                                span.line, span.col, name
                            ));
                        }
                        if !info.ty.is_assignable_from(&val_ty) {
                            return Err(format!(
                                "On line {} (column {}): '{}' expects '{}', so it cannot be assigned '{}'.",
                                span.line, span.col, name, info.ty.display(), val_ty.display()
                            ));
                        }
                    }
                }
                if let AssignTarget::Property(obj, prop) = target {
                    if matches!(obj.as_ref(), Expr::This(_)) && !self.in_initializer {
                        if let Some(ref cname) = self.current_class {
                            if self
                                .class_fixed_fields
                                .get(cname)
                                .map_or(false, |f| f.contains(prop))
                            {
                                return Err(format!(
                                    "On line {}: Field '{}' on class '{}' is 'fixed' and can only be set inside 'create(...)'.",
                                    span.line, prop, cname
                                ));
                            }
                        }
                    }
                }
                Ok(val_ty)
            }
            Expr::Call { callee, args, span } => {
                for a in args {
                    self.check_expr(&a.value)?;
                }
                if let Expr::Ident(fn_name, _) = callee.as_ref() {
                    if let Some(overloads) = self.functions.get(fn_name).cloned() {
                        let matched = overloads.iter().find(|sig| {
                            if sig.is_variadic {
                                args.len() >= sig.min_params
                            } else {
                                args.len() >= sig.min_params && args.len() <= sig.params.len()
                            }
                        });
                        if let Some(sig) = matched {
                            return Ok(sig.ret.clone());
                        }
                        let first = &overloads[0];
                        return Err(format!(
                            "On line {} (column {}): '{}' expects {} to {} input(s), but got {}.",
                            span.line,
                            span.col,
                            fn_name,
                            first.min_params,
                            first.params.len(),
                            args.len()
                        ));
                    }
                }
                self.check_expr(callee)?;
                Ok(Ty::Any)
            }
            Expr::Get { object, name, span } => {
                let obj_ty = self.check_expr(object)?;
                if let Ty::Class(cname) = obj_ty {
                    if let Some(variants) = self.enums.get(&cname) {
                        if !variants.contains(name) {
                            return Err(format!(
                                "On line {} (column {}): Enum '{}' does not have a choice named '{}'.",
                                span.line, span.col, cname, name
                            ));
                        }
                        return Ok(Ty::Class(cname));
                    }
                    if self.current_class.as_deref() != Some(cname.as_str()) {
                        if let Some(privs) = self.class_privates.get(&cname) {
                            if privs.contains(name) {
                                return Err(format!(
                                    "AccessError on line {}: '{}' is private inside class '{}'.",
                                    span.line, name, cname
                                ));
                            }
                        }
                        if let Some(prots) = self.class_protected.get(&cname) {
                            if prots.contains(name) && !self.is_subclass_of(self.current_class.as_deref(), &cname) {
                                return Err(format!(
                                    "AccessError on line {}: '{}' is protected on class '{}' (only '{}' and its subclasses can access it).",
                                    span.line, name, cname, cname
                                ));
                            }
                        }
                    }
                }
                Ok(Ty::Any)
            }
            Expr::OptionalGet { object, .. } | Expr::TryProp { expr: object, .. } => {
                self.check_expr(object)?;
                Ok(Ty::Any)
            }
            Expr::Is { expr, .. } => {
                self.check_expr(expr)?;
                Ok(Ty::YesNo)
            }
            Expr::Make {
                class_name,
                args,
                span,
            } => {
                if self.abstract_classes.contains(class_name) {
                    return Err(format!(
                        "On line {} (column {}): '{}' is an abstract class, so you cannot create it directly with 'make'.",
                        span.line, span.col, class_name
                    ));
                }
                for a in args {
                    self.check_expr(&a.value)?;
                }
                Ok(Ty::Class(class_name.clone()))
            }
            Expr::FnExpr { params, body, .. } => {
                self.push_scope();
                for p in params {
                    self.define_var(&p.name, Ty::Any, false);
                }
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
                Ok(Ty::Any)
            }
            Expr::List { elements, .. } => {
                for e in elements {
                    self.check_expr(e)?;
                }
                Ok(Ty::List)
            }
            Expr::Record { entries, .. } => {
                for (_, v) in entries {
                    self.check_expr(v)?;
                }
                Ok(Ty::Record)
            }
            Expr::Index { object, index, .. } => {
                self.check_expr(object)?;
                self.check_expr(index)?;
                Ok(Ty::Any)
            }
            Expr::Background { body, .. } => {
                self.push_scope();
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
                Ok(Ty::Any)
            }
            Expr::BackgroundFn { func, .. } => {
                self.check_expr(func)?;
                Ok(Ty::Any)
            }
            Expr::WaitFor { target, all, .. } => {
                self.check_expr(target)?;
                if *all {
                    Ok(Ty::List)
                } else {
                    Ok(Ty::Any)
                }
            }
            Expr::Match { value, arms, .. } => {
                self.check_expr(value)?;
                for (pat, expr) in arms {
                    self.push_scope();
                    match pat {
                        MatchPattern::Ok(b) | MatchPattern::Err(b) | MatchPattern::Binding(b) => {
                            self.define_var(b, Ty::Any, true);
                        }
                        MatchPattern::Literal(lit) => {
                            self.check_expr(lit)?;
                        }
                        MatchPattern::Wildcard => {}
                    }
                    self.check_expr(expr)?;
                    self.pop_scope();
                }
                Ok(Ty::Any)
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.check_expr(cond)?;
                let t = self.check_expr(then_expr)?;
                let _ = self.check_expr(else_expr)?;
                Ok(t)
            }
        }
    }
}
