//! Core IR для нативного бэкенда.
//!
//! IR намеренно простой: виртуальные регистры, плоский список инструкций
//! и явные метки. Кодогенератор может хранить регистры в стековых слотах
//! и не заботиться о SSA-построении.

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use pl_ast::{
    BinOp as AstBinOp, Block, Expr, Item, Literal, LogicTerm, MatchArm, Pattern, Program, Stmt,
    TypeExpr, UnOp,
};
use pl_lexer::Span;

/// Скалярный тип элемента списка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElemType {
    Int,
    Float,
    Bool,
    Str,
    Char,
    Bytes,
    Adt(AdtId),
    Record(RecordId),
}

impl ElemType {
    pub fn ty(self) -> Type {
        match self {
            ElemType::Int => Type::Int,
            ElemType::Float => Type::Float,
            ElemType::Bool => Type::Bool,
            ElemType::Str => Type::Str,
            ElemType::Char => Type::Char,
            ElemType::Bytes => Type::Bytes,
            ElemType::Adt(id) => Type::Adt(id),
            ElemType::Record(id) => Type::Record(id),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AdtId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdtVariant {
    pub name: String,
    pub fields: Vec<ElemType>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdtLayout {
    pub name: String,
    pub variants: Vec<AdtVariant>,
    pub max_fields: u32,
}

/// Тип значения в core IR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Int,
    Float,
    Bool,
    Str,
    Char,
    Bytes,
    Unit,
    List(ElemType),
    Record(RecordId),
    Adt(AdtId),
}

impl Type {
    pub fn name(self) -> String {
        match self {
            Type::Int => "Int".to_string(),
            Type::Float => "Float".to_string(),
            Type::Bool => "Bool".to_string(),
            Type::Str => "Str".to_string(),
            Type::Char => "Char".to_string(),
            Type::Bytes => "Bytes".to_string(),
            Type::Unit => "()".to_string(),
            Type::List(elem) => format!("[{}]", elem.name()),
            Type::Record(id) => format!("record#{}", id.0),
            Type::Adt(id) => format!("adt#{}", id.0),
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
    ConstFloat {
        dst: Reg,
        value: f64,
    },
    ConstBytes {
        dst: Reg,
        value: Vec<u8>,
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
    IntToStr {
        dst: Reg,
        src: Reg,
    },
    BoolToStr {
        dst: Reg,
        src: Reg,
    },
    CharToStr {
        dst: Reg,
        src: Reg,
    },
    FloatToStr {
        dst: Reg,
        src: Reg,
    },
    BytesLen {
        dst: Reg,
        src: Reg,
    },
    BytesGet {
        dst: Reg,
        src: Reg,
        index: Reg,
    },
    BytesSlice {
        dst: Reg,
        src: Reg,
        start: Reg,
        end: Reg,
    },
    BytesConcat {
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
    },
    BytesPatch {
        dst: Reg,
        src: Reg,
        offset: Reg,
        replacement: Reg,
    },
    BytesEq {
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
    },
    StrBytes {
        dst: Reg,
        src: Reg,
    },
    BytesToStr {
        dst: Reg,
        src: Reg,
    },
    BytesToDisplayStr {
        dst: Reg,
        src: Reg,
    },
    ReadFile {
        dst: Reg,
        path: Reg,
    },
    WriteFile {
        path: Reg,
        content: Reg,
    },
    FileExists {
        dst: Reg,
        path: Reg,
    },
    EnvGet {
        dst: Reg,
        name: Reg,
    },
    Raise {
        signal: Reg,
    },
    Sleep {
        millis: Reg,
    },
    StrStartsWith {
        dst: Reg,
        text: Reg,
        pattern: Reg,
    },
    StrEndsWith {
        dst: Reg,
        text: Reg,
        pattern: Reg,
    },
    StrTrim {
        dst: Reg,
        src: Reg,
    },
    ParseInt {
        dst: Reg,
        src: Reg,
    },
    ParseFloat {
        dst: Reg,
        src: Reg,
    },
    FmtFixed {
        dst: Reg,
        value: Reg,
        digits: Reg,
    },
    SpawnBegin {
        dst: Reg,
    },
    TaskPid {
        dst: Reg,
        task: Reg,
    },
    TaskReturn {
        task: Reg,
        value: Option<Reg>,
        ty: Type,
    },
    Await {
        dst: Option<Reg>,
        task: Reg,
        ty: Type,
    },
    TaskCancel {
        task: Reg,
    },
    ReadU32Le {
        dst: Reg,
        src: Reg,
        offset: Reg,
    },
    ReadU64Le {
        dst: Reg,
        src: Reg,
        offset: Reg,
    },
    WriteU32Le {
        dst: Reg,
        src: Reg,
        offset: Reg,
        value: Reg,
    },
    WriteU64Le {
        dst: Reg,
        src: Reg,
        offset: Reg,
        value: Reg,
    },
    ElfIsValid {
        dst: Reg,
        src: Reg,
    },
    ElfSection {
        dst: Reg,
        data: Reg,
        name: Reg,
        field: u8,
    },
    StrSlice {
        dst: Reg,
        src: Reg,
        start: Reg,
        end: Reg,
    },
    StrReplace {
        dst: Reg,
        text: Reg,
        from: Reg,
        to: Reg,
    },
    StrSplit {
        dst: Reg,
        text: Reg,
        separator: Reg,
    },
    StrSplitWhitespace {
        dst: Reg,
        text: Reg,
    },
    IntToStrFmt {
        dst: Reg,
        src: Reg,
        base: u32,
        width: u32,
        uppercase: bool,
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
    ListIndexSafe {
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
    ListSlice {
        dst: Reg,
        src: Reg,
        start: Reg,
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
    AdtMake {
        dst: Reg,
        adt: AdtId,
        variant: u32,
        values: Vec<Reg>,
    },
    AdtTag {
        dst: Reg,
        src: Reg,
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
    /// Напечатать Float и перевод строки.
    PrintFloat(Reg),
    /// Напечатать Bytes в отладочном виде и перевод строки.
    PrintBytes(Reg),
    /// Напечатать Str-значение и перевод строки.
    PrintStrValue(Reg),
    /// Напечатать Char и перевод строки.
    PrintChar(Reg),
    /// Паника: сообщение Str и завершение процесса.
    Panic(Reg),
    /// Немедленный exit с кодом Int.
    Exit(Reg),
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
    pub adts: Vec<AdtLayout>,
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
    adts: Vec<AdtLayout>,
    adt_by_name: HashMap<String, AdtId>,
    constructors: HashMap<String, ConstructorInfo>,
}

#[derive(Clone, Debug)]
struct ConstructorInfo {
    adt: AdtId,
    variant: u32,
    fields: Vec<ElemType>,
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
    is_async: bool,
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
    collect_adts(program, &mut layouts)?;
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
        signatures.insert(
            function.name.name.clone(),
            Signature {
                params,
                ret,
                is_async: function.is_async,
            },
        );
    }

    if !signatures.contains_key("main") {
        return Err(LowerError::new(
            "для нативного бинарника нужна функция `main`",
            program.span,
        ));
    }

    let logic = pl_logic::LogicProgram::collect(&program.items)
        .map_err(|error| LowerError::new(error, program.span))?;
    let mut functions = Vec::new();
    for function in decls {
        functions.push(lower_function(function, &signatures, &mut layouts, &logic)?);
    }

    Ok(Module {
        functions,
        records: layouts.records,
        adts: layouts.adts,
    })
}

fn lower_function(
    decl: &pl_ast::FnDecl,
    signatures: &HashMap<String, Signature>,
    layouts: &mut Layouts,
    logic: &pl_logic::LogicProgram,
) -> Result<Function, LowerError> {
    let signature = signatures
        .get(&decl.name.name)
        .cloned()
        .expect("signature collected");

    let mut lowerer = FunctionLowerer {
        signatures,
        layouts,
        logic,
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
        task_types: HashMap::new(),
    };

    for (param, ty) in decl.params.iter().zip(signature.params.iter()) {
        let reg = lowerer.alloc_reg(*ty);
        lowerer.function.params.push(reg);
        lowerer.locals[0].insert(param.name.name.clone(), Value::scalar(*ty, reg));
    }

    let value = if lowerer.function.ret == Type::Unit {
        lowerer.lower_block(&decl.body)?
    } else {
        lowerer.lower_block_expected(&decl.body, Some(lowerer.function.ret))?
    };
    let returns = match lowerer.function.ret {
        Type::Unit => None,
        ty => match value.reg {
            Some(reg) if value.ty == ty => Some(reg),
            _ => {
                let reg = lowerer.alloc_reg(ty);
                match ty {
                    Type::Int => lowerer.emit(Inst::ConstInt { dst: reg, value: 0 }),
                    Type::Float => lowerer.emit(Inst::ConstFloat {
                        dst: reg,
                        value: 0.0,
                    }),
                    Type::Bool => lowerer.emit(Inst::ConstBool {
                        dst: reg,
                        value: false,
                    }),
                    Type::Str => lowerer.emit(Inst::ConstStr {
                        dst: reg,
                        value: String::new(),
                    }),
                    Type::Char => lowerer.emit(Inst::ConstInt { dst: reg, value: 0 }),
                    Type::Bytes => lowerer.emit(Inst::ConstBytes {
                        dst: reg,
                        value: Vec::new(),
                    }),
                    Type::List(elem) => lowerer.emit(Inst::ListMake {
                        dst: reg,
                        elem,
                        elems: Vec::new(),
                    }),
                    Type::Record(_) | Type::Adt(_) => {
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

fn collect_adts(program: &Program, layouts: &mut Layouts) -> Result<(), LowerError> {
    for item in &program.items {
        let Item::Type(decl) = item else {
            continue;
        };
        if !decl.params.is_empty() {
            continue;
        }
        let is_adt = matches!(decl.value, TypeExpr::Sum { .. } | TypeExpr::Named { .. });
        if !is_adt {
            continue;
        }
        if layouts.adt_by_name.contains_key(&decl.name.name) {
            continue;
        }
        let id = AdtId(layouts.adts.len() as u32);
        layouts.adts.push(AdtLayout {
            name: decl.name.name.clone(),
            variants: Vec::new(),
            max_fields: 0,
        });
        layouts.adt_by_name.insert(decl.name.name.clone(), id);
    }

    for item in &program.items {
        let Item::Type(decl) = item else {
            continue;
        };
        let Some(id) = layouts.adt_by_name.get(&decl.name.name).copied() else {
            continue;
        };
        let variants = match &decl.value {
            TypeExpr::Sum { variants, .. } => variants.clone(),
            TypeExpr::Named { .. } => vec![decl.value.clone()],
            _ => continue,
        };
        let mut lowered = Vec::new();
        for variant in &variants {
            let TypeExpr::Named { path, args, span } = &variant else {
                return Err(LowerError::new(
                    "вариант ADT должен иметь имя",
                    variant.span(),
                ));
            };
            let Some(name) = path.last() else {
                return Err(LowerError::new("пустое имя варианта", *span));
            };
            let mut fields = Vec::new();
            for arg in args {
                let ty = type_from_expr(arg, layouts)?;
                let elem = elem_type_from(ty, arg.span())?;
                fields.push(elem);
            }
            lowered.push(AdtVariant {
                name: name.name.clone(),
                fields,
            });
        }
        let max_fields = lowered
            .iter()
            .map(|variant| variant.fields.len() as u32)
            .max()
            .unwrap_or(0);
        layouts.adts[id.0 as usize].variants = lowered;
        layouts.adts[id.0 as usize].max_fields = max_fields;
    }

    for (adt_index, adt) in layouts.adts.iter().enumerate() {
        for (variant_index, variant) in adt.variants.iter().enumerate() {
            layouts.constructors.insert(
                variant.name.clone(),
                ConstructorInfo {
                    adt: AdtId(adt_index as u32),
                    variant: variant_index as u32,
                    fields: variant.fields.clone(),
                },
            );
        }
    }
    Ok(())
}

fn elem_type_from(ty: Type, span: Span) -> Result<ElemType, LowerError> {
    match ty {
        Type::Int => Ok(ElemType::Int),
        Type::Float => Ok(ElemType::Float),
        Type::Bool => Ok(ElemType::Bool),
        Type::Str => Ok(ElemType::Str),
        Type::Char => Ok(ElemType::Char),
        Type::Bytes => Ok(ElemType::Bytes),
        Type::Adt(id) => Ok(ElemType::Adt(id)),
        Type::Record(id) => Ok(ElemType::Record(id)),
        other => Err(LowerError::new(
            format!(
                "значение типа {} пока не поддерживается здесь",
                other.name()
            ),
            span,
        )),
    }
}

fn type_from_expr(ty: &TypeExpr, layouts: &mut Layouts) -> Result<Type, LowerError> {
    match ty {
        TypeExpr::Named { path, args, span } => {
            let Some(name) = path.last() else {
                return Err(LowerError::new("пустой тип", *span));
            };
            if let Some(id) = layouts.adt_by_name.get(&name.name).copied() {
                if !args.is_empty() {
                    return Err(LowerError::new(
                        "generic ADT в native пока не поддерживаются",
                        *span,
                    ));
                }
                return Ok(Type::Adt(id));
            }
            let lower = name.name.to_ascii_lowercase();
            if is_integer_type(&lower) {
                Ok(Type::Int)
            } else if lower == "bool" {
                Ok(Type::Bool)
            } else if lower == "str" {
                Ok(Type::Str)
            } else if lower == "char" {
                Ok(Type::Char)
            } else if lower == "float" || lower == "f64" {
                Ok(Type::Float)
            } else if lower == "bytes" {
                Ok(Type::Bytes)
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
            let elem = elem_type_from(elem, *span)?;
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
                let elem = elem_type_from(ty, name.span)?;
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

fn expr_diverges(expr: &Expr) -> bool {
    match expr {
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Ident(ident) => ident.name == "panic" || ident.name == "exit",
            Expr::Path { segments, .. } => segments
                .last()
                .is_some_and(|segment| segment.name == "panic" || segment.name == "exit"),
            _ => false,
        },
        Expr::If {
            then_block,
            else_branch,
            ..
        } => block_diverges(then_block) && else_branch.as_deref().is_some_and(expr_diverges),
        Expr::Block(block) => block_diverges(block),
        _ => false,
    }
}

fn block_diverges(block: &Block) -> bool {
    block.stmts.last().is_some_and(|stmt| match stmt {
        Stmt::Expr(expr) => expr_diverges(expr),
        Stmt::Return {
            value: Some(expr), ..
        } => expr_diverges(expr),
        _ => false,
    })
}

enum InterpolationPart {
    Text(String),
    Var { name: String, spec: Option<String> },
}

fn parse_interpolation(text: &str, span: Span) -> Result<Vec<InterpolationPart>, LowerError> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                literal.push('{');
            }
            '{' => {
                if !literal.is_empty() {
                    parts.push(InterpolationPart::Text(std::mem::take(&mut literal)));
                }
                let mut inner = String::new();
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '}' {
                        closed = true;
                        break;
                    }
                    inner.push(ch);
                }
                if !closed {
                    return Err(LowerError::new("незавершённая интерполяция", span));
                }
                let (name, spec) = match inner.split_once(':') {
                    Some((name, spec)) => (name.trim(), Some(spec.trim().to_string())),
                    None => (inner.trim(), None),
                };
                if name.is_empty()
                    || !name.chars().enumerate().all(|(index, ch)| {
                        ch == '_' || ch.is_alphanumeric() && (index > 0 || !ch.is_ascii_digit())
                    })
                {
                    return Err(LowerError::new(
                        format!("в интерполяции ожидалось имя переменной, получено `{name}`"),
                        span,
                    ));
                }
                if spec.as_deref() == Some("") {
                    return Err(LowerError::new("пустой format spec в интерполяции", span));
                }
                parts.push(InterpolationPart::Var {
                    name: name.to_string(),
                    spec,
                });
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                literal.push('}');
            }
            '}' => {
                return Err(LowerError::new("одиночная `}` в native-строке", span));
            }
            other => literal.push(other),
        }
    }
    if !literal.is_empty() {
        parts.push(InterpolationPart::Text(literal));
    }
    Ok(parts)
}

fn logic_term_kind(term: &LogicTerm) -> &'static str {
    match term {
        LogicTerm::Var { .. } => "переменной",
        LogicTerm::Atom { .. } => "атома",
        LogicTerm::Int { .. } => "Int",
        LogicTerm::Float { .. } => "Float",
        LogicTerm::Str { .. } => "Str",
        LogicTerm::Bool { .. } => "Bool",
        LogicTerm::Unit { .. } => "Unit",
        LogicTerm::List { .. } => "списка",
        LogicTerm::Record { .. } => "записи",
    }
}

fn parse_int_spec(spec: &str) -> (u32, u32, bool) {
    let mut digits = String::new();
    let mut format = None;
    for ch in spec.chars() {
        if ch.is_ascii_digit() && format.is_none() {
            digits.push(ch);
        } else {
            format = Some(ch);
            break;
        }
    }
    let width = digits.parse::<u32>().unwrap_or(0);
    match format {
        Some('x') => (16, width, false),
        Some('X') => (16, width, true),
        Some('b') => (2, width, false),
        Some('o') => (8, width, false),
        _ => (10, width, false),
    }
}

fn flatten_or_pattern(pattern: &Pattern, out: &mut Vec<Pattern>) {
    match pattern {
        Pattern::Or { left, right, .. } => {
            flatten_or_pattern(left, out);
            flatten_or_pattern(right, out);
        }
        other => out.push(other.clone()),
    }
}

struct FunctionLowerer<'a> {
    signatures: &'a HashMap<String, Signature>,
    layouts: &'a mut Layouts,
    logic: &'a pl_logic::LogicProgram,
    function: Function,
    locals: Vec<HashMap<String, Value>>,
    loops: Vec<(Label, Label)>,
    next_label: u32,
    task_types: HashMap<Reg, Type>,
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

    fn try_lookup(&self, name: &str) -> Option<Value> {
        for scope in self.locals.iter().rev() {
            if let Some(value) = scope.get(name) {
                return Some(*value);
            }
        }
        None
    }

    fn lookup(&self, name: &str, span: Span) -> Result<Value, LowerError> {
        self.try_lookup(name).ok_or_else(|| {
            LowerError::new(format!("нативный бэкенд: неизвестное имя `{name}`"), span)
        })
    }

    fn define(&mut self, name: String, value: Value) {
        self.locals
            .last_mut()
            .expect("local scope")
            .insert(name, value);
    }

    fn lower_block(&mut self, block: &Block) -> Result<Value, LowerError> {
        self.lower_block_expected(block, None)
    }

    fn lower_block_expected(
        &mut self,
        block: &Block,
        expected_tail: Option<Type>,
    ) -> Result<Value, LowerError> {
        self.locals.push(HashMap::new());
        let mut result = Value::unit();
        for (index, stmt) in block.stmts.iter().enumerate() {
            let is_last = index + 1 == block.stmts.len();
            if is_last {
                if let (Some(expected), Stmt::Expr(expr)) = (expected_tail, stmt) {
                    result = self.lower_expr_expected(expr, expected)?;
                    continue;
                }
            }
            result = self.lower_stmt(stmt)?;
        }
        self.locals.pop();
        Ok(result)
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> Result<Value, LowerError> {
        match stmt {
            Stmt::Let {
                name,
                ty,
                value,
                span,
                ..
            } => {
                let expected = match ty {
                    Some(ty) => Some(type_from_expr(ty, self.layouts)?),
                    None => None,
                };
                let value = match expected {
                    Some(expected) => self.lower_expr_expected(value, expected)?,
                    None => self.lower_expr(value)?,
                };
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
                let diverges = value.as_ref().is_some_and(expr_diverges);
                let lowered = match value {
                    Some(expr) => self.lower_expr_expected(expr, self.function.ret)?,
                    None => Value::unit(),
                };
                if lowered.ty == Type::Unit && diverges {
                    return Ok(Value::unit());
                }
                match (self.function.ret, lowered.reg) {
                    (Type::Unit, _) => self.emit(Inst::Return(None)),
                    (ty, Some(reg)) if ty == lowered.ty => {
                        self.emit(Inst::Return(Some(reg)));
                    }
                    (ty, _) => {
                        return Err(LowerError::new(
                            format!(
                                "return ожидает {}, получено {}",
                                ty.name(),
                                lowered.ty.name()
                            ),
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
            Expr::Float { value, .. } => {
                let dst = self.alloc_reg(Type::Float);
                self.emit(Inst::ConstFloat { dst, value: *value });
                Ok(Value::scalar(Type::Float, dst))
            }
            Expr::Char { value, .. } => {
                let dst = self.alloc_reg(Type::Char);
                self.emit(Inst::ConstInt {
                    dst,
                    value: *value as i64,
                });
                Ok(Value::scalar(Type::Char, dst))
            }
            Expr::Unit { .. } => Ok(Value::unit()),
            Expr::Str { value, span } => {
                let parts = parse_interpolation(value, *span)?;
                if parts.is_empty() {
                    let dst = self.alloc_reg(Type::Str);
                    self.emit(Inst::ConstStr {
                        dst,
                        value: String::new(),
                    });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                let mut result: Option<Value> = None;
                for part in parts {
                    let value = match part {
                        InterpolationPart::Text(text) => {
                            let dst = self.alloc_reg(Type::Str);
                            self.emit(Inst::ConstStr { dst, value: text });
                            Value::scalar(Type::Str, dst)
                        }
                        InterpolationPart::Var { name, spec } => {
                            let value = self.try_lookup(&name).ok_or_else(|| {
                                LowerError::new(
                                    format!("неизвестная переменная `{name}` в интерполяции"),
                                    *span,
                                )
                            })?;
                            match value.ty {
                                Type::Str => value,
                                Type::Int => {
                                    let Some(src) = value.reg else {
                                        return Err(LowerError::new(
                                            "Int-интерполяция без регистра",
                                            *span,
                                        ));
                                    };
                                    let dst = self.alloc_reg(Type::Str);
                                    if let Some(spec) = spec {
                                        let (base, width, uppercase) = parse_int_spec(&spec);
                                        self.emit(Inst::IntToStrFmt {
                                            dst,
                                            src,
                                            base,
                                            width,
                                            uppercase,
                                        });
                                    } else {
                                        self.emit(Inst::IntToStr { dst, src });
                                    }
                                    Value::scalar(Type::Str, dst)
                                }
                                Type::Bool => {
                                    let Some(src) = value.reg else {
                                        return Err(LowerError::new(
                                            "Bool-интерполяция без регистра",
                                            *span,
                                        ));
                                    };
                                    let dst = self.alloc_reg(Type::Str);
                                    self.emit(Inst::BoolToStr { dst, src });
                                    Value::scalar(Type::Str, dst)
                                }
                                Type::Char => {
                                    let Some(src) = value.reg else {
                                        return Err(LowerError::new(
                                            "Char-интерполяция без регистра",
                                            *span,
                                        ));
                                    };
                                    let dst = self.alloc_reg(Type::Str);
                                    self.emit(Inst::CharToStr { dst, src });
                                    Value::scalar(Type::Str, dst)
                                }
                                Type::Float => {
                                    let Some(src) = value.reg else {
                                        return Err(LowerError::new(
                                            "Float-интерполяция без регистра",
                                            *span,
                                        ));
                                    };
                                    let dst = self.alloc_reg(Type::Str);
                                    self.emit(Inst::FloatToStr { dst, src });
                                    Value::scalar(Type::Str, dst)
                                }
                                Type::Bytes => {
                                    let Some(src) = value.reg else {
                                        return Err(LowerError::new(
                                            "Bytes-интерполяция без регистра",
                                            *span,
                                        ));
                                    };
                                    let dst = self.alloc_reg(Type::Str);
                                    self.emit(Inst::BytesToDisplayStr { dst, src });
                                    Value::scalar(Type::Str, dst)
                                }
                                other => {
                                    return Err(LowerError::new(
                                        format!(
                                            "native-интерполяция поддерживает Str/Int/Bool/Char/Float/Bytes, `{name}` имеет {}",
                                            other.name()
                                        ),
                                        *span,
                                    ));
                                }
                            }
                        }
                    };
                    result = Some(match result {
                        None => value,
                        Some(previous) => {
                            let (Some(lhs), Some(rhs)) = (previous.reg, value.reg) else {
                                return Err(LowerError::new("интерполяция без регистра", *span));
                            };
                            let dst = self.alloc_reg(Type::Str);
                            self.emit(Inst::StrConcat { dst, lhs, rhs });
                            Value::scalar(Type::Str, dst)
                        }
                    });
                }
                result.ok_or_else(|| LowerError::new("пустая интерполяция", *span))
            }
            Expr::Solve { goal, span } => self.lower_solve(goal, *span),
            Expr::Ref { expr, .. } => self.lower_expr(expr),
            Expr::Spawn { block, .. } => self.lower_spawn(block),
            Expr::Await { expr, .. } => self.lower_await(expr),
            Expr::Bytes { value, .. } => {
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::ConstBytes {
                    dst,
                    value: value.clone(),
                });
                Ok(Value::scalar(Type::Bytes, dst))
            }
            Expr::Ident(ident) => {
                if let Some(value) = self.try_lookup(&ident.name) {
                    return Ok(value);
                }
                if let Some(info) = self.layouts.constructors.get(&ident.name).cloned() {
                    if info.fields.is_empty() {
                        return self.lower_constructor(&info, &[], ident.span);
                    }
                }
                Err(LowerError::new(
                    format!("нативный бэкенд: неизвестное имя `{}`", ident.name),
                    ident.span,
                ))
            }
            Expr::Path { segments, span } => {
                let Some(last) = segments.last() else {
                    return Err(LowerError::new("пустой путь", *span));
                };
                if let Some(info) = self.layouts.constructors.get(&last.name).cloned() {
                    if info.fields.is_empty() {
                        return self.lower_constructor(&info, &[], *span);
                    }
                }
                Err(LowerError::new(
                    format!("нативный бэкенд: неизвестный путь `{}`", last.name),
                    *span,
                ))
            }
            Expr::Match {
                scrutinee,
                arms,
                span,
            } => self.lower_match(scrutinee, arms, *span),
            Expr::Unary { op, expr, span } => {
                let value = self.lower_expr(expr)?;
                let (op, ty) = match op {
                    UnOp::Neg if value.ty == Type::Int => (UnaryOp::Neg, Type::Int),
                    UnOp::Neg if value.ty == Type::Float => (UnaryOp::Neg, Type::Float),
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
                if left.ty == Type::Bytes || right.ty == Type::Bytes {
                    return self.lower_bytes_binary(*op, left, right, *span);
                }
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
                let (name, name_span) = match callee.as_ref() {
                    Expr::Ident(ident) => (ident.name.clone(), ident.span),
                    Expr::Path { segments, span } => {
                        let Some(last) = segments.last() else {
                            return Err(LowerError::new("пустой путь вызова", *span));
                        };
                        (last.name.clone(), *span)
                    }
                    _ => {
                        return Err(LowerError::new(
                            "нативный бэкенд поддерживает только прямые вызовы функций",
                            *span,
                        ));
                    }
                };
                if name == "println" {
                    return self.lower_println(args, *span);
                }
                if name == "assert" {
                    if args.len() != 1 {
                        return Err(LowerError::new("assert ожидает Bool", *span));
                    }
                    let cond = self.lower_expr(&args[0])?;
                    if cond.ty != Type::Bool {
                        return Err(LowerError::new("assert ожидает Bool", args[0].span()));
                    }
                    let Some(cond) = cond.reg else {
                        return Err(LowerError::new("assert без регистра", args[0].span()));
                    };
                    let ok = self.fresh_label();
                    let fail = self.fresh_label();
                    self.emit(Inst::BrIf {
                        cond,
                        then_label: ok,
                        else_label: fail,
                    });
                    self.emit(Inst::Label(fail));
                    let message = self.alloc_reg(Type::Str);
                    self.emit(Inst::ConstStr {
                        dst: message,
                        value: "assert failed".to_string(),
                    });
                    self.emit(Inst::Panic(message));
                    self.emit(Inst::Label(ok));
                    return Ok(Value::unit());
                }
                if name == "assert_eq" && args.len() == 2 {
                    let left = self.lower_expr(&args[0])?;
                    let right = self.lower_expr(&args[1])?;
                    let (op, ty) = binary_type(AstBinOp::Eq, left.ty, right.ty, *span)?;
                    let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                        return Err(LowerError::new("assert_eq без регистра", *span));
                    };
                    let cond = self.alloc_reg(ty);
                    self.emit(Inst::Binary {
                        dst: cond,
                        op,
                        lhs,
                        rhs,
                    });
                    let ok = self.fresh_label();
                    let fail = self.fresh_label();
                    self.emit(Inst::BrIf {
                        cond,
                        then_label: ok,
                        else_label: fail,
                    });
                    self.emit(Inst::Label(fail));
                    let message = self.alloc_reg(Type::Str);
                    self.emit(Inst::ConstStr {
                        dst: message,
                        value: "assert_eq failed".to_string(),
                    });
                    self.emit(Inst::Panic(message));
                    self.emit(Inst::Label(ok));
                    return Ok(Value::unit());
                }
                if name == "starts_with" || name == "ends_with" {
                    if args.len() != 2 {
                        return Err(LowerError::new(format!("{name} ожидает две Str"), *span));
                    }
                    let text = self.lower_expr(&args[0])?;
                    let pattern = self.lower_expr(&args[1])?;
                    if text.ty != Type::Str || pattern.ty != Type::Str {
                        return Err(LowerError::new(format!("{name} ожидает две Str"), *span));
                    }
                    let (Some(text), Some(pattern)) = (text.reg, pattern.reg) else {
                        return Err(LowerError::new("Str без регистра", *span));
                    };
                    let dst = self.alloc_reg(Type::Bool);
                    if name == "starts_with" {
                        self.emit(Inst::StrStartsWith { dst, text, pattern });
                    } else {
                        self.emit(Inst::StrEndsWith { dst, text, pattern });
                    }
                    return Ok(Value::scalar(Type::Bool, dst));
                }
                if name == "trim" {
                    if args.len() != 1 {
                        return Err(LowerError::new("trim ожидает Str", *span));
                    }
                    let text = self.lower_expr(&args[0])?;
                    if text.ty != Type::Str {
                        return Err(LowerError::new("trim ожидает Str", args[0].span()));
                    }
                    let Some(src) = text.reg else {
                        return Err(LowerError::new("Str без регистра", args[0].span()));
                    };
                    let dst = self.alloc_reg(Type::Str);
                    self.emit(Inst::StrTrim { dst, src });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                if name == "split_whitespace" {
                    if args.len() != 1 {
                        return Err(LowerError::new("split_whitespace ожидает Str", *span));
                    }
                    let text = self.lower_expr(&args[0])?;
                    if text.ty != Type::Str {
                        return Err(LowerError::new(
                            "split_whitespace ожидает Str",
                            args[0].span(),
                        ));
                    }
                    let Some(text) = text.reg else {
                        return Err(LowerError::new("Str без регистра", args[0].span()));
                    };
                    let ty = Type::List(ElemType::Str);
                    let dst = self.alloc_reg(ty);
                    self.emit(Inst::StrSplitWhitespace { dst, text });
                    return Ok(Value::scalar(ty, dst));
                }
                if name == "split" {
                    if args.len() != 2 {
                        return Err(LowerError::new("split ожидает две Str", *span));
                    }
                    let text = self.lower_expr(&args[0])?;
                    let separator = self.lower_expr(&args[1])?;
                    if text.ty != Type::Str || separator.ty != Type::Str {
                        return Err(LowerError::new("split ожидает две Str", *span));
                    }
                    let (Some(text), Some(separator)) = (text.reg, separator.reg) else {
                        return Err(LowerError::new("split без регистра", *span));
                    };
                    let ty = Type::List(ElemType::Str);
                    let dst = self.alloc_reg(ty);
                    self.emit(Inst::StrSplit {
                        dst,
                        text,
                        separator,
                    });
                    return Ok(Value::scalar(ty, dst));
                }
                if name == "replace" {
                    if args.len() != 3 {
                        return Err(LowerError::new("replace ожидает три Str", *span));
                    }
                    let text = self.lower_expr(&args[0])?;
                    let from = self.lower_expr(&args[1])?;
                    let to = self.lower_expr(&args[2])?;
                    if text.ty != Type::Str || from.ty != Type::Str || to.ty != Type::Str {
                        return Err(LowerError::new("replace ожидает три Str", *span));
                    }
                    let (Some(text), Some(from), Some(to)) = (text.reg, from.reg, to.reg) else {
                        return Err(LowerError::new("replace без регистра", *span));
                    };
                    let dst = self.alloc_reg(Type::Str);
                    self.emit(Inst::StrReplace {
                        dst,
                        text,
                        from,
                        to,
                    });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                if name == "slice" {
                    if args.len() != 3 {
                        return Err(LowerError::new("slice ожидает Str, Int и Int", *span));
                    }
                    let text = self.lower_expr(&args[0])?;
                    let start = self.lower_expr(&args[1])?;
                    let end = self.lower_expr(&args[2])?;
                    if text.ty != Type::Str || start.ty != Type::Int || end.ty != Type::Int {
                        return Err(LowerError::new("slice ожидает Str, Int и Int", *span));
                    }
                    let (Some(src), Some(start), Some(end)) = (text.reg, start.reg, end.reg) else {
                        return Err(LowerError::new("slice без регистра", *span));
                    };
                    let dst = self.alloc_reg(Type::Str);
                    self.emit(Inst::StrSlice {
                        dst,
                        src,
                        start,
                        end,
                    });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                if name == "elf_section_offset"
                    || name == "elf_section_size"
                    || name == "elf_section_addr"
                    || name == "elf_section_exists"
                {
                    if args.len() != 2 {
                        return Err(LowerError::new(
                            format!("{name} ожидает Bytes и Str"),
                            *span,
                        ));
                    }
                    let data = self.lower_expr(&args[0])?;
                    let section = self.lower_expr(&args[1])?;
                    if data.ty != Type::Bytes || section.ty != Type::Str {
                        return Err(LowerError::new(
                            format!("{name} ожидает Bytes и Str"),
                            *span,
                        ));
                    }
                    let (Some(data), Some(section)) = (data.reg, section.reg) else {
                        return Err(LowerError::new("ELF-аргумент без регистра", *span));
                    };
                    let (field, ty) = match name.as_str() {
                        "elf_section_exists" => (0u8, Type::Bool),
                        "elf_section_offset" => (1u8, Type::Int),
                        "elf_section_size" => (2u8, Type::Int),
                        _ => (3u8, Type::Int),
                    };
                    let dst = self.alloc_reg(ty);
                    self.emit(Inst::ElfSection {
                        dst,
                        data,
                        name: section,
                        field,
                    });
                    return Ok(Value::scalar(ty, dst));
                }
                if name == "elf_is_valid" {
                    if args.len() != 1 {
                        return Err(LowerError::new("elf_is_valid ожидает Bytes", *span));
                    }
                    let data = self.lower_expr(&args[0])?;
                    if data.ty != Type::Bytes {
                        return Err(LowerError::new(
                            "elf_is_valid ожидает Bytes",
                            args[0].span(),
                        ));
                    }
                    let Some(src) = data.reg else {
                        return Err(LowerError::new("Bytes без регистра", args[0].span()));
                    };
                    let dst = self.alloc_reg(Type::Bool);
                    self.emit(Inst::ElfIsValid { dst, src });
                    return Ok(Value::scalar(Type::Bool, dst));
                }
                if name == "read_u32_le" || name == "read_u64_le" {
                    if args.len() != 2 {
                        return Err(LowerError::new(
                            format!("{name} ожидает Bytes и Int"),
                            *span,
                        ));
                    }
                    let data = self.lower_expr(&args[0])?;
                    let offset = self.lower_expr(&args[1])?;
                    if data.ty != Type::Bytes || offset.ty != Type::Int {
                        return Err(LowerError::new(
                            format!("{name} ожидает Bytes и Int"),
                            *span,
                        ));
                    }
                    let (Some(src), Some(offset)) = (data.reg, offset.reg) else {
                        return Err(LowerError::new("Bytes без регистра", *span));
                    };
                    let dst = self.alloc_reg(Type::Int);
                    if name == "read_u32_le" {
                        self.emit(Inst::ReadU32Le { dst, src, offset });
                    } else {
                        self.emit(Inst::ReadU64Le { dst, src, offset });
                    }
                    return Ok(Value::scalar(Type::Int, dst));
                }
                if name == "write_u32_le" || name == "write_u64_le" {
                    if args.len() != 3 {
                        return Err(LowerError::new(
                            format!("{name} ожидает Bytes, Int и Int"),
                            *span,
                        ));
                    }
                    let data = self.lower_expr(&args[0])?;
                    let offset = self.lower_expr(&args[1])?;
                    let value = self.lower_expr(&args[2])?;
                    if data.ty != Type::Bytes || offset.ty != Type::Int || value.ty != Type::Int {
                        return Err(LowerError::new(
                            format!("{name} ожидает Bytes, Int и Int"),
                            *span,
                        ));
                    }
                    let (Some(src), Some(offset), Some(value)) = (data.reg, offset.reg, value.reg)
                    else {
                        return Err(LowerError::new("Bytes без регистра", *span));
                    };
                    let dst = self.alloc_reg(Type::Bytes);
                    if name == "write_u32_le" {
                        self.emit(Inst::WriteU32Le {
                            dst,
                            src,
                            offset,
                            value,
                        });
                    } else {
                        self.emit(Inst::WriteU64Le {
                            dst,
                            src,
                            offset,
                            value,
                        });
                    }
                    return Ok(Value::scalar(Type::Bytes, dst));
                }
                if name == "fmt_fixed" {
                    if args.len() != 2 {
                        return Err(LowerError::new("fmt_fixed ожидает Float и Int", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    let digits = self.lower_expr(&args[1])?;
                    if value.ty != Type::Float || digits.ty != Type::Int {
                        return Err(LowerError::new("fmt_fixed ожидает Float и Int", *span));
                    }
                    let (Some(value), Some(digits)) = (value.reg, digits.reg) else {
                        return Err(LowerError::new("fmt_fixed без регистра", *span));
                    };
                    let dst = self.alloc_reg(Type::Str);
                    self.emit(Inst::FmtFixed { dst, value, digits });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                if name == "parse_float" {
                    if args.len() != 1 {
                        return Err(LowerError::new("parse_float ожидает Str", *span));
                    }
                    let text = self.lower_expr(&args[0])?;
                    if text.ty != Type::Str {
                        return Err(LowerError::new("parse_float ожидает Str", args[0].span()));
                    }
                    let Some(src) = text.reg else {
                        return Err(LowerError::new("Str без регистра", args[0].span()));
                    };
                    let dst = self.alloc_reg(Type::Float);
                    self.emit(Inst::ParseFloat { dst, src });
                    return Ok(Value::scalar(Type::Float, dst));
                }
                if name == "parse_int" {
                    if args.len() != 1 {
                        return Err(LowerError::new("parse_int ожидает Str", *span));
                    }
                    let text = self.lower_expr(&args[0])?;
                    if text.ty != Type::Str {
                        return Err(LowerError::new("parse_int ожидает Str", args[0].span()));
                    }
                    let Some(src) = text.reg else {
                        return Err(LowerError::new("Str без регистра", args[0].span()));
                    };
                    let dst = self.alloc_reg(Type::Int);
                    self.emit(Inst::ParseInt { dst, src });
                    return Ok(Value::scalar(Type::Int, dst));
                }
                if name == "fmt_hex" || name == "fmt_bin" {
                    if args.len() != 1 {
                        return Err(LowerError::new(format!("{name} ожидает один Int"), *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    if value.ty != Type::Int {
                        return Err(LowerError::new(
                            format!("{name} ожидает Int"),
                            args[0].span(),
                        ));
                    }
                    let Some(src) = value.reg else {
                        return Err(LowerError::new("fmt без регистра", args[0].span()));
                    };
                    let prefix = self.alloc_reg(Type::Str);
                    self.emit(Inst::ConstStr {
                        dst: prefix,
                        value: if name == "fmt_hex" { "0x" } else { "0b" }.to_string(),
                    });
                    let digits = self.alloc_reg(Type::Str);
                    self.emit(Inst::IntToStrFmt {
                        dst: digits,
                        src,
                        base: if name == "fmt_hex" { 16 } else { 2 },
                        width: 0,
                        uppercase: false,
                    });
                    let dst = self.alloc_reg(Type::Str);
                    self.emit(Inst::StrConcat {
                        dst,
                        lhs: prefix,
                        rhs: digits,
                    });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                if name == "cancel" {
                    if args.len() != 1 {
                        return Err(LowerError::new("cancel ожидает одну задачу", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    if let Some(task) = value.reg {
                        if self.task_types.contains_key(&task) {
                            self.emit(Inst::TaskCancel { task });
                        }
                    }
                    return Ok(Value::unit());
                }
                if name == "sleep" && args.len() == 1 {
                    let value = self.lower_expr(&args[0])?;
                    if value.ty != Type::Int {
                        return Err(LowerError::new("sleep ожидает Int-миллисекунды", *span));
                    }
                    let Some(reg) = value.reg else {
                        return Err(LowerError::new("sleep без регистра", args[0].span()));
                    };
                    self.emit(Inst::Sleep { millis: reg });
                    return Ok(Value::unit());
                }
                if name == "exit" {
                    if args.len() != 1 {
                        return Err(LowerError::new("exit ожидает один Int", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    if value.ty != Type::Int {
                        return Err(LowerError::new("exit ожидает Int", args[0].span()));
                    }
                    let Some(reg) = value.reg else {
                        return Err(LowerError::new("exit без регистра", args[0].span()));
                    };
                    self.emit(Inst::Exit(reg));
                    return Ok(Value::unit());
                }
                if name == "panic" {
                    if args.len() != 1 {
                        return Err(LowerError::new("panic ожидает один Str", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    if value.ty != Type::Str {
                        return Err(LowerError::new("panic ожидает Str", args[0].span()));
                    }
                    let Some(reg) = value.reg else {
                        return Err(LowerError::new("panic без регистра", args[0].span()));
                    };
                    self.emit(Inst::Panic(reg));
                    return Ok(Value::unit());
                }
                if name == "len" && args.len() == 1 {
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
                    if value.ty == Type::Bytes {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Bytes без регистра", args[0].span()));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::BytesLen { dst, src });
                        return Ok(Value::scalar(Type::Int, dst));
                    }
                    return Err(LowerError::new(
                        "нативный `len` пока поддерживает Str, List и Bytes",
                        args[0].span(),
                    ));
                }
                if let Some(value) = self.lower_bytes_builtin(&name, args, *span)? {
                    return Ok(value);
                }
                if let Some(info) = self.layouts.constructors.get(&name).cloned() {
                    return self.lower_constructor(&info, args, *span);
                }
                let Some(signature) = self.signatures.get(&name).cloned() else {
                    return Err(LowerError::new(
                        format!("неизвестная функция `{name}`"),
                        name_span,
                    ));
                };
                if args.len() != signature.params.len() {
                    return Err(LowerError::new(
                        format!(
                            "`{name}` ожидает {} аргументов, получено {}",
                            signature.params.len(),
                            args.len()
                        ),
                        *span,
                    ));
                }
                let mut lowered = Vec::new();
                for (arg, expected) in args.iter().zip(signature.params.iter()) {
                    let value = self.lower_expr_expected(arg, *expected)?;
                    if value.ty != *expected {
                        return Err(LowerError::new(
                            format!(
                                "аргумент `{name}` ожидает {}, получено {}",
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
                if signature.is_async {
                    let ret = signature.ret;
                    return self.lower_forked(|lowerer| {
                        let dst = if ret == Type::Unit {
                            None
                        } else {
                            Some(lowerer.alloc_reg(ret))
                        };
                        lowerer.emit(Inst::Call {
                            dst,
                            function: name,
                            args: lowered,
                        });
                        Ok(match dst {
                            Some(reg) => Value::scalar(ret, reg),
                            None => Value::unit(),
                        })
                    });
                }
                let dst = if signature.ret == Type::Unit {
                    None
                } else {
                    Some(self.alloc_reg(signature.ret))
                };
                self.emit(Inst::Call {
                    dst,
                    function: name,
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

    fn lower_spawn(&mut self, block: &Block) -> Result<Value, LowerError> {
        self.lower_forked(|lowerer| lowerer.lower_block(block))
    }

    fn lower_forked<F>(&mut self, child: F) -> Result<Value, LowerError>
    where
        F: FnOnce(&mut Self) -> Result<Value, LowerError>,
    {
        let task = self.alloc_reg(Type::Int);
        self.emit(Inst::SpawnBegin { dst: task });
        let pid = self.alloc_reg(Type::Int);
        self.emit(Inst::TaskPid { dst: pid, task });
        let zero = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt {
            dst: zero,
            value: 0,
        });
        let is_child = self.alloc_reg(Type::Bool);
        self.emit(Inst::Binary {
            dst: is_child,
            op: BinaryOp::Eq,
            lhs: pid,
            rhs: zero,
        });
        let child_label = self.fresh_label();
        let parent_label = self.fresh_label();
        let end_label = self.fresh_label();
        self.emit(Inst::BrIf {
            cond: is_child,
            then_label: child_label,
            else_label: parent_label,
        });
        self.emit(Inst::Label(child_label));
        let value = child(self)?;
        let supported = matches!(
            value.ty,
            Type::Unit
                | Type::Int
                | Type::Float
                | Type::Bool
                | Type::Char
                | Type::Str
                | Type::Bytes
        );
        if !supported {
            return Err(LowerError::new(
                format!("native spawn пока не умеет возвращать {}", value.ty.name()),
                Span::default(),
            ));
        }
        self.emit(Inst::TaskReturn {
            task,
            value: value.reg,
            ty: value.ty,
        });
        self.emit(Inst::Jump(end_label));
        self.emit(Inst::Label(parent_label));
        self.task_types.insert(task, value.ty);
        self.emit(Inst::Jump(end_label));
        self.emit(Inst::Label(end_label));
        Ok(Value::scalar(Type::Int, task))
    }

    fn lower_await(&mut self, expr: &Expr) -> Result<Value, LowerError> {
        let value = self.lower_expr(expr)?;
        if let Some(reg) = value.reg {
            if let Some(ty) = self.task_types.get(&reg).copied() {
                let dst = if ty == Type::Unit {
                    None
                } else {
                    Some(self.alloc_reg(ty))
                };
                self.emit(Inst::Await { dst, task: reg, ty });
                return Ok(match dst {
                    Some(reg) => Value::scalar(ty, reg),
                    None => Value::unit(),
                });
            }
        }
        Ok(value)
    }

    fn lower_solve(&mut self, goal: &pl_ast::LogicGoal, span: Span) -> Result<Value, LowerError> {
        let vars = pl_logic::query_variable_names(goal);
        let solutions = self
            .logic
            .solve(goal)
            .map_err(|error| LowerError::new(format!("native solve: {error}"), span))?;
        if solutions.is_empty() {
            let record = self.layouts.intern_record(Vec::new());
            let ty = Type::List(ElemType::Record(record));
            let dst = self.alloc_reg(ty);
            self.emit(Inst::ListMake {
                dst,
                elem: ElemType::Record(record),
                elems: Vec::new(),
            });
            return Ok(Value::scalar(ty, dst));
        }
        let mut fields = Vec::new();
        for name in &vars {
            let term = solutions[0].get(name).ok_or_else(|| {
                LowerError::new(format!("native solve: нет значения для `{name}`"), span)
            })?;
            fields.push((name.clone(), self.logic_term_elem(term, span)?));
        }
        let record = self.layouts.intern_record(fields);
        let layout = self.layouts.records[record.0 as usize].clone();
        let mut elems = Vec::new();
        for solution in &solutions {
            let mut values = Vec::new();
            for field in &layout.fields {
                let term = solution.get(&field.name).ok_or_else(|| {
                    LowerError::new(format!("native solve: нет поля `{}`", field.name), span)
                })?;
                values.push(self.logic_term_reg(term, span)?);
            }
            let dst = self.alloc_reg(Type::Record(record));
            self.emit(Inst::RecordMake {
                dst,
                record,
                values,
            });
            elems.push(dst);
        }
        let ty = Type::List(ElemType::Record(record));
        let dst = self.alloc_reg(ty);
        self.emit(Inst::ListMake {
            dst,
            elem: ElemType::Record(record),
            elems,
        });
        Ok(Value::scalar(ty, dst))
    }

    fn logic_term_elem(&mut self, term: &LogicTerm, span: Span) -> Result<ElemType, LowerError> {
        match term {
            LogicTerm::Int { .. } => Ok(ElemType::Int),
            LogicTerm::Float { .. } => Ok(ElemType::Float),
            LogicTerm::Bool { .. } => Ok(ElemType::Bool),
            LogicTerm::Str { .. } => Ok(ElemType::Str),
            LogicTerm::List { items, .. } => {
                let Some(first) = items.first() else {
                    return Err(LowerError::new(
                        "native solve: пустой список в решении не типизируется",
                        span,
                    ));
                };
                let elem = self.logic_term_elem(first, span)?;
                Ok(elem)
            }
            LogicTerm::Record { fields, .. } => {
                let mut lowered = Vec::new();
                for (name, value) in fields {
                    lowered.push((name.name.clone(), self.logic_term_elem(value, span)?));
                }
                Ok(ElemType::Record(self.layouts.intern_record(lowered)))
            }
            other => Err(LowerError::new(
                format!(
                    "native solve: тип {} пока не поддерживается",
                    logic_term_kind(other)
                ),
                span,
            )),
        }
    }

    fn logic_term_reg(&mut self, term: &LogicTerm, span: Span) -> Result<Reg, LowerError> {
        match term {
            LogicTerm::Int { value, .. } => {
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt { dst, value: *value });
                Ok(dst)
            }
            LogicTerm::Float { value, .. } => {
                let dst = self.alloc_reg(Type::Float);
                self.emit(Inst::ConstFloat { dst, value: *value });
                Ok(dst)
            }
            LogicTerm::Bool { value, .. } => {
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::ConstBool { dst, value: *value });
                Ok(dst)
            }
            LogicTerm::Str { value, .. } => {
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::ConstStr {
                    dst,
                    value: value.clone(),
                });
                Ok(dst)
            }
            LogicTerm::List { items, .. } => {
                let Some(first) = items.first() else {
                    return Err(LowerError::new(
                        "native solve: пустой список в решении не типизируется",
                        span,
                    ));
                };
                let elem = self.logic_term_elem(first, span)?;
                let mut elems = Vec::new();
                for item in items {
                    elems.push(self.logic_term_reg(item, span)?);
                }
                let ty = Type::List(elem);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListMake { dst, elem, elems });
                Ok(dst)
            }
            LogicTerm::Record { fields, .. } => {
                let mut lowered = Vec::new();
                for (name, value) in fields {
                    lowered.push((name.name.clone(), self.logic_term_elem(value, span)?));
                }
                let record = self.layouts.intern_record(lowered);
                let layout = self.layouts.records[record.0 as usize].clone();
                let mut values = Vec::new();
                for field in &layout.fields {
                    let (_, value) = fields
                        .iter()
                        .find(|(name, _)| name.name == field.name)
                        .ok_or_else(|| {
                            LowerError::new(
                                format!("native solve: нет поля `{}`", field.name),
                                span,
                            )
                        })?;
                    values.push(self.logic_term_reg(value, span)?);
                }
                let dst = self.alloc_reg(Type::Record(record));
                self.emit(Inst::RecordMake {
                    dst,
                    record,
                    values,
                });
                Ok(dst)
            }
            other => Err(LowerError::new(
                format!(
                    "native solve: значение {} пока не поддерживается",
                    logic_term_kind(other)
                ),
                span,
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
                    if !value.contains('{') && !value.contains('}') {
                        self.emit(Inst::PrintStr(format!("{value}\n")));
                        return Ok(Value::unit());
                    }
                }
                let value = self.lower_expr(arg)?;
                match (value.ty, value.reg) {
                    (Type::Unit, _) => {
                        self.emit(Inst::PrintStr("\n".to_string()));
                    }
                    (Type::Int, Some(reg)) => {
                        self.emit(Inst::PrintInt(reg));
                    }
                    (Type::Float, Some(reg)) => {
                        self.emit(Inst::PrintFloat(reg));
                    }
                    (Type::Bool, Some(reg)) => self.lower_print_bool(reg),
                    (Type::Str, Some(reg)) => {
                        self.emit(Inst::PrintStrValue(reg));
                    }
                    (Type::Char, Some(reg)) => {
                        self.emit(Inst::PrintChar(reg));
                    }
                    (Type::Bytes, Some(reg)) => {
                        self.emit(Inst::PrintBytes(reg));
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
            Type::Float => Ok(ElemType::Float),
            Type::Bool => Ok(ElemType::Bool),
            Type::Str => Ok(ElemType::Str),
            Type::Char => Ok(ElemType::Char),
            Type::Bytes => Ok(ElemType::Bytes),
            Type::Adt(id) => Ok(ElemType::Adt(id)),
            Type::Record(id) => Ok(ElemType::Record(id)),
            other => Err(LowerError::new(
                format!(
                    "значение типа {} пока не поддерживается здесь",
                    other.name()
                ),
                span,
            )),
        }
    }

    fn lower_constructor(
        &mut self,
        info: &ConstructorInfo,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, LowerError> {
        if args.len() != info.fields.len() {
            return Err(LowerError::new(
                format!(
                    "конструктор ожидает {} аргументов, получено {}",
                    info.fields.len(),
                    args.len()
                ),
                span,
            ));
        }
        let mut values = Vec::new();
        for (arg, expected) in args.iter().zip(info.fields.iter()) {
            let value = self.lower_expr(arg)?;
            if value.ty != expected.ty() {
                return Err(LowerError::new(
                    format!(
                        "аргумент конструктора ожидает {}, получено {}",
                        expected.ty().name(),
                        value.ty.name()
                    ),
                    arg.span(),
                ));
            }
            let Some(reg) = value.reg else {
                return Err(LowerError::new(
                    "аргумент конструктора без регистра",
                    arg.span(),
                ));
            };
            values.push(reg);
        }
        let dst = self.alloc_reg(Type::Adt(info.adt));
        self.emit(Inst::AdtMake {
            dst,
            adt: info.adt,
            variant: info.variant,
            values,
        });
        Ok(Value::scalar(Type::Adt(info.adt), dst))
    }

    fn combine_cond(&mut self, cond: &mut Option<Reg>, new: Reg) {
        match cond.take() {
            None => *cond = Some(new),
            Some(previous) => {
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst,
                    op: BinaryOp::And,
                    lhs: previous,
                    rhs: new,
                });
                *cond = Some(dst);
            }
        }
    }

    fn emit_default(&mut self, ty: Type, span: Span) -> Result<Reg, LowerError> {
        let dst = self.alloc_reg(ty);
        match ty {
            Type::Int => self.emit(Inst::ConstInt { dst, value: 0 }),
            Type::Float => self.emit(Inst::ConstFloat { dst, value: 0.0 }),
            Type::Bool => self.emit(Inst::ConstBool { dst, value: false }),
            Type::Str => self.emit(Inst::ConstStr {
                dst,
                value: String::new(),
            }),
            Type::Char => self.emit(Inst::ConstInt { dst, value: 0 }),
            Type::Bytes => self.emit(Inst::ConstBytes {
                dst,
                value: Vec::new(),
            }),
            Type::List(elem) => self.emit(Inst::ListMake {
                dst,
                elem,
                elems: Vec::new(),
            }),
            Type::Record(_) | Type::Adt(_) => {
                self.emit(Inst::ConstInt { dst, value: 0 });
            }
            Type::Unit => {
                return Err(LowerError::new("у () нет значения по умолчанию", span));
            }
        }
        Ok(dst)
    }

    fn lower_constructor_pattern(
        &mut self,
        info: &ConstructorInfo,
        args: &[Pattern],
        source: Reg,
        source_ty: Type,
        cond: &mut Option<Reg>,
        span: Span,
    ) -> Result<(), LowerError> {
        let Type::Adt(adt) = source_ty else {
            return Err(LowerError::new("конструкторный паттерн ожидает ADT", span));
        };
        if adt != info.adt {
            return Err(LowerError::new("конструктор из другого ADT", span));
        }
        if args.len() != info.fields.len() {
            return Err(LowerError::new(
                "несовпадение числа полей конструктора",
                span,
            ));
        }
        let tag = self.alloc_reg(Type::Int);
        self.emit(Inst::AdtTag {
            dst: tag,
            src: source,
        });
        let expected = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt {
            dst: expected,
            value: i64::from(info.variant),
        });
        let equal = self.alloc_reg(Type::Bool);
        self.emit(Inst::Binary {
            dst: equal,
            op: BinaryOp::Eq,
            lhs: tag,
            rhs: expected,
        });
        self.combine_cond(cond, equal);
        for (index, (arg, field)) in args.iter().zip(info.fields.iter()).enumerate() {
            let field_reg = self.alloc_reg(field.ty());
            self.emit(Inst::FieldLoad {
                dst: field_reg,
                base: source,
                offset: 8 + (index as u32) * 8,
                ty: *field,
            });
            self.lower_pattern(arg, field_reg, field.ty(), cond)?;
        }
        Ok(())
    }

    fn lower_pattern(
        &mut self,
        pattern: &Pattern,
        source: Reg,
        source_ty: Type,
        cond: &mut Option<Reg>,
    ) -> Result<(), LowerError> {
        match pattern {
            Pattern::Wildcard { .. } => Ok(()),
            Pattern::Ident(ident) => {
                if let Some(info) = self.layouts.constructors.get(&ident.name).cloned() {
                    if info.fields.is_empty() {
                        return self.lower_constructor_pattern(
                            &info,
                            &[],
                            source,
                            source_ty,
                            cond,
                            ident.span,
                        );
                    }
                    return Err(LowerError::new(
                        format!(
                            "конструктор `{}` требует {} аргументов",
                            ident.name,
                            info.fields.len()
                        ),
                        ident.span,
                    ));
                }
                self.define(ident.name.clone(), Value::scalar(source_ty, source));
                Ok(())
            }
            Pattern::Literal { value, span } => {
                let literal = match (value, source_ty) {
                    (Literal::Int(value), Type::Int) => {
                        let reg = self.alloc_reg(Type::Int);
                        self.emit(Inst::ConstInt {
                            dst: reg,
                            value: *value,
                        });
                        reg
                    }
                    (Literal::Bool(value), Type::Bool) => {
                        let reg = self.alloc_reg(Type::Bool);
                        self.emit(Inst::ConstBool {
                            dst: reg,
                            value: *value,
                        });
                        reg
                    }
                    (Literal::Str(value), Type::Str) => {
                        let reg = self.alloc_reg(Type::Str);
                        self.emit(Inst::ConstStr {
                            dst: reg,
                            value: value.clone(),
                        });
                        reg
                    }
                    (Literal::Char(value), Type::Char) => {
                        let reg = self.alloc_reg(Type::Char);
                        self.emit(Inst::ConstInt {
                            dst: reg,
                            value: *value as i64,
                        });
                        reg
                    }
                    _ => {
                        return Err(LowerError::new(
                            "литеральный паттерн не совпадает с типом match",
                            *span,
                        ));
                    }
                };
                let equal = self.alloc_reg(Type::Bool);
                if source_ty == Type::Str {
                    self.emit(Inst::StrEq {
                        dst: equal,
                        lhs: source,
                        rhs: literal,
                    });
                } else {
                    self.emit(Inst::Binary {
                        dst: equal,
                        op: BinaryOp::Eq,
                        lhs: source,
                        rhs: literal,
                    });
                }
                self.combine_cond(cond, equal);
                Ok(())
            }
            Pattern::Constructor { path, args, span } => {
                let Some(name) = path.last() else {
                    return Err(LowerError::new("пустой конструктор в паттерне", *span));
                };
                let Some(info) = self.layouts.constructors.get(&name.name).cloned() else {
                    return Err(LowerError::new(
                        format!("неизвестный конструктор `{}`", name.name),
                        *span,
                    ));
                };
                self.lower_constructor_pattern(&info, args, source, source_ty, cond, *span)
            }
            Pattern::Record { fields, span } => {
                let Type::Record(id) = source_ty else {
                    return Err(LowerError::new("record-паттерн ожидает запись", *span));
                };
                let layout = self.layouts.records[id.0 as usize].clone();
                for (name, pattern) in fields {
                    let Some((index, field)) = layout
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, field)| field.name == name.name)
                    else {
                        return Err(LowerError::new(
                            format!("в записи нет поля `{}`", name.name),
                            name.span,
                        ));
                    };
                    let field_reg = self.alloc_reg(field.ty.ty());
                    self.emit(Inst::FieldLoad {
                        dst: field_reg,
                        base: source,
                        offset: (index as u32) * 8,
                        ty: field.ty,
                    });
                    match pattern {
                        Some(pattern) => {
                            self.lower_pattern(pattern, field_reg, field.ty.ty(), cond)?;
                        }
                        None => {
                            self.define(name.name.clone(), Value::scalar(field.ty.ty(), field_reg))
                        }
                    }
                }
                Ok(())
            }
            Pattern::Or { span, .. } => Err(LowerError::new(
                "or-паттерны в native пока не поддерживаются",
                *span,
            )),
            Pattern::List { items, rest, span } => {
                let Type::List(elem) = source_ty else {
                    return Err(LowerError::new("list-паттерн ожидает список", *span));
                };
                let len = self.alloc_reg(Type::Int);
                self.emit(Inst::ListLen {
                    dst: len,
                    src: source,
                });
                let expected = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: expected,
                    value: items.len() as i64,
                });
                let check = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: check,
                    op: if rest.is_some() {
                        BinaryOp::Ge
                    } else {
                        BinaryOp::Eq
                    },
                    lhs: len,
                    rhs: expected,
                });
                self.combine_cond(cond, check);
                for (index, pattern) in items.iter().enumerate() {
                    let index_reg = self.alloc_reg(Type::Int);
                    self.emit(Inst::ConstInt {
                        dst: index_reg,
                        value: index as i64,
                    });
                    let item = self.alloc_reg(elem.ty());
                    self.emit(Inst::ListIndexSafe {
                        dst: item,
                        list: source,
                        index: index_reg,
                        elem,
                    });
                    self.lower_pattern(pattern, item, elem.ty(), cond)?;
                }
                if let Some(rest) = rest {
                    match rest.as_ref() {
                        Pattern::Wildcard { .. } => {}
                        Pattern::Ident(ident) => {
                            let start = self.alloc_reg(Type::Int);
                            self.emit(Inst::ConstInt {
                                dst: start,
                                value: items.len() as i64,
                            });
                            let dst = self.alloc_reg(Type::List(elem));
                            self.emit(Inst::ListSlice {
                                dst,
                                src: source,
                                start,
                                elem,
                            });
                            self.define(ident.name.clone(), Value::scalar(Type::List(elem), dst));
                        }
                        other => {
                            return Err(LowerError::new(
                                "rest-паттерн в native должен быть именем или `_`",
                                other.span(),
                            ));
                        }
                    }
                }
                Ok(())
            }
            Pattern::Tuple { span, .. } => Err(LowerError::new(
                "tuple-паттерны в native пока не поддерживаются",
                *span,
            )),
        }
    }

    fn expand_or_arms(&self, arms: &[MatchArm], span: Span) -> Result<Vec<MatchArm>, LowerError> {
        let mut expanded = Vec::new();
        for arm in arms {
            let mut alternatives = Vec::new();
            flatten_or_pattern(&arm.pattern, &mut alternatives);
            let mut expected_bindings: Option<BTreeSet<String>> = None;
            for alternative in &alternatives {
                let mut bindings = BTreeSet::new();
                self.collect_pattern_bindings(alternative, &mut bindings);
                match &expected_bindings {
                    None => expected_bindings = Some(bindings),
                    Some(expected) if *expected == bindings => {}
                    Some(_) => {
                        return Err(LowerError::new(
                            "or-паттерны в native требуют одинаковых привязок",
                            span,
                        ));
                    }
                }
                expanded.push(MatchArm {
                    pattern: alternative.clone(),
                    guard: arm.guard.clone(),
                    body: arm.body.clone(),
                    span: arm.span,
                });
            }
        }
        Ok(expanded)
    }

    fn collect_pattern_bindings(&self, pattern: &Pattern, out: &mut BTreeSet<String>) {
        match pattern {
            Pattern::Wildcard { .. } | Pattern::Literal { .. } => {}
            Pattern::Ident(ident) => {
                if !self.layouts.constructors.contains_key(&ident.name) {
                    out.insert(ident.name.clone());
                }
            }
            Pattern::List { items, rest, .. } => {
                for item in items {
                    self.collect_pattern_bindings(item, out);
                }
                if let Some(rest) = rest {
                    self.collect_pattern_bindings(rest, out);
                }
            }
            Pattern::Tuple { items, .. } => {
                for item in items {
                    self.collect_pattern_bindings(item, out);
                }
            }
            Pattern::Record { fields, .. } => {
                for (name, pattern) in fields {
                    if let Some(pattern) = pattern {
                        self.collect_pattern_bindings(pattern, out);
                    } else {
                        out.insert(name.name.clone());
                    }
                }
            }
            Pattern::Constructor { args, .. } => {
                for arg in args {
                    self.collect_pattern_bindings(arg, out);
                }
            }
            Pattern::Or { left, right, .. } => {
                self.collect_pattern_bindings(left, out);
                self.collect_pattern_bindings(right, out);
            }
        }
    }

    fn lower_match(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
        span: Span,
    ) -> Result<Value, LowerError> {
        let expanded = self.expand_or_arms(arms, span)?;
        let arms = expanded.as_slice();
        let value = self.lower_expr(scrutinee)?;
        let Some(source) = value.reg else {
            return Err(LowerError::new("match по значению без регистра", span));
        };
        let source_ty = value.ty;
        let fallback = self.fresh_label();
        let end = self.fresh_label();
        let mut result: Option<(Type, Reg)> = None;

        for (index, arm) in arms.iter().enumerate() {
            let body_label = self.fresh_label();
            let fail = if index + 1 == arms.len() {
                fallback
            } else {
                self.fresh_label()
            };
            self.locals.push(HashMap::new());
            let mut cond = None;
            self.lower_pattern(&arm.pattern, source, source_ty, &mut cond)?;
            if let Some(cond) = cond {
                self.emit(Inst::BrIf {
                    cond,
                    then_label: body_label,
                    else_label: fail,
                });
            } else {
                self.emit(Inst::Jump(body_label));
            }
            self.emit(Inst::Label(body_label));
            if let Some(guard) = &arm.guard {
                let guard = self.lower_expr(guard)?;
                if guard.ty != Type::Bool {
                    return Err(LowerError::new("guard должен быть Bool", arm.span));
                }
                let Some(guard) = guard.reg else {
                    return Err(LowerError::new("guard без регистра", arm.span));
                };
                let ok = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: guard,
                    then_label: ok,
                    else_label: fail,
                });
                self.emit(Inst::Label(ok));
            }
            let body = self.lower_expr(&arm.body)?;
            if body.ty != Type::Unit {
                match &result {
                    None => {
                        let dst = self.alloc_reg(body.ty);
                        result = Some((body.ty, dst));
                    }
                    Some((ty, _)) if *ty == body.ty => {}
                    Some((ty, _)) => {
                        return Err(LowerError::new(
                            format!(
                                "ветви match имеют разные типы: {} и {}",
                                ty.name(),
                                body.ty.name()
                            ),
                            arm.body.span(),
                        ));
                    }
                }
                let (_, dst) = result.expect("result allocated");
                let Some(src) = body.reg else {
                    return Err(LowerError::new("ветвь match без регистра", arm.body.span()));
                };
                self.emit(Inst::Copy { dst, src });
            }
            self.locals.pop();
            self.emit(Inst::Jump(end));
            if index + 1 != arms.len() {
                self.emit(Inst::Label(fail));
            }
        }

        self.emit(Inst::Label(fallback));
        if let Some((ty, dst)) = result {
            let fallback_value = self.emit_default(ty, span)?;
            self.emit(Inst::Copy {
                dst,
                src: fallback_value,
            });
        }
        self.emit(Inst::Jump(end));
        self.emit(Inst::Label(end));

        Ok(match result {
            Some((ty, reg)) => Value::scalar(ty, reg),
            None => Value::unit(),
        })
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

    fn lower_expr_expected(&mut self, expr: &Expr, expected: Type) -> Result<Value, LowerError> {
        if let Expr::List { items, span } = expr {
            if items.is_empty() {
                let Type::List(elem) = expected else {
                    return Err(LowerError::new("пустой список требует тип [T]", *span));
                };
                let dst = self.alloc_reg(Type::List(elem));
                self.emit(Inst::ListMake {
                    dst,
                    elem,
                    elems: Vec::new(),
                });
                return Ok(Value::scalar(Type::List(elem), dst));
            }
        }
        let value = self.lower_expr(expr)?;
        if value.ty != expected && !(value.ty == Type::Unit && expr_diverges(expr)) {
            return Err(LowerError::new(
                format!(
                    "ожидался тип {}, получено {}",
                    expected.name(),
                    value.ty.name()
                ),
                expr.span(),
            ));
        }
        Ok(value)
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
            Type::Float => ElemType::Float,
            Type::Bool => ElemType::Bool,
            Type::Str => ElemType::Str,
            Type::Char => ElemType::Char,
            Type::Bytes => ElemType::Bytes,
            Type::Adt(id) => ElemType::Adt(id),
            Type::Record(id) => ElemType::Record(id),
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
        if base.ty == Type::Bytes {
            let Some(src) = base.reg else {
                return Err(LowerError::new("Bytes без регистра", span));
            };
            let index_value = self.lower_expr(index)?;
            if index_value.ty != Type::Int {
                return Err(LowerError::new(
                    "индекс Bytes должен быть Int",
                    index.span(),
                ));
            }
            let Some(index_reg) = index_value.reg else {
                return Err(LowerError::new("индекс без регистра", index.span()));
            };
            let dst = self.alloc_reg(Type::Int);
            self.emit(Inst::BytesGet {
                dst,
                src,
                index: index_reg,
            });
            return Ok(Value::scalar(Type::Int, dst));
        }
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

    fn lower_bytes_binary(
        &mut self,
        op: AstBinOp,
        left: Value,
        right: Value,
        span: Span,
    ) -> Result<Value, LowerError> {
        if left.ty != Type::Bytes || right.ty != Type::Bytes {
            return Err(LowerError::new(
                format!(
                    "байтовый оператор не применим к {} и {}",
                    left.ty.name(),
                    right.ty.name()
                ),
                span,
            ));
        }
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new("Bytes без регистра", span));
        };
        match op {
            AstBinOp::Eq | AstBinOp::NotEq => {
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::BytesEq { dst, lhs, rhs });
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
                "для Bytes поддерживаются только `==` и `!=`",
                span,
            )),
        }
    }

    fn lower_bytes_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let expect = |args: &[Expr], count: usize| {
            if args.len() != count {
                return Err(LowerError::new(
                    format!(
                        "`{name}` ожидает {count} аргументов, получено {}",
                        args.len()
                    ),
                    span,
                ));
            }
            Ok(())
        };
        match name {
            "bytes_len" => {
                expect(args, 1)?;
                let value = self.lower_expr(&args[0])?;
                if value.ty != Type::Bytes {
                    return Err(LowerError::new("bytes_len ожидает Bytes", args[0].span()));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Bytes без регистра", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::BytesLen { dst, src });
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            "bytes_get" => {
                expect(args, 2)?;
                let value = self.lower_expr(&args[0])?;
                let index = self.lower_expr(&args[1])?;
                if value.ty != Type::Bytes || index.ty != Type::Int {
                    return Err(LowerError::new("bytes_get ожидает Bytes и Int", span));
                }
                let (Some(src), Some(index)) = (value.reg, index.reg) else {
                    return Err(LowerError::new("bytes_get без регистра", span));
                };
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::BytesGet { dst, src, index });
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            "bytes_slice" => {
                expect(args, 3)?;
                let value = self.lower_expr(&args[0])?;
                let start = self.lower_expr(&args[1])?;
                let end = self.lower_expr(&args[2])?;
                if value.ty != Type::Bytes || start.ty != Type::Int || end.ty != Type::Int {
                    return Err(LowerError::new(
                        "bytes_slice ожидает Bytes, Int и Int",
                        span,
                    ));
                }
                let (Some(src), Some(start), Some(end)) = (value.reg, start.reg, end.reg) else {
                    return Err(LowerError::new("bytes_slice без регистра", span));
                };
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::BytesSlice {
                    dst,
                    src,
                    start,
                    end,
                });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_concat" => {
                expect(args, 2)?;
                let left = self.lower_expr(&args[0])?;
                let right = self.lower_expr(&args[1])?;
                if left.ty != Type::Bytes || right.ty != Type::Bytes {
                    return Err(LowerError::new("bytes_concat ожидает два Bytes", span));
                }
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("bytes_concat без регистра", span));
                };
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::BytesConcat { dst, lhs, rhs });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_patch" => {
                expect(args, 3)?;
                let value = self.lower_expr(&args[0])?;
                let offset = self.lower_expr(&args[1])?;
                let replacement = self.lower_expr(&args[2])?;
                if value.ty != Type::Bytes
                    || offset.ty != Type::Int
                    || replacement.ty != Type::Bytes
                {
                    return Err(LowerError::new(
                        "bytes_patch ожидает Bytes, Int и Bytes",
                        span,
                    ));
                }
                let (Some(src), Some(offset), Some(replacement)) =
                    (value.reg, offset.reg, replacement.reg)
                else {
                    return Err(LowerError::new("bytes_patch без регистра", span));
                };
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::BytesPatch {
                    dst,
                    src,
                    offset,
                    replacement,
                });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_to_str" => {
                expect(args, 1)?;
                let value = self.lower_expr(&args[0])?;
                if value.ty != Type::Bytes {
                    return Err(LowerError::new(
                        "bytes_to_str ожидает Bytes",
                        args[0].span(),
                    ));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Bytes без регистра", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::BytesToStr { dst, src });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "read_file" | "read_file_bytes" => {
                expect(args, 1)?;
                let path = self.lower_expr(&args[0])?;
                if path.ty != Type::Str {
                    return Err(LowerError::new(
                        format!("{name} ожидает Str-путь"),
                        args[0].span(),
                    ));
                }
                let Some(path) = path.reg else {
                    return Err(LowerError::new("путь без регистра", args[0].span()));
                };
                let ty = if name == "read_file" {
                    Type::Str
                } else {
                    Type::Bytes
                };
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ReadFile { dst, path });
                Ok(Some(Value::scalar(ty, dst)))
            }
            "write_file" | "write_file_bytes" => {
                expect(args, 2)?;
                let path = self.lower_expr(&args[0])?;
                let content = self.lower_expr(&args[1])?;
                let expected = if name == "write_file" {
                    Type::Str
                } else {
                    Type::Bytes
                };
                if path.ty != Type::Str || content.ty != expected {
                    return Err(LowerError::new(
                        format!(
                            "{name} ожидает Str-путь и {expected}",
                            expected = expected.name()
                        ),
                        span,
                    ));
                }
                let (Some(path), Some(content)) = (path.reg, content.reg) else {
                    return Err(LowerError::new("write_file без регистра", span));
                };
                self.emit(Inst::WriteFile { path, content });
                Ok(Some(Value::unit()))
            }
            "os_raise" => {
                expect(args, 1)?;
                let signal = self.lower_expr(&args[0])?;
                if signal.ty != Type::Int {
                    return Err(LowerError::new(
                        "os_raise ожидает Int-номер сигнала",
                        args[0].span(),
                    ));
                }
                let Some(signal) = signal.reg else {
                    return Err(LowerError::new("сигнал без регистра", args[0].span()));
                };
                self.emit(Inst::Raise { signal });
                Ok(Some(Value::unit()))
            }
            "os_env" => {
                expect(args, 1)?;
                let name = self.lower_expr(&args[0])?;
                if name.ty != Type::Str {
                    return Err(LowerError::new("os_env ожидает Str-имя", args[0].span()));
                }
                let Some(name) = name.reg else {
                    return Err(LowerError::new("имя без регистра", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::EnvGet { dst, name });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "file_exists" => {
                expect(args, 1)?;
                let path = self.lower_expr(&args[0])?;
                if path.ty != Type::Str {
                    return Err(LowerError::new(
                        "file_exists ожидает Str-путь",
                        args[0].span(),
                    ));
                }
                let Some(path) = path.reg else {
                    return Err(LowerError::new("путь без регистра", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::FileExists { dst, path });
                Ok(Some(Value::scalar(Type::Bool, dst)))
            }
            "str_bytes" => {
                expect(args, 1)?;
                let value = self.lower_expr(&args[0])?;
                if value.ty != Type::Str {
                    return Err(LowerError::new("str_bytes ожидает Str", args[0].span()));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Str без регистра", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::StrBytes { dst, src });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            _ => Ok(None),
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
        AstBinOp::Add => (BinaryOp::Add, left),
        AstBinOp::Sub => (BinaryOp::Sub, left),
        AstBinOp::Mul => (BinaryOp::Mul, left),
        AstBinOp::Div => (BinaryOp::Div, left),
        AstBinOp::Mod => (BinaryOp::Mod, left),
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
    let expected = if matches!(op, BinaryOp::And | BinaryOp::Or) {
        Type::Bool
    } else {
        left
    };
    if left != expected || right != expected {
        return Err(LowerError::new(
            format!("оператор не применим к {} и {}", left.name(), right.name()),
            span,
        ));
    }
    if matches!(
        op,
        BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::Shl | BinaryOp::Shr
    ) && left != Type::Int
    {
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
    fn lowers_adt_and_match() {
        let module = lower_src(
            "type Maybe = Nothing | Just(Int)\n\
             fn get(value: Maybe) -> Int {\n\
             \x20 match value { Nothing => 0, Just(x) => x }\n\
             \x20 }\n\
             fn main() { println(get(Just(7))) }",
        );
        assert_eq!(module.adts.len(), 1);
        assert_eq!(module.adts[0].variants.len(), 2);
        let main = module.functions.iter().find(|f| f.name == "main").unwrap();
        assert!(
            main.body
                .iter()
                .any(|inst| matches!(inst, Inst::AdtMake { .. }))
        );
        let get = module.functions.iter().find(|f| f.name == "get").unwrap();
        assert!(
            get.body
                .iter()
                .any(|inst| matches!(inst, Inst::AdtTag { .. }))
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
