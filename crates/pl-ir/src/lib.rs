//! Core IR для нативного бэкенда.
//!
//! IR намеренно простой: виртуальные регистры, плоский список инструкций
//! и явные метки. Кодогенератор может хранить регистры в стековых слотах
//! и не заботиться о SSA-построении.

use std::collections::HashMap;
use std::fmt;

use pl_ast::{BinOp as AstBinOp, Block, Expr, Item, Program, Stmt, TypeExpr, UnOp};
use pl_lexer::Span;

/// Скалярный тип элемента списка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElemType {
    Int,
    Bool,
    Str,
}

impl ElemType {
    pub fn ty(self) -> Type {
        match self {
            ElemType::Int => Type::Int,
            ElemType::Bool => Type::Bool,
            ElemType::Str => Type::Str,
        }
    }

    pub fn name(self) -> String {
        self.ty().name()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecordId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordField {
    pub name: String,
    pub ty: ElemType,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordLayout {
    pub fields: Vec<RecordField>,
}

/// Тип значения в core IR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Int,
    Bool,
    Str,
    Unit,
    List(ElemType),
    Record(RecordId),
}

impl Type {
    pub fn name(self) -> String {
        match self {
            Type::Int => "Int".to_string(),
            Type::Bool => "Bool".to_string(),
            Type::Str => "Str".to_string(),
            Type::Unit => "()".to_string(),
            Type::List(elem) => format!("[{}]", elem.name()),
            Type::Record(id) => format!("record#{}", id.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Reg(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Label(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inst {
    ConstInt {
        dst: Reg,
        value: i64,
    },
    ConstBool {
        dst: Reg,
        value: bool,
    },
    ConstStr {
        dst: Reg,
        value: String,
    },
    Copy {
        dst: Reg,
        src: Reg,
    },
    Binary {
        dst: Reg,
        op: BinaryOp,
        lhs: Reg,
        rhs: Reg,
    },
    Unary {
        dst: Reg,
        op: UnaryOp,
        src: Reg,
    },
    StrConcat {
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
    },
    StrEq {
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
    },
    StrLen {
        dst: Reg,
        src: Reg,
    },
    ListMake {
        dst: Reg,
        elem: ElemType,
        elems: Vec<Reg>,
    },
    ListLen {
        dst: Reg,
        src: Reg,
    },
    ListIndex {
        dst: Reg,
        list: Reg,
        index: Reg,
        elem: ElemType,
    },
    ListConcat {
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
        elem: ElemType,
    },
    RecordMake {
        dst: Reg,
        record: RecordId,
        values: Vec<Reg>,
    },
    FieldLoad {
        dst: Reg,
        base: Reg,
        offset: u32,
        ty: ElemType,
    },
    Call {
        dst: Option<Reg>,
        function: String,
        args: Vec<Reg>,
    },
    /// Напечатать строку как есть (обычно уже с `\n`).
    PrintStr(String),
    /// Напечатать Int и перевод строки.
    PrintInt(Reg),
    /// Напечатать Str-значение и перевод строки.
    PrintStrValue(Reg),
    Label(Label),
    Jump(Label),
    BrIf {
        cond: Reg,
        then_label: Label,
        else_label: Label,
    },
    Return(Option<Reg>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    /// Регистры параметров занимают начало `regs`.
    pub params: Vec<Reg>,
    pub ret: Type,
    pub regs: Vec<Type>,
    pub body: Vec<Inst>,
}

impl Function {
    pub fn reg_type(&self, reg: Reg) -> Option<Type> {
        self.regs.get(reg.0 as usize).copied()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module {
    pub functions: Vec<Function>,
    pub records: Vec<RecordLayout>,
}

#[derive(Clone, Debug)]
pub struct LowerError {
    pub message: String,
    pub span: Span,
}

impl LowerError {
    fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LowerError {}

#[derive(Default)]
struct Layouts {
    records: Vec<RecordLayout>,
}

impl Layouts {
    fn intern_record(&mut self, mut fields: Vec<(String, ElemType)>) -> RecordId {
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some(index) = self.records.iter().position(|layout| {
            layout.fields.len() == fields.len()
                && layout
                    .fields
                    .iter()
                    .zip(fields.iter())
                    .all(|(field, (name, ty))| field.name == *name && field.ty == *ty)
        }) {
            return RecordId(index as u32);
        }
        let id = RecordId(self.records.len() as u32);
        self.records.push(RecordLayout {
            fields: fields
                .into_iter()
                .map(|(name, ty)| RecordField { name, ty })
                .collect(),
        });
        id
    }
}

#[derive(Clone, Debug)]
struct Signature {
    params: Vec<Type>,
    ret: Type,
}

#[derive(Clone, Copy, Debug)]
struct Value {
    ty: Type,
    reg: Option<Reg>,
}

impl Value {
    fn unit() -> Self {
        Self {
            ty: Type::Unit,
            reg: None,
        }
    }

    fn scalar(ty: Type, reg: Reg) -> Self {
        Self { ty, reg: Some(reg) }
    }
}

pub fn lower(program: &Program) -> Result<Module, LowerError> {
    let mut layouts = Layouts::default();
    let mut decls = Vec::new();
    for item in &program.items {
        if let Item::Fn(function) = item {
            decls.push(function);
        }
    }

    let mut signatures = HashMap::new();
    for function in &decls {
        let mut params = Vec::new();
        for param in &function.params {
            params.push(type_from_expr(&param.ty, &mut layouts)?);
        }
        let ret = match &function.ret {
            Some(ty) => type_from_expr(ty, &mut layouts)?,
            None => Type::Unit,
        };
        signatures.insert(function.name.name.clone(), Signature { params, ret });
    }

    if !signatures.contains_key("main") {
        return Err(LowerError::new(
            "для нативного бинарника нужна функция `main`",
            program.span,
        ));
    }

    let mut functions = Vec::new();
    for function in decls {
        functions.push(lower_function(function, &signatures, &mut layouts)?);
    }

    Ok(Module {
        functions,
        records: layouts.records,
    })
}

fn lower_function(
    decl: &pl_ast::FnDecl,
    signatures: &HashMap<String, Signature>,
    layouts: &mut Layouts,
) -> Result<Function, LowerError> {
    let signature = signatures
        .get(&decl.name.name)
        .cloned()
        .expect("signature collected");

    let mut lowerer = FunctionLowerer {
        signatures,
        layouts,
        function: Function {
            name: decl.name.name.clone(),
            params: Vec::new(),
            ret: signature.ret,
            regs: Vec::new(),
            body: Vec::new(),
        },
        locals: vec![HashMap::new()],
        loops: Vec::new(),
        next_label: 0,
    };

    for (param, ty) in decl.params.iter().zip(signature.params.iter()) {
        let reg = lowerer.alloc_reg(*ty);
        lowerer.function.params.push(reg);
        lowerer.locals[0].insert(param.name.name.clone(), Value::scalar(*ty, reg));
    }

    let value = lowerer.lower_block(&decl.body)?;
    let returns = match lowerer.function.ret {
        Type::Unit => None,
        ty => match value.reg {
            Some(reg) if value.ty == ty => Some(reg),
            _ => {
                let reg = lowerer.alloc_reg(ty);
                match ty {
                    Type::Int => lowerer.emit(Inst::ConstInt { dst: reg, value: 0 }),
                    Type::Bool => lowerer.emit(Inst::ConstBool {
                        dst: reg,
                        value: false,
                    }),
                    Type::Str => lowerer.emit(Inst::ConstStr {
                        dst: reg,
                        value: String::new(),
                    }),
                    Type::List(elem) => lowerer.emit(Inst::ListMake {
                        dst: reg,
                        elem,
                        elems: Vec::new(),
                    }),
                    Type::Record(_) => {
                        lowerer.emit(Inst::ConstInt { dst: reg, value: 0 });
                    }
                    Type::Unit => {}
                }
                Some(reg)
            }
        },
    };
    lowerer.emit(Inst::Return(returns));

    Ok(lowerer.function)
}

fn type_from_expr(ty: &TypeExpr, layouts: &mut Layouts) -> Result<Type, LowerError> {
    match ty {
        TypeExpr::Named { path, span, .. } => {
            let Some(name) = path.last() else {
                return Err(LowerError::new("пустой тип", *span));
            };
            let lower = name.name.to_ascii_lowercase();
            if is_integer_type(&lower) {
                Ok(Type::Int)
            } else if lower == "bool" {
                Ok(Type::Bool)
            } else if lower == "str" {
                Ok(Type::Str)
            } else if lower == "unit" {
                Ok(Type::Unit)
            } else {
                Err(LowerError::new(
                    format!(
                        "нативный бэкенд M4a пока не поддерживает тип `{}`",
                        name.name
                    ),
                    *span,
                ))
            }
        }
        TypeExpr::Unit { .. } => Ok(Type::Unit),
        TypeExpr::Tuple { items, .. } if items.is_empty() => Ok(Type::Unit),
        TypeExpr::List { inner, span } => {
            let elem = type_from_expr(inner, layouts)?;
            let elem = match elem {
                Type::Int => ElemType::Int,
                Type::Bool => ElemType::Bool,
                Type::Str => ElemType::Str,
                other => {
                    return Err(LowerError::new(
                        format!(
                            "нативный бэкенд M4b пока не поддерживает список из {}",
                            other.name()
                        ),
                        *span,
                    ));
                }
            };
            Ok(Type::List(elem))
        }
        TypeExpr::Record {
            fields, open, span, ..
        } => {
            if *open {
                return Err(LowerError::new(
                    "нативный бэкенд M4b пока не поддерживает открытые записи",
                    *span,
                ));
            }
            let mut layout = Vec::new();
            for (name, ty) in fields {
                let ty = type_from_expr(ty, layouts)?;
                let elem = match ty {
                    Type::Int => ElemType::Int,
                    Type::Bool => ElemType::Bool,
                    Type::Str => ElemType::Str,
                    other => {
                        return Err(LowerError::new(
                            format!("поле записи типа {} пока не поддерживается", other.name()),
                            name.span,
                        ));
                    }
                };
                layout.push((name.name.clone(), elem));
            }
            let id = layouts.intern_record(layout);
            Ok(Type::Record(id))
        }
        other => Err(LowerError::new(
            "нативный бэкенд M4b пока поддерживает только Int, Bool, Str и ()",
            other.span(),
        )),
    }
}

fn is_integer_type(name: &str) -> bool {
    matches!(
        name,
        "int"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "isize"
            | "usize"
    )
}

struct FunctionLowerer<'a> {
    signatures: &'a HashMap<String, Signature>,
    layouts: &'a mut Layouts,
    function: Function,
    locals: Vec<HashMap<String, Value>>,
    loops: Vec<(Label, Label)>,
    next_label: u32,
}

impl<'a> FunctionLowerer<'a> {
    fn alloc_reg(&mut self, ty: Type) -> Reg {
        let reg = Reg(self.function.regs.len() as u32);
        self.function.regs.push(ty);
        reg
    }

    fn emit(&mut self, inst: Inst) {
        self.function.body.push(inst);
    }

    fn fresh_label(&mut self) -> Label {
        let label = Label(self.next_label);
        self.next_label += 1;
        label
    }

    fn lookup(&self, name: &str, span: Span) -> Result<Value, LowerError> {
        for scope in self.locals.iter().rev() {
            if let Some(value) = scope.get(name) {
                return Ok(*value);
            }
        }
        Err(LowerError::new(
            format!("нативный бэкенд: неизвестное имя `{name}`"),
            span,
        ))
    }

    fn define(&mut self, name: String, value: Value) {
        self.locals
            .last_mut()
            .expect("local scope")
            .insert(name, value);
    }

    fn lower_block(&mut self, block: &Block) -> Result<Value, LowerError> {
        self.locals.push(HashMap::new());
        let mut result = Value::unit();
        for stmt in &block.stmts {
            result = self.lower_stmt(stmt)?;
        }
        self.locals.pop();
        Ok(result)
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> Result<Value, LowerError> {
        match stmt {
            Stmt::Let {
                name, value, span, ..
            } => {
                let value = self.lower_expr(value)?;
                if value.ty == Type::Unit {
                    self.define(name.name.clone(), Value::unit());
                } else {
                    let Some(reg) = value.reg else {
                        return Err(LowerError::new("значение без регистра", *span));
                    };
                    self.define(name.name.clone(), Value::scalar(value.ty, reg));
                }
                Ok(Value::unit())
            }
            Stmt::Assign {
                target,
                value,
                span,
                ..
            } => {
                let Expr::Ident(ident) = target else {
                    return Err(LowerError::new(
                        "нативный бэкенд M4a поддерживает присваивание только переменным",
                        *span,
                    ));
                };
                let target = self.lookup(&ident.name, ident.span)?;
                let value = self.lower_expr(value)?;
                if target.ty != value.ty {
                    return Err(LowerError::new(
                        format!(
                            "несовместимые типы присваивания: {} и {}",
                            target.ty.name(),
                            value.ty.name()
                        ),
                        *span,
                    ));
                }
                if let (Some(dst), Some(src)) = (target.reg, value.reg) {
                    self.emit(Inst::Copy { dst, src });
                }
                Ok(Value::unit())
            }
            Stmt::Expr(expr) => self.lower_expr(expr),
            Stmt::Return { value, span } => {
                let value = match value {
                    Some(expr) => self.lower_expr(expr)?,
                    None => Value::unit(),
                };
                match (self.function.ret, value.reg) {
                    (Type::Unit, _) => self.emit(Inst::Return(None)),
                    (ty, Some(reg)) if ty == value.ty => {
                        self.emit(Inst::Return(Some(reg)));
                    }
                    (ty, _) => {
                        return Err(LowerError::new(
                            format!("return ожидает {}, получено {}", ty.name(), value.ty.name()),
                            *span,
                        ));
                    }
                }
                Ok(Value::unit())
            }
            Stmt::Break { span } => {
                let Some((end, _)) = self.loops.last().copied() else {
                    return Err(LowerError::new("`break` вне цикла", *span));
                };
                self.emit(Inst::Jump(end));
                Ok(Value::unit())
            }
            Stmt::Continue { span } => {
                let Some((_, cond)) = self.loops.last().copied() else {
                    return Err(LowerError::new("`continue` вне цикла", *span));
                };
                self.emit(Inst::Jump(cond));
                Ok(Value::unit())
            }
            Stmt::While { cond, body, span } => {
                self.lower_while(cond, body, *span)?;
                Ok(Value::unit())
            }
            Stmt::For {
                name,
                iterable,
                body,
                span,
            } => {
                self.lower_for(name, iterable, body, *span)?;
                Ok(Value::unit())
            }
        }
    }

    fn lower_expr(&mut self, expr: &Expr) -> Result<Value, LowerError> {
        match expr {
            Expr::Int { value, .. } => {
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt { dst, value: *value });
                Ok(Value::scalar(Type::Int, dst))
            }
            Expr::Bool { value, .. } => {
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::ConstBool { dst, value: *value });
                Ok(Value::scalar(Type::Bool, dst))
            }
            Expr::Unit { .. } => Ok(Value::unit()),
            Expr::Str { value, .. } => {
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::ConstStr {
                    dst,
                    value: value.clone(),
                });
                Ok(Value::scalar(Type::Str, dst))
            }
            Expr::Ident(ident) => self.lookup(&ident.name, ident.span),
            Expr::Unary { op, expr, span } => {
                let value = self.lower_expr(expr)?;
                let (op, ty) = match op {
                    UnOp::Neg if value.ty == Type::Int => (UnaryOp::Neg, Type::Int),
                    UnOp::Not if value.ty == Type::Bool => (UnaryOp::Not, Type::Bool),
                    _ => {
                        return Err(LowerError::new(
                            format!("унарный оператор не применим к {}", value.ty.name()),
                            *span,
                        ));
                    }
                };
                let Some(src) = value.reg else {
                    return Err(LowerError::new("операнд без регистра", *span));
                };
                let dst = self.alloc_reg(ty);
                self.emit(Inst::Unary { dst, op, src });
                Ok(Value::scalar(ty, dst))
            }
            Expr::Binary {
                op, lhs, rhs, span, ..
            } => {
                if matches!(op, AstBinOp::And | AstBinOp::Or) {
                    return self.lower_short_circuit(*op, lhs, rhs, *span);
                }
                let left = self.lower_expr(lhs)?;
                let right = self.lower_expr(rhs)?;
                if left.ty == Type::Str || right.ty == Type::Str {
                    return self.lower_string_binary(*op, left, right, *span);
                }
                if matches!(left.ty, Type::List(_)) || matches!(right.ty, Type::List(_)) {
                    return self.lower_list_binary(*op, left, right, *span);
                }
                let (op, ty) = binary_type(*op, left.ty, right.ty, *span)?;
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("операнд без регистра", *span));
                };
                let dst = self.alloc_reg(ty);
                self.emit(Inst::Binary { dst, op, lhs, rhs });
                Ok(Value::scalar(ty, dst))
            }
            Expr::If {
                cond,
                then_block,
                else_branch,
                span,
            } => self.lower_if(cond, then_block, else_branch.as_deref(), *span),
            Expr::Call { callee, args, span } => {
                let Expr::Ident(ident) = callee.as_ref() else {
                    return Err(LowerError::new(
                        "нативный бэкенд M4a поддерживает только прямые вызовы функций",
                        *span,
                    ));
                };
                if ident.name == "println" {
                    return self.lower_println(args, *span);
                }
                if ident.name == "len" && args.len() == 1 {
                    let value = self.lower_expr(&args[0])?;
                    if value.ty == Type::Str {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Str без регистра", args[0].span()));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::StrLen { dst, src });
                        return Ok(Value::scalar(Type::Int, dst));
                    }
                    if matches!(value.ty, Type::List(_)) {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("список без регистра", args[0].span()));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::ListLen { dst, src });
                        return Ok(Value::scalar(Type::Int, dst));
                    }
                    return Err(LowerError::new(
                        "нативный `len` пока поддерживает Str и List",
                        args[0].span(),
                    ));
                }
                let Some(signature) = self.signatures.get(&ident.name).cloned() else {
                    return Err(LowerError::new(
                        format!("неизвестная функция `{}`", ident.name),
                        *span,
                    ));
                };
                if args.len() != signature.params.len() {
                    return Err(LowerError::new(
                        format!(
                            "`{}` ожидает {} аргументов, получено {}",
                            ident.name,
                            signature.params.len(),
                            args.len()
                        ),
                        *span,
                    ));
                }
                let mut lowered = Vec::new();
                for (arg, expected) in args.iter().zip(signature.params.iter()) {
                    let value = self.lower_expr(arg)?;
                    if value.ty != *expected {
                        return Err(LowerError::new(
                            format!(
                                "аргумент `{}` ожидает {}, получено {}",
                                ident.name,
                                expected.name(),
                                value.ty.name()
                            ),
                            arg.span(),
                        ));
                    }
                    let Some(reg) = value.reg else {
                        return Err(LowerError::new("аргумент без регистра", arg.span()));
                    };
                    lowered.push(reg);
                }
                let dst = if signature.ret == Type::Unit {
                    None
                } else {
                    Some(self.alloc_reg(signature.ret))
                };
                self.emit(Inst::Call {
                    dst,
                    function: ident.name.clone(),
                    args: lowered,
                });
                Ok(match dst {
                    Some(reg) => Value::scalar(signature.ret, reg),
                    None => Value::unit(),
                })
            }
            Expr::List { items, span } => self.lower_list(items, *span),
            Expr::Index { base, index, span } => self.lower_index(base, index, *span),
            Expr::Record { fields, span } => self.lower_record(fields, *span),
            Expr::Field { base, field, span } => self.lower_field(base, field, *span),
            Expr::Block(block) => self.lower_block(block),
            other => Err(LowerError::new(
                "нативный бэкенд M4a пока не поддерживает это выражение",
                other.span(),
            )),
        }
    }

    fn lower_println(&mut self, args: &[Expr], span: Span) -> Result<Value, LowerError> {
        match args {
            [] => {
                self.emit(Inst::PrintStr("\n".to_string()));
                Ok(Value::unit())
            }
            [arg] => {
                if let Expr::Str { value, .. } = arg {
                    self.emit(Inst::PrintStr(format!("{value}\n")));
                    return Ok(Value::unit());
                }
                let value = self.lower_expr(arg)?;
                match (value.ty, value.reg) {
                    (Type::Unit, _) => {
                        self.emit(Inst::PrintStr("\n".to_string()));
                    }
                    (Type::Int, Some(reg)) => {
                        self.emit(Inst::PrintInt(reg));
                    }
                    (Type::Bool, Some(reg)) => self.lower_print_bool(reg),
                    (Type::Str, Some(reg)) => {
                        self.emit(Inst::PrintStrValue(reg));
                    }
                    (ty, _) => {
                        return Err(LowerError::new(
                            format!("println пока не умеет печатать {}", ty.name()),
                            span,
                        ));
                    }
                }
                Ok(Value::unit())
            }
            _ => Err(LowerError::new(
                "println принимает не больше одного аргумента",
                span,
            )),
        }
    }

    fn lower_if(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&Expr>,
        span: Span,
    ) -> Result<Value, LowerError> {
        let cond = self.lower_expr(cond)?;
        if cond.ty != Type::Bool {
            return Err(LowerError::new("условие if должно быть Bool", span));
        }
        let Some(cond) = cond.reg else {
            return Err(LowerError::new("условие if без регистра", span));
        };

        let then_label = self.fresh_label();
        let else_label = self.fresh_label();
        let end_label = self.fresh_label();
        self.emit(Inst::BrIf {
            cond,
            then_label,
            else_label,
        });

        self.emit(Inst::Label(then_label));
        let then_value = self.lower_block(then_block)?;
        let result = if then_value.ty == Type::Unit {
            None
        } else {
            Some(self.alloc_reg(then_value.ty))
        };
        if let (Some(dst), Some(src)) = (result, then_value.reg) {
            self.emit(Inst::Copy { dst, src });
        }
        self.emit(Inst::Jump(end_label));

        self.emit(Inst::Label(else_label));
        let else_value = match else_branch {
            Some(branch) => {
                let value = self.lower_expr(branch)?;
                if value.ty != then_value.ty {
                    return Err(LowerError::new(
                        "ветви if имеют несовместимые типы",
                        branch.span(),
                    ));
                }
                if let (Some(dst), Some(src)) = (result, value.reg) {
                    self.emit(Inst::Copy { dst, src });
                }
                value
            }
            None => {
                if result.is_some() {
                    return Err(LowerError::new(
                        "if без else не может возвращать значение",
                        span,
                    ));
                }
                Value::unit()
            }
        };
        self.emit(Inst::Jump(end_label));

        self.emit(Inst::Label(end_label));

        if then_value.ty == Type::Unit {
            Ok(Value::unit())
        } else {
            let Some(reg) = result else {
                return Err(LowerError::new("if без результата", span));
            };
            let _ = else_value;
            Ok(Value::scalar(then_value.ty, reg))
        }
    }

    fn elem_type(ty: Type, span: Span) -> Result<ElemType, LowerError> {
        match ty {
            Type::Int => Ok(ElemType::Int),
            Type::Bool => Ok(ElemType::Bool),
            Type::Str => Ok(ElemType::Str),
            other => Err(LowerError::new(
                format!(
                    "значение типа {} пока не поддерживается здесь",
                    other.name()
                ),
                span,
            )),
        }
    }

    fn lower_record(
        &mut self,
        fields: &[(pl_ast::Ident, Expr)],
        span: Span,
    ) -> Result<Value, LowerError> {
        let mut lowered = Vec::new();
        for (name, expr) in fields {
            let value = self.lower_expr(expr)?;
            let elem = Self::elem_type(value.ty, expr.span())?;
            let Some(reg) = value.reg else {
                return Err(LowerError::new("поле записи без регистра", expr.span()));
            };
            lowered.push((name.name.clone(), elem, reg));
        }
        let id = self.layouts.intern_record(
            lowered
                .iter()
                .map(|(name, elem, _)| (name.clone(), *elem))
                .collect(),
        );
        let layout = self.layouts.records[id.0 as usize].clone();
        let mut values = Vec::with_capacity(layout.fields.len());
        for field in &layout.fields {
            let Some((_, _, reg)) = lowered.iter().find(|(name, _, _)| name == &field.name) else {
                return Err(LowerError::new(
                    format!("в записи нет поля `{}`", field.name),
                    span,
                ));
            };
            values.push(*reg);
        }
        let dst = self.alloc_reg(Type::Record(id));
        self.emit(Inst::RecordMake {
            dst,
            record: id,
            values,
        });
        Ok(Value::scalar(Type::Record(id), dst))
    }

    fn lower_field(
        &mut self,
        base: &Expr,
        field: &pl_ast::Ident,
        span: Span,
    ) -> Result<Value, LowerError> {
        let base = self.lower_expr(base)?;
        let Type::Record(id) = base.ty else {
            return Err(LowerError::new(
                "нативный доступ к полю пока поддерживает только записи",
                span,
            ));
        };
        let Some(base) = base.reg else {
            return Err(LowerError::new("запись без регистра", span));
        };
        let layout = self.layouts.records[id.0 as usize].clone();
        let Some((index, field_layout)) = layout
            .fields
            .iter()
            .enumerate()
            .find(|(_, item)| item.name == field.name)
        else {
            return Err(LowerError::new(
                format!("в записи нет поля `{}`", field.name),
                field.span,
            ));
        };
        let ty = field_layout.ty.ty();
        let dst = self.alloc_reg(ty);
        self.emit(Inst::FieldLoad {
            dst,
            base,
            offset: (index as u32) * 8,
            ty: field_layout.ty,
        });
        Ok(Value::scalar(ty, dst))
    }

    fn lower_list(&mut self, items: &[Expr], span: Span) -> Result<Value, LowerError> {
        let Some(first) = items.first() else {
            return Err(LowerError::new(
                "пустой список в native требует явной аннотации (M4b.2b)",
                span,
            ));
        };
        let first = self.lower_expr(first)?;
        let elem = match first.ty {
            Type::Int => ElemType::Int,
            Type::Bool => ElemType::Bool,
            Type::Str => ElemType::Str,
            other => {
                return Err(LowerError::new(
                    format!("список из {} пока не поддерживается", other.name()),
                    span,
                ));
            }
        };
        let mut elems = Vec::new();
        let Some(reg) = first.reg else {
            return Err(LowerError::new("элемент списка без регистра", span));
        };
        elems.push(reg);
        for item in &items[1..] {
            let value = self.lower_expr(item)?;
            if value.ty != elem.ty() {
                return Err(LowerError::new(
                    format!(
                        "элементы списка имеют разные типы: {} и {}",
                        elem.ty().name(),
                        value.ty.name()
                    ),
                    item.span(),
                ));
            }
            let Some(reg) = value.reg else {
                return Err(LowerError::new("элемент списка без регистра", item.span()));
            };
            elems.push(reg);
        }
        let dst = self.alloc_reg(Type::List(elem));
        self.emit(Inst::ListMake { dst, elem, elems });
        Ok(Value::scalar(Type::List(elem), dst))
    }

    fn lower_index(&mut self, base: &Expr, index: &Expr, span: Span) -> Result<Value, LowerError> {
        let base = self.lower_expr(base)?;
        let Type::List(elem) = base.ty else {
            return Err(LowerError::new(
                "нативная индексация пока поддерживает только списки",
                span,
            ));
        };
        let Some(list) = base.reg else {
            return Err(LowerError::new("список без регистра", span));
        };
        let index_value = self.lower_expr(index)?;
        if index_value.ty != Type::Int {
            return Err(LowerError::new(
                "индекс списка должен быть Int",
                index.span(),
            ));
        }
        let Some(index_reg) = index_value.reg else {
            return Err(LowerError::new("индекс без регистра", index.span()));
        };
        let ty = elem.ty();
        let dst = self.alloc_reg(ty);
        self.emit(Inst::ListIndex {
            dst,
            list,
            index: index_reg,
            elem,
        });
        Ok(Value::scalar(ty, dst))
    }

    fn lower_list_binary(
        &mut self,
        op: AstBinOp,
        left: Value,
        right: Value,
        span: Span,
    ) -> Result<Value, LowerError> {
        let (Type::List(left_elem), Type::List(right_elem)) = (left.ty, right.ty) else {
            return Err(LowerError::new("оба операнда должны быть списками", span));
        };
        if left_elem != right_elem {
            return Err(LowerError::new(
                format!(
                    "списки разных типов: [{}] и [{}]",
                    left_elem.name(),
                    right_elem.name()
                ),
                span,
            ));
        }
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new("список без регистра", span));
        };
        match op {
            AstBinOp::Add => {
                let dst = self.alloc_reg(Type::List(left_elem));
                self.emit(Inst::ListConcat {
                    dst,
                    lhs,
                    rhs,
                    elem: left_elem,
                });
                Ok(Value::scalar(Type::List(left_elem), dst))
            }
            _ => Err(LowerError::new(
                "для списков в native поддерживается только `+`",
                span,
            )),
        }
    }

    fn lower_string_binary(
        &mut self,
        op: AstBinOp,
        left: Value,
        right: Value,
        span: Span,
    ) -> Result<Value, LowerError> {
        if left.ty != Type::Str || right.ty != Type::Str {
            return Err(LowerError::new(
                format!(
                    "строковый оператор не применим к {} и {}",
                    left.ty.name(),
                    right.ty.name()
                ),
                span,
            ));
        }
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new("Str без регистра", span));
        };
        match op {
            AstBinOp::Add => {
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::StrConcat { dst, lhs, rhs });
                Ok(Value::scalar(Type::Str, dst))
            }
            AstBinOp::Eq | AstBinOp::NotEq => {
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::StrEq { dst, lhs, rhs });
                if op == AstBinOp::NotEq {
                    self.emit(Inst::Unary {
                        dst,
                        op: UnaryOp::Not,
                        src: dst,
                    });
                }
                Ok(Value::scalar(Type::Bool, dst))
            }
            _ => Err(LowerError::new(
                "для Str поддерживаются только `+`, `==` и `!=`",
                span,
            )),
        }
    }

    fn lower_print_bool(&mut self, reg: Reg) {
        let true_label = self.fresh_label();
        let false_label = self.fresh_label();
        let end_label = self.fresh_label();
        self.emit(Inst::BrIf {
            cond: reg,
            then_label: true_label,
            else_label: false_label,
        });
        self.emit(Inst::Label(true_label));
        self.emit(Inst::PrintStr("true\n".to_string()));
        self.emit(Inst::Jump(end_label));
        self.emit(Inst::Label(false_label));
        self.emit(Inst::PrintStr("false\n".to_string()));
        self.emit(Inst::Jump(end_label));
        self.emit(Inst::Label(end_label));
    }

    fn lower_short_circuit(
        &mut self,
        op: AstBinOp,
        lhs: &Expr,
        rhs: &Expr,
        span: Span,
    ) -> Result<Value, LowerError> {
        let left = self.lower_expr(lhs)?;
        if left.ty != Type::Bool {
            return Err(LowerError::new("логический оператор ожидает Bool", span));
        }
        let Some(left) = left.reg else {
            return Err(LowerError::new("Bool без регистра", span));
        };

        let dst = self.alloc_reg(Type::Bool);
        let rhs_label = self.fresh_label();
        let short_label = self.fresh_label();
        let end_label = self.fresh_label();
        let (then_label, else_label) = match op {
            AstBinOp::And => (rhs_label, short_label),
            AstBinOp::Or => (short_label, rhs_label),
            _ => unreachable!(),
        };
        self.emit(Inst::BrIf {
            cond: left,
            then_label,
            else_label,
        });

        self.emit(Inst::Label(short_label));
        self.emit(Inst::ConstBool {
            dst,
            value: op == AstBinOp::Or,
        });
        self.emit(Inst::Jump(end_label));

        self.emit(Inst::Label(rhs_label));
        let right = self.lower_expr(rhs)?;
        if right.ty != Type::Bool {
            return Err(LowerError::new(
                "логический оператор ожидает Bool",
                rhs.span(),
            ));
        }
        let Some(right) = right.reg else {
            return Err(LowerError::new("Bool без регистра", rhs.span()));
        };
        self.emit(Inst::Copy { dst, src: right });
        self.emit(Inst::Jump(end_label));

        self.emit(Inst::Label(end_label));
        Ok(Value::scalar(Type::Bool, dst))
    }

    fn lower_for(
        &mut self,
        name: &pl_ast::Ident,
        iterable: &Expr,
        body: &Block,
        span: Span,
    ) -> Result<(), LowerError> {
        let iterable = self.lower_expr(iterable)?;
        let Type::List(elem) = iterable.ty else {
            return Err(LowerError::new(
                "нативный `for` пока поддерживает только списки",
                span,
            ));
        };
        let Some(list) = iterable.reg else {
            return Err(LowerError::new("список без регистра", span));
        };
        let len = self.alloc_reg(Type::Int);
        self.emit(Inst::ListLen {
            dst: len,
            src: list,
        });
        let index = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt {
            dst: index,
            value: 0,
        });
        let one = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt { dst: one, value: 1 });

        let head = self.fresh_label();
        let body_label = self.fresh_label();
        let increment = self.fresh_label();
        let end = self.fresh_label();
        self.emit(Inst::Jump(head));
        self.emit(Inst::Label(head));
        let cond = self.alloc_reg(Type::Bool);
        self.emit(Inst::Binary {
            dst: cond,
            op: BinaryOp::Lt,
            lhs: index,
            rhs: len,
        });
        self.emit(Inst::BrIf {
            cond,
            then_label: body_label,
            else_label: end,
        });

        self.emit(Inst::Label(body_label));
        self.locals.push(HashMap::new());
        let elem_ty = elem.ty();
        let elem_reg = self.alloc_reg(elem_ty);
        self.emit(Inst::ListIndex {
            dst: elem_reg,
            list,
            index,
            elem,
        });
        self.define(name.name.clone(), Value::scalar(elem_ty, elem_reg));
        self.loops.push((end, increment));
        let body_result = self.lower_block(body);
        self.loops.pop();
        self.locals.pop();
        body_result?;

        self.emit(Inst::Label(increment));
        self.emit(Inst::Binary {
            dst: index,
            op: BinaryOp::Add,
            lhs: index,
            rhs: one,
        });
        self.emit(Inst::Jump(head));
        self.emit(Inst::Label(end));
        Ok(())
    }

    fn lower_while(&mut self, cond: &Expr, body: &Block, span: Span) -> Result<(), LowerError> {
        let head = self.fresh_label();
        let body_label = self.fresh_label();
        let end = self.fresh_label();

        self.emit(Inst::Jump(head));
        self.emit(Inst::Label(head));
        let condition = self.lower_expr(cond)?;
        if condition.ty != Type::Bool {
            return Err(LowerError::new("условие while должно быть Bool", span));
        }
        let Some(condition) = condition.reg else {
            return Err(LowerError::new("условие while без регистра", span));
        };
        self.emit(Inst::BrIf {
            cond: condition,
            then_label: body_label,
            else_label: end,
        });
        self.emit(Inst::Label(body_label));
        self.loops.push((end, head));
        self.lower_block(body)?;
        self.loops.pop();
        self.emit(Inst::Jump(head));
        self.emit(Inst::Label(end));
        Ok(())
    }
}

