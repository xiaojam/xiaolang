use crate::token::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
    Protected,
}

#[derive(Debug, Clone)]
pub struct TypeAnnotation {
    pub name: String,
    pub nullable: bool,
    pub type_args: Vec<TypeAnnotation>,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub is_variadic: bool,
    pub type_ann: Option<TypeAnnotation>,
    pub default_value: Option<Expr>,
    pub decorators: Vec<Decorator>,
}

#[derive(Debug, Clone)]
pub struct Decorator {
    pub name: String,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub name: String,
    pub type_params: Vec<String>,
    pub params: Vec<Param>,
    pub return_type: Option<TypeAnnotation>,
    pub body: Vec<Stmt>,
    pub decorators: Vec<Decorator>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct InterfaceMethodSig {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<TypeAnnotation>,
}

#[derive(Debug, Clone)]
pub enum MatchPattern {
    Ok(String),
    Err(String),
    Literal(Expr),
    Binding(String),
    Wildcard,
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: MatchPattern,
    pub guard: Option<Expr>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CatchClause {
    pub error_type: Option<String>,
    pub var_name: String,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    VarDecl {
        name: String,
        is_const: bool,
        type_ann: Option<TypeAnnotation>,
        initializer: Option<Expr>,
        span: Span,
    },
    DestructureRecord {
        names: Vec<String>,
        is_const: bool,
        initializer: Expr,
        span: Span,
    },
    DestructureList {
        names: Vec<String>,
        is_const: bool,
        initializer: Expr,
        span: Span,
    },
    InterfaceDecl {
        name: String,
        type_params: Vec<String>,
        methods: Vec<InterfaceMethodSig>,
        span: Span,
    },
    Enum {
        name: String,
        variants: Vec<String>,
        span: Span,
    },
    FnDecl(FnDecl),
    ClassDecl {
        is_abstract: bool,
        name: String,
        type_params: Vec<String>,
        superclass: Option<String>,
        implements: Vec<String>,
        fields: Vec<(Visibility, bool, bool, String, Option<TypeAnnotation>, Option<Expr>)>,
        methods: Vec<(Visibility, bool, bool, FnDecl)>,
        decorators: Vec<Decorator>,
        field_validations: Vec<(String, Vec<String>)>,
        entity_meta: Option<crate::object::EntityMeta>,
        json_meta: Option<crate::object::JsonClassMeta>,
        span: Span,
    },
    MapperDecl {
        name: String,
        source_type: String,
        target_type: String,
        mappings: Vec<(String, Expr)>,
        ignores: Vec<String>,
        span: Span,
    },
    RepositoryDecl {
        name: String,
        entity_name: String,
        methods: Vec<FnDecl>,
        span: Span,
    },
    Cleanup {
        body: Vec<Stmt>,
        span: Span,
    },
    TypeAlias {
        name: String,
        target: TypeAnnotation,
        span: Span,
    },
    Extend {
        target_type: String,
        methods: Vec<FnDecl>,
        span: Span,
    },
    If {
        cond: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Option<Vec<Stmt>>,
        span: Span,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    For {
        init: Option<Box<Stmt>>,
        cond: Option<Expr>,
        incr: Option<Expr>,
        body: Vec<Stmt>,
        span: Span,
    },
    ForIn {
        var_name: String,
        iterable: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    ForRange {
        var_name: String,
        start: Expr,
        end: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    Repeat {
        count: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    Break(Span),
    Continue(Span),
    Match {
        value: Expr,
        arms: Vec<MatchArm>,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Show {
        value: Expr,
        span: Span,
    },
    TryCatch {
        try_body: Vec<Stmt>,
        catches: Vec<CatchClause>,
        finally_body: Vec<Stmt>,
        span: Span,
    },
    Throw {
        value: Expr,
        span: Span,
    },
    Import {
        names: Vec<String>,
        path: String,
        span: Span,
    },
    Export {
        stmt: Box<Stmt>,
        span: Span,
    },
    Spawn {
        body: Vec<Stmt>,
        span: Span,
    },
    Sleep {
        duration: Expr,
        span: Span,
    },
    Block {
        stmts: Vec<Stmt>,
        span: Span,
    },
    ExprStmt {
        expr: Expr,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    In,
    NullishCoalesce,
}

#[derive(Debug, Clone)]
pub enum AssignTarget {
    Var(String),
    Property(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone)]
pub struct CallArg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Int(i64, Span),
    Float(f64, Span),
    Bool(bool, Span),
    String(String, Span),
    Null(Span),
    Ident(String, Span),
    This(Span),
    Super(String, Span),
    Unary {
        op: UnaryOp,
        right: Box<Expr>,
        span: Span,
    },
    Binary {
        left: Box<Expr>,
        op: BinaryOp,
        right: Box<Expr>,
        span: Span,
    },
    Assign {
        target: AssignTarget,
        value: Box<Expr>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<CallArg>,
        span: Span,
    },
    Get {
        object: Box<Expr>,
        name: String,
        span: Span,
    },
    OptionalGet {
        object: Box<Expr>,
        name: String,
        span: Span,
    },
    TryProp {
        expr: Box<Expr>,
        span: Span,
    },
    Is {
        expr: Box<Expr>,
        type_name: String,
        negated: bool,
        span: Span,
    },
    Make {
        class_name: String,
        args: Vec<CallArg>,
        span: Span,
    },
    FnExpr {
        params: Vec<Param>,
        return_type: Option<TypeAnnotation>,
        body: Vec<Stmt>,
        span: Span,
    },
    List {
        elements: Vec<Expr>,
        span: Span,
    },
    Record {
        entries: Vec<(String, Expr)>,
        span: Span,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Background {
        body: Vec<Stmt>,
        span: Span,
    },
    BackgroundFn {
        func: Box<Expr>,
        span: Span,
    },
    WaitFor {
        target: Box<Expr>,
        all: bool,
        span: Span,
    },
    Match {
        value: Box<Expr>,
        arms: Vec<(MatchPattern, Expr)>,
        span: Span,
    },
    Ternary {
        cond: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
        span: Span,
    },
}
