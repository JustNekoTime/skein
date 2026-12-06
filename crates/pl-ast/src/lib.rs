//! Skein AST. For now this is a syntax tree without names or types:
//! exactly what recursive descent reconstructed.

use pl_lexer::{FloatSuffix, IntSuffix, Span};

#[derive(Debug, Clone, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

impl Ident {
    pub fn new(name: impl Into<String>, span: Span) -> Self {
        Self {
            name: name.into(),
            span,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Fn(FnDecl),
    Type(TypeDecl),
    Trait(TraitDecl),
    Impl(ImplDecl),
    Rel(RelDecl),
    Fact(FactDecl),
    Table(TableDecl),
    Mod(ModDecl),
    Use(UseDecl),
    UseGroup(Vec<UseDecl>),
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::Fn(item) => item.span,
            Item::Type(item) => item.span,
            Item::Trait(item) => item.span,
            Item::Impl(item) => item.span,
            Item::Rel(item) => item.span,
            Item::Fact(item) => item.span,
            Item::Table(item) => item.span,
            Item::Mod(item) => item.span,
            Item::Use(item) => item.span,
            Item::UseGroup(items) => items.first().map(|item| item.span).unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraitDecl {
    pub is_pub: bool,
    pub name: Ident,
    pub params: Vec<Ident>,
    pub methods: Vec<TraitMethodDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraitMethodDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    /// Body of a default method; `None` means the method is required in impl.
    pub body: Option<Block>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImplDecl {
    pub type_params: Vec<TypeParam>,
    pub trait_name: Ident,
    pub trait_args: Vec<TypeExpr>,
    pub methods: Vec<FnDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeParam {
    pub name: Ident,
    pub bounds: Vec<Ident>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub name: Ident,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDecl {
    pub attributes: Vec<Attribute>,
    pub is_pub: bool,
    pub is_async: bool,
    pub name: Ident,
    pub lifetimes: Vec<String>,
    pub type_params: Vec<TypeParam>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: Ident,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeDecl {
    pub attributes: Vec<Attribute>,
    pub is_pub: bool,
    pub is_linear: bool,
    pub name: Ident,
    pub params: Vec<Ident>,
    pub value: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModDecl {
    pub is_pub: bool,
    pub name: Ident,
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UseDecl {
    pub path: Vec<Ident>,
    pub glob: bool,
    pub alias: Option<Ident>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelDecl {
    pub is_pub: bool,
    pub name: Ident,
    pub params: Vec<LogicParam>,
    pub clauses: Vec<LogicGoal>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogicParam {
    pub name: Option<Ident>,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FactDecl {
    pub name: Ident,
    pub args: Vec<LogicTerm>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableDecl {
    pub name: Ident,
    pub arity: usize,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LogicTerm {
    Var {
        name: String,
        /// `?name` is a variable included in the typed solution.
        query: bool,
        span: Span,
    },
    Atom {
        name: String,
        span: Span,
    },
    Int {
        value: i64,
        span: Span,
    },
    Float {
        value: f64,
        span: Span,
    },
    Str {
        value: String,
        span: Span,
    },
    Bool {
        value: bool,
        span: Span,
    },
    Unit {
        span: Span,
    },
    List {
        items: Vec<LogicTerm>,
        span: Span,
    },
    Record {
        fields: Vec<(Ident, LogicTerm)>,
        span: Span,
    },
}

impl LogicTerm {
    pub fn span(&self) -> Span {
        match self {
            LogicTerm::Var { span, .. }
            | LogicTerm::Atom { span, .. }
            | LogicTerm::Int { span, .. }
            | LogicTerm::Float { span, .. }
            | LogicTerm::Str { span, .. }
            | LogicTerm::Bool { span, .. }
            | LogicTerm::Unit { span }
            | LogicTerm::List { span, .. }
            | LogicTerm::Record { span, .. } => *span,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LogicGoal {
    Atom {
        name: String,
        args: Vec<LogicTerm>,
        span: Span,
    },
    And {
        goals: Vec<LogicGoal>,
        span: Span,
    },
    Or {
        goals: Vec<LogicGoal>,
        span: Span,
    },
    Not {
        goal: Box<LogicGoal>,
        span: Span,
    },
    Is {
        target: LogicTerm,
        expr: Box<Expr>,
        span: Span,
    },
    Cut {
        span: Span,
    },
    True {
        span: Span,
    },
}

impl LogicGoal {
    pub fn span(&self) -> Span {
        match self {
            LogicGoal::Atom { span, .. }
            | LogicGoal::And { span, .. }
            | LogicGoal::Or { span, .. }
            | LogicGoal::Not { span, .. }
            | LogicGoal::Is { span, .. }
            | LogicGoal::Cut { span }
            | LogicGoal::True { span } => *span,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    Named {
        path: Vec<Ident>,
        args: Vec<TypeExpr>,
        span: Span,
    },
    Ref {
        mutable: bool,
        lifetime: Option<String>,
        inner: Box<TypeExpr>,
        span: Span,
    },
    List {
        inner: Box<TypeExpr>,
        span: Span,
    },
    Record {
        fields: Vec<(Ident, TypeExpr)>,
        open: bool,
        tail: Option<Ident>,
        span: Span,
    },
    Tuple {
        items: Vec<TypeExpr>,
        span: Span,
    },
    Unit {
        span: Span,
    },
    Sum {
        variants: Vec<TypeExpr>,
        span: Span,
    },
    Function {
        params: Vec<TypeExpr>,
        ret: Box<TypeExpr>,
        span: Span,
    },
}

impl TypeExpr {
    pub fn span(&self) -> Span {
        match self {
            TypeExpr::Named { span, .. }
            | TypeExpr::Ref { span, .. }
            | TypeExpr::List { span, .. }
            | TypeExpr::Record { span, .. }
            | TypeExpr::Tuple { span, .. }
            | TypeExpr::Unit { span }
            | TypeExpr::Sum { span, .. }
            | TypeExpr::Function { span, .. } => *span,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let {
        mutable: bool,
        name: Ident,
        ty: Option<TypeExpr>,
        value: Expr,
        span: Span,
    },
    Assign {
        target: Expr,
        value: Expr,
        span: Span,
    },
    Expr(Expr),
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Break {
        span: Span,
    },
    Continue {
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    For {
        name: Ident,
        iterable: Expr,
        body: Block,
        span: Span,
    },
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::Let { span, .. }
            | Stmt::Assign { span, .. }
            | Stmt::Return { span, .. }
            | Stmt::Break { span }
            | Stmt::Continue { span }
            | Stmt::While { span, .. }
            | Stmt::For { span, .. } => *span,
            Stmt::Expr(expr) => expr.span(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int {
        value: i64,
        suffix: Option<IntSuffix>,
        span: Span,
    },
    Float {
        value: f64,
        suffix: Option<FloatSuffix>,
        span: Span,
    },
    Bool {
        value: bool,
        span: Span,
    },
    Str {
        value: String,
        span: Span,
    },
    Char {
        value: char,
        span: Span,
    },
    Bytes {
        value: Vec<u8>,
        span: Span,
    },
    Ident(Ident),
    Path {
        segments: Vec<Ident>,
        span: Span,
    },
    List {
        items: Vec<Expr>,
        span: Span,
    },
    Record {
        fields: Vec<(Ident, Expr)>,
        span: Span,
    },
    Tuple {
        items: Vec<Expr>,
        span: Span,
    },
    Unit {
        span: Span,
    },
    Unary {
        op: UnOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
    Pipeline {
        stages: Vec<Expr>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        span: Span,
    },
    Field {
        base: Box<Expr>,
        field: Ident,
        span: Span,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Lambda {
        params: Vec<Ident>,
        body: Box<Expr>,
        span: Span,
    },
    Ref {
        mutable: bool,
        expr: Box<Expr>,
        span: Span,
    },
    Question {
        expr: Box<Expr>,
        span: Span,
    },
    If {
        cond: Box<Expr>,
        then_block: Block,
        else_branch: Option<Box<Expr>>,
        span: Span,
    },
    Match {
        scrutinee: Box<Expr>,
        arms: Vec<MatchArm>,
        span: Span,
    },
    Block(Block),
    /// `(2 *)` fixes the left operand.
    SectionLeft {
        op: BinOp,
        lhs: Box<Expr>,
        span: Span,
    },
    /// `(* 2)` fixes the right operand.
    SectionRight {
        op: BinOp,
        rhs: Box<Expr>,
        span: Span,
    },
    /// `\word` is a word used as a value.
    Quote {
        name: Ident,
        span: Span,
    },
    Await {
        expr: Box<Expr>,
        span: Span,
    },
    Spawn {
        block: Block,
        span: Span,
    },
    Solve {
        goal: LogicGoal,
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Int { span, .. }
            | Expr::Float { span, .. }
            | Expr::Bool { span, .. }
            | Expr::Str { span, .. }
            | Expr::Char { span, .. }
            | Expr::Bytes { span, .. }
            | Expr::Path { span, .. }
            | Expr::List { span, .. }
            | Expr::Record { span, .. }
            | Expr::Tuple { span, .. }
            | Expr::Unit { span }
            | Expr::Unary { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Pipeline { span, .. }
            | Expr::Call { span, .. }
            | Expr::Field { span, .. }
            | Expr::Index { span, .. }
            | Expr::Lambda { span, .. }
            | Expr::Ref { span, .. }
            | Expr::Question { span, .. }
            | Expr::If { span, .. }
            | Expr::Match { span, .. }
            | Expr::SectionLeft { span, .. }
            | Expr::SectionRight { span, .. }
            | Expr::Quote { span, .. }
            | Expr::Await { span, .. }
            | Expr::Spawn { span, .. }
            | Expr::Solve { span, .. } => *span,
            Expr::Ident(ident) => ident.span,
            Expr::Block(block) => block.span,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    Wildcard {
        span: Span,
    },
    Ident(Ident),
    Literal {
        value: Literal,
        span: Span,
    },
    List {
        items: Vec<Pattern>,
        rest: Option<Box<Pattern>>,
        span: Span,
    },
    Tuple {
        items: Vec<Pattern>,
        span: Span,
    },
    Record {
        fields: Vec<(Ident, Option<Pattern>)>,
        span: Span,
    },
    Constructor {
        path: Vec<Ident>,
        args: Vec<Pattern>,
        span: Span,
    },
    Or {
        left: Box<Pattern>,
        right: Box<Pattern>,
        span: Span,
    },
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Wildcard { span }
            | Pattern::Literal { span, .. }
            | Pattern::List { span, .. }
            | Pattern::Tuple { span, .. }
            | Pattern::Record { span, .. }
            | Pattern::Constructor { span, .. }
            | Pattern::Or { span, .. } => *span,
            Pattern::Ident(ident) => ident.span,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Int(i64),
    Bool(bool),
    Str(String),
    Char(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    NotEq,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
    BitAnd,
    BitOr,
    Shl,
    Shr,
}

impl BinOp {
    pub fn as_str(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Eq => "==",
            BinOp::NotEq => "!=",
            BinOp::Lt => "<",
            BinOp::Gt => ">",
            BinOp::Le => "<=",
            BinOp::Ge => ">=",
            BinOp::And => "and",
            BinOp::Or => "or",
            BinOp::BitAnd => "&",
            BinOp::BitOr => "|",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    Deref,
}

impl UnOp {
    pub fn as_str(self) -> &'static str {
        match self {
            UnOp::Neg => "-",
            UnOp::Not => "not",
            UnOp::Deref => "*",
        }
    }
}