fn binary_type(
    op: AstBinOp,
    left: Type,
    right: Type,
    span: Span,
) -> Result<(BinaryOp, Type), LowerError> {
    let (op, result) = match op {
        AstBinOp::Add => (BinaryOp::Add, Type::Int),
        AstBinOp::Sub => (BinaryOp::Sub, Type::Int),
        AstBinOp::Mul => (BinaryOp::Mul, Type::Int),
        AstBinOp::Div => (BinaryOp::Div, Type::Int),
        AstBinOp::Mod => (BinaryOp::Mod, Type::Int),
        AstBinOp::Eq => (BinaryOp::Eq, Type::Bool),
        AstBinOp::NotEq => (BinaryOp::NotEq, Type::Bool),
        AstBinOp::Lt => (BinaryOp::Lt, Type::Bool),
        AstBinOp::Gt => (BinaryOp::Gt, Type::Bool),
        AstBinOp::Le => (BinaryOp::Le, Type::Bool),
        AstBinOp::Ge => (BinaryOp::Ge, Type::Bool),
        AstBinOp::And => (BinaryOp::And, Type::Bool),
        AstBinOp::Or => (BinaryOp::Or, Type::Bool),
        AstBinOp::BitAnd => (BinaryOp::BitAnd, Type::Int),
        AstBinOp::BitOr => (BinaryOp::BitOr, Type::Int),
        AstBinOp::Shl => (BinaryOp::Shl, Type::Int),
        AstBinOp::Shr => (BinaryOp::Shr, Type::Int),
    };
    let expected = if result == Type::Bool && !matches!(op, BinaryOp::And | BinaryOp::Or) {
        left
    } else if matches!(op, BinaryOp::And | BinaryOp::Or) {
        Type::Bool
    } else {
        Type::Int
    };
    if left != expected || right != expected {
        return Err(LowerError::new(
            format!("оператор не применим к {} и {}", left.name(), right.name()),
            span,
        ));
    }
    Ok((op, result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pl_parser::parse_source;

    fn lower_src(source: &str) -> Module {
        let program = parse_source(source).expect("parse");
        lower(&program).expect("lower")
    }

    #[test]
    fn lowers_native_hello() {
        let module = lower_src("fn main() {\n  println(\"hello, native pl\")\n}");
        assert_eq!(module.functions.len(), 1);
        let main = &module.functions[0];
        assert_eq!(main.name, "main");
        assert_eq!(main.ret, Type::Unit);
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::PrintStr(text) if text == "hello, native pl\n"))
        );
    }

    #[test]
    fn lowers_arithmetic_function() {
        let module = lower_src(
            "fn add(a: Int, b: Int) -> Int { a + b }\n\
             fn main() -> Int { add(2, 3) * 2 }",
        );
        assert_eq!(module.functions.len(), 2);
        let main = module.functions.iter().find(|f| f.name == "main").unwrap();
        assert_eq!(main.ret, Type::Int);
        assert!(main.body.iter().any(|inst| {
            matches!(inst, Inst::Call { function, args, dst } if function == "add" && args.len() == 2 && dst.is_some())
        }));
    }

    #[test]
    fn lowers_while_and_assignment() {
        let module = lower_src(
            "fn main() -> Int {\n\
             \x20 let sum = 0\n\
             \x20 let i = 0\n\
             \x20 while i < 3 {\n\
             \x20   sum := sum + i\n\
             \x20   i := i + 1\n\
             \x20 }\n\
             \x20 sum\n\
             \x20 }",
        );
        let main = &module.functions[0];
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::BrIf { .. }))
        );
        assert!(main.body.iter().any(|inst| matches!(inst, Inst::Jump(_))));
    }

    #[test]
    fn lowers_string_values_and_ops() {
        let module = lower_src(
            "fn main() {\n\
             \x20 let a = \"hello\"\n\
             \x20 let b = a + \" world\"\n\
             \x20 println(b)\n\
             \x20 println(len(b))\n\
             \x20 }",
        );
        let main = &module.functions[0];
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::ConstStr { value, .. } if value == "hello"))
        );
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::StrConcat { .. }))
        );
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::StrLen { .. }))
        );
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::PrintStrValue(_)))
        );
    }

    #[test]
    fn lowers_record_literal_and_field() {
        let module = lower_src(
            "fn main() {\n\
             \x20 let user = %{name: \"Ada\", age: 42}\n\
             \x20 println(user.name)\n\
             \x20 }",
        );
        let main = &module.functions[0];
        assert_eq!(module.records.len(), 1);
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::RecordMake { .. }))
        );
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::FieldLoad { offset: 8, .. }))
        );
    }

    #[test]
    fn lowers_list_literal_for_and_index() {
        let module = lower_src(
            "fn main() {\n\
             \x20 let xs = [1, 2, 3]\n\
             \x20 for x in xs { println(x) }\n\
             \x20 let ys = [4, 5]\n\
             \x20 println(ys[0])\n\
             \x20 }",
        );
        let main = &module.functions[0];
        assert!(main.body.iter().any(|inst| matches!(
            inst,
            Inst::ListMake { elem: ElemType::Int, elems, .. } if elems.len() == 3
        )));
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::ListIndex { .. }))
        );
    }
}
