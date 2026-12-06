//! Core IR for the native backend.
//!
//! The IR is intentionally simple: virtual registers, a flat instruction list
//! and explicit labels. The code generator may keep registers in stack slots
//! and does not have to worry about SSA construction.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use pl_ast::{
    BinOp as AstBinOp, Block, Expr, FnDecl, Ident, Item, Literal, LogicTerm, MatchArm, Param,
    Pattern, Program, Stmt, TypeExpr, UnOp,
};
use pl_lexer::Span;

/// Scalar element type for lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElemType {
    Int,
    Float,
    Bool,
    Str,
    Char,
    Bytes,
    List(u32),
    Adt(AdtId),
    Record(RecordId),
    Ref(RefId),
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
            ElemType::List(id) => Type::NestedList(id),
            ElemType::Adt(id) => Type::Adt(id),
            ElemType::Record(id) => Type::Record(id),
            ElemType::Ref(id) => Type::Ref(id),
        }
    }

    pub fn name(self) -> String {
        self.ty().name()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FunctionSigId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionSig {
    pub params: Vec<Type>,
    pub ret: Type,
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
    pub display_order: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AdtId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RefId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefInfo {
    pub mutable: bool,
    pub inner: Type,
}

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

/// Value type in the core IR.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    NestedList(u32),
    Ref(RefId),
    Function(FunctionSigId),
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
            Type::NestedList(_) => "list".to_string(),
            Type::Ref(_) => "Ref".to_string(),
            Type::Function(_) => "fn".to_string(),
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
    TaskSelf {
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
    TaskRelease {
        task: Reg,
    },
    AllocShared {
        dst: Reg,
        size: Reg,
    },
    ArenaStrClone {
        dst: Reg,
        src: Reg,
    },
    Free {
        ptr: Reg,
        size: Reg,
    },
    ArenaFree {
        ptr: Reg,
        size: Reg,
    },
    AllocHeap {
        dst: Reg,
        size: Reg,
    },
    HeapStrClone {
        dst: Reg,
        src: Reg,
    },
    ListReverse {
        dst: Reg,
        src: Reg,
    },
    ListTake {
        dst: Reg,
        src: Reg,
        count: Reg,
    },
    ListDrop {
        dst: Reg,
        src: Reg,
        count: Reg,
    },
    ListPush {
        dst: Reg,
        list: Reg,
        value: Reg,
        elem: ElemType,
    },
    ListRange {
        dst: Reg,
        start: Reg,
        end: Reg,
    },
    ListSumInt {
        dst: Reg,
        src: Reg,
    },
    ListSumFloat {
        dst: Reg,
        src: Reg,
    },
    StrCmp {
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
    },
    StrChars {
        dst: Reg,
        src: Reg,
    },
    StrJoin {
        dst: Reg,
        list: Reg,
        separator: Reg,
    },
    IntToFloat {
        dst: Reg,
        src: Reg,
    },
    FloatToInt {
        dst: Reg,
        src: Reg,
    },
    BoolToInt {
        dst: Reg,
        src: Reg,
    },
    FloatAbs {
        dst: Reg,
        src: Reg,
    },
    FieldStore {
        base: Reg,
        offset: u32,
        value: Reg,
        ty: ElemType,
    },
    StrFind {
        dst: Reg,
        src: Reg,
        start: Reg,
        needle: Reg,
    },
    TcpListen {
        dst: Reg,
        addr: Reg,
    },
    TcpAccept {
        dst: Reg,
        listener: Reg,
    },
    TcpRead {
        dst: Reg,
        stream: Reg,
    },
    TcpReadLine {
        dst: Reg,
        stream: Reg,
    },
    TcpWrite {
        stream: Reg,
        data: Reg,
    },
    TcpLocalAddr {
        dst: Reg,
        listener: Reg,
    },
    TcpClose {
        handle: Reg,
    },
    TcpNonblocking {
        handle: Reg,
        flag: Reg,
    },
    TcpAcceptOpt {
        dst: Reg,
        listener: Reg,
    },
    TcpReadOpt {
        dst: Reg,
        stream: Reg,
    },
    HandleNew {
        dst: Reg,
        value: Option<Reg>,
        kind: u8,
    },
    HandleGet {
        dst: Reg,
        handle: Reg,
        elem: ElemType,
        kind: u8,
    },
    HandleSet {
        handle: Reg,
        value: Reg,
        elem: ElemType,
        kind: u8,
    },
    HandleLock {
        handle: Reg,
    },
    HandleUnlock {
        handle: Reg,
    },
    HandleReadRaw {
        dst: Reg,
        handle: Reg,
    },
    HandleWriteRaw {
        handle: Reg,
        value: Reg,
    },
    HandleClone {
        handle: Reg,
        kind: u8,
    },
    HandleWrap {
        dst: Reg,
        block: Reg,
        adt: AdtId,
        arena: bool,
    },
    HandleUnref {
        dst: Reg,
        handle: Reg,
        kind: u8,
    },
    ChanSend {
        chan: Reg,
        value: Reg,
        elem: ElemType,
    },
    ChanRecv {
        dst: Reg,
        chan: Reg,
        elem: ElemType,
    },
    ToRaw {
        dst: Reg,
        src: Reg,
        ty: ElemType,
    },
    FromRaw {
        dst: Reg,
        src: Reg,
        ty: ElemType,
    },
    SharedCopy {
        dst: Reg,
        src: Reg,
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
    BoxNew {
        dst: Reg,
        value: Option<Reg>,
        ty: Type,
    },
    LoadRef {
        dst: Reg,
        ptr: Reg,
        ty: Type,
    },
    StoreRef {
        ptr: Reg,
        value: Reg,
        ty: Type,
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
    FuncAddr {
        dst: Reg,
        function: String,
    },
    CallIndirect {
        dst: Option<Reg>,
        callee: Reg,
        params: Vec<Type>,
        ret: Type,
        args: Vec<Reg>,
    },
    /// Print a string as-is (usually already ending in `\n`).
    PrintStr(String),
    /// Print an Int followed by a newline.
    PrintInt(Reg),
    /// Print a Float followed by a newline.
    PrintFloat(Reg),
    /// Print Bytes in debug form followed by a newline.
    PrintBytes(Reg),
    /// Print a Str value followed by a newline.
    PrintStrValue(Reg),
    /// Print a value without a trailing newline.
    PrintValue {
        reg: Reg,
        ty: Type,
    },
    /// Print a Char followed by a newline.
    PrintChar(Reg),
    /// Panic: a Str message and terminate the process.
    Panic(Reg),
    /// Immediate exit with an Int code.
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
    /// Parameter registers occupy the beginning of `regs`.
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
    builtin_adts: HashMap<(String, Vec<ElemType>), AdtId>,
    list_elems: Vec<ElemType>,
    refs: Vec<RefInfo>,
    generic_adts: HashMap<String, pl_ast::TypeDecl>,
    record_aliases: HashMap<String, TypeExpr>,
    generic_constructors: HashMap<String, GenericConstructor>,
    constructors: HashMap<String, ConstructorInfo>,
    function_sigs: Vec<FunctionSig>,
}

#[derive(Clone, Debug)]
struct GenericConstructor {
    adt_name: String,
    variant: u32,
    fields: Vec<TypeExpr>,
}

#[derive(Clone, Debug)]
struct ConstructorInfo {
    adt: AdtId,
    variant: u32,
    fields: Vec<ElemType>,
}

impl Layouts {
    fn intern_function_sig(&mut self, params: Vec<Type>, ret: Type) -> FunctionSigId {
        if let Some(index) = self
            .function_sigs
            .iter()
            .position(|sig| sig.params == params && sig.ret == ret)
        {
            return FunctionSigId(index as u32);
        }
        let id = FunctionSigId(self.function_sigs.len() as u32);
        self.function_sigs.push(FunctionSig { params, ret });
        id
    }

    fn intern_record(&mut self, mut fields: Vec<(String, ElemType)>) -> RecordId {
        let display_order: Vec<String> = fields.iter().map(|(name, _)| name.clone()).collect();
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
            display_order,
        });
        id
    }

    fn resolve_generic_type(
        &mut self,
        expr: &TypeExpr,
        subst: &HashMap<String, Type>,
    ) -> Result<Type, LowerError> {
        match expr {
            TypeExpr::Named { path, args, span } => {
                let Some(name) = path.last() else {
                    return Err(LowerError::new("empty type", *span));
                };
                if args.is_empty() {
                    if let Some(ty) = subst.get(&name.name) {
                        return Ok(*ty);
                    }
                }
                let mut resolved = Vec::new();
                for arg in args {
                    resolved.push(self.resolve_generic_type(arg, subst)?);
                }
                if name.name == "Option" && resolved.len() == 1 {
                    let elem = elem_type_from(resolved[0], *span, self)?;
                    let id = self.intern_builtin_adt("Option", vec![elem]);
                    return Ok(Type::Adt(id));
                }
                if name.name == "Result" && resolved.len() == 2 {
                    let ok = elem_type_from(resolved[0], *span, self)?;
                    let err = elem_type_from(resolved[1], *span, self)?;
                    let id = self.intern_builtin_adt("Result", vec![ok, err]);
                    return Ok(Type::Adt(id));
                }
                if name.name == "File" && resolved.is_empty() {
                    return Ok(Type::Adt(self.intern_file_adt()));
                }
                if self.generic_adts.contains_key(&name.name) {
                    return self.instantiate_generic(&name.name, resolved, *span);
                }
                if let Some(id) = self.adt_by_name.get(&name.name) {
                    return Ok(Type::Adt(*id));
                }
                Err(LowerError::new(
                    format!("unknown type `{}`", name.name),
                    *span,
                ))
            }
            TypeExpr::List { inner, span } => {
                let inner_ty = self.resolve_generic_type(inner, subst)?;
                let elem = match inner_ty {
                    Type::List(inner_elem) => ElemType::List(self.intern_list_elem(inner_elem)),
                    Type::NestedList(id) => ElemType::List(id),
                    other => elem_type_from(other, *span, self)?,
                };
                Ok(Type::List(elem))
            }
            other => type_from_expr(other, self),
        }
    }

    fn instantiate_generic(
        &mut self,
        name: &str,
        args: Vec<Type>,
        span: Span,
    ) -> Result<Type, LowerError> {
        let decl = self
            .generic_adts
            .get(name)
            .cloned()
            .ok_or_else(|| LowerError::new(format!("unknown generic ADT `{name}`"), span))?;
        if decl.params.len() != args.len() {
            return Err(LowerError::new(
                format!("`{name}` expects {} type arguments", decl.params.len()),
                span,
            ));
        }
        let mut elems = Vec::new();
        for arg in &args {
            elems.push(elem_type_from(*arg, span, self)?);
        }
        if let Some(id) = self.builtin_adts.get(&(name.to_string(), elems.clone())) {
            return Ok(Type::Adt(*id));
        }
        let id = AdtId(self.adts.len() as u32);
        self.adts.push(AdtLayout {
            name: name.to_string(),
            variants: Vec::new(),
            max_fields: 0,
        });
        self.builtin_adts.insert((name.to_string(), elems), id);
        let subst: HashMap<String, Type> = decl
            .params
            .iter()
            .zip(args.iter())
            .map(|(param, ty)| (param.name.clone(), *ty))
            .collect();
        let variants = match &decl.value {
            TypeExpr::Sum { variants, .. } => variants.clone(),
            TypeExpr::Named { .. } => vec![decl.value.clone()],
            _ => {
                return Err(LowerError::new(format!("`{name}` is not an ADT"), span));
            }
        };
        let mut lowered = Vec::new();
        for variant in &variants {
            let TypeExpr::Named { path, args, span } = variant else {
                return Err(LowerError::new("ADT variant must have a name", span));
            };
            let Some(variant_name) = path.last() else {
                return Err(LowerError::new("empty variant name", *span));
            };
            let mut fields = Vec::new();
            for field in args {
                let ty = self.resolve_generic_type(field, &subst)?;
                fields.push(elem_type_from(ty, field.span(), self)?);
            }
            lowered.push(AdtVariant {
                name: variant_name.name.clone(),
                fields,
            });
        }
        let max_fields = lowered
            .iter()
            .map(|variant| variant.fields.len() as u32)
            .max()
            .unwrap_or(0);
        self.adts[id.0 as usize] = AdtLayout {
            name: name.to_string(),
            variants: lowered,
            max_fields,
        };
        Ok(Type::Adt(id))
    }

    fn intern_ref(&mut self, mutable: bool, inner: Type) -> RefId {
        if let Some(index) = self
            .refs
            .iter()
            .position(|info| info.mutable == mutable && info.inner == inner)
        {
            return RefId(index as u32);
        }
        let id = RefId(self.refs.len() as u32);
        self.refs.push(RefInfo { mutable, inner });
        id
    }

    fn intern_list_elem(&mut self, elem: ElemType) -> u32 {
        if let Some(index) = self.list_elems.iter().position(|item| *item == elem) {
            return index as u32;
        }
        let id = self.list_elems.len() as u32;
        self.list_elems.push(elem);
        id
    }

    fn intern_tcp_adt(&mut self, name: &str) -> AdtId {
        if let Some(id) = self.builtin_adts.get(&(name.to_string(), Vec::new())) {
            return *id;
        }
        let id = AdtId(self.adts.len() as u32);
        self.adts.push(AdtLayout {
            name: name.to_string(),
            variants: vec![AdtVariant {
                name: name.to_string(),
                fields: vec![ElemType::Int],
            }],
            max_fields: 1,
        });
        self.builtin_adts.insert((name.to_string(), Vec::new()), id);
        id
    }

    fn intern_file_adt(&mut self) -> AdtId {
        if let Some(id) = self.builtin_adts.get(&("File".to_string(), Vec::new())) {
            return *id;
        }
        let id = AdtId(self.adts.len() as u32);
        self.adts.push(AdtLayout {
            name: "File".to_string(),
            variants: vec![AdtVariant {
                name: "File".into(),
                fields: vec![ElemType::Str, ElemType::Int, ElemType::Bool, ElemType::Str],
            }],
            max_fields: 4,
        });
        self.builtin_adts
            .insert(("File".to_string(), Vec::new()), id);
        id
    }

    fn intern_builtin_adt(&mut self, name: &str, params: Vec<ElemType>) -> AdtId {
        if let Some(id) = self.builtin_adts.get(&(name.to_string(), params.clone())) {
            return *id;
        }
        let id = AdtId(self.adts.len() as u32);
        let variants = match name {
            "Option" => vec![
                AdtVariant {
                    name: "None".into(),
                    fields: Vec::new(),
                },
                AdtVariant {
                    name: "Some".into(),
                    fields: vec![params[0]],
                },
            ],
            "Result" => vec![
                AdtVariant {
                    name: "Ok".into(),
                    fields: vec![params[0]],
                },
                AdtVariant {
                    name: "Err".into(),
                    fields: vec![params[1]],
                },
            ],
            "Mutex" | "Shared" | "Chan" | "RwLock" => vec![AdtVariant {
                name: name.to_string(),
                fields: vec![ElemType::Int],
            }],
            _ => unreachable!("builtin ADT"),
        };
        self.adts.push(AdtLayout {
            name: name.to_string(),
            variants,
            max_fields: 1,
        });
        self.builtin_adts.insert((name.to_string(), params), id);
        id
    }
}

#[derive(Clone, Debug)]
struct Signature {
    params: Vec<Type>,
    ret: Type,
    is_async: bool,
}

struct GenericInstance {
    decl: pl_ast::FnDecl,
    subst: HashMap<String, Type>,
    name: String,
    signature: Signature,
}

#[derive(Clone)]
struct TraitInfo {
    params: Vec<String>,
    methods: HashMap<String, pl_ast::TraitMethodDecl>,
}

#[derive(Clone)]
struct ImplInfo {
    trait_name: String,
    type_params: Vec<pl_ast::TypeParam>,
    trait_args: Vec<TypeExpr>,
    methods: HashMap<String, pl_ast::FnDecl>,
}

struct LiftedFunction {
    decl: FnDecl,
    signature: Signature,
}

struct Monomorph {
    functions: HashMap<String, pl_ast::FnDecl>,
    traits: HashMap<String, TraitInfo>,
    impls: Vec<ImplInfo>,
    cache: HashMap<(String, Vec<Type>), String>,
    queue: Vec<GenericInstance>,
    lifted: Vec<LiftedFunction>,
    next: u32,
}

impl Monomorph {
    fn new() -> Self {
        Self {
            functions: HashMap::new(),
            traits: HashMap::new(),
            impls: Vec::new(),
            cache: HashMap::new(),
            queue: Vec::new(),
            lifted: Vec::new(),
            next: 0,
        }
    }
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
    let mut items = Vec::new();
    flatten_items(&program.items, &mut items);
    let mut decls = Vec::new();
    for item in &items {
        if let Item::Fn(function) = item {
            decls.push(function);
        }
    }

    let mut aliases = HashMap::new();
    collect_use_aliases(&program.items, &mut aliases);
    let mut generic = Monomorph::new();
    for item in &items {
        match item {
            Item::Trait(decl) => {
                let methods = decl
                    .methods
                    .iter()
                    .map(|method| (method.name.name.clone(), method.clone()))
                    .collect();
                generic.traits.insert(
                    decl.name.name.clone(),
                    TraitInfo {
                        params: decl.params.iter().map(|p| p.name.clone()).collect(),
                        methods,
                    },
                );
            }
            Item::Impl(decl) => {
                let methods = decl
                    .methods
                    .iter()
                    .map(|method| (method.name.name.clone(), method.clone()))
                    .collect();
                generic.impls.push(ImplInfo {
                    trait_name: decl.trait_name.name.clone(),
                    type_params: decl.type_params.clone(),
                    trait_args: decl.trait_args.clone(),
                    methods,
                });
            }
            _ => {}
        }
    }
    let mut signatures = HashMap::new();
    for function in &decls {
        if !function.type_params.is_empty() {
            generic
                .functions
                .insert(function.name.name.clone(), (*function).clone());
            continue;
        }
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
            "a `main` function is required for a native binary",
            program.span,
        ));
    }

    let logic = pl_logic::LogicProgram::collect(&program.items)
        .map_err(|error| LowerError::new(error, program.span))?;
    let mut functions = Vec::new();
    for function in &decls {
        if !function.type_params.is_empty() {
            continue;
        }
        let signature = signatures
            .get(&function.name.name)
            .cloned()
            .expect("signature collected");
        functions.push(lower_function(
            function,
            signature,
            function.name.name.clone(),
            HashMap::new(),
            &signatures,
            &aliases,
            &mut layouts,
            &logic,
            &mut generic,
        )?);
    }
    loop {
        if let Some(instance) = generic.queue.pop() {
            signatures.insert(instance.name.clone(), instance.signature.clone());
            functions.push(lower_function(
                &instance.decl,
                instance.signature.clone(),
                instance.name.clone(),
                instance.subst,
                &signatures,
                &aliases,
                &mut layouts,
                &logic,
                &mut generic,
            )?);
            continue;
        }
        let Some(lifted) = generic.lifted.pop() else {
            break;
        };
        signatures.insert(lifted.decl.name.name.clone(), lifted.signature.clone());
        let name = lifted.decl.name.name.clone();
        match lower_function(
            &lifted.decl,
            lifted.signature,
            name,
            HashMap::new(),
            &signatures,
            &aliases,
            &mut layouts,
            &logic,
            &mut generic,
        ) {
            Ok(function) => functions.push(function),
            Err(error) if error.message.contains("unknown name") => {
                return Err(LowerError::new(
                    format!(
                        "native: the lambda captures an outer variable; capturing lambdas are not supported ({})",
                        error.message
                    ),
                    error.span,
                ));
            }
            Err(error) => return Err(error),
        }
    }

    Ok(Module {
        functions,
        records: layouts.records,
        adts: layouts.adts,
    })
}

#[allow(clippy::too_many_arguments)]
fn lower_function(
    decl: &pl_ast::FnDecl,
    signature: Signature,
    name: String,
    type_subst: HashMap<String, Type>,
    signatures: &HashMap<String, Signature>,
    aliases: &HashMap<String, String>,
    layouts: &mut Layouts,
    logic: &pl_logic::LogicProgram,
    generic: &mut Monomorph,
) -> Result<Function, LowerError> {
    let mut lowerer = FunctionLowerer {
        signatures,
        aliases,
        layouts,
        logic,
        function: Function {
            name,
            params: Vec::new(),
            ret: signature.ret,
            regs: Vec::new(),
            body: Vec::new(),
        },
        locals: vec![HashMap::new()],
        loops: Vec::new(),
        next_label: 0,
        task_types: HashMap::new(),
        pending_chans: HashMap::new(),
        box_locals: block_has_ref(&decl.body),
        boxed_regs: HashMap::new(),
        moved_boxed: HashSet::new(),
        owned_refs: HashMap::new(),
        owned_boxed_refs: HashMap::new(),
        claimed_refs: HashSet::new(),
        pending_owned_refs: Vec::new(),
        owned_regs: HashMap::new(),
        moved_regs: HashSet::new(),
        escaped_regs: HashSet::new(),
        borrowed_regs: HashSet::new(),
        pending_temp_frees: Vec::new(),
        pending_temp_regs: HashSet::new(),
        generic,
        type_subst,
    };

    for (param, ty) in decl.params.iter().zip(signature.params.iter()) {
        let reg = lowerer.alloc_reg(*ty);
        lowerer.function.params.push(reg);
        lowerer.locals[0].insert(param.name.name.clone(), Value::scalar(*ty, reg));
        if !lowerer.box_locals && FunctionLowerer::owns_memory(*ty) {
            lowerer.owned_regs.insert(reg, *ty);
        }
        if let Some((kind, _, _)) = lowerer.handle_info(*ty) {
            if kind == 4 {
                lowerer.escaped_regs.insert(reg);
            }
        }
    }
    if lowerer.box_locals {
        for (param, ty) in decl.params.iter().zip(signature.params.iter()) {
            if matches!(ty, Type::Ref(_)) {
                continue;
            }
            let Some(value) = lowerer.locals[0].get(&param.name.name).copied() else {
                continue;
            };
            let Some(reg) = value.reg else {
                continue;
            };
            let box_reg = lowerer.alloc_reg(Type::Int);
            lowerer.emit(Inst::BoxNew {
                dst: box_reg,
                value: Some(reg),
                ty: *ty,
            });
            lowerer.boxed_regs.insert(box_reg, *ty);
            lowerer.locals[0].insert(param.name.name.clone(), Value::scalar(*ty, box_reg));
        }
    }

    let value = if lowerer.function.ret == Type::Unit {
        lowerer.lower_block(&decl.body)?
    } else {
        lowerer.lower_block_expected(&decl.body, Some(lowerer.function.ret))?
    };
    lowerer.mark_moved(value);
    let params_scope = lowerer.locals[0].clone();
    lowerer.drop_values(&params_scope)?;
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
                    Type::Function(_) => lowerer.emit(Inst::ConstInt { dst: reg, value: 0 }),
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
                    Type::NestedList(id) => {
                        let elem = lowerer.layouts.list_elems[id as usize];
                        lowerer.emit(Inst::ListMake {
                            dst: reg,
                            elem,
                            elems: Vec::new(),
                        });
                    }
                    Type::Record(_) | Type::Adt(_) | Type::Ref(_) => {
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

fn collect_use_aliases(items: &[Item], out: &mut HashMap<String, String>) {
    for item in items {
        match item {
            Item::Use(decl) => {
                if let (Some(alias), Some(original)) = (&decl.alias, decl.path.last()) {
                    out.insert(alias.name.clone(), original.name.clone());
                }
            }
            Item::UseGroup(decls) => {
                for decl in decls {
                    if let (Some(alias), Some(original)) = (&decl.alias, decl.path.last()) {
                        out.insert(alias.name.clone(), original.name.clone());
                    }
                }
            }
            Item::Mod(module) => collect_use_aliases(&module.items, out),
            _ => {}
        }
    }
}

fn flatten_items<'a>(items: &'a [Item], out: &mut Vec<&'a Item>) {
    for item in items {
        match item {
            Item::Mod(module) => flatten_items(&module.items, out),
            _ => out.push(item),
        }
    }
}

fn collect_adts(program: &Program, layouts: &mut Layouts) -> Result<(), LowerError> {
    let mut items = Vec::new();
    flatten_items(&program.items, &mut items);
    for item in &items {
        let Item::Type(decl) = item else {
            continue;
        };
        if !decl.params.is_empty() {
            layouts
                .generic_adts
                .insert(decl.name.name.clone(), decl.clone());
            continue;
        }
        if let TypeExpr::Record { open: false, .. } = &decl.value {
            layouts
                .record_aliases
                .insert(decl.name.name.clone(), decl.value.clone());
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

    for item in &items {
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
                    "ADT variant must have a name",
                    variant.span(),
                ));
            };
            let Some(name) = path.last() else {
                return Err(LowerError::new("empty variant name", *span));
            };
            let mut fields = Vec::new();
            for arg in args {
                let ty = type_from_expr(arg, layouts)?;
                let elem = elem_type_from(ty, arg.span(), layouts)?;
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
    let generic: Vec<(String, pl_ast::TypeDecl)> = layouts
        .generic_adts
        .iter()
        .map(|(name, decl)| (name.clone(), decl.clone()))
        .collect();
    for (name, decl) in generic {
        let variants = match &decl.value {
            TypeExpr::Sum { variants, .. } => variants.clone(),
            TypeExpr::Named { .. } => vec![decl.value.clone()],
            _ => continue,
        };
        for (variant, expr) in variants.iter().enumerate() {
            let TypeExpr::Named { path, args, .. } = expr else {
                continue;
            };
            let Some(variant_name) = path.last() else {
                continue;
            };
            layouts.generic_constructors.insert(
                variant_name.name.clone(),
                GenericConstructor {
                    adt_name: name.clone(),
                    variant: variant as u32,
                    fields: args.clone(),
                },
            );
        }
    }
    Ok(())
}

fn elem_type_from(ty: Type, span: Span, layouts: &mut Layouts) -> Result<ElemType, LowerError> {
    match ty {
        Type::Int => Ok(ElemType::Int),
        Type::Float => Ok(ElemType::Float),
        Type::Bool => Ok(ElemType::Bool),
        Type::Str => Ok(ElemType::Str),
        Type::Char => Ok(ElemType::Char),
        Type::Bytes => Ok(ElemType::Bytes),
        Type::List(elem) => Ok(ElemType::List(layouts.intern_list_elem(elem))),
        Type::NestedList(id) => Ok(ElemType::List(id)),
        Type::Adt(id) => Ok(ElemType::Adt(id)),
        Type::Record(id) => Ok(ElemType::Record(id)),
        Type::Ref(id) => Ok(ElemType::Ref(id)),
        other => Err(LowerError::new(
            format!("a value of type {} is not yet supported here", other.name()),
            span,
        )),
    }
}

fn type_to_expr(ty: Type, layouts: &Layouts) -> TypeExpr {
    let span = Span::default();
    let named = |name: &str| TypeExpr::Named {
        path: vec![pl_ast::Ident {
            name: name.to_string(),
            span,
        }],
        args: Vec::new(),
        span,
    };
    match ty {
        Type::Int => named("Int"),
        Type::Float => named("Float"),
        Type::Bool => named("Bool"),
        Type::Str => named("Str"),
        Type::Char => named("Char"),
        Type::Bytes => named("Bytes"),
        Type::Unit => TypeExpr::Unit { span },
        Type::List(elem) => TypeExpr::List {
            inner: Box::new(elem_type_to_expr(elem, layouts)),
            span,
        },
        Type::NestedList(id) => TypeExpr::List {
            inner: Box::new(elem_type_to_expr(layouts.list_elems[id as usize], layouts)),
            span,
        },
        Type::Adt(id) => {
            if let Some((key, _)) = layouts.builtin_adts.iter().find(|(_, value)| **value == id) {
                TypeExpr::Named {
                    path: vec![pl_ast::Ident {
                        name: key.0.clone(),
                        span,
                    }],
                    args: key
                        .1
                        .iter()
                        .map(|elem| elem_type_to_expr(*elem, layouts))
                        .collect(),
                    span,
                }
            } else {
                named(&layouts.adts[id.0 as usize].name)
            }
        }
        Type::Record(id) => {
            let layout = &layouts.records[id.0 as usize];
            if !layout.fields.is_empty()
                && layout
                    .fields
                    .iter()
                    .all(|field| field.name.parse::<usize>().is_ok())
            {
                TypeExpr::Tuple {
                    items: layout
                        .fields
                        .iter()
                        .map(|field| elem_type_to_expr(field.ty, layouts))
                        .collect(),
                    span,
                }
            } else {
                TypeExpr::Record {
                    fields: layout
                        .fields
                        .iter()
                        .map(|field| {
                            (
                                pl_ast::Ident {
                                    name: field.name.clone(),
                                    span,
                                },
                                elem_type_to_expr(field.ty, layouts),
                            )
                        })
                        .collect(),
                    open: false,
                    tail: None,
                    span,
                }
            }
        }
        Type::Function(id) => {
            let sig = &layouts.function_sigs[id.0 as usize];
            TypeExpr::Function {
                params: sig
                    .params
                    .iter()
                    .map(|ty| type_to_expr(*ty, layouts))
                    .collect(),
                ret: Box::new(type_to_expr(sig.ret, layouts)),
                span,
            }
        }
        Type::Ref(id) => {
            let info = layouts.refs[id.0 as usize];
            TypeExpr::Ref {
                mutable: info.mutable,
                lifetime: None,
                inner: Box::new(type_to_expr(info.inner, layouts)),
                span,
            }
        }
    }
}

fn elem_type_to_expr(elem: ElemType, layouts: &Layouts) -> TypeExpr {
    match elem {
        ElemType::Int => type_to_expr(Type::Int, layouts),
        ElemType::Float => type_to_expr(Type::Float, layouts),
        ElemType::Bool => type_to_expr(Type::Bool, layouts),
        ElemType::Str => type_to_expr(Type::Str, layouts),
        ElemType::Char => type_to_expr(Type::Char, layouts),
        ElemType::Bytes => type_to_expr(Type::Bytes, layouts),
        ElemType::List(id) => TypeExpr::List {
            inner: Box::new(elem_type_to_expr(layouts.list_elems[id as usize], layouts)),
            span: Span::default(),
        },
        ElemType::Adt(id) => type_to_expr(Type::Adt(id), layouts),
        ElemType::Record(id) => type_to_expr(Type::Record(id), layouts),
        ElemType::Ref(id) => type_to_expr(Type::Ref(id), layouts),
    }
}

fn substitute_type_expr(
    ty: &TypeExpr,
    subst: &HashMap<String, Type>,
    layouts: &Layouts,
) -> TypeExpr {
    match ty {
        TypeExpr::Function { params, ret, span } => TypeExpr::Function {
            params: params
                .iter()
                .map(|param| substitute_type_expr(param, subst, layouts))
                .collect(),
            ret: Box::new(substitute_type_expr(ret, subst, layouts)),
            span: *span,
        },
        TypeExpr::Named { path, args, span } => {
            if args.is_empty() && path.len() == 1 {
                if let Some(ty) = subst.get(&path[0].name) {
                    return type_to_expr(*ty, layouts);
                }
            }
            TypeExpr::Named {
                path: path.clone(),
                args: args
                    .iter()
                    .map(|arg| substitute_type_expr(arg, subst, layouts))
                    .collect(),
                span: *span,
            }
        }
        TypeExpr::Ref {
            mutable,
            lifetime,
            inner,
            span,
        } => TypeExpr::Ref {
            mutable: *mutable,
            lifetime: lifetime.clone(),
            inner: Box::new(substitute_type_expr(inner, subst, layouts)),
            span: *span,
        },
        TypeExpr::List { inner, span } => TypeExpr::List {
            inner: Box::new(substitute_type_expr(inner, subst, layouts)),
            span: *span,
        },
        TypeExpr::Record {
            fields,
            open,
            tail,
            span,
        } => {
            let mut out_fields: Vec<(pl_ast::Ident, TypeExpr)> = fields
                .iter()
                .map(|(name, ty)| (name.clone(), substitute_type_expr(ty, subst, layouts)))
                .collect();
            if *open {
                if let Some(tail) = tail {
                    if let Some(Type::Record(rest_id)) = subst.get(&tail.name).copied() {
                        for field in &layouts.records[rest_id.0 as usize].fields {
                            out_fields.push((
                                pl_ast::Ident {
                                    name: field.name.clone(),
                                    span: Span::default(),
                                },
                                type_to_expr(field.ty.ty(), layouts),
                            ));
                        }
                        return TypeExpr::Record {
                            fields: out_fields,
                            open: false,
                            tail: None,
                            span: *span,
                        };
                    }
                }
            }
            TypeExpr::Record {
                fields: out_fields,
                open: *open,
                tail: tail.clone(),
                span: *span,
            }
        }
        TypeExpr::Tuple { items, span } => TypeExpr::Tuple {
            items: items
                .iter()
                .map(|item| substitute_type_expr(item, subst, layouts))
                .collect(),
            span: *span,
        },
        TypeExpr::Unit { span } => TypeExpr::Unit { span: *span },
        TypeExpr::Sum { variants, span } => TypeExpr::Sum {
            variants: variants
                .iter()
                .map(|variant| substitute_type_expr(variant, subst, layouts))
                .collect(),
            span: *span,
        },
    }
}

fn type_from_expr_subst(
    ty: &TypeExpr,
    subst: &HashMap<String, Type>,
    layouts: &mut Layouts,
) -> Result<Type, LowerError> {
    let substituted = substitute_type_expr(ty, subst, layouts);
    type_from_expr(&substituted, layouts)
}

fn type_from_expr(ty: &TypeExpr, layouts: &mut Layouts) -> Result<Type, LowerError> {
    match ty {
        TypeExpr::Function { params, ret, .. } => {
            let params = params
                .iter()
                .map(|param| type_from_expr(param, layouts))
                .collect::<Result<Vec<_>, _>>()?;
            let ret = type_from_expr(ret, layouts)?;
            Ok(Type::Function(layouts.intern_function_sig(params, ret)))
        }
        TypeExpr::Ref { mutable, inner, .. } => {
            let inner = type_from_expr(inner, layouts)?;
            Ok(Type::Ref(layouts.intern_ref(*mutable, inner)))
        }
        TypeExpr::Named { path, args, span } => {
            let Some(name) = path.last() else {
                return Err(LowerError::new("empty type", *span));
            };
            if name.name == "File" && args.is_empty() {
                return Ok(Type::Adt(layouts.intern_file_adt()));
            }
            if matches!(name.name.as_str(), "TcpListener" | "TcpStream") && args.is_empty() {
                return Ok(Type::Adt(layouts.intern_tcp_adt(&name.name)));
            }
            if name.name == "Option" && args.len() == 1 {
                let inner = type_from_expr(&args[0], layouts)?;
                let elem = elem_type_from(inner, args[0].span(), layouts)?;
                return Ok(Type::Adt(layouts.intern_builtin_adt("Option", vec![elem])));
            }
            if matches!(name.name.as_str(), "Mutex" | "Shared" | "Chan" | "RwLock")
                && args.len() == 1
            {
                let inner = type_from_expr(&args[0], layouts)?;
                let elem = elem_type_from(inner, args[0].span(), layouts)?;
                return Ok(Type::Adt(
                    layouts.intern_builtin_adt(&name.name, vec![elem]),
                ));
            }
            if name.name == "Result" && args.len() == 2 {
                let ok = type_from_expr(&args[0], layouts)?;
                let err = type_from_expr(&args[1], layouts)?;
                let ok = elem_type_from(ok, args[0].span(), layouts)?;
                let err = elem_type_from(err, args[1].span(), layouts)?;
                return Ok(Type::Adt(
                    layouts.intern_builtin_adt("Result", vec![ok, err]),
                ));
            }
            if let Some(alias) = layouts.record_aliases.get(&name.name).cloned() {
                if !args.is_empty() {
                    return Err(LowerError::new(
                        "generic record aliases are not supported in native",
                        *span,
                    ));
                }
                return type_from_expr(&alias, layouts);
            }
            if layouts.generic_adts.contains_key(&name.name) {
                let mut resolved = Vec::new();
                for arg in args {
                    resolved.push(type_from_expr(arg, layouts)?);
                }
                return layouts.instantiate_generic(&name.name, resolved, *span);
            }
            if let Some(id) = layouts.adt_by_name.get(&name.name).copied() {
                if !args.is_empty() {
                    return Err(LowerError::new(
                        "generic ADTs are not yet supported in native",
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
                        "the native M4a backend does not yet support type `{}`",
                        name.name
                    ),
                    *span,
                ))
            }
        }
        TypeExpr::Unit { .. } => Ok(Type::Unit),
        TypeExpr::Tuple { items, .. } if items.is_empty() => Ok(Type::Unit),
        TypeExpr::Tuple { items, .. } => {
            let mut fields = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let ty = type_from_expr(item, layouts)?;
                fields.push((index.to_string(), elem_type_from(ty, item.span(), layouts)?));
            }
            Ok(Type::Record(layouts.intern_record(fields)))
        }
        TypeExpr::List { inner, span } => {
            let inner_ty = type_from_expr(inner, layouts)?;
            let elem = match inner_ty {
                Type::List(inner_elem) => ElemType::List(layouts.intern_list_elem(inner_elem)),
                Type::NestedList(id) => ElemType::List(id),
                other => elem_type_from(other, *span, layouts)?,
            };
            Ok(Type::List(elem))
        }
        TypeExpr::Record {
            fields, open, span, ..
        } => {
            if *open {
                return Err(LowerError::new(
                    "the native M4b backend does not yet support open records",
                    *span,
                ));
            }
            let mut layout = Vec::new();
            for (name, ty) in fields {
                let ty = type_from_expr(ty, layouts)?;
                let elem = elem_type_from(ty, name.span, layouts)?;
                layout.push((name.name.clone(), elem));
            }
            let id = layouts.intern_record(layout);
            Ok(Type::Record(id))
        }
        other => Err(LowerError::new(
            "the native M4b backend currently supports only Int, Bool, Str and ()",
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

fn block_has_ref(block: &Block) -> bool {
    block.stmts.iter().any(stmt_has_ref)
}

fn stmt_has_ref(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Let { value, .. } => expr_has_ref(value),
        Stmt::Assign { target, value, .. } => expr_has_ref(target) || expr_has_ref(value),
        Stmt::Expr(expr) => expr_has_ref(expr),
        Stmt::Return { value, .. } => value.as_ref().is_some_and(expr_has_ref),
        Stmt::While { cond, body, .. } => expr_has_ref(cond) || block_has_ref(body),
        Stmt::For { iterable, body, .. } => expr_has_ref(iterable) || block_has_ref(body),
        Stmt::Break { .. } | Stmt::Continue { .. } => false,
    }
}

fn expr_has_ref(expr: &Expr) -> bool {
    match expr {
        Expr::Ref { .. } => true,
        Expr::List { items, .. } | Expr::Tuple { items, .. } => items.iter().any(expr_has_ref),
        Expr::Record { fields, .. } => fields.iter().any(|(_, value)| expr_has_ref(value)),
        Expr::Unary { expr, .. } | Expr::Question { expr, .. } | Expr::Await { expr, .. } => {
            expr_has_ref(expr)
        }
        Expr::Binary { lhs, rhs, .. } => expr_has_ref(lhs) || expr_has_ref(rhs),
        Expr::Pipeline { stages, .. } => stages.iter().any(expr_has_ref),
        Expr::Call { callee, args, .. } => expr_has_ref(callee) || args.iter().any(expr_has_ref),
        Expr::Field { base, .. } => expr_has_ref(base),
        Expr::Index { base, index, .. } => expr_has_ref(base) || expr_has_ref(index),
        Expr::Lambda { body, .. } => expr_has_ref(body),
        Expr::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            expr_has_ref(cond)
                || block_has_ref(then_block)
                || else_branch.as_deref().is_some_and(expr_has_ref)
        }
        Expr::Match {
            scrutinee, arms, ..
        } => {
            expr_has_ref(scrutinee)
                || arms.iter().any(|arm| {
                    arm.guard.as_ref().is_some_and(expr_has_ref) || expr_has_ref(&arm.body)
                })
        }
        Expr::Block(block) => block_has_ref(block),
        Expr::SectionLeft { lhs, .. } => expr_has_ref(lhs),
        Expr::SectionRight { rhs, .. } => expr_has_ref(rhs),
        Expr::Spawn { block, .. } => block_has_ref(block),
        _ => false,
    }
}

fn value_span(_value: &Value, args: &[Expr]) -> Span {
    args.first().map(|arg| arg.span()).unwrap_or_default()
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
                    return Err(LowerError::new("unterminated interpolation", span));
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
                        format!("expected a variable name in the interpolation, got `{name}`"),
                        span,
                    ));
                }
                if spec.as_deref() == Some("") {
                    return Err(LowerError::new("empty format spec in interpolation", span));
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
                return Err(LowerError::new("single `}` in a native string", span));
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
        LogicTerm::Var { .. } => "variable",
        LogicTerm::Atom { .. } => "atom",
        LogicTerm::Int { .. } => "Int",
        LogicTerm::Float { .. } => "Float",
        LogicTerm::Str { .. } => "Str",
        LogicTerm::Bool { .. } => "Bool",
        LogicTerm::Unit { .. } => "Unit",
        LogicTerm::List { .. } => "list",
        LogicTerm::Record { .. } => "record",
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
    aliases: &'a HashMap<String, String>,
    layouts: &'a mut Layouts,
    logic: &'a pl_logic::LogicProgram,
    function: Function,
    locals: Vec<HashMap<String, Value>>,
    loops: Vec<(Label, Label)>,
    next_label: u32,
    task_types: HashMap<Reg, Type>,
    pending_chans: HashMap<Reg, Option<ElemType>>,
    box_locals: bool,
    boxed_regs: HashMap<Reg, Type>,
    moved_boxed: HashSet<Reg>,
    owned_refs: HashMap<Reg, (Type, bool)>,
    owned_boxed_refs: HashMap<Reg, (Type, bool)>,
    claimed_refs: HashSet<Reg>,
    pending_owned_refs: Vec<(Reg, Type, bool)>,
    owned_regs: HashMap<Reg, Type>,
    moved_regs: HashSet<Reg>,
    escaped_regs: HashSet<Reg>,
    borrowed_regs: HashSet<Reg>,
    pending_temp_frees: Vec<Value>,
    pending_temp_regs: HashSet<Reg>,
    generic: &'a mut Monomorph,
    type_subst: HashMap<String, Type>,
}

impl<'a> FunctionLowerer<'a> {
    fn alloc_reg(&mut self, ty: Type) -> Reg {
        let reg = Reg(self.function.regs.len() as u32);
        self.function.regs.push(ty);
        reg
    }

    fn emit(&mut self, inst: Inst) {
        match &inst {
            Inst::FieldLoad { dst, .. }
            | Inst::ListIndex { dst, .. }
            | Inst::ListIndexSafe { dst, .. }
            | Inst::LoadRef { dst, .. } => {
                self.borrowed_regs.insert(*dst);
            }
            _ => {}
        }
        let mut escapes: Vec<Reg> = Vec::new();
        match &inst {
            Inst::ListMake { elems, .. } => escapes.extend(elems.iter().copied()),
            Inst::ListPush { value, .. } => escapes.push(*value),
            Inst::RecordMake { values, .. } => escapes.extend(values.iter().copied()),
            Inst::FieldStore { value, .. } => escapes.push(*value),
            Inst::AdtMake { values, .. } => escapes.extend(values.iter().copied()),
            Inst::Call { args, .. } => {
                escapes.extend(args.iter().copied());
            }
            Inst::CallIndirect { callee, args, .. } => {
                escapes.push(*callee);
                escapes.extend(args.iter().copied());
            }
            Inst::FuncAddr { dst, .. } => escapes.push(*dst),
            Inst::HandleNew { value, .. } => escapes.extend(value.iter().copied()),
            Inst::HandleSet { value, .. } | Inst::HandleWriteRaw { value, .. } => {
                escapes.push(*value);
            }
            Inst::ChanSend { value, .. } => escapes.push(*value),
            Inst::HandleGet { dst, .. }
            | Inst::ChanRecv { dst, .. }
            | Inst::FromRaw { dst, .. }
            | Inst::FieldLoad { dst, .. }
            | Inst::ListIndex { dst, .. }
            | Inst::ListIndexSafe { dst, .. }
            | Inst::LoadRef { dst, .. } => escapes.push(*dst),
            Inst::ToRaw { src, .. } => escapes.push(*src),
            Inst::Copy { dst, src } => {
                escapes.push(*dst);
                escapes.push(*src);
            }
            Inst::BoxNew { value, .. } => escapes.extend(value.iter().copied()),
            Inst::StoreRef { value, .. } => escapes.push(*value),
            Inst::Await { dst, .. } => escapes.extend(dst.iter().copied()),
            _ => {}
        }
        for reg in escapes {
            if let Some(ty) = self.function.regs.get(reg.0 as usize) {
                if self.is_handle_type(*ty) {
                    self.escaped_regs.insert(reg);
                }
            }
        }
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
        self.try_lookup(name)
            .ok_or_else(|| LowerError::new(format!("native backend: unknown name `{name}`"), span))
    }

    fn load_local(&mut self, value: Value) -> Result<Value, LowerError> {
        if let Some(reg) = value.reg {
            if let Some(ty) = self.boxed_regs.get(&reg).copied() {
                let dst = self.alloc_reg(ty);
                self.emit(Inst::LoadRef { dst, ptr: reg, ty });
                return Ok(Value::scalar(ty, dst));
            }
        }
        Ok(value)
    }

    fn define(&mut self, name: String, value: Value) {
        if self.box_locals && value.ty != Type::Unit {
            if let Some(reg) = value.reg {
                let box_reg = self.alloc_reg(Type::Int);
                self.emit(Inst::BoxNew {
                    dst: box_reg,
                    value: Some(reg),
                    ty: value.ty,
                });
                self.boxed_regs.insert(box_reg, value.ty);
                self.moved_boxed.remove(&box_reg);
                if matches!(value.ty, Type::Ref(_)) {
                    if let Some(reg) = value.reg {
                        if let Some((inner, owns_inner)) = self.owned_refs.get(&reg).copied() {
                            if self.claimed_refs.insert(reg) {
                                self.owned_boxed_refs.insert(box_reg, (inner, owns_inner));
                            }
                        }
                    }
                }
                self.locals
                    .last_mut()
                    .expect("local scope")
                    .insert(name, Value::scalar(value.ty, box_reg));
                return;
            }
        }
        if !self.box_locals && Self::owns_memory(value.ty) {
            if let Some(reg) = value.reg {
                if self.borrowed_regs.contains(&reg) {
                    self.escaped_regs.insert(reg);
                } else {
                    self.owned_regs.insert(reg, value.ty);
                    self.moved_regs.remove(&reg);
                }
            }
        }
        self.locals
            .last_mut()
            .expect("local scope")
            .insert(name, value);
    }

    fn transfer_if_owned(&mut self, src: Value, dst: Reg, dst_ty: Type) {
        if let Some(reg) = src.reg {
            if Self::owns_memory(src.ty) && !self.is_handle_type(src.ty) {
                self.owned_regs.remove(&reg);
                self.moved_regs.remove(&reg);
            }
        }
        self.claim_value(Value::scalar(dst_ty, dst));
    }

    fn claim_value(&mut self, value: Value) {
        if let Some(reg) = value.reg {
            self.borrowed_regs.remove(&reg);
            self.escaped_regs.remove(&reg);
            self.moved_regs.remove(&reg);
            if Self::owns_memory(value.ty) {
                self.owned_regs.insert(reg, value.ty);
            }
        }
    }

    fn define_owned(&mut self, name: String, value: Value) {
        if let Some(reg) = value.reg {
            self.borrowed_regs.remove(&reg);
            self.escaped_regs.remove(&reg);
            self.moved_regs.remove(&reg);
            if Self::owns_memory(value.ty) {
                self.owned_regs.insert(reg, value.ty);
            }
        }
        self.locals
            .last_mut()
            .expect("local scope")
            .insert(name, value);
    }

    fn define_borrowed(&mut self, name: String, value: Value) {
        if let Some(reg) = value.reg {
            self.owned_regs.remove(&reg);
            self.moved_regs.remove(&reg);
            if Self::owns_memory(value.ty) {
                self.escaped_regs.insert(reg);
            }
        }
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
        self.drop_current_scope()?;
        self.locals.pop();
        Ok(result)
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> Result<Value, LowerError> {
        let result = self.lower_stmt_inner(stmt);
        if result.is_ok() {
            self.flush_pending_temps()?;
        } else {
            self.pending_temp_frees.clear();
            self.pending_temp_regs.clear();
        }
        result
    }

    fn lower_stmt_inner(&mut self, stmt: &Stmt) -> Result<Value, LowerError> {
        match stmt {
            Stmt::Let {
                name,
                ty,
                value,
                span,
                ..
            } => {
                let expected = match ty {
                    Some(ty) => Some(type_from_expr_subst(ty, &self.type_subst, self.layouts)?),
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
                        return Err(LowerError::new("value has no register", *span));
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
                match target {
                    Expr::Ident(ident) => {
                        let target = self.lookup(&ident.name, ident.span)?;
                        let value = self.lower_expr(value)?;
                        if !self.types_compatible(target.ty, value.ty) {
                            return Err(LowerError::new(
                                format!(
                                    "incompatible assignment types: {} and {}",
                                    target.ty.name(),
                                    value.ty.name()
                                ),
                                *span,
                            ));
                        }
                        let (Some(dst), Some(src)) = (target.reg, value.reg) else {
                            return Err(LowerError::new("assignment has no register", *span));
                        };
                        if !self.box_locals
                            && self.owned_regs.contains_key(&dst)
                            && !self.moved_regs.contains(&dst)
                        {
                            let old_ty = self.owned_regs[&dst];
                            self.deep_free(Value::scalar(old_ty, dst), 0, false)?;
                        }
                        if !self.box_locals && Self::owns_memory(target.ty) {
                            self.owned_regs.insert(dst, target.ty);
                            self.moved_regs.remove(&dst);
                        }
                        if self.boxed_regs.contains_key(&dst) {
                            self.emit(Inst::StoreRef {
                                ptr: dst,
                                value: src,
                                ty: target.ty,
                            });
                        } else {
                            self.emit(Inst::Copy { dst, src });
                        }
                    }
                    Expr::Unary {
                        op: UnOp::Deref,
                        expr,
                        ..
                    } => {
                        let reference = self.lower_expr(expr)?;
                        let Type::Ref(id) = reference.ty else {
                            return Err(LowerError::new(
                                "assignment through `*` expects a reference",
                                *span,
                            ));
                        };
                        let info = self.layouts.refs[id.0 as usize];
                        let value = self.lower_expr(value)?;
                        if !self.types_compatible(info.inner, value.ty) {
                            return Err(LowerError::new(
                                format!(
                                    "incompatible assignment types: {} and {}",
                                    info.inner.name(),
                                    value.ty.name()
                                ),
                                *span,
                            ));
                        }
                        let (Some(ptr), Some(src)) = (reference.reg, value.reg) else {
                            return Err(LowerError::new("assignment has no register", *span));
                        };
                        self.emit(Inst::StoreRef {
                            ptr,
                            value: src,
                            ty: info.inner,
                        });
                    }
                    Expr::Field { .. } | Expr::Index { .. } => {
                        let (ptr, ty, _, _) = self.lower_lvalue(target, true, *span)?;
                        let value = self.lower_expr(value)?;
                        if !self.types_compatible(ty, value.ty) {
                            return Err(LowerError::new(
                                format!(
                                    "incompatible assignment types: {} and {}",
                                    ty.name(),
                                    value.ty.name()
                                ),
                                *span,
                            ));
                        }
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("value has no register", *span));
                        };
                        self.emit(Inst::StoreRef {
                            ptr,
                            value: src,
                            ty,
                        });
                    }
                    _ => {
                        return Err(LowerError::new(
                            "the native backend does not support this kind of assignment",
                            *span,
                        ));
                    }
                }
                Ok(Value::unit())
            }
            Stmt::Expr(expr) => self.lower_expr(expr),
            Stmt::Return { value, span } => {
                let diverges = value.as_ref().is_some_and(expr_diverges);
                let mut lowered = match value {
                    Some(expr) => self.lower_expr_expected(expr, self.function.ret)?,
                    None => Value::unit(),
                };
                if lowered.ty == Type::Unit && diverges {
                    return Ok(Value::unit());
                }
                if self.handle_info(lowered.ty).is_some()
                    && lowered
                        .reg
                        .is_some_and(|reg| self.escaped_regs.contains(&reg))
                {
                    lowered = self.clone_handle_value(lowered, false)?;
                }
                if let Type::Ref(id) = lowered.ty {
                    let info = self.layouts.refs[id.0 as usize];
                    if !info.mutable {
                        let copied = self.deep_copy_to_heap(lowered, 0, *span)?;
                        if let Some(reg) = lowered.reg {
                            if let Some((inner, owns_inner)) = self.owned_refs.remove(&reg) {
                                self.claimed_refs.remove(&reg);
                                self.free_owned_ref(reg, inner, owns_inner)?;
                            }
                        }
                        lowered = copied;
                    } else if let Some(reg) = lowered.reg {
                        if self.owned_refs.contains_key(&reg) {
                            return Err(LowerError::new(
                                "a temporary `&mut` reference cannot be returned",
                                *span,
                            ));
                        }
                        self.owned_refs.remove(&reg);
                        self.claimed_refs.remove(&reg);
                    }
                }
                if Self::owns_memory(lowered.ty) {
                    self.mark_moved(lowered);
                }
                match (self.function.ret, lowered.reg) {
                    (Type::Unit, _) => self.emit(Inst::Return(None)),
                    (ty, Some(reg)) if ty == lowered.ty => {
                        self.emit(Inst::Return(Some(reg)));
                    }
                    (ty, _) => {
                        return Err(LowerError::new(
                            format!("return expects {}, got {}", ty.name(), lowered.ty.name()),
                            *span,
                        ));
                    }
                }
                Ok(Value::unit())
            }
            Stmt::Break { span } => {
                let Some((end, _)) = self.loops.last().copied() else {
                    return Err(LowerError::new("`break` outside a loop", *span));
                };
                self.emit(Inst::Jump(end));
                Ok(Value::unit())
            }
            Stmt::Continue { span } => {
                let Some((_, cond)) = self.loops.last().copied() else {
                    return Err(LowerError::new("`continue` outside a loop", *span));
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
            Expr::Tuple { items, span } => self.lower_tuple(items, *span),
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
                                    format!("unknown variable `{name}` in interpolation"),
                                    *span,
                                )
                            })?;
                            let value = self.load_local(value)?;
                            match value.ty {
                                Type::Str => value,
                                Type::Int => {
                                    let Some(src) = value.reg else {
                                        return Err(LowerError::new(
                                            "Int interpolation has no register",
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
                                            "Bool interpolation has no register",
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
                                            "Char interpolation has no register",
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
                                            "Float interpolation has no register",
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
                                            "Bytes interpolation has no register",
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
                                            "native interpolation supports Str/Int/Bool/Char/Float/Bytes, but `{name}` has {}",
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
                                return Err(LowerError::new(
                                    "interpolation has no register",
                                    *span,
                                ));
                            };
                            let dst = self.alloc_reg(Type::Str);
                            self.emit(Inst::StrConcat { dst, lhs, rhs });
                            Value::scalar(Type::Str, dst)
                        }
                    });
                }
                result.ok_or_else(|| LowerError::new("empty interpolation", *span))
            }
            Expr::Pipeline { stages, span } => self.lower_pipeline(stages, *span),
            Expr::Question { expr, span } => self.lower_question(expr, *span),
            Expr::Solve { goal, span } => self.lower_solve(goal, *span),
            Expr::Ref {
                mutable,
                expr,
                span,
            } => {
                let (ptr, inner, owns_box, owns_inner) =
                    self.lower_lvalue(expr, *mutable, *span)?;
                if owns_box {
                    self.owned_refs.insert(ptr, (inner, owns_inner));
                }
                let id = self.layouts.intern_ref(*mutable, inner);
                Ok(Value::scalar(Type::Ref(id), ptr))
            }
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
                    let box_reg = value
                        .reg
                        .filter(|reg| self.box_locals && self.boxed_regs.contains_key(reg));
                    let loaded = self.load_local(value)?;
                    if let Some(box_reg) = box_reg {
                        if !matches!(loaded.ty, Type::Ref(_)) {
                            self.moved_boxed.insert(box_reg);
                        }
                    } else {
                        self.mark_moved(loaded);
                    }
                    return Ok(loaded);
                }
                if let Some(info) = self.layouts.constructors.get(&ident.name).cloned() {
                    if info.fields.is_empty() {
                        return self.lower_constructor(&info, &[], ident.span);
                    }
                }
                let name = self
                    .aliases
                    .get(&ident.name)
                    .cloned()
                    .unwrap_or_else(|| ident.name.clone());
                if let Some(signature) = self.signatures.get(&name).cloned() {
                    let sig = self
                        .layouts
                        .intern_function_sig(signature.params, signature.ret);
                    let ty = Type::Function(sig);
                    let dst = self.alloc_reg(ty);
                    self.emit(Inst::FuncAddr {
                        dst,
                        function: name,
                    });
                    return Ok(Value::scalar(ty, dst));
                }
                Err(LowerError::new(
                    format!("native backend: unknown name `{}`", ident.name),
                    ident.span,
                ))
            }
            Expr::Path { segments, span } => {
                let Some(last) = segments.last() else {
                    return Err(LowerError::new("empty path", *span));
                };
                if let Some(info) = self.layouts.constructors.get(&last.name).cloned() {
                    if info.fields.is_empty() {
                        return self.lower_constructor(&info, &[], *span);
                    }
                }
                Err(LowerError::new(
                    format!("native backend: unknown path `{}`", last.name),
                    *span,
                ))
            }
            Expr::Match {
                scrutinee,
                arms,
                span,
            } => self.lower_match(scrutinee, arms, *span, None),
            Expr::Unary { op, expr, span } => {
                let value = self.lower_expr(expr)?;
                if matches!(op, UnOp::Deref) {
                    return self.deref_value(value, *span);
                }
                let (op, ty) = match op {
                    UnOp::Neg if value.ty == Type::Int => (UnaryOp::Neg, Type::Int),
                    UnOp::Neg if value.ty == Type::Float => (UnaryOp::Neg, Type::Float),
                    UnOp::Not if value.ty == Type::Bool => (UnaryOp::Not, Type::Bool),
                    _ => {
                        return Err(LowerError::new(
                            format!("unary operator is not applicable to {}", value.ty.name()),
                            *span,
                        ));
                    }
                };
                let Some(src) = value.reg else {
                    return Err(LowerError::new("operand has no register", *span));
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
                    self.restore_expr_ident(lhs);
                    self.restore_expr_ident(rhs);
                    return self.lower_bytes_binary(*op, left, right, *span);
                }
                if left.ty == Type::Str || right.ty == Type::Str {
                    self.restore_expr_ident(lhs);
                    self.restore_expr_ident(rhs);
                    return self.lower_string_binary(*op, left, right, *span);
                }
                if matches!(left.ty, Type::List(_)) || matches!(right.ty, Type::List(_)) {
                    return self.lower_list_binary(*op, left, right, *span);
                }
                let (op, ty) = binary_type(*op, left.ty, right.ty, *span)?;
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("operand has no register", *span));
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
                if let Expr::Ident(ident) = callee.as_ref() {
                    if let Some(value) = self.try_lookup(&ident.name) {
                        let loaded = self.load_local(value)?;
                        if matches!(loaded.ty, Type::Function(_)) {
                            return self.lower_indirect_call(loaded, args, *span);
                        }
                    }
                }
                let (name, name_span) = match callee.as_ref() {
                    Expr::Ident(ident) => (ident.name.clone(), ident.span),
                    Expr::Path { segments, span } => {
                        let Some(last) = segments.last() else {
                            return Err(LowerError::new("empty call path", *span));
                        };
                        (last.name.clone(), *span)
                    }
                    _ => {
                        let callee_value = self.lower_expr(callee)?;
                        return self.lower_indirect_call(callee_value, args, *span);
                    }
                };
                let name = self.aliases.get(&name).cloned().unwrap_or(name);
                if name == "clone" && args.len() == 1 {
                    let value = self.lower_expr(&args[0])?;
                    return self.deep_copy_to_heap(value, 0, *span);
                }
                if let Some(value) = self.lower_handle_builtin(&name, args, *span)? {
                    return Ok(value);
                }
                if let Some(value) = self.lower_tcp_builtin(&name, args, *span)? {
                    return Ok(value);
                }
                if let Some(value) = self.lower_file_builtin(&name, args, *span)? {
                    return Ok(value);
                }
                if let Some(value) = self.lower_stdlib_builtin(&name, args, *span)? {
                    return Ok(value);
                }
                if name == "println" {
                    return self.lower_println(args, *span);
                }
                if name == "print" {
                    return self.lower_print(args, *span);
                }
                if name == "assert" {
                    if args.len() != 1 {
                        return Err(LowerError::new("assert expects Bool", *span));
                    }
                    let cond = self.lower_expr(&args[0])?;
                    if cond.ty != Type::Bool {
                        return Err(LowerError::new("assert expects Bool", args[0].span()));
                    }
                    let Some(cond) = cond.reg else {
                        return Err(LowerError::new("assert has no register", args[0].span()));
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
                if name == "eq" && args.len() == 2 {
                    let left = self.lower_expr(&args[0])?;
                    let right = self.lower_expr(&args[1])?;
                    self.restore_direct_args(args);
                    if left.ty == Type::Bytes || right.ty == Type::Bytes {
                        return self.lower_bytes_binary(AstBinOp::Eq, left, right, *span);
                    }
                    if left.ty == Type::Str || right.ty == Type::Str {
                        return self.lower_string_binary(AstBinOp::Eq, left, right, *span);
                    }
                    let (op, ty) = binary_type(AstBinOp::Eq, left.ty, right.ty, *span)?;
                    let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                        return Err(LowerError::new("eq has no register", *span));
                    };
                    let dst = self.alloc_reg(ty);
                    self.emit(Inst::Binary { dst, op, lhs, rhs });
                    return Ok(Value::scalar(ty, dst));
                }
                if name == "assert_eq" && args.len() == 2 {
                    let left = self.lower_expr(&args[0])?;
                    let right = self.lower_expr(&args[1])?;
                    self.restore_direct_args(args);
                    let (op, ty) = binary_type(AstBinOp::Eq, left.ty, right.ty, *span)?;
                    let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                        return Err(LowerError::new("assert_eq has no register", *span));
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
                if let Some(value) = self.lower_operator_builtin(&name, args, *span)? {
                    return Ok(value);
                }
                if name == "starts_with" || name == "ends_with" {
                    if args.len() != 2 {
                        return Err(LowerError::new(
                            format!("{name} expects two Str values"),
                            *span,
                        ));
                    }
                    let text = self.lower_ref_arg(&args[0])?;
                    let pattern = self.lower_expr(&args[1])?;
                    if text.ty != Type::Str || pattern.ty != Type::Str {
                        return Err(LowerError::new(
                            format!("{name} expects two Str values"),
                            *span,
                        ));
                    }
                    let (Some(text), Some(pattern)) = (text.reg, pattern.reg) else {
                        return Err(LowerError::new("Str has no register", *span));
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
                        return Err(LowerError::new("trim expects Str", *span));
                    }
                    let text = self.lower_ref_arg(&args[0])?;
                    if text.ty != Type::Str {
                        return Err(LowerError::new("trim expects Str", args[0].span()));
                    }
                    let Some(src) = text.reg else {
                        return Err(LowerError::new("Str has no register", args[0].span()));
                    };
                    let dst = self.alloc_reg(Type::Str);
                    self.emit(Inst::StrTrim { dst, src });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                if name == "split_whitespace" {
                    if args.len() != 1 {
                        return Err(LowerError::new("split_whitespace expects Str", *span));
                    }
                    let text = self.lower_ref_arg(&args[0])?;
                    if text.ty != Type::Str {
                        return Err(LowerError::new(
                            "split_whitespace expects Str",
                            args[0].span(),
                        ));
                    }
                    let Some(text) = text.reg else {
                        return Err(LowerError::new("Str has no register", args[0].span()));
                    };
                    let ty = Type::List(ElemType::Str);
                    let dst = self.alloc_reg(ty);
                    self.emit(Inst::StrSplitWhitespace { dst, text });
                    return Ok(Value::scalar(ty, dst));
                }
                if name == "split" {
                    if args.len() != 2 {
                        return Err(LowerError::new("split expects two Str values", *span));
                    }
                    let text = self.lower_ref_arg(&args[0])?;
                    let separator = self.lower_expr(&args[1])?;
                    if text.ty != Type::Str || separator.ty != Type::Str {
                        return Err(LowerError::new("split expects two Str values", *span));
                    }
                    let (Some(text), Some(separator)) = (text.reg, separator.reg) else {
                        return Err(LowerError::new("split has no register", *span));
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
                        return Err(LowerError::new("replace expects three Str values", *span));
                    }
                    let text = self.lower_ref_arg(&args[0])?;
                    let from = self.lower_expr(&args[1])?;
                    let to = self.lower_expr(&args[2])?;
                    if text.ty != Type::Str || from.ty != Type::Str || to.ty != Type::Str {
                        return Err(LowerError::new("replace expects three Str values", *span));
                    }
                    let (Some(text), Some(from), Some(to)) = (text.reg, from.reg, to.reg) else {
                        return Err(LowerError::new("replace has no register", *span));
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
                        return Err(LowerError::new("slice expects Str, Int and Int", *span));
                    }
                    let text = self.lower_ref_arg(&args[0])?;
                    let start = self.lower_expr(&args[1])?;
                    let end = self.lower_expr(&args[2])?;
                    if text.ty != Type::Str || start.ty != Type::Int || end.ty != Type::Int {
                        return Err(LowerError::new("slice expects Str, Int and Int", *span));
                    }
                    let (Some(src), Some(start), Some(end)) = (text.reg, start.reg, end.reg) else {
                        return Err(LowerError::new("slice has no register", *span));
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
                            format!("{name} expects Bytes and Str"),
                            *span,
                        ));
                    }
                    let data = self.lower_ref_arg(&args[0])?;
                    let section = self.lower_ref_arg(&args[1])?;
                    if data.ty != Type::Bytes || section.ty != Type::Str {
                        return Err(LowerError::new(
                            format!("{name} expects Bytes and Str"),
                            *span,
                        ));
                    }
                    let (Some(data), Some(section)) = (data.reg, section.reg) else {
                        return Err(LowerError::new("ELF argument has no register", *span));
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
                        return Err(LowerError::new("elf_is_valid expects Bytes", *span));
                    }
                    let data = self.lower_ref_arg(&args[0])?;
                    if data.ty != Type::Bytes {
                        return Err(LowerError::new(
                            "elf_is_valid expects Bytes",
                            args[0].span(),
                        ));
                    }
                    let Some(src) = data.reg else {
                        return Err(LowerError::new("Bytes has no register", args[0].span()));
                    };
                    let dst = self.alloc_reg(Type::Bool);
                    self.emit(Inst::ElfIsValid { dst, src });
                    return Ok(Value::scalar(Type::Bool, dst));
                }
                if name == "read_u32_le" || name == "read_u64_le" {
                    if args.len() != 2 {
                        return Err(LowerError::new(
                            format!("{name} expects Bytes and Int"),
                            *span,
                        ));
                    }
                    let data = self.lower_ref_arg(&args[0])?;
                    let offset = self.lower_expr(&args[1])?;
                    if data.ty != Type::Bytes || offset.ty != Type::Int {
                        return Err(LowerError::new(
                            format!("{name} expects Bytes and Int"),
                            *span,
                        ));
                    }
                    let (Some(src), Some(offset)) = (data.reg, offset.reg) else {
                        return Err(LowerError::new("Bytes has no register", *span));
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
                            format!("{name} expects Bytes, Int and Int"),
                            *span,
                        ));
                    }
                    let data = self.lower_ref_arg(&args[0])?;
                    let offset = self.lower_expr(&args[1])?;
                    let value = self.lower_expr(&args[2])?;
                    if data.ty != Type::Bytes || offset.ty != Type::Int || value.ty != Type::Int {
                        return Err(LowerError::new(
                            format!("{name} expects Bytes, Int and Int"),
                            *span,
                        ));
                    }
                    let (Some(src), Some(offset), Some(value)) = (data.reg, offset.reg, value.reg)
                    else {
                        return Err(LowerError::new("Bytes has no register", *span));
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
                        return Err(LowerError::new("fmt_fixed expects Float and Int", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    let digits = self.lower_expr(&args[1])?;
                    if value.ty != Type::Float || digits.ty != Type::Int {
                        return Err(LowerError::new("fmt_fixed expects Float and Int", *span));
                    }
                    let (Some(value), Some(digits)) = (value.reg, digits.reg) else {
                        return Err(LowerError::new("fmt_fixed has no register", *span));
                    };
                    let dst = self.alloc_reg(Type::Str);
                    self.emit(Inst::FmtFixed { dst, value, digits });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                if name == "parse_float" {
                    if args.len() != 1 {
                        return Err(LowerError::new("parse_float expects Str", *span));
                    }
                    let text = self.lower_ref_arg(&args[0])?;
                    if text.ty != Type::Str {
                        return Err(LowerError::new("parse_float expects Str", args[0].span()));
                    }
                    let Some(src) = text.reg else {
                        return Err(LowerError::new("Str has no register", args[0].span()));
                    };
                    let dst = self.alloc_reg(Type::Float);
                    self.emit(Inst::ParseFloat { dst, src });
                    return Ok(Value::scalar(Type::Float, dst));
                }
                if name == "parse_int" {
                    if args.len() != 1 {
                        return Err(LowerError::new("parse_int expects Str", *span));
                    }
                    let text = self.lower_ref_arg(&args[0])?;
                    if text.ty != Type::Str {
                        return Err(LowerError::new("parse_int expects Str", args[0].span()));
                    }
                    let Some(src) = text.reg else {
                        return Err(LowerError::new("Str has no register", args[0].span()));
                    };
                    let dst = self.alloc_reg(Type::Int);
                    self.emit(Inst::ParseInt { dst, src });
                    return Ok(Value::scalar(Type::Int, dst));
                }
                if name == "fmt_hex" || name == "fmt_bin" {
                    if args.len() != 1 {
                        return Err(LowerError::new(
                            format!("{name} expects a single Int"),
                            *span,
                        ));
                    }
                    let value = self.lower_expr(&args[0])?;
                    if value.ty != Type::Int {
                        return Err(LowerError::new(
                            format!("{name} expects Int"),
                            args[0].span(),
                        ));
                    }
                    let Some(src) = value.reg else {
                        return Err(LowerError::new("fmt has no register", args[0].span()));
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
                        return Err(LowerError::new("cancel expects one task", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    if let Some(task) = value.reg {
                        if self.task_types.contains_key(&task) {
                            self.emit(Inst::TaskCancel { task });
                            self.emit(Inst::TaskRelease { task });
                        }
                    }
                    return Ok(Value::unit());
                }
                if name == "sleep" && args.len() == 1 {
                    let value = self.lower_expr(&args[0])?;
                    if value.ty != Type::Int {
                        return Err(LowerError::new("sleep expects Int milliseconds", *span));
                    }
                    let Some(reg) = value.reg else {
                        return Err(LowerError::new("sleep has no register", args[0].span()));
                    };
                    self.emit(Inst::Sleep { millis: reg });
                    return Ok(Value::unit());
                }
                if name == "exit" {
                    if args.len() != 1 {
                        return Err(LowerError::new("exit expects a single Int", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    if value.ty != Type::Int {
                        return Err(LowerError::new("exit expects Int", args[0].span()));
                    }
                    let Some(reg) = value.reg else {
                        return Err(LowerError::new("exit has no register", args[0].span()));
                    };
                    self.emit(Inst::Exit(reg));
                    return Ok(Value::unit());
                }
                if name == "panic" {
                    if args.len() != 1 {
                        return Err(LowerError::new("panic expects a single Str", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    if value.ty != Type::Str {
                        return Err(LowerError::new("panic expects Str", args[0].span()));
                    }
                    let Some(reg) = value.reg else {
                        return Err(LowerError::new("panic has no register", args[0].span()));
                    };
                    self.emit(Inst::Panic(reg));
                    return Ok(Value::unit());
                }
                if name == "len" && args.len() == 1 {
                    let value = self.lower_expr(&args[0])?;
                    self.restore_direct_args(args);
                    if value.ty == Type::Str {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Str has no register", args[0].span()));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::StrLen { dst, src });
                        self.free_temp_value(value)?;
                        return Ok(Value::scalar(Type::Int, dst));
                    }
                    if matches!(value.ty, Type::List(_) | Type::NestedList(_)) {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("list has no register", args[0].span()));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::ListLen { dst, src });
                        self.free_temp_value(value)?;
                        return Ok(Value::scalar(Type::Int, dst));
                    }
                    if value.ty == Type::Bytes {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Bytes has no register", args[0].span()));
                        };
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::BytesLen { dst, src });
                        self.free_temp_value(value)?;
                        return Ok(Value::scalar(Type::Int, dst));
                    }
                    return Err(LowerError::new(
                        "native `len` currently supports Str, List and Bytes",
                        args[0].span(),
                    ));
                }
                if let Some(value) = self.lower_bytes_builtin(&name, args, *span)? {
                    return Ok(value);
                }
                if name == "Some" {
                    if args.len() != 1 {
                        return Err(LowerError::new("Some expects one argument", *span));
                    }
                    let value = self.lower_expr(&args[0])?;
                    let elem = elem_type_from(value.ty, args[0].span(), self.layouts)?;
                    let id = self.layouts.intern_builtin_adt("Option", vec![elem]);
                    return self.lower_builtin_constructor(id, 1, vec![value], args, *span);
                }
                if name == "Ok" || name == "Err" {
                    return Err(LowerError::new(
                        format!("{name} requires a Result type context"),
                        *span,
                    ));
                }
                if name == "None" {
                    return Err(LowerError::new(
                        "None requires an Option type context",
                        *span,
                    ));
                }
                if let Some(info) = self.layouts.generic_constructors.get(&name).cloned() {
                    return self.lower_generic_constructor(&info, args, *span);
                }
                if let Some(info) = self.layouts.constructors.get(&name).cloned() {
                    return self.lower_constructor(&info, args, *span);
                }
                if !self.signatures.contains_key(&name) {
                    if let Some(decl) = self.generic.functions.get(&name).cloned() {
                        return self.lower_generic_call(&name, &decl, args, None, *span);
                    }
                    if let Some(value) = self.lower_trait_call(&name, args, *span)? {
                        return Ok(value);
                    }
                }
                let Some(signature) = self.signatures.get(&name).cloned() else {
                    return Err(LowerError::new(
                        format!("unknown function `{name}`"),
                        name_span,
                    ));
                };
                if args.len() != signature.params.len() {
                    return Err(LowerError::new(
                        format!(
                            "`{name}` expects {} arguments, got {}",
                            signature.params.len(),
                            args.len()
                        ),
                        *span,
                    ));
                }
                let mut values = Vec::new();
                for (arg, expected) in args.iter().zip(signature.params.iter()) {
                    values.push(self.lower_expr_expected(arg, *expected)?);
                }
                let lowered =
                    self.prepare_user_call_args(&name, &signature.params, values, *span)?;
                if signature.is_async {
                    let ret = signature.ret;
                    return self.lower_forked(|lowerer| {
                        let dst = if ret == Type::Unit {
                            None
                        } else {
                            Some(lowerer.alloc_reg(ret))
                        };
                        if let Some(dst) = dst {
                            if lowerer.handle_info(ret).is_some() {
                                lowerer.escaped_regs.insert(dst);
                            }
                        }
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
                "the native M4a backend does not yet support this expression",
                other.span(),
            )),
        }
    }

    fn file_field_load(&mut self, base: Reg, index: usize) -> Result<Reg, LowerError> {
        let field = match index {
            0 => ElemType::Str,
            1 => ElemType::Int,
            2 => ElemType::Bool,
            3 => ElemType::Str,
            _ => return Err(LowerError::new("unknown File field", Span::default())),
        };
        let dst = self.alloc_reg(field.ty());
        self.emit(Inst::FieldLoad {
            dst,
            base,
            offset: 8 + (index as u32) * 8,
            ty: field,
        });
        Ok(dst)
    }

    fn file_field_store(&mut self, base: Reg, index: usize, value: Reg) {
        let field = match index {
            0 | 3 => ElemType::Str,
            1 => ElemType::Int,
            2 => ElemType::Bool,
            _ => return,
        };
        self.emit(Inst::FieldStore {
            base,
            offset: 8 + (index as u32) * 8,
            value,
            ty: field,
        });
    }

    fn make_file(&mut self, path: Reg, content: Reg) -> Result<Value, LowerError> {
        let id = self.layouts.intern_file_adt();
        let cursor = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt {
            dst: cursor,
            value: 0,
        });
        let dirty = self.alloc_reg(Type::Bool);
        self.emit(Inst::ConstBool {
            dst: dirty,
            value: false,
        });
        let dst = self.alloc_reg(Type::Adt(id));
        self.emit(Inst::AdtMake {
            dst,
            adt: id,
            variant: 0,
            values: vec![content, cursor, dirty, path],
        });
        Ok(Value::scalar(Type::Adt(id), dst))
    }

    fn file_parts(&mut self, value: Value, span: Span) -> Result<Reg, LowerError> {
        let Type::Adt(id) = value.ty else {
            return Err(LowerError::new("expected File", span));
        };
        if self.layouts.adts[id.0 as usize].name != "File" {
            return Err(LowerError::new("expected File", span));
        }
        value
            .reg
            .ok_or_else(|| LowerError::new("File has no register", span))
    }

    fn handle_info(&self, ty: Type) -> Option<(u8, ElemType, AdtId)> {
        let Type::Adt(id) = ty else {
            return None;
        };
        let layout = self.layouts.adts.get(id.0 as usize)?;
        let kind = match layout.name.as_str() {
            "Shared" => 0,
            "Mutex" => 1,
            "RwLock" => 2,
            "Chan" => 3,
            "TcpListener" | "TcpStream" => 4,
            _ => return None,
        };
        let elem = self.handle_elem(id).unwrap_or(ElemType::Int);
        Some((kind, elem, id))
    }

    fn is_handle_type(&self, ty: Type) -> bool {
        self.handle_info(ty).is_some()
    }

    fn is_capture_copyable(&self, ty: Type) -> bool {
        if !Self::owns_memory(ty) || matches!(ty, Type::Ref(_)) {
            return false;
        }
        if let Type::Adt(id) = ty {
            if matches!(
                self.layouts.adts[id.0 as usize].name.as_str(),
                "Task" | "File"
            ) {
                return false;
            }
        }
        true
    }

    fn contains_handle_type(&self, ty: Type) -> bool {
        self.contains_handle_type_depth(ty, 0)
    }

    fn contains_handle_type_depth(&self, ty: Type, depth: usize) -> bool {
        if depth > 16 {
            return false;
        }
        if self.is_handle_type(ty) {
            return true;
        }
        match ty {
            Type::List(elem) => self.contains_handle_type_depth(elem.ty(), depth + 1),
            Type::NestedList(id) => self
                .contains_handle_type_depth(self.layouts.list_elems[id as usize].ty(), depth + 1),
            Type::Record(id) => self.layouts.records[id.0 as usize]
                .fields
                .iter()
                .any(|field| self.contains_handle_type_depth(field.ty.ty(), depth + 1)),
            Type::Adt(id) => self.layouts.adts[id.0 as usize]
                .variants
                .iter()
                .any(|variant| {
                    variant
                        .fields
                        .iter()
                        .any(|field| self.contains_handle_type_depth(field.ty(), depth + 1))
                }),
            Type::Ref(id) => {
                self.contains_handle_type_depth(self.layouts.refs[id.0 as usize].inner, depth + 1)
            }
            _ => false,
        }
    }

    fn handle_elem(&self, id: AdtId) -> Option<ElemType> {
        self.layouts
            .builtin_adts
            .iter()
            .find(|(key, value)| {
                **value == id && matches!(key.0.as_str(), "Mutex" | "Shared" | "Chan" | "RwLock")
            })
            .and_then(|(key, _)| key.1.first().copied())
    }

    fn handle_parts(
        &mut self,
        value: Value,
        expected: &str,
        span: Span,
    ) -> Result<(AdtId, Reg), LowerError> {
        let Type::Adt(id) = value.ty else {
            return Err(LowerError::new(format!("expected {expected}"), span));
        };
        if self.layouts.adts[id.0 as usize].name != expected {
            return Err(LowerError::new(format!("expected {expected}"), span));
        }
        let Some(base) = value.reg else {
            return Err(LowerError::new("handle has no register", span));
        };
        let ptr = self.alloc_reg(Type::Int);
        self.emit(Inst::FieldLoad {
            dst: ptr,
            base,
            offset: 8,
            ty: ElemType::Int,
        });
        Ok((id, ptr))
    }

    fn wrap_handle(&mut self, id: AdtId, ptr: Reg) -> Value {
        let dst = self.alloc_reg(Type::Adt(id));
        self.emit(Inst::AdtMake {
            dst,
            adt: id,
            variant: 0,
            values: vec![ptr],
        });
        Value::scalar(Type::Adt(id), dst)
    }

    fn elem_compatible(&self, left: ElemType, right: ElemType) -> bool {
        left == right
            || match (left, right) {
                (ElemType::List(a), ElemType::List(b)) => self.elem_compatible(
                    self.layouts.list_elems[a as usize],
                    self.layouts.list_elems[b as usize],
                ),
                _ => false,
            }
    }

    fn types_compatible(&self, expected: Type, actual: Type) -> bool {
        expected == actual
            || match (expected, actual) {
                (Type::List(a), Type::List(b)) => self.elem_compatible(a, b),
                (Type::NestedList(a), Type::NestedList(b)) => self.elem_compatible(
                    self.layouts.list_elems[a as usize],
                    self.layouts.list_elems[b as usize],
                ),
                (Type::NestedList(id), Type::List(inner))
                | (Type::List(inner), Type::NestedList(id)) => {
                    self.elem_compatible(self.layouts.list_elems[id as usize], inner)
                }
                _ => false,
            }
    }

    fn elem_matches(&self, elem: ElemType, ty: Type) -> bool {
        match elem {
            ElemType::List(id) => match ty {
                Type::List(inner) => {
                    self.elem_compatible(self.layouts.list_elems[id as usize], inner)
                }
                Type::NestedList(value) => self.elem_compatible(
                    self.layouts.list_elems[id as usize],
                    self.layouts.list_elems[value as usize],
                ),
                _ => false,
            },
            _ => ty == elem.ty(),
        }
    }

    fn value_to_raw(
        &mut self,
        value: Value,
        elem: ElemType,
        span: Span,
    ) -> Result<Reg, LowerError> {
        if !self.elem_matches(elem, value.ty) {
            return Err(LowerError::new(
                format!(
                    "expected element {}, got {}",
                    elem.ty().name(),
                    value.ty.name()
                ),
                span,
            ));
        }
        let Some(src) = value.reg else {
            return Err(LowerError::new("value has no register", span));
        };
        let dst = self.alloc_reg(Type::Int);
        self.emit(Inst::ToRaw { dst, src, ty: elem });
        Ok(dst)
    }

    fn value_to_shared_raw(
        &mut self,
        value: Value,
        elem: ElemType,
        span: Span,
    ) -> Result<Reg, LowerError> {
        if matches!(
            elem,
            ElemType::Str
                | ElemType::Bytes
                | ElemType::List(_)
                | ElemType::Record(_)
                | ElemType::Adt(_)
                | ElemType::Ref(_)
        ) {
            if !self.elem_matches(elem, value.ty) {
                return Err(LowerError::new(
                    format!(
                        "expected element {}, got {}",
                        elem.ty().name(),
                        value.ty.name()
                    ),
                    span,
                ));
            }
            let Some(src) = value.reg else {
                return Err(LowerError::new("value has no register", span));
            };
            let owned = self.owned_regs.contains_key(&src);
            let borrowed = self.borrowed_regs.contains(&src);
            let raw = if matches!(elem, ElemType::Str | ElemType::Bytes) {
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::SharedCopy { dst, src });
                dst
            } else if self.is_handle_type(elem.ty()) {
                let copied = self.clone_handle_value(value, true)?;
                self.value_to_raw(copied, elem, span)?
            } else {
                let copied = self.deep_copy_to_arena(value, 0, span)?;
                self.value_to_raw(copied, elem, span)?
            };
            if owned {
                self.moved_regs.remove(&src);
            } else if !borrowed {
                self.deep_free(value, 0, false)?;
                self.moved_regs.insert(src);
            }
            Ok(raw)
        } else {
            self.value_to_raw(value, elem, span)
        }
    }

    fn raw_to_value(&mut self, raw: Reg, elem: ElemType) -> Value {
        let ty = elem.ty();
        let dst = self.alloc_reg(ty);
        self.emit(Inst::FromRaw {
            dst,
            src: raw,
            ty: elem,
        });
        Value::scalar(ty, dst)
    }

    fn lower_operator_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        if self.signatures.contains_key(name) || self.generic.functions.contains_key(name) {
            return Ok(None);
        }
        if name == "compare" {
            if args.len() != 2 {
                return Err(LowerError::new("compare expects two arguments", span));
            }
            let left = self.lower_expr(&args[0])?;
            let right = self.lower_expr(&args[1])?;
            self.restore_direct_args(args);
            if left.ty == Type::Str && right.ty == Type::Str {
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("compare has no register", span));
                };
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::StrCmp { dst, lhs, rhs });
                return Ok(Some(Value::scalar(Type::Int, dst)));
            }
            if left.ty != right.ty || !matches!(left.ty, Type::Int | Type::Float | Type::Char) {
                return Err(LowerError::new(
                    format!(
                        "compare does not support {} and {}",
                        left.ty.name(),
                        right.ty.name()
                    ),
                    span,
                ));
            }
            let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                return Err(LowerError::new("compare has no register", span));
            };
            let gt = self.alloc_reg(Type::Bool);
            self.emit(Inst::Binary {
                dst: gt,
                op: BinaryOp::Gt,
                lhs,
                rhs,
            });
            let lt = self.alloc_reg(Type::Bool);
            self.emit(Inst::Binary {
                dst: lt,
                op: BinaryOp::Lt,
                lhs,
                rhs,
            });
            let gt_int = self.alloc_reg(Type::Int);
            self.emit(Inst::BoolToInt {
                dst: gt_int,
                src: gt,
            });
            let lt_int = self.alloc_reg(Type::Int);
            self.emit(Inst::BoolToInt {
                dst: lt_int,
                src: lt,
            });
            let dst = self.alloc_reg(Type::Int);
            self.emit(Inst::Binary {
                dst,
                op: BinaryOp::Sub,
                lhs: gt_int,
                rhs: lt_int,
            });
            return Ok(Some(Value::scalar(Type::Int, dst)));
        }
        let op = match name {
            "add" => AstBinOp::Add,
            "sub" => AstBinOp::Sub,
            "mul" => AstBinOp::Mul,
            "div" => AstBinOp::Div,
            _ => return Ok(None),
        };
        if args.len() != 2 {
            return Err(LowerError::new(
                format!("{name} expects two arguments"),
                span,
            ));
        }
        let left = self.lower_expr(&args[0])?;
        let right = self.lower_expr(&args[1])?;
        if left.ty == Type::Bytes || right.ty == Type::Bytes {
            return Ok(Some(self.lower_bytes_binary(op, left, right, span)?));
        }
        if left.ty == Type::Str || right.ty == Type::Str {
            return Ok(Some(self.lower_string_binary(op, left, right, span)?));
        }
        if matches!(left.ty, Type::List(_)) || matches!(right.ty, Type::List(_)) {
            return Ok(Some(self.lower_list_binary(op, left, right, span)?));
        }
        let (op, ty) = binary_type(op, left.ty, right.ty, span)?;
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new(
                format!("{name}: operand has no register"),
                span,
            ));
        };
        let dst = self.alloc_reg(ty);
        self.emit(Inst::Binary { dst, op, lhs, rhs });
        Ok(Some(Value::scalar(ty, dst)))
    }

    fn lower_handle_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let result = self.lower_handle_builtin_inner(name, args, span);
        if result.is_ok() {
            self.restore_direct_args(args);
        }
        result
    }

    fn lower_handle_builtin_inner(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        if self.signatures.contains_key(name) {
            return Ok(None);
        }
        let arity = |count: usize| {
            if args.len() != count {
                Err(LowerError::new(
                    format!("{name} expects {count} arguments"),
                    span,
                ))
            } else {
                Ok(())
            }
        };
        let new_handle = |lowerer: &mut Self,
                          value: Option<Value>,
                          adt_name: &str,
                          kind: u8|
         -> Result<Value, LowerError> {
            let elem = match &value {
                Some(value) => elem_type_from(value.ty, span, lowerer.layouts)?,
                None => ElemType::Int,
            };
            let id = lowerer.layouts.intern_builtin_adt(adt_name, vec![elem]);
            let raw = match value {
                Some(value) => Some(lowerer.value_to_shared_raw(value, elem, span)?),
                None => None,
            };
            let dst = lowerer.alloc_reg(Type::Int);
            lowerer.emit(Inst::HandleNew {
                dst,
                value: raw,
                kind,
            });
            Ok(lowerer.wrap_handle(id, dst))
        };
        match name {
            "shared" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                Ok(Some(new_handle(self, Some(value), "Shared", 0)?))
            }
            "shared_get" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "Shared", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Shared has no type", span))?;
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleGet {
                    dst: raw,
                    handle: ptr,
                    elem,
                    kind: 0,
                });
                let stored = self.raw_to_value(raw, elem);
                Ok(Some(self.deep_copy_to_heap(stored, 0, args[0].span())?))
            }
            "mutex" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                Ok(Some(new_handle(self, Some(value), "Mutex", 1)?))
            }
            "mutex_get" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "Mutex", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Mutex has no type", span))?;
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleGet {
                    dst: raw,
                    handle: ptr,
                    elem,
                    kind: 1,
                });
                let stored = self.raw_to_value(raw, elem);
                Ok(Some(self.deep_copy_to_heap(stored, 0, args[0].span())?))
            }
            "mutex_set" => {
                arity(2)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "Mutex", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Mutex has no type", span))?;
                let old = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleReadRaw {
                    dst: old,
                    handle: ptr,
                });
                let new_value = self.lower_expr(&args[1])?;
                let raw = self.value_to_shared_raw(new_value, elem, args[1].span())?;
                self.emit(Inst::HandleSet {
                    handle: ptr,
                    value: raw,
                    elem,
                    kind: 1,
                });
                self.deep_free(Value::scalar(elem.ty(), old), 0, true)?;
                Ok(Some(Value::unit()))
            }
            "mutex_update" => {
                arity(2)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "Mutex", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Mutex has no type", span))?;
                self.emit(Inst::HandleLock { handle: ptr });
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleReadRaw {
                    dst: raw,
                    handle: ptr,
                });
                let old_raw = raw;
                let stored = self.raw_to_value(old_raw, elem);
                let current = self.deep_copy_to_heap(stored, 0, span)?;
                let updated = self.lower_lambda_apply(&args[1], &[current], span)?;
                if updated.ty != elem.ty() {
                    return Err(LowerError::new(
                        format!(
                            "mutex_update expects {}, got {}",
                            elem.ty().name(),
                            updated.ty.name()
                        ),
                        args[1].span(),
                    ));
                }
                let new_raw = self.value_to_shared_raw(updated, elem, args[1].span())?;
                self.emit(Inst::HandleWriteRaw {
                    handle: ptr,
                    value: new_raw,
                });
                self.emit(Inst::HandleUnlock { handle: ptr });
                self.deep_free(Value::scalar(elem.ty(), old_raw), 0, true)?;
                Ok(Some(Value::unit()))
            }
            "rwlock" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                Ok(Some(new_handle(self, Some(value), "RwLock", 2)?))
            }
            "rw_read" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "RwLock", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("RwLock has no type", span))?;
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleGet {
                    dst: raw,
                    handle: ptr,
                    elem,
                    kind: 2,
                });
                let stored = self.raw_to_value(raw, elem);
                Ok(Some(self.deep_copy_to_heap(stored, 0, args[0].span())?))
            }
            "rw_write" => {
                arity(2)?;
                let value = self.lower_expr(&args[0])?;
                let (id, ptr) = self.handle_parts(value, "RwLock", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("RwLock has no type", span))?;
                let old = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleReadRaw {
                    dst: old,
                    handle: ptr,
                });
                let new_value = self.lower_expr(&args[1])?;
                let raw = self.value_to_shared_raw(new_value, elem, args[1].span())?;
                self.emit(Inst::HandleSet {
                    handle: ptr,
                    value: raw,
                    elem,
                    kind: 2,
                });
                self.deep_free(Value::scalar(elem.ty(), old), 0, true)?;
                Ok(Some(Value::unit()))
            }
            "send" => {
                arity(2)?;
                let value = self.lower_expr(&args[0])?;
                if let (Type::Int, Some(reg)) = (value.ty, value.reg) {
                    if let Some(pending) = self.pending_chans.get(&reg).copied() {
                        let message = self.lower_expr(&args[1])?;
                        let elem = match pending {
                            Some(elem) => elem,
                            None => {
                                let elem =
                                    elem_type_from(message.ty, args[1].span(), self.layouts)?;
                                self.pending_chans.insert(reg, Some(elem));
                                elem
                            }
                        };
                        let raw = self.value_to_shared_raw(message, elem, args[1].span())?;
                        self.emit(Inst::ChanSend {
                            chan: reg,
                            value: raw,
                            elem,
                        });
                        return Ok(Some(Value::unit()));
                    }
                }
                let (id, ptr) = self.handle_parts(value, "Chan", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Chan has no type", span))?;
                let message = self.lower_expr(&args[1])?;
                let raw = self.value_to_shared_raw(message, elem, args[1].span())?;
                self.emit(Inst::ChanSend {
                    chan: ptr,
                    value: raw,
                    elem,
                });
                Ok(Some(Value::unit()))
            }
            "recv" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                if let (Type::Int, Some(reg)) = (value.ty, value.reg) {
                    if let Some(pending) = self.pending_chans.get(&reg).copied() {
                        let Some(elem) = pending else {
                            return Err(LowerError::new(
                                "recv: channel type was not inferred (send or a Chan[T] annotation is required)",
                                span,
                            ));
                        };
                        let raw = self.alloc_reg(Type::Int);
                        self.emit(Inst::ChanRecv {
                            dst: raw,
                            chan: reg,
                            elem,
                        });
                        let copied =
                            self.deep_copy_to_heap(Value::scalar(elem.ty(), raw), 0, span)?;
                        self.deep_free(Value::scalar(elem.ty(), raw), 0, true)?;
                        return Ok(Some(copied));
                    }
                }
                let (id, ptr) = self.handle_parts(value, "Chan", args[0].span())?;
                let elem = self
                    .handle_elem(id)
                    .ok_or_else(|| LowerError::new("Chan has no type", span))?;
                let raw = self.alloc_reg(Type::Int);
                self.emit(Inst::ChanRecv {
                    dst: raw,
                    chan: ptr,
                    elem,
                });
                let copied = self.deep_copy_to_heap(Value::scalar(elem.ty(), raw), 0, span)?;
                self.deep_free(Value::scalar(elem.ty(), raw), 0, true)?;
                Ok(Some(copied))
            }
            "chan" => {
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::HandleNew {
                    dst,
                    value: None,
                    kind: 3,
                });
                self.pending_chans.insert(dst, None);
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            _ => Ok(None),
        }
    }

    fn tcp_handle(&mut self, value: Value, expected: &str, span: Span) -> Result<Reg, LowerError> {
        let Type::Adt(id) = value.ty else {
            return Err(LowerError::new(
                format!("{expected} expects a TCP handle"),
                span,
            ));
        };
        if self.layouts.adts[id.0 as usize].name != expected {
            return Err(LowerError::new(
                format!("{expected} expects a TCP handle"),
                span,
            ));
        }
        let Some(base) = value.reg else {
            return Err(LowerError::new("TCP handle has no register", span));
        };
        let ptr = self.alloc_reg(Type::Int);
        self.emit(Inst::FieldLoad {
            dst: ptr,
            base,
            offset: 8,
            ty: ElemType::Int,
        });
        Ok(ptr)
    }

    fn wrap_tcp(&mut self, name: &str, fd: Reg) -> Value {
        let id = self.layouts.intern_tcp_adt(name);
        let dst = self.alloc_reg(Type::Adt(id));
        self.emit(Inst::AdtMake {
            dst,
            adt: id,
            variant: 0,
            values: vec![fd],
        });
        Value::scalar(Type::Adt(id), dst)
    }

    fn lower_tcp_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let result = self.lower_tcp_builtin_inner(name, args, span);
        if result.is_ok() {
            self.restore_direct_args(args);
        }
        result
    }

    fn lower_tcp_builtin_inner(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let arity = |count: usize| {
            if args.len() != count {
                Err(LowerError::new(
                    format!("{name} expects {count} arguments"),
                    span,
                ))
            } else {
                Ok(())
            }
        };
        match name {
            "tcp_listen" => {
                arity(1)?;
                let addr = self.lower_expr(&args[0])?;
                if addr.ty != Type::Str {
                    return Err(LowerError::new("tcp_listen expects Str", args[0].span()));
                }
                let Some(addr) = addr.reg else {
                    return Err(LowerError::new("address has no register", args[0].span()));
                };
                let fd = self.alloc_reg(Type::Int);
                self.emit(Inst::TcpListen { dst: fd, addr });
                Ok(Some(self.wrap_tcp("TcpListener", fd)))
            }
            "tcp_accept" => {
                arity(1)?;
                let listener = self.lower_expr(&args[0])?;
                let listener = self.tcp_handle(listener, "TcpListener", args[0].span())?;
                let fd = self.alloc_reg(Type::Int);
                self.emit(Inst::TcpAccept { dst: fd, listener });
                Ok(Some(self.wrap_tcp("TcpStream", fd)))
            }
            "tcp_read" => {
                arity(1)?;
                let stream = self.lower_expr(&args[0])?;
                let stream = self.tcp_handle(stream, "TcpStream", args[0].span())?;
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::TcpRead { dst, stream });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "tcp_read_line" => {
                arity(1)?;
                let stream = self.lower_expr(&args[0])?;
                let stream = self.tcp_handle(stream, "TcpStream", args[0].span())?;
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::TcpReadLine { dst, stream });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "tcp_write" => {
                arity(2)?;
                let stream = self.lower_expr(&args[0])?;
                let stream = self.tcp_handle(stream, "TcpStream", args[0].span())?;
                let data = self.lower_expr(&args[1])?;
                if data.ty != Type::Str {
                    return Err(LowerError::new("tcp_write expects Str", args[1].span()));
                }
                let Some(data) = data.reg else {
                    return Err(LowerError::new("data has no register", args[1].span()));
                };
                self.emit(Inst::TcpWrite { stream, data });
                Ok(Some(Value::unit()))
            }
            "tcp_local_addr" => {
                arity(1)?;
                let listener = self.lower_expr(&args[0])?;
                let listener = self.tcp_handle(listener, "TcpListener", args[0].span())?;
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::TcpLocalAddr { dst, listener });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "tcp_close" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let Type::Adt(id) = value.ty else {
                    return Err(LowerError::new("tcp_close expects a TCP handle", span));
                };
                let kind = self.layouts.adts[id.0 as usize].name.clone();
                if kind != "TcpListener" && kind != "TcpStream" {
                    return Err(LowerError::new("tcp_close expects a TCP handle", span));
                }
                let handle = self.tcp_handle(value, &kind, span)?;
                self.emit(Inst::TcpClose { handle });
                Ok(Some(Value::unit()))
            }
            "tcp_listener_nonblocking" | "tcp_stream_nonblocking" => {
                arity(2)?;
                let expected = if name == "tcp_listener_nonblocking" {
                    "TcpListener"
                } else {
                    "TcpStream"
                };
                let value = self.lower_expr(&args[0])?;
                let handle = self.tcp_handle(value, expected, args[0].span())?;
                let flag = self.lower_expr(&args[1])?;
                if flag.ty != Type::Bool {
                    return Err(LowerError::new(
                        format!("{name} expects Bool"),
                        args[1].span(),
                    ));
                }
                let Some(flag) = flag.reg else {
                    return Err(LowerError::new("flag has no register", args[1].span()));
                };
                self.emit(Inst::TcpNonblocking { handle, flag });
                Ok(Some(Value::unit()))
            }
            "tcp_accept_opt" => {
                arity(1)?;
                let listener = self.lower_expr(&args[0])?;
                let listener = self.tcp_handle(listener, "TcpListener", args[0].span())?;
                let fd = self.alloc_reg(Type::Int);
                self.emit(Inst::TcpAcceptOpt { dst: fd, listener });
                let stream = self.wrap_tcp("TcpStream", fd);
                let stream_reg = stream.reg.expect("stream reg");
                let stream_id = self.layouts.intern_tcp_adt("TcpStream");
                let elem = ElemType::Adt(stream_id);
                let id = self.layouts.intern_builtin_adt("Option", vec![elem]);
                let opt = self.alloc_reg(Type::Adt(id));
                let minus_one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: minus_one,
                    value: -1,
                });
                let has = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has,
                    op: BinaryOp::NotEq,
                    lhs: fd,
                    rhs: minus_one,
                });
                let some_label = self.fresh_label();
                let none_label = self.fresh_label();
                let merge = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: has,
                    then_label: some_label,
                    else_label: none_label,
                });
                self.emit(Inst::Label(some_label));
                self.emit(Inst::AdtMake {
                    dst: opt,
                    adt: id,
                    variant: 1,
                    values: vec![stream_reg],
                });
                self.emit(Inst::Jump(merge));
                self.emit(Inst::Label(none_label));
                self.emit(Inst::AdtMake {
                    dst: opt,
                    adt: id,
                    variant: 0,
                    values: Vec::new(),
                });
                self.emit(Inst::Label(merge));
                Ok(Some(Value::scalar(Type::Adt(id), opt)))
            }
            "tcp_read_opt" => {
                arity(1)?;
                let stream = self.lower_expr(&args[0])?;
                let stream = self.tcp_handle(stream, "TcpStream", args[0].span())?;
                let text = self.alloc_reg(Type::Str);
                self.emit(Inst::TcpReadOpt { dst: text, stream });
                let zero = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: zero,
                    value: 0,
                });
                let has = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has,
                    op: BinaryOp::NotEq,
                    lhs: text,
                    rhs: zero,
                });
                let elem = ElemType::Str;
                let id = self.layouts.intern_builtin_adt("Option", vec![elem]);
                let opt = self.alloc_reg(Type::Adt(id));
                let some_label = self.fresh_label();
                let none_label = self.fresh_label();
                let merge = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: has,
                    then_label: some_label,
                    else_label: none_label,
                });
                self.emit(Inst::Label(some_label));
                self.emit(Inst::AdtMake {
                    dst: opt,
                    adt: id,
                    variant: 1,
                    values: vec![text],
                });
                self.emit(Inst::Jump(merge));
                self.emit(Inst::Label(none_label));
                self.emit(Inst::AdtMake {
                    dst: opt,
                    adt: id,
                    variant: 0,
                    values: Vec::new(),
                });
                self.emit(Inst::Label(merge));
                Ok(Some(Value::scalar(Type::Adt(id), opt)))
            }
            _ => Ok(None),
        }
    }

    fn lower_file_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let arity = |count: usize| {
            if args.len() != count {
                Err(LowerError::new(
                    format!("{name} expects {count} arguments"),
                    span,
                ))
            } else {
                Ok(())
            }
        };
        match name {
            "open" | "create" => {
                arity(1)?;
                let path = self.lower_expr(&args[0])?;
                if path.ty != Type::Str {
                    return Err(LowerError::new("open/create expects a Str path", span));
                }
                let Some(path_reg) = path.reg else {
                    return Err(LowerError::new("path has no register", span));
                };
                let content = self.alloc_reg(Type::Str);
                if name == "open" {
                    self.emit(Inst::ReadFile {
                        dst: content,
                        path: path_reg,
                    });
                } else {
                    self.emit(Inst::ConstStr {
                        dst: content,
                        value: String::new(),
                    });
                }
                Ok(Some(self.make_file(path_reg, content)?))
            }
            "read" => {
                arity(1)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let base = self.file_parts(file, span)?;
                let content = self.file_field_load(base, 0)?;
                Ok(Some(Value::scalar(Type::Str, content)))
            }
            "write" | "append" => {
                arity(2)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let data = self.lower_expr(&args[1])?;
                if data.ty != Type::Str {
                    return Err(LowerError::new("write expects Str", span));
                }
                let base = self.file_parts(file, span)?;
                let Some(data) = data.reg else {
                    return Err(LowerError::new("data has no register", span));
                };
                let content = self.file_field_load(base, 0)?;
                let cursor = self.file_field_load(base, 1)?;
                let content_len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen {
                    dst: content_len,
                    src: content,
                });
                let data_len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen {
                    dst: data_len,
                    src: data,
                });
                let start = if name == "append" {
                    let len = self.alloc_reg(Type::Int);
                    self.emit(Inst::StrLen {
                        dst: len,
                        src: content,
                    });
                    len
                } else {
                    cursor
                };
                let zero = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: zero,
                    value: 0,
                });
                let prefix = self.alloc_reg(Type::Str);
                self.emit(Inst::StrSlice {
                    dst: prefix,
                    src: content,
                    start: zero,
                    end: start,
                });
                let end = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: end,
                    op: BinaryOp::Add,
                    lhs: start,
                    rhs: data_len,
                });
                let suffix = self.alloc_reg(Type::Str);
                let has_suffix = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has_suffix,
                    op: BinaryOp::Lt,
                    lhs: end,
                    rhs: content_len,
                });
                let suffix_label = self.fresh_label();
                let empty_label = self.fresh_label();
                let merge = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: has_suffix,
                    then_label: suffix_label,
                    else_label: empty_label,
                });
                self.emit(Inst::Label(suffix_label));
                self.emit(Inst::StrSlice {
                    dst: suffix,
                    src: content,
                    start: end,
                    end: content_len,
                });
                self.emit(Inst::Jump(merge));
                self.emit(Inst::Label(empty_label));
                self.emit(Inst::ConstStr {
                    dst: suffix,
                    value: String::new(),
                });
                self.emit(Inst::Label(merge));
                let with_data = self.alloc_reg(Type::Str);
                self.emit(Inst::StrConcat {
                    dst: with_data,
                    lhs: prefix,
                    rhs: data,
                });
                let new_content = self.alloc_reg(Type::Str);
                self.emit(Inst::StrConcat {
                    dst: new_content,
                    lhs: with_data,
                    rhs: suffix,
                });
                self.file_field_store(base, 0, new_content);
                self.file_field_store(base, 1, end);
                let dirty = self.alloc_reg(Type::Bool);
                self.emit(Inst::ConstBool {
                    dst: dirty,
                    value: true,
                });
                self.file_field_store(base, 2, dirty);
                Ok(Some(Value::unit()))
            }
            "read_line" => {
                arity(1)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let base = self.file_parts(file, span)?;
                let content = self.file_field_load(base, 0)?;
                let cursor = self.file_field_load(base, 1)?;
                let content_len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen {
                    dst: content_len,
                    src: content,
                });
                let newline = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: newline,
                    value: 10,
                });
                let found = self.alloc_reg(Type::Int);
                self.emit(Inst::StrFind {
                    dst: found,
                    src: content,
                    start: cursor,
                    needle: newline,
                });
                let minus_one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: minus_one,
                    value: -1,
                });
                let has_line = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has_line,
                    op: BinaryOp::NotEq,
                    lhs: found,
                    rhs: minus_one,
                });
                let found_label = self.fresh_label();
                let eof_label = self.fresh_label();
                let merge = self.fresh_label();
                let line_end = self.alloc_reg(Type::Int);
                let next_cursor = self.alloc_reg(Type::Int);
                self.emit(Inst::BrIf {
                    cond: has_line,
                    then_label: found_label,
                    else_label: eof_label,
                });
                self.emit(Inst::Label(found_label));
                self.emit(Inst::Copy {
                    dst: line_end,
                    src: found,
                });
                let one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt { dst: one, value: 1 });
                self.emit(Inst::Binary {
                    dst: next_cursor,
                    op: BinaryOp::Add,
                    lhs: found,
                    rhs: one,
                });
                self.emit(Inst::Jump(merge));
                self.emit(Inst::Label(eof_label));
                self.emit(Inst::Copy {
                    dst: line_end,
                    src: content_len,
                });
                self.emit(Inst::Copy {
                    dst: next_cursor,
                    src: content_len,
                });
                self.emit(Inst::Label(merge));
                let line = self.alloc_reg(Type::Str);
                self.emit(Inst::StrSlice {
                    dst: line,
                    src: content,
                    start: cursor,
                    end: line_end,
                });
                self.file_field_store(base, 1, next_cursor);
                Ok(Some(Value::scalar(Type::Str, line)))
            }
            "read_bytes" => {
                arity(2)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let count = self.lower_expr(&args[1])?;
                if count.ty != Type::Int {
                    return Err(LowerError::new("read_bytes expects Int", span));
                }
                let base = self.file_parts(file, span)?;
                let Some(count) = count.reg else {
                    return Err(LowerError::new("count has no register", span));
                };
                let content = self.file_field_load(base, 0)?;
                let cursor = self.file_field_load(base, 1)?;
                let content_len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen {
                    dst: content_len,
                    src: content,
                });
                let end = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: end,
                    op: BinaryOp::Add,
                    lhs: cursor,
                    rhs: count,
                });
                let too_far = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: too_far,
                    op: BinaryOp::Gt,
                    lhs: end,
                    rhs: content_len,
                });
                let clamp = self.fresh_label();
                let merge = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: too_far,
                    then_label: clamp,
                    else_label: merge,
                });
                self.emit(Inst::Label(clamp));
                self.emit(Inst::Copy {
                    dst: end,
                    src: content_len,
                });
                self.emit(Inst::Label(merge));
                let chunk = self.alloc_reg(Type::Str);
                self.emit(Inst::StrSlice {
                    dst: chunk,
                    src: content,
                    start: cursor,
                    end,
                });
                self.file_field_store(base, 1, end);
                Ok(Some(Value::scalar(Type::Str, chunk)))
            }
            "seek" => {
                arity(2)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let position = self.lower_expr(&args[1])?;
                if position.ty != Type::Int {
                    return Err(LowerError::new("seek expects Int", span));
                }
                let base = self.file_parts(file, span)?;
                let Some(position) = position.reg else {
                    return Err(LowerError::new("position has no register", span));
                };
                self.file_field_store(base, 1, position);
                Ok(Some(Value::unit()))
            }
            "truncate" => {
                arity(1)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let base = self.file_parts(file, span)?;
                let content = self.file_field_load(base, 0)?;
                let cursor = self.file_field_load(base, 1)?;
                let zero = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: zero,
                    value: 0,
                });
                let truncated = self.alloc_reg(Type::Str);
                self.emit(Inst::StrSlice {
                    dst: truncated,
                    src: content,
                    start: zero,
                    end: cursor,
                });
                self.file_field_store(base, 0, truncated);
                let dirty = self.alloc_reg(Type::Bool);
                self.emit(Inst::ConstBool {
                    dst: dirty,
                    value: true,
                });
                self.file_field_store(base, 2, dirty);
                Ok(Some(Value::unit()))
            }
            "close" => {
                arity(1)?;
                let file = self.lower_maybe_ref_arg(&args[0])?;
                let base = self.file_parts(file, span)?;
                let content = self.file_field_load(base, 0)?;
                let path = self.file_field_load(base, 3)?;
                self.emit(Inst::WriteFile { path, content });
                Ok(Some(Value::unit()))
            }
            _ => Ok(None),
        }
    }

    fn list_elem_type(&self, ty: Type) -> Option<ElemType> {
        match ty {
            Type::List(elem) => Some(elem),
            Type::NestedList(id) => Some(self.layouts.list_elems[id as usize]),
            _ => None,
        }
    }

    fn lower_list_arg(&mut self, expr: &Expr) -> Result<(Reg, ElemType), LowerError> {
        let value = self.lower_expr(expr)?;
        let Some(elem) = self.list_elem_type(value.ty) else {
            return Err(LowerError::new(
                format!("expected a list, got {}", value.ty.name()),
                expr.span(),
            ));
        };
        let Some(reg) = value.reg else {
            return Err(LowerError::new("list has no register", expr.span()));
        };
        Ok((reg, elem))
    }

    fn type_display_value(&self, value: Value) -> String {
        if value.ty == Type::Int {
            if let Some(reg) = value.reg {
                if self.pending_chans.contains_key(&reg) {
                    return "Chan".to_string();
                }
                if self.task_types.contains_key(&reg) {
                    return "Task".to_string();
                }
            }
        }
        self.type_display(value.ty)
    }

    fn type_display(&self, ty: Type) -> String {
        match ty {
            Type::List(_) | Type::NestedList(_) => "List".to_string(),
            Type::Adt(id) => {
                let name = self
                    .layouts
                    .adts
                    .get(id.0 as usize)
                    .map(|layout| layout.name.as_str())
                    .unwrap_or("");
                match name {
                    "File" | "Mutex" | "Shared" | "Chan" | "RwLock" | "TcpListener"
                    | "TcpStream" => name.to_string(),
                    _ => "Variant".to_string(),
                }
            }
            Type::Record(id) => {
                let tuple = self
                    .layouts
                    .records
                    .get(id.0 as usize)
                    .is_some_and(|layout| {
                        !layout.fields.is_empty()
                            && layout
                                .fields
                                .iter()
                                .all(|field| field.name.parse::<usize>().is_ok())
                    });
                if tuple {
                    "Tuple".to_string()
                } else {
                    "Record".to_string()
                }
            }
            other => other.name(),
        }
    }

    fn lower_question(&mut self, expr: &Expr, span: Span) -> Result<Value, LowerError> {
        let value = self.lower_expr(expr)?;
        let Type::Adt(id) = value.ty else {
            return Err(LowerError::new("`?` expects Option or Result", span));
        };
        let Some(source) = value.reg else {
            return Err(LowerError::new("value has no register", span));
        };
        let layout = self.layouts.adts[id.0 as usize].clone();
        let (error_variant, success_variant) = match layout.name.as_str() {
            "Option" => (0u32, 1u32),
            "Result" => (1u32, 0u32),
            _ => return Err(LowerError::new("`?` expects Option or Result", span)),
        };
        let tag = self.alloc_reg(Type::Int);
        self.emit(Inst::AdtTag {
            dst: tag,
            src: source,
        });
        let error_tag = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt {
            dst: error_tag,
            value: i64::from(error_variant),
        });
        let cond = self.alloc_reg(Type::Bool);
        self.emit(Inst::Binary {
            dst: cond,
            op: BinaryOp::Eq,
            lhs: tag,
            rhs: error_tag,
        });
        let fail = self.fresh_label();
        let ok = self.fresh_label();
        let end = self.fresh_label();
        self.emit(Inst::BrIf {
            cond,
            then_label: fail,
            else_label: ok,
        });
        self.emit(Inst::Label(fail));
        let Type::Adt(ret_id) = self.function.ret else {
            return Err(LowerError::new(
                "`?` requires the function to return Option/Result",
                span,
            ));
        };
        let ret_layout = self.layouts.adts[ret_id.0 as usize].clone();
        if ret_layout.name != layout.name {
            return Err(LowerError::new(
                "`?` is incompatible with the function return type",
                span,
            ));
        }
        let mut values = Vec::new();
        if layout.name == "Result" {
            let field = layout.variants[error_variant as usize].fields[0];
            let payload = self.alloc_reg(field.ty());
            self.emit(Inst::FieldLoad {
                dst: payload,
                base: source,
                offset: 8,
                ty: field,
            });
            values.push(payload);
        }
        let returned = self.alloc_reg(Type::Adt(ret_id));
        self.emit(Inst::AdtMake {
            dst: returned,
            adt: ret_id,
            variant: error_variant,
            values,
        });
        self.emit(Inst::Return(Some(returned)));
        self.emit(Inst::Jump(end));
        self.emit(Inst::Label(ok));
        let success_field = layout.variants[success_variant as usize].fields[0];
        let payload_ty = success_field.ty();
        let payload = self.alloc_reg(payload_ty);
        self.emit(Inst::FieldLoad {
            dst: payload,
            base: source,
            offset: 8,
            ty: success_field,
        });
        self.emit(Inst::Jump(end));
        self.emit(Inst::Label(end));
        Ok(Value::scalar(payload_ty, payload))
    }

    fn lower_pipeline(&mut self, stages: &[Expr], span: Span) -> Result<Value, LowerError> {
        let Some((first, rest)) = stages.split_first() else {
            return Err(LowerError::new("empty pipeline", span));
        };
        let mut stack = vec![self.lower_expr(first)?];
        for stage in rest {
            self.lower_stack_stage(stage, &mut stack, span)?;
        }
        if stack.len() != 1 {
            return Err(LowerError::new(
                format!("pipeline leaves {} values", stack.len()),
                span,
            ));
        }
        Ok(stack.pop().expect("pipeline result"))
    }

    fn take_stack_values(
        &mut self,
        stack: &mut Vec<Value>,
        count: usize,
        span: Span,
    ) -> Result<Vec<Value>, LowerError> {
        if stack.len() < count {
            return Err(LowerError::new(
                format!(
                    "pipeline is missing values: needs {count}, stack has {}",
                    stack.len()
                ),
                span,
            ));
        }
        let start = stack.len() - count;
        Ok(stack.split_off(start))
    }

    fn lower_stack_stage(
        &mut self,
        stage: &Expr,
        stack: &mut Vec<Value>,
        span: Span,
    ) -> Result<(), LowerError> {
        match stage {
            Expr::Call { callee, args, .. } => {
                let Some(name) = Self::call_name(callee) else {
                    return Err(LowerError::new("pipeline supports only direct calls", span));
                };
                match name.as_str() {
                    "each" => {
                        let previous = stack
                            .pop()
                            .ok_or_else(|| LowerError::new("each has no value", span))?;
                        stack.push(self.lower_each(previous, args, span)?);
                    }
                    "map" => {
                        let previous = stack
                            .pop()
                            .ok_or_else(|| LowerError::new("map has no value", span))?;
                        stack.push(self.lower_map(previous, args, span)?);
                    }
                    "where" | "filter" => {
                        let previous = stack
                            .pop()
                            .ok_or_else(|| LowerError::new("where has no value", span))?;
                        stack.push(self.lower_where(previous, args, span)?);
                    }
                    "fold" => {
                        let previous = stack
                            .pop()
                            .ok_or_else(|| LowerError::new("fold has no value", span))?;
                        stack.push(self.lower_fold(previous, args, span)?);
                    }
                    "take" | "drop" => {
                        if args.len() != 1 {
                            return Err(LowerError::new(
                                format!("{name} in a pipeline expects one argument"),
                                span,
                            ));
                        }
                        let previous = stack
                            .pop()
                            .ok_or_else(|| LowerError::new(format!("{name} has no value"), span))?;
                        let count = self.lower_expr(&args[0])?;
                        stack.push(self.lower_list_take_drop_values(
                            previous,
                            count,
                            name == "take",
                            span,
                        )?);
                    }
                    "push" => {
                        if args.len() != 1 {
                            return Err(LowerError::new(
                                "push in a pipeline expects one argument",
                                span,
                            ));
                        }
                        let previous = stack
                            .pop()
                            .ok_or_else(|| LowerError::new("push has no value", span))?;
                        let value = self.lower_expr(&args[0])?;
                        stack.push(self.lower_list_push_values(previous, value, span)?);
                    }
                    "join" => {
                        if args.len() != 1 {
                            return Err(LowerError::new(
                                "join in a pipeline expects a separator",
                                span,
                            ));
                        }
                        let previous = stack
                            .pop()
                            .ok_or_else(|| LowerError::new("join has no value", span))?;
                        let separator = self.lower_expr(&args[0])?;
                        stack.push(self.lower_list_join_values(previous, separator, span)?);
                    }
                    _ => self.lower_stack_call(&name, args, stack, span)?,
                }
            }
            Expr::Ident(ident) => self.lower_stack_call(&ident.name, &[], stack, span)?,
            Expr::Path { segments, .. } => {
                let name = segments
                    .last()
                    .map(|segment| segment.name.clone())
                    .ok_or_else(|| LowerError::new("empty path", span))?;
                self.lower_stack_call(&name, &[], stack, span)?;
            }
            Expr::Quote { name, .. } => {
                self.lower_stack_call(&name.name, &[], stack, span)?;
            }
            _ => {
                stack.push(self.lower_expr(stage)?);
            }
        }
        Ok(())
    }

    fn lower_stack_call(
        &mut self,
        name: &str,
        args: &[Expr],
        stack: &mut Vec<Value>,
        span: Span,
    ) -> Result<(), LowerError> {
        if matches!(name, "add" | "sub" | "mul" | "div")
            && !self.signatures.contains_key(name)
            && !self.generic.functions.contains_key(name)
        {
            if args.len() > 2 {
                return Err(LowerError::new(
                    format!("{name} expects at most two arguments"),
                    span,
                ));
            }
            let needed = 2 - args.len();
            let mut values = self.take_stack_values(stack, needed, span)?;
            for arg in args {
                values.push(self.lower_expr(arg)?);
            }
            let result = self.lower_operator_values(name, &values, span)?;
            stack.push(result);
            return Ok(());
        }
        if let Some(signature) = self.signatures.get(name).cloned() {
            if args.len() > signature.params.len() {
                return Err(LowerError::new(
                    format!("`{name}` receives too many arguments"),
                    span,
                ));
            }
            let needed = signature.params.len() - args.len();
            let mut values = self.take_stack_values(stack, needed, span)?;
            for arg in args {
                values.push(self.lower_expr(arg)?);
            }
            let result = self.lower_user_call_values(name, &signature, values, span)?;
            stack.push(result);
            return Ok(());
        }
        if args.is_empty() {
            let previous = stack
                .pop()
                .ok_or_else(|| LowerError::new(format!("{name} has no value"), span))?;
            let result = self.lower_unary_builtin_value(name, previous, span)?;
            stack.push(result);
            return Ok(());
        }
        Err(LowerError::new(
            format!("pipeline: {name} with arguments is not yet supported"),
            span,
        ))
    }

    fn lower_operator_values(
        &mut self,
        name: &str,
        values: &[Value],
        span: Span,
    ) -> Result<Value, LowerError> {
        if values.len() != 2 {
            return Err(LowerError::new(format!("{name} expects two values"), span));
        }
        let left = values[0];
        let right = values[1];
        let op = match name {
            "add" => AstBinOp::Add,
            "sub" => AstBinOp::Sub,
            "mul" => AstBinOp::Mul,
            "div" => AstBinOp::Div,
            _ => return Err(LowerError::new(format!("{name} is not an operator"), span)),
        };
        if left.ty == Type::Bytes || right.ty == Type::Bytes {
            return self.lower_bytes_binary(op, left, right, span);
        }
        if left.ty == Type::Str || right.ty == Type::Str {
            return self.lower_string_binary(op, left, right, span);
        }
        if matches!(left.ty, Type::List(_)) || matches!(right.ty, Type::List(_)) {
            return self.lower_list_binary(op, left, right, span);
        }
        let (op, ty) = binary_type(op, left.ty, right.ty, span)?;
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new(
                format!("{name}: operand has no register"),
                span,
            ));
        };
        let dst = self.alloc_reg(ty);
        self.emit(Inst::Binary { dst, op, lhs, rhs });
        Ok(Value::scalar(ty, dst))
    }

    fn call_name(callee: &Expr) -> Option<String> {
        match callee {
            Expr::Ident(ident) => Some(ident.name.clone()),
            Expr::Path { segments, .. } => segments.last().map(|s| s.name.clone()),
            _ => None,
        }
    }

    fn lower_trait_call(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        let candidates: Vec<(String, TraitInfo)> = self
            .generic
            .traits
            .iter()
            .filter(|(_, info)| info.methods.contains_key(name))
            .map(|(trait_name, info)| (trait_name.clone(), info.clone()))
            .collect();
        if candidates.is_empty() {
            return Ok(None);
        }
        let mut values = Vec::new();
        for arg in args {
            values.push(self.lower_expr(arg)?);
        }
        for (trait_name, trait_info) in candidates {
            let impls = self.generic.impls.clone();
            for imp in impls {
                if imp.trait_name != trait_name || imp.trait_args.len() != trait_info.params.len() {
                    continue;
                }
                let impl_params: Vec<String> = imp
                    .type_params
                    .iter()
                    .map(|param| param.name.name.clone())
                    .collect();
                let mut impl_subst = HashMap::new();
                let mut inferred = true;
                for (trait_arg, value) in imp.trait_args.iter().zip(values.iter()) {
                    if self
                        .infer_generic_param(
                            trait_arg,
                            value.ty,
                            &impl_params,
                            &mut impl_subst,
                            span,
                        )
                        .is_err()
                    {
                        inferred = false;
                        break;
                    }
                }
                if !inferred
                    || !impl_params
                        .iter()
                        .all(|param| impl_subst.contains_key(param))
                {
                    continue;
                }
                let mut trait_subst = HashMap::new();
                let mut trait_arg_types = Vec::new();
                let mut resolved = true;
                for (param, trait_arg) in trait_info.params.iter().zip(imp.trait_args.iter()) {
                    match type_from_expr_subst(trait_arg, &impl_subst, self.layouts) {
                        Ok(ty) => {
                            trait_arg_types.push(ty);
                            trait_subst.insert(param.clone(), ty);
                        }
                        Err(_) => {
                            resolved = false;
                            break;
                        }
                    }
                }
                if !resolved {
                    continue;
                }
                let (method, method_subst) = if let Some(method) = imp.methods.get(name) {
                    (method.clone(), impl_subst.clone())
                } else if let Some(trait_method) = trait_info.methods.get(name) {
                    let Some(body) = trait_method.body.clone() else {
                        continue;
                    };
                    (
                        pl_ast::FnDecl {
                            attributes: Vec::new(),
                            is_pub: false,
                            is_async: false,
                            name: trait_method.name.clone(),
                            lifetimes: Vec::new(),
                            type_params: Vec::new(),
                            params: trait_method.params.clone(),
                            ret: trait_method.ret.clone(),
                            body,
                            span: trait_method.span,
                        },
                        trait_subst,
                    )
                } else {
                    continue;
                };
                let mut concrete_params = Vec::new();
                let mut method_ok = true;
                for param in &method.params {
                    match type_from_expr_subst(&param.ty, &method_subst, self.layouts) {
                        Ok(ty) => concrete_params.push(ty),
                        Err(_) => {
                            method_ok = false;
                            break;
                        }
                    }
                }
                if !method_ok || concrete_params.len() != values.len() {
                    continue;
                }
                let ret = match &method.ret {
                    Some(ty) => match type_from_expr_subst(ty, &method_subst, self.layouts) {
                        Ok(ty) => ty,
                        Err(_) => continue,
                    },
                    None => Type::Unit,
                };
                if values
                    .iter()
                    .zip(concrete_params.iter())
                    .any(|(value, expected)| !self.types_compatible(*expected, value.ty))
                {
                    continue;
                }
                let key = (
                    format!("trait:{trait_name}::{name}"),
                    trait_arg_types.clone(),
                );
                let specialized = if let Some(existing) = self.generic.cache.get(&key).cloned() {
                    existing
                } else {
                    let specialized = format!("{name}__t{}", self.generic.next);
                    self.generic.next += 1;
                    self.generic.cache.insert(key, specialized.clone());
                    let signature = Signature {
                        params: concrete_params.clone(),
                        ret,
                        is_async: false,
                    };
                    self.generic.queue.push(GenericInstance {
                        decl: method,
                        subst: method_subst.clone(),
                        name: specialized.clone(),
                        signature,
                    });
                    specialized
                };
                let signature = Signature {
                    params: concrete_params,
                    ret,
                    is_async: false,
                };
                return self
                    .lower_user_call_values(&specialized, &signature, values, span)
                    .map(Some);
            }
        }
        Ok(None)
    }

    fn lower_generic_call(
        &mut self,
        name: &str,
        decl: &pl_ast::FnDecl,
        args: &[Expr],
        expected: Option<Type>,
        span: Span,
    ) -> Result<Value, LowerError> {
        if args.len() != decl.params.len() {
            return Err(LowerError::new(
                format!(
                    "`{name}` expects {} arguments, got {}",
                    decl.params.len(),
                    args.len()
                ),
                span,
            ));
        }
        let mut values = Vec::new();
        for arg in args {
            values.push(self.lower_expr(arg)?);
        }
        let params: Vec<String> = decl
            .type_params
            .iter()
            .map(|param| param.name.name.clone())
            .collect();
        let mut subst = HashMap::new();
        for (param, value) in decl.params.iter().zip(values.iter()) {
            self.infer_generic_param(
                &param.ty,
                value.ty,
                &params,
                &mut subst,
                value_span(value, args),
            )?;
        }
        if let (Some(expected), Some(ret)) = (expected, decl.ret.as_ref()) {
            self.infer_generic_param(ret, expected, &params, &mut subst, span)?;
        }
        let mut concrete_params = Vec::new();
        for param in &decl.params {
            concrete_params.push(type_from_expr_subst(&param.ty, &subst, self.layouts)?);
        }
        for param in &params {
            if !subst.contains_key(param) {
                return Err(LowerError::new(
                    format!("could not infer type argument `{param}` for `{name}`"),
                    span,
                ));
            }
        }
        let ret = match &decl.ret {
            Some(ty) => type_from_expr_subst(ty, &subst, self.layouts)?,
            None => Type::Unit,
        };
        for ((value, expected), arg) in values.iter().zip(concrete_params.iter()).zip(args.iter()) {
            if !self.types_compatible(*expected, value.ty) {
                return Err(LowerError::new(
                    format!(
                        "argument `{name}` expects {}, got {}",
                        expected.name(),
                        value.ty.name()
                    ),
                    arg.span(),
                ));
            }
        }
        let type_args: Vec<Type> = params.iter().map(|param| subst[param]).collect();
        let key = (name.to_string(), type_args);
        let specialized = if let Some(existing) = self.generic.cache.get(&key).cloned() {
            existing
        } else {
            let specialized = format!("{name}__g{}", self.generic.next);
            self.generic.next += 1;
            self.generic.cache.insert(key, specialized.clone());
            let signature = Signature {
                params: concrete_params.clone(),
                ret,
                is_async: decl.is_async,
            };
            self.generic.queue.push(GenericInstance {
                decl: decl.clone(),
                subst: subst.clone(),
                name: specialized.clone(),
                signature,
            });
            specialized
        };
        let signature = Signature {
            params: concrete_params,
            ret,
            is_async: decl.is_async,
        };
        self.lower_user_call_values(&specialized, &signature, values, span)
    }

    fn prepare_user_call_args(
        &mut self,
        name: &str,
        params: &[Type],
        values: Vec<Value>,
        span: Span,
    ) -> Result<Vec<Reg>, LowerError> {
        if values.len() != params.len() {
            return Err(LowerError::new(
                format!(
                    "`{name}` expects {} arguments, got {}",
                    params.len(),
                    values.len()
                ),
                span,
            ));
        }
        let mut regs = Vec::new();
        for (value, expected) in values.into_iter().zip(params.iter()) {
            if !self.types_compatible(*expected, value.ty) {
                return Err(LowerError::new(
                    format!(
                        "argument `{name}` expects {}, got {}",
                        expected.name(),
                        value.ty.name()
                    ),
                    span,
                ));
            }
            let Some(mut reg) = value.reg else {
                return Err(LowerError::new("argument has no register", span));
            };
            if let Some((kind, _, _)) = self.handle_info(value.ty) {
                if kind != 4 {
                    let cloned = self.clone_handle_value(Value::scalar(value.ty, reg), false)?;
                    let Some(cloned) = cloned.reg else {
                        return Err(LowerError::new("handle clone has no register", span));
                    };
                    self.moved_regs.remove(&reg);
                    reg = cloned;
                }
            }
            if matches!(value.ty, Type::Ref(_))
                && self.owned_refs.contains_key(&reg)
                && !self.claimed_refs.contains(&reg)
            {
                if let Some((inner_ty, owns_inner)) = self.owned_refs.get(&reg).copied() {
                    self.pending_owned_refs.push((reg, inner_ty, owns_inner));
                }
            }
            regs.push(reg);
        }
        Ok(regs)
    }

    fn lower_indirect_call(
        &mut self,
        callee: Value,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, LowerError> {
        let Type::Function(id) = callee.ty else {
            return Err(LowerError::new("indirect call is not a function", span));
        };
        let signature = self.layouts.function_sigs[id.0 as usize].clone();
        if args.len() != signature.params.len() {
            return Err(LowerError::new(
                format!(
                    "indirect function expects {} arguments, got {}",
                    signature.params.len(),
                    args.len()
                ),
                span,
            ));
        }
        let mut values = Vec::new();
        for (arg, expected) in args.iter().zip(signature.params.iter()) {
            values.push(self.lower_expr_expected(arg, *expected)?);
        }
        let regs = self.prepare_user_call_args("fn", &signature.params, values, span)?;
        let Some(callee) = callee.reg else {
            return Err(LowerError::new("indirect call has no register", span));
        };
        let dst = if signature.ret == Type::Unit {
            None
        } else {
            Some(self.alloc_reg(signature.ret))
        };
        if let (Some(dst), Type::Ref(id)) = (dst, signature.ret) {
            let info = self.layouts.refs[id.0 as usize];
            if !info.mutable {
                self.owned_refs.insert(dst, (info.inner, true));
            }
        }
        self.emit(Inst::CallIndirect {
            dst,
            callee,
            params: signature.params,
            ret: signature.ret,
            args: regs,
        });
        Ok(match dst {
            Some(reg) => Value::scalar(signature.ret, reg),
            None => Value::unit(),
        })
    }

    fn lower_user_call_values(
        &mut self,
        name: &str,
        signature: &Signature,
        values: Vec<Value>,
        span: Span,
    ) -> Result<Value, LowerError> {
        let regs = self.prepare_user_call_args(name, &signature.params, values, span)?;
        let dst = if signature.ret == Type::Unit {
            None
        } else {
            Some(self.alloc_reg(signature.ret))
        };
        if signature.is_async {
            if let Some(dst) = dst {
                if self.handle_info(signature.ret).is_some() {
                    self.escaped_regs.insert(dst);
                }
            }
        }
        if let (Some(dst), Type::Ref(id)) = (dst, signature.ret) {
            let info = self.layouts.refs[id.0 as usize];
            if !info.mutable {
                self.owned_refs.insert(dst, (info.inner, true));
            }
        }
        self.emit(Inst::Call {
            dst,
            function: name.to_string(),
            args: regs,
        });
        Ok(match dst {
            Some(reg) => Value::scalar(signature.ret, reg),
            None => Value::unit(),
        })
    }

    fn lower_unary_builtin_value(
        &mut self,
        name: &str,
        value: Value,
        span: Span,
    ) -> Result<Value, LowerError> {
        match name {
            "len" => match value.ty {
                Type::Str => {
                    let Some(src) = value.reg else {
                        return Err(LowerError::new("Str has no register", span));
                    };
                    let dst = self.alloc_reg(Type::Int);
                    self.emit(Inst::StrLen { dst, src });
                    self.free_temp_value(value)?;
                    Ok(Value::scalar(Type::Int, dst))
                }
                Type::Bytes => {
                    let Some(src) = value.reg else {
                        return Err(LowerError::new("Bytes has no register", span));
                    };
                    let dst = self.alloc_reg(Type::Int);
                    self.emit(Inst::BytesLen { dst, src });
                    self.free_temp_value(value)?;
                    Ok(Value::scalar(Type::Int, dst))
                }
                Type::List(_) | Type::NestedList(_) => {
                    let Some(src) = value.reg else {
                        return Err(LowerError::new("list has no register", span));
                    };
                    let dst = self.alloc_reg(Type::Int);
                    self.emit(Inst::ListLen { dst, src });
                    self.free_temp_value(value)?;
                    Ok(Value::scalar(Type::Int, dst))
                }
                other => Err(LowerError::new(
                    format!("len does not support {}", other.name()),
                    span,
                )),
            },
            "reverse" => {
                let Some(elem) = self.list_elem_type(value.ty) else {
                    return Err(LowerError::new("reverse expects a list", span));
                };
                let Some(src) = value.reg else {
                    return Err(LowerError::new("list has no register", span));
                };
                let borrowed = self.borrowed_regs.contains(&src);
                let ty = Type::List(elem);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListReverse { dst, src });
                let result = Value::scalar(ty, dst);
                if borrowed {
                    let copied = self.deep_copy_to_heap(result, 0, span)?;
                    self.shallow_free_list(dst)?;
                    return Ok(copied);
                }
                self.shallow_free_list(src)?;
                Ok(result)
            }
            "head" | "last" => {
                let Some(elem) = self.list_elem_type(value.ty) else {
                    return Err(LowerError::new(format!("{name} expects a list"), span));
                };
                let Some(list) = value.reg else {
                    return Err(LowerError::new("list has no register", span));
                };
                let borrowed = self.borrowed_regs.contains(&list);
                let index = if name == "head" {
                    let reg = self.alloc_reg(Type::Int);
                    self.emit(Inst::ConstInt { dst: reg, value: 0 });
                    reg
                } else {
                    let len = self.alloc_reg(Type::Int);
                    self.emit(Inst::ListLen {
                        dst: len,
                        src: list,
                    });
                    let one = self.alloc_reg(Type::Int);
                    self.emit(Inst::ConstInt { dst: one, value: 1 });
                    let index = self.alloc_reg(Type::Int);
                    self.emit(Inst::Binary {
                        dst: index,
                        op: BinaryOp::Sub,
                        lhs: len,
                        rhs: one,
                    });
                    index
                };
                let ty = elem.ty();
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListIndex {
                    dst,
                    list,
                    index,
                    elem,
                });
                if borrowed {
                    let result = Value::scalar(ty, dst);
                    let result = if Self::owns_memory(ty) {
                        self.deep_copy_to_heap(result, 0, span)?
                    } else {
                        result
                    };
                    self.claim_value(result);
                    return Ok(result);
                }
                if name == "head" {
                    let one = self.const_int(1);
                    self.free_list_dropped(list, elem, one, false)?;
                } else {
                    self.free_list_dropped(list, elem, index, true)?;
                }
                self.shallow_free_list(list)?;
                let result = Value::scalar(ty, dst);
                self.claim_value(result);
                Ok(result)
            }
            "sum" => {
                let Type::List(elem) = value.ty else {
                    return Err(LowerError::new("sum expects a list", span));
                };
                let Some(src) = value.reg else {
                    return Err(LowerError::new("list has no register", span));
                };
                let ty = elem.ty();
                let dst = self.alloc_reg(ty);
                match elem {
                    ElemType::Int => self.emit(Inst::ListSumInt { dst, src }),
                    ElemType::Float => self.emit(Inst::ListSumFloat { dst, src }),
                    _ => {
                        return Err(LowerError::new(
                            format!("sum does not support {}", elem.name()),
                            span,
                        ));
                    }
                }
                self.free_temp_value(value)?;
                Ok(Value::scalar(ty, dst))
            }
            "odd" | "even" => {
                if value.ty != Type::Int {
                    return Err(LowerError::new(format!("{name} expects Int"), span));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Int has no register", span));
                };
                let one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt { dst: one, value: 1 });
                let masked = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: masked,
                    op: BinaryOp::BitAnd,
                    lhs: src,
                    rhs: one,
                });
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst,
                    op: if name == "odd" {
                        BinaryOp::Eq
                    } else {
                        BinaryOp::NotEq
                    },
                    lhs: masked,
                    rhs: one,
                });
                Ok(Value::scalar(Type::Bool, dst))
            }
            "str" | "show" => {
                let shown = self.lower_show_value(value, span)?;
                self.free_temp_value(value)?;
                Ok(shown)
            }
            "int" => {
                let parsed = self.lower_int_value(value, span)?;
                self.free_temp_value(value)?;
                Ok(parsed)
            }
            "float" => {
                let parsed = self.lower_float_value(value, span)?;
                self.free_temp_value(value)?;
                Ok(parsed)
            }
            "type_of" => {
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::ConstStr {
                    dst,
                    value: self.type_display_value(value),
                });
                self.free_temp_value(value)?;
                Ok(Value::scalar(Type::Str, dst))
            }
            _ => Err(LowerError::new(
                format!("pipeline: {name} is not yet supported"),
                span,
            )),
        }
    }

    fn lower_show_value(&mut self, value: Value, span: Span) -> Result<Value, LowerError> {
        self.value_to_str(value, 0, span)
    }

    fn lower_int_value(&mut self, value: Value, span: Span) -> Result<Value, LowerError> {
        if value.ty == Type::Int {
            return Ok(value);
        }
        let Some(src) = value.reg else {
            return Err(LowerError::new("value has no register", span));
        };
        let dst = self.alloc_reg(Type::Int);
        match value.ty {
            Type::Float => self.emit(Inst::FloatToInt { dst, src }),
            Type::Bool => self.emit(Inst::BoolToInt { dst, src }),
            Type::Str => self.emit(Inst::ParseInt { dst, src }),
            other => {
                return Err(LowerError::new(
                    format!("int does not support {}", other.name()),
                    span,
                ));
            }
        }
        Ok(Value::scalar(Type::Int, dst))
    }

    fn lower_float_value(&mut self, value: Value, span: Span) -> Result<Value, LowerError> {
        if value.ty == Type::Float {
            return Ok(value);
        }
        let Some(src) = value.reg else {
            return Err(LowerError::new("value has no register", span));
        };
        let dst = self.alloc_reg(Type::Float);
        match value.ty {
            Type::Int => self.emit(Inst::IntToFloat { dst, src }),
            Type::Str => self.emit(Inst::ParseFloat { dst, src }),
            other => {
                return Err(LowerError::new(
                    format!("float does not support {}", other.name()),
                    span,
                ));
            }
        }
        Ok(Value::scalar(Type::Float, dst))
    }

    fn lower_lambda_apply(
        &mut self,
        lambda: &Expr,
        args: &[Value],
        span: Span,
    ) -> Result<Value, LowerError> {
        match lambda {
            Expr::Lambda { params, body, .. } => {
                if params.len() != args.len() {
                    return Err(LowerError::new(
                        format!(
                            "lambda expects {} arguments, got {}",
                            params.len(),
                            args.len()
                        ),
                        span,
                    ));
                }
                self.locals.push(HashMap::new());
                for (param, value) in params.iter().zip(args.iter()) {
                    self.locals
                        .last_mut()
                        .expect("scope")
                        .insert(param.name.clone(), *value);
                }
                let result = self.lower_expr(body);
                self.locals.pop();
                result
            }
            Expr::SectionLeft { op, lhs, .. } => {
                if args.len() != 1 {
                    return Err(LowerError::new("section expects one argument", span));
                }
                let left = self.lower_expr(lhs)?;
                let Some(right) = args[0].reg else {
                    return Err(LowerError::new("argument has no register", span));
                };
                let Some(left_reg) = left.reg else {
                    return Err(LowerError::new("section has no register", span));
                };
                let (op, ty) = binary_type(*op, left.ty, args[0].ty, span)?;
                let dst = self.alloc_reg(ty);
                self.emit(Inst::Binary {
                    dst,
                    op,
                    lhs: left_reg,
                    rhs: right,
                });
                Ok(Value::scalar(ty, dst))
            }
            Expr::SectionRight { op, rhs, .. } => {
                if args.len() != 1 {
                    return Err(LowerError::new("section expects one argument", span));
                }
                let right = self.lower_expr(rhs)?;
                let Some(left) = args[0].reg else {
                    return Err(LowerError::new("argument has no register", span));
                };
                let Some(right_reg) = right.reg else {
                    return Err(LowerError::new("section has no register", span));
                };
                let (op, ty) = binary_type(*op, args[0].ty, right.ty, span)?;
                let dst = self.alloc_reg(ty);
                self.emit(Inst::Binary {
                    dst,
                    op,
                    lhs: left,
                    rhs: right_reg,
                });
                Ok(Value::scalar(ty, dst))
            }
            Expr::Quote { name, .. } => {
                if let Some(signature) = self.signatures.get(&name.name).cloned() {
                    return self.lower_user_call_values(
                        &name.name,
                        &signature,
                        args.to_vec(),
                        span,
                    );
                }
                if args.len() == 2 {
                    let op = match name.name.as_str() {
                        "add" => Some(AstBinOp::Add),
                        "sub" => Some(AstBinOp::Sub),
                        "mul" => Some(AstBinOp::Mul),
                        "div" => Some(AstBinOp::Div),
                        _ => None,
                    };
                    if let Some(op) = op {
                        let (Some(lhs), Some(rhs)) = (args[0].reg, args[1].reg) else {
                            return Err(LowerError::new("argument has no register", span));
                        };
                        let (op, ty) = binary_type(op, args[0].ty, args[1].ty, span)?;
                        let dst = self.alloc_reg(ty);
                        self.emit(Inst::Binary { dst, op, lhs, rhs });
                        return Ok(Value::scalar(ty, dst));
                    }
                }
                if args.len() != 1 {
                    return Err(LowerError::new(
                        format!("\\{}: unsupported arity", name.name),
                        span,
                    ));
                }
                self.lower_unary_builtin_value(&name.name, args[0], span)
            }
            Expr::Ident(ident) => {
                let signature = self.signatures.get(&ident.name).cloned().ok_or_else(|| {
                    LowerError::new(format!("unknown function `{}`", ident.name), span)
                })?;
                self.lower_user_call_values(&ident.name, &signature, args.to_vec(), span)
            }
            _ => Err(LowerError::new("unsupported lambda", span)),
        }
    }

    fn lower_list_loop_setup(
        &mut self,
        list: Reg,
        elem: ElemType,
    ) -> (Reg, Reg, Reg, Label, Label, Label) {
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
        let _ = elem;
        let head = self.fresh_label();
        let body = self.fresh_label();
        let end = self.fresh_label();
        self.emit(Inst::Jump(head));
        (len, index, one, head, body, end)
    }

    fn lower_map(
        &mut self,
        previous: Value,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, LowerError> {
        if args.len() != 1 {
            return Err(LowerError::new("map expects a lambda", span));
        }
        let Some(elem) = self.list_elem_type(previous.ty) else {
            return Err(LowerError::new("map expects a list", span));
        };
        let Some(list) = previous.reg else {
            return Err(LowerError::new("list has no register", span));
        };
        let borrowed = self.borrowed_regs.contains(&list);
        let arg_reg = self.alloc_reg(elem.ty());
        self.borrowed_regs.insert(arg_reg);
        let start = self.function.body.len();
        let mapped =
            self.lower_lambda_apply(&args[0], &[Value::scalar(elem.ty(), arg_reg)], span)?;
        let insts: Vec<Inst> = self.function.body.drain(start..).collect();
        let mapped_ty = mapped.ty;
        let Some(mapped_reg) = mapped.reg else {
            return Err(LowerError::new("map: lambda returned Unit", span));
        };
        let out_elem = match mapped_ty {
            Type::Int => ElemType::Int,
            Type::Float => ElemType::Float,
            Type::Bool => ElemType::Bool,
            Type::Str => ElemType::Str,
            Type::Char => ElemType::Char,
            Type::Bytes => ElemType::Bytes,
            Type::Adt(id) => ElemType::Adt(id),
            Type::Record(id) => ElemType::Record(id),
            Type::List(inner) => ElemType::List(self.layouts.intern_list_elem(inner)),
            Type::NestedList(id) => ElemType::List(id),
            Type::Ref(_) => {
                return Err(LowerError::new(
                    "map: references in a list are not supported",
                    span,
                ));
            }
            Type::Function(_) => {
                return Err(LowerError::new(
                    "map: function types in a list are not supported",
                    span,
                ));
            }
            Type::Unit => return Err(LowerError::new("map: lambda returned Unit", span)),
        };
        let out_ty = Type::List(out_elem);
        let dst = self.alloc_reg(out_ty);
        self.emit(Inst::ListMake {
            dst,
            elem: out_elem,
            elems: Vec::new(),
        });
        let (len, index, one, head, body, end) = self.lower_list_loop_setup(list, elem);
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
            then_label: body,
            else_label: end,
        });
        self.emit(Inst::Label(body));
        let item = self.alloc_reg(elem.ty());
        self.emit(Inst::ListIndex {
            dst: item,
            list,
            index,
            elem,
        });
        self.emit(Inst::Copy {
            dst: arg_reg,
            src: item,
        });
        self.function.body.extend(insts);
        let mapped_value =
            self.aggregate_value_reg(Value::scalar(mapped_ty, mapped_reg), None, span)?;
        let pushed = self.alloc_reg(out_ty);
        self.emit(Inst::ListPush {
            dst: pushed,
            list: dst,
            value: mapped_value,
            elem: out_elem,
        });
        self.shallow_free_list(dst)?;
        self.emit(Inst::Copy { dst, src: pushed });
        if !borrowed && Self::owns_memory(elem.ty()) {
            self.deep_free(Value::scalar(elem.ty(), item), 0, false)?;
        }
        self.emit(Inst::Binary {
            dst: index,
            op: BinaryOp::Add,
            lhs: index,
            rhs: one,
        });
        self.emit(Inst::Jump(head));
        self.emit(Inst::Label(end));
        if !borrowed {
            self.shallow_free_list(list)?;
        }
        Ok(Value::scalar(out_ty, dst))
    }

    fn lower_each(
        &mut self,
        previous: Value,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, LowerError> {
        if args.len() != 1 {
            return Err(LowerError::new("each expects a lambda", span));
        }
        let Some(elem) = self.list_elem_type(previous.ty) else {
            return Err(LowerError::new("each expects a list", span));
        };
        let Some(list) = previous.reg else {
            return Err(LowerError::new("list has no register", span));
        };
        let borrowed = self.borrowed_regs.contains(&list);
        let arg_reg = self.alloc_reg(elem.ty());
        self.borrowed_regs.insert(arg_reg);
        let start = self.function.body.len();
        let _ = self.lower_lambda_apply(&args[0], &[Value::scalar(elem.ty(), arg_reg)], span)?;
        let insts: Vec<Inst> = self.function.body.drain(start..).collect();
        let (len, index, one, head, body, end) = self.lower_list_loop_setup(list, elem);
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
            then_label: body,
            else_label: end,
        });
        self.emit(Inst::Label(body));
        let item = self.alloc_reg(elem.ty());
        self.emit(Inst::ListIndex {
            dst: item,
            list,
            index,
            elem,
        });
        self.emit(Inst::Copy {
            dst: arg_reg,
            src: item,
        });
        self.function.body.extend(insts);
        if !borrowed && Self::owns_memory(elem.ty()) {
            self.deep_free(Value::scalar(elem.ty(), item), 0, false)?;
        }
        self.emit(Inst::Binary {
            dst: index,
            op: BinaryOp::Add,
            lhs: index,
            rhs: one,
        });
        self.emit(Inst::Jump(head));
        self.emit(Inst::Label(end));
        if !borrowed {
            self.shallow_free_list(list)?;
        }
        Ok(Value::unit())
    }

    fn lower_where(
        &mut self,
        previous: Value,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, LowerError> {
        if args.len() != 1 {
            return Err(LowerError::new("where expects a predicate", span));
        }
        let Some(elem) = self.list_elem_type(previous.ty) else {
            return Err(LowerError::new("where expects a list", span));
        };
        let Some(list) = previous.reg else {
            return Err(LowerError::new("list has no register", span));
        };
        let borrowed = self.borrowed_regs.contains(&list);
        let arg_reg = self.alloc_reg(elem.ty());
        self.borrowed_regs.insert(arg_reg);
        let start = self.function.body.len();
        let predicate =
            self.lower_lambda_apply(&args[0], &[Value::scalar(elem.ty(), arg_reg)], span)?;
        let insts: Vec<Inst> = self.function.body.drain(start..).collect();
        if predicate.ty != Type::Bool {
            return Err(LowerError::new("where: predicate must return Bool", span));
        }
        let Some(predicate) = predicate.reg else {
            return Err(LowerError::new("where: predicate has no register", span));
        };
        let out_ty = Type::List(elem);
        let dst = self.alloc_reg(out_ty);
        self.emit(Inst::ListMake {
            dst,
            elem,
            elems: Vec::new(),
        });
        let (len, index, one, head, body, end) = self.lower_list_loop_setup(list, elem);
        let push_label = self.fresh_label();
        let drop_label = self.fresh_label();
        let next_label = self.fresh_label();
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
            then_label: body,
            else_label: end,
        });
        self.emit(Inst::Label(body));
        let item = self.alloc_reg(elem.ty());
        self.emit(Inst::ListIndex {
            dst: item,
            list,
            index,
            elem,
        });
        self.emit(Inst::Copy {
            dst: arg_reg,
            src: item,
        });
        self.function.body.extend(insts);
        self.emit(Inst::BrIf {
            cond: predicate,
            then_label: push_label,
            else_label: drop_label,
        });
        self.emit(Inst::Label(push_label));
        let kept = self.aggregate_value_reg(Value::scalar(elem.ty(), item), None, span)?;
        let pushed = self.alloc_reg(out_ty);
        self.emit(Inst::ListPush {
            dst: pushed,
            list: dst,
            value: kept,
            elem,
        });
        self.shallow_free_list(dst)?;
        self.emit(Inst::Copy { dst, src: pushed });
        self.emit(Inst::Jump(next_label));
        self.emit(Inst::Label(drop_label));
        self.emit(Inst::Label(next_label));
        if !borrowed && Self::owns_memory(elem.ty()) {
            self.deep_free(Value::scalar(elem.ty(), item), 0, false)?;
        }
        self.emit(Inst::Binary {
            dst: index,
            op: BinaryOp::Add,
            lhs: index,
            rhs: one,
        });
        self.emit(Inst::Jump(head));
        self.emit(Inst::Label(end));
        if !borrowed {
            self.shallow_free_list(list)?;
        }
        Ok(Value::scalar(out_ty, dst))
    }

    fn lower_fold(
        &mut self,
        previous: Value,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, LowerError> {
        if args.len() != 2 {
            return Err(LowerError::new(
                "fold expects an init value and a lambda",
                span,
            ));
        }
        let Some(elem) = self.list_elem_type(previous.ty) else {
            return Err(LowerError::new("fold expects a list", span));
        };
        let Some(list) = previous.reg else {
            return Err(LowerError::new("list has no register", span));
        };
        let init = self.lower_expr(&args[0])?;
        let init_reg = self.aggregate_value_reg(init, Some(&args[0]), span)?;
        let acc = self.alloc_reg(init.ty);
        self.emit(Inst::Copy {
            dst: acc,
            src: init_reg,
        });
        let borrowed = self.borrowed_regs.contains(&list);
        let acc_arg = self.alloc_reg(init.ty);
        self.borrowed_regs.insert(acc_arg);
        let item_arg = self.alloc_reg(elem.ty());
        self.borrowed_regs.insert(item_arg);
        let start = self.function.body.len();
        let folded = self.lower_lambda_apply(
            &args[1],
            &[
                Value::scalar(init.ty, acc_arg),
                Value::scalar(elem.ty(), item_arg),
            ],
            span,
        )?;
        let insts: Vec<Inst> = self.function.body.drain(start..).collect();
        if folded.ty != init.ty {
            return Err(LowerError::new("fold: accumulator type changed", span));
        }
        let Some(folded_reg) = folded.reg else {
            return Err(LowerError::new("fold: lambda returned Unit", span));
        };
        let (len, index, one, head, body, end) = self.lower_list_loop_setup(list, elem);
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
            then_label: body,
            else_label: end,
        });
        self.emit(Inst::Label(body));
        let item = self.alloc_reg(elem.ty());
        self.emit(Inst::ListIndex {
            dst: item,
            list,
            index,
            elem,
        });
        self.emit(Inst::Copy {
            dst: acc_arg,
            src: acc,
        });
        self.emit(Inst::Copy {
            dst: item_arg,
            src: item,
        });
        self.function.body.extend(insts);
        let folded_value =
            self.aggregate_value_reg(Value::scalar(init.ty, folded_reg), None, span)?;
        if Self::owns_memory(init.ty) {
            self.deep_free(Value::scalar(init.ty, acc), 0, false)?;
        }
        if !borrowed && Self::owns_memory(elem.ty()) {
            self.deep_free(Value::scalar(elem.ty(), item), 0, false)?;
        }
        self.emit(Inst::Copy {
            dst: acc,
            src: folded_value,
        });
        self.emit(Inst::Binary {
            dst: index,
            op: BinaryOp::Add,
            lhs: index,
            rhs: one,
        });
        self.emit(Inst::Jump(head));
        self.emit(Inst::Label(end));
        if !borrowed {
            self.shallow_free_list(list)?;
        }
        self.claim_value(Value::scalar(init.ty, acc));
        Ok(Value::scalar(init.ty, acc))
    }

    fn lower_list_take_drop_values(
        &mut self,
        previous: Value,
        count: Value,
        take: bool,
        span: Span,
    ) -> Result<Value, LowerError> {
        let Some(elem) = self.list_elem_type(previous.ty) else {
            return Err(LowerError::new("take/drop expects a list", span));
        };
        let Some(list) = previous.reg else {
            return Err(LowerError::new("list has no register", span));
        };
        if count.ty != Type::Int {
            return Err(LowerError::new("take/drop expects Int", span));
        }
        let Some(count_reg) = count.reg else {
            return Err(LowerError::new("counter has no register", span));
        };
        let borrowed = self.borrowed_regs.contains(&list);
        let ty = Type::List(elem);
        let dst = self.alloc_reg(ty);
        if take {
            self.emit(Inst::ListTake {
                dst,
                src: list,
                count: count_reg,
            });
        } else {
            self.emit(Inst::ListDrop {
                dst,
                src: list,
                count: count_reg,
            });
        }
        let value = Value::scalar(ty, dst);
        if borrowed {
            let copied = self.deep_copy_to_heap(value, 0, span)?;
            self.shallow_free_list(dst)?;
            return Ok(copied);
        }
        self.free_list_dropped(list, elem, count_reg, !take)?;
        self.shallow_free_list(list)?;
        Ok(value)
    }

    fn lower_list_push_values(
        &mut self,
        previous: Value,
        value: Value,
        span: Span,
    ) -> Result<Value, LowerError> {
        let Some(elem) = self.list_elem_type(previous.ty) else {
            return Err(LowerError::new("push expects a list", span));
        };
        let Some(list) = previous.reg else {
            return Err(LowerError::new("list has no register", span));
        };
        let value_elem = self.elem_type(value.ty, span)?;
        if !self.elem_compatible(elem, value_elem) {
            return Err(LowerError::new(
                format!("push expects {}", elem.name()),
                span,
            ));
        }
        let value = self.aggregate_value_reg(value, None, span)?;
        let borrowed = self.borrowed_regs.contains(&list);
        let ty = Type::List(elem);
        let dst = self.alloc_reg(ty);
        self.emit(Inst::ListPush {
            dst,
            list,
            value,
            elem,
        });
        let result = Value::scalar(ty, dst);
        if borrowed {
            let copied = self.deep_copy_to_heap(result, 0, span)?;
            self.shallow_free_list(dst)?;
            return Ok(copied);
        }
        self.shallow_free_list(list)?;
        Ok(result)
    }

    fn lower_list_join_values(
        &mut self,
        previous: Value,
        separator: Value,
        span: Span,
    ) -> Result<Value, LowerError> {
        let Some(elem) = self.list_elem_type(previous.ty) else {
            return Err(LowerError::new("join expects a list", span));
        };
        if elem != ElemType::Str || separator.ty != Type::Str {
            return Err(LowerError::new("join expects [Str] and Str", span));
        }
        let Some(list) = previous.reg else {
            return Err(LowerError::new("list has no register", span));
        };
        let Some(separator) = separator.reg else {
            return Err(LowerError::new("separator has no register", span));
        };
        let borrowed = self.borrowed_regs.contains(&list);
        let dst = self.alloc_reg(Type::Str);
        self.emit(Inst::StrJoin {
            dst,
            list,
            separator,
        });
        if !borrowed {
            self.deep_free(Value::scalar(Type::List(ElemType::Str), list), 0, false)?;
        }
        Ok(Value::scalar(Type::Str, dst))
    }

    fn lower_stdlib_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, LowerError> {
        if self.signatures.contains_key(name) {
            return Ok(None);
        }
        let arity = |count: usize| {
            if args.len() != count {
                Err(LowerError::new(
                    format!("{name} expects {count} arguments, got {}", args.len()),
                    span,
                ))
            } else {
                Ok(())
            }
        };
        match name {
            "head" | "last" => {
                arity(1)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                let borrowed = self.borrowed_regs.contains(&list);
                let index = if name == "head" {
                    let reg = self.alloc_reg(Type::Int);
                    self.emit(Inst::ConstInt { dst: reg, value: 0 });
                    reg
                } else {
                    let len = self.alloc_reg(Type::Int);
                    self.emit(Inst::ListLen {
                        dst: len,
                        src: list,
                    });
                    let one = self.alloc_reg(Type::Int);
                    self.emit(Inst::ConstInt { dst: one, value: 1 });
                    let index = self.alloc_reg(Type::Int);
                    self.emit(Inst::Binary {
                        dst: index,
                        op: BinaryOp::Sub,
                        lhs: len,
                        rhs: one,
                    });
                    index
                };
                let ty = elem.ty();
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListIndex {
                    dst,
                    list,
                    index,
                    elem,
                });
                if borrowed {
                    let value = Value::scalar(ty, dst);
                    let value = if Self::owns_memory(ty) {
                        self.deep_copy_to_heap(value, 0, span)?
                    } else {
                        value
                    };
                    self.claim_value(value);
                    return Ok(Some(value));
                }
                if name == "head" {
                    let one = self.const_int(1);
                    self.free_list_dropped(list, elem, one, false)?;
                } else {
                    self.free_list_dropped(list, elem, index, true)?;
                }
                self.shallow_free_list(list)?;
                let value = Value::scalar(ty, dst);
                self.claim_value(value);
                Ok(Some(value))
            }
            "reverse" => {
                arity(1)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                let borrowed = self.borrowed_regs.contains(&list);
                let ty = Type::List(elem);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListReverse { dst, src: list });
                let value = Value::scalar(ty, dst);
                if borrowed {
                    let copied = self.deep_copy_to_heap(value, 0, span)?;
                    self.shallow_free_list(dst)?;
                    return Ok(Some(copied));
                }
                self.shallow_free_list(list)?;
                Ok(Some(value))
            }
            "take" | "drop" => {
                arity(2)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                let borrowed = self.borrowed_regs.contains(&list);
                let count = self.lower_expr(&args[1])?;
                if count.ty != Type::Int {
                    return Err(LowerError::new(
                        format!("{name} expects Int"),
                        args[1].span(),
                    ));
                }
                let Some(count) = count.reg else {
                    return Err(LowerError::new("counter has no register", args[1].span()));
                };
                let ty = Type::List(elem);
                let dst = self.alloc_reg(ty);
                if name == "take" {
                    self.emit(Inst::ListTake {
                        dst,
                        src: list,
                        count,
                    });
                } else {
                    self.emit(Inst::ListDrop {
                        dst,
                        src: list,
                        count,
                    });
                }
                let value = Value::scalar(ty, dst);
                if borrowed {
                    let copied = self.deep_copy_to_heap(value, 0, span)?;
                    self.shallow_free_list(dst)?;
                    return Ok(Some(copied));
                }
                if name == "take" {
                    self.free_list_dropped(list, elem, count, false)?;
                } else {
                    self.free_list_dropped(list, elem, count, true)?;
                }
                self.shallow_free_list(list)?;
                Ok(Some(value))
            }
            "push" => {
                arity(2)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                let borrowed = self.borrowed_regs.contains(&list);
                let value = self.lower_expr(&args[1])?;
                let value_elem = self.elem_type(value.ty, args[1].span())?;
                if !self.elem_compatible(elem, value_elem) {
                    return Err(LowerError::new(
                        format!("push expects {}", elem.name()),
                        args[1].span(),
                    ));
                }
                let value = self.aggregate_value_reg(value, Some(&args[1]), args[1].span())?;
                let ty = Type::List(elem);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListPush {
                    dst,
                    list,
                    value,
                    elem,
                });
                let value = Value::scalar(ty, dst);
                if borrowed {
                    let copied = self.deep_copy_to_heap(value, 0, span)?;
                    self.shallow_free_list(dst)?;
                    return Ok(Some(copied));
                }
                self.shallow_free_list(list)?;
                Ok(Some(value))
            }
            "range" => {
                arity(2)?;
                let start = self.lower_expr(&args[0])?;
                let end = self.lower_expr(&args[1])?;
                if start.ty != Type::Int || end.ty != Type::Int {
                    return Err(LowerError::new("range expects Int and Int", span));
                }
                let (Some(start), Some(end)) = (start.reg, end.reg) else {
                    return Err(LowerError::new("range has no register", span));
                };
                let ty = Type::List(ElemType::Int);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::ListRange { dst, start, end });
                Ok(Some(Value::scalar(ty, dst)))
            }
            "sum" => {
                arity(1)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                self.restore_direct_args(args);
                let ty = elem.ty();
                let dst = self.alloc_reg(ty);
                match elem {
                    ElemType::Int => self.emit(Inst::ListSumInt { dst, src: list }),
                    ElemType::Float => self.emit(Inst::ListSumFloat { dst, src: list }),
                    _ => {
                        return Err(LowerError::new(
                            format!("sum does not support {}", elem.name()),
                            span,
                        ));
                    }
                }
                self.free_temp_value(Value::scalar(Type::List(elem), list))?;
                Ok(Some(Value::scalar(ty, dst)))
            }
            "odd" | "even" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                if value.ty != Type::Int {
                    return Err(LowerError::new(format!("{name} expects Int"), span));
                }
                let Some(value) = value.reg else {
                    return Err(LowerError::new("Int has no register", span));
                };
                let one = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt { dst: one, value: 1 });
                let masked = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: masked,
                    op: BinaryOp::BitAnd,
                    lhs: value,
                    rhs: one,
                });
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst,
                    op: if name == "odd" {
                        BinaryOp::Eq
                    } else {
                        BinaryOp::NotEq
                    },
                    lhs: masked,
                    rhs: one,
                });
                Ok(Some(Value::scalar(Type::Bool, dst)))
            }
            "int" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                self.restore_direct_args(args);
                let dst = self.alloc_reg(Type::Int);
                match value.ty {
                    Type::Int => return Ok(Some(value)),
                    Type::Float => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Float has no register", span));
                        };
                        self.emit(Inst::FloatToInt { dst, src });
                    }
                    Type::Bool => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Bool has no register", span));
                        };
                        self.emit(Inst::BoolToInt { dst, src });
                    }
                    Type::Str => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Str has no register", span));
                        };
                        self.emit(Inst::ParseInt { dst, src });
                    }
                    other => {
                        return Err(LowerError::new(
                            format!("int does not support {}", other.name()),
                            span,
                        ));
                    }
                }
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            "float" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                self.restore_direct_args(args);
                let dst = self.alloc_reg(Type::Float);
                match value.ty {
                    Type::Float => return Ok(Some(value)),
                    Type::Int => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Int has no register", span));
                        };
                        self.emit(Inst::IntToFloat { dst, src });
                    }
                    Type::Str => {
                        let Some(src) = value.reg else {
                            return Err(LowerError::new("Str has no register", span));
                        };
                        self.emit(Inst::ParseFloat { dst, src });
                    }
                    other => {
                        return Err(LowerError::new(
                            format!("float does not support {}", other.name()),
                            span,
                        ));
                    }
                }
                Ok(Some(Value::scalar(Type::Float, dst)))
            }
            "str" | "show" => {
                arity(1)?;
                let source = self.lower_expr(&args[0])?;
                let is_str = source.ty == Type::Str;
                let value = self.lower_show_value(source, span)?;
                self.free_temp_value(source)?;
                if !is_str {
                    self.restore_direct_args(args);
                }
                Ok(Some(value))
            }
            "min" | "max" => {
                arity(2)?;
                let left = self.lower_expr(&args[0])?;
                let right = self.lower_expr(&args[1])?;
                if left.ty != right.ty {
                    return Err(LowerError::new("min/max expect identical types", span));
                }
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("min/max has no register", span));
                };
                let cond = self.alloc_reg(Type::Bool);
                match left.ty {
                    Type::Str => {
                        let cmp = self.alloc_reg(Type::Int);
                        self.emit(Inst::StrCmp { dst: cmp, lhs, rhs });
                        let zero = self.alloc_reg(Type::Int);
                        self.emit(Inst::ConstInt {
                            dst: zero,
                            value: 0,
                        });
                        self.emit(Inst::Binary {
                            dst: cond,
                            op: if name == "min" {
                                BinaryOp::Lt
                            } else {
                                BinaryOp::Gt
                            },
                            lhs: cmp,
                            rhs: zero,
                        });
                    }
                    Type::Int | Type::Float | Type::Char => {
                        self.emit(Inst::Binary {
                            dst: cond,
                            op: if name == "min" {
                                BinaryOp::Lt
                            } else {
                                BinaryOp::Gt
                            },
                            lhs,
                            rhs,
                        });
                    }
                    other => {
                        return Err(LowerError::new(
                            format!("{name} does not support {}", other.name()),
                            span,
                        ));
                    }
                }
                let dst = self.alloc_reg(left.ty);
                let left_label = self.fresh_label();
                let right_label = self.fresh_label();
                let end_label = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond,
                    then_label: left_label,
                    else_label: right_label,
                });
                self.emit(Inst::Label(left_label));
                self.emit(Inst::Copy { dst, src: lhs });
                self.emit(Inst::Jump(end_label));
                self.emit(Inst::Label(right_label));
                self.emit(Inst::Copy { dst, src: rhs });
                self.emit(Inst::Jump(end_label));
                self.emit(Inst::Label(end_label));
                Ok(Some(Value::scalar(left.ty, dst)))
            }
            "abs" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                let Some(src) = value.reg else {
                    return Err(LowerError::new("abs has no register", span));
                };
                let dst = self.alloc_reg(value.ty);
                match value.ty {
                    Type::Int => {
                        let zero = self.alloc_reg(Type::Int);
                        self.emit(Inst::ConstInt {
                            dst: zero,
                            value: 0,
                        });
                        let cond = self.alloc_reg(Type::Bool);
                        self.emit(Inst::Binary {
                            dst: cond,
                            op: BinaryOp::Lt,
                            lhs: src,
                            rhs: zero,
                        });
                        let neg_label = self.fresh_label();
                        let pos_label = self.fresh_label();
                        let end_label = self.fresh_label();
                        self.emit(Inst::BrIf {
                            cond,
                            then_label: neg_label,
                            else_label: pos_label,
                        });
                        self.emit(Inst::Label(neg_label));
                        self.emit(Inst::Unary {
                            dst,
                            op: UnaryOp::Neg,
                            src,
                        });
                        self.emit(Inst::Jump(end_label));
                        self.emit(Inst::Label(pos_label));
                        self.emit(Inst::Copy { dst, src });
                        self.emit(Inst::Label(end_label));
                    }
                    Type::Float => {
                        self.emit(Inst::FloatAbs { dst, src });
                    }
                    other => {
                        return Err(LowerError::new(
                            format!("abs does not support {}", other.name()),
                            span,
                        ));
                    }
                }
                Ok(Some(Value::scalar(value.ty, dst)))
            }
            "type_of" => {
                arity(1)?;
                let value = self.lower_expr(&args[0])?;
                self.free_temp_value(value)?;
                self.restore_direct_args(args);
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::ConstStr {
                    dst,
                    value: self.type_display_value(value),
                });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "chars" => {
                arity(1)?;
                let value = self.lower_ref_arg(&args[0])?;
                if value.ty != Type::Str {
                    return Err(LowerError::new("chars expects Str", span));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Str has no register", span));
                };
                let ty = Type::List(ElemType::Char);
                let dst = self.alloc_reg(ty);
                self.emit(Inst::StrChars { dst, src });
                Ok(Some(Value::scalar(ty, dst)))
            }
            "join" => {
                arity(2)?;
                let (list, elem) = self.lower_list_arg(&args[0])?;
                if elem != ElemType::Str {
                    return Err(LowerError::new("join expects [Str]", span));
                }
                let separator = self.lower_expr(&args[1])?;
                if separator.ty != Type::Str {
                    return Err(LowerError::new("join expects a Str separator", span));
                }
                let Some(separator) = separator.reg else {
                    return Err(LowerError::new("separator has no register", span));
                };
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::StrJoin {
                    dst,
                    list,
                    separator,
                });
                self.free_temp_value(Value::scalar(Type::List(ElemType::Str), list))?;
                self.restore_direct_args(args);
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            _ => Ok(None),
        }
    }

    fn lower_spawn(&mut self, block: &Block) -> Result<Value, LowerError> {
        self.lower_forked(|lowerer| lowerer.lower_block(block))
    }

    fn lower_forked<F>(&mut self, child: F) -> Result<Value, LowerError>
    where
        F: FnOnce(&mut Self) -> Result<Value, LowerError>,
    {
        let captures: Vec<(Reg, Type)> = self
            .owned_regs
            .iter()
            .filter(|(_, ty)| self.is_capture_copyable(**ty))
            .map(|(reg, ty)| (*reg, *ty))
            .collect();
        let parent_owned = self.owned_regs.clone();
        let parent_moved = self.moved_regs.clone();
        let parent_escaped = self.escaped_regs.clone();
        let parent_borrowed = self.borrowed_regs.clone();
        let start = self.function.body.len();
        let value = child(self)?;
        let child_insts: Vec<Inst> = self.function.body.drain(start..).collect();
        let cleanup: Vec<(Reg, Type)> = captures
            .iter()
            .filter(|(reg, _)| self.owned_regs.contains_key(reg) && !self.moved_regs.contains(reg))
            .cloned()
            .collect();
        self.owned_regs = parent_owned;
        self.moved_regs = parent_moved;
        self.escaped_regs = parent_escaped;
        self.borrowed_regs = parent_borrowed;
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
        self.emit(Inst::TaskSelf { task });
        for (reg, ty) in &captures {
            let copied = self.deep_copy_to_heap(Value::scalar(*ty, *reg), 0, Span::default())?;
            let Some(copied) = copied.reg else {
                return Err(LowerError::new(
                    "spawn capture has no register",
                    Span::default(),
                ));
            };
            self.function.body.push(Inst::Copy {
                dst: *reg,
                src: copied,
            });
        }
        self.function.body.extend(child_insts);
        for (reg, ty) in &cleanup {
            self.deep_free(Value::scalar(*ty, *reg), 0, false)?;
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
                let value = match dst {
                    Some(reg) => Value::scalar(ty, reg),
                    None => Value::unit(),
                };
                let source = value;
                let value = self.deep_copy_to_arena(source, 0, expr.span())?;
                if self.contains_handle_type(source.ty) {
                    self.release_handles_only(source, 0)?;
                }
                self.emit(Inst::TaskRelease { task: reg });
                return Ok(value);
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
                LowerError::new(format!("native solve: no value for `{name}`"), span)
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
                    LowerError::new(format!("native solve: no field `{}`", field.name), span)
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
                        "native solve: an empty list in a solution cannot be typed",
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
                    "native solve: type {} is not yet supported",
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
                        "native solve: an empty list in a solution cannot be typed",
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
                                format!("native solve: no field `{}`", field.name),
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
                    "native solve: value {} is not yet supported",
                    logic_term_kind(other)
                ),
                span,
            )),
        }
    }

    fn owns_memory(ty: Type) -> bool {
        matches!(
            ty,
            Type::Str
                | Type::Bytes
                | Type::List(_)
                | Type::NestedList(_)
                | Type::Record(_)
                | Type::Adt(_)
        )
    }

    fn is_copy_elem(elem: ElemType) -> bool {
        matches!(
            elem,
            ElemType::Int | ElemType::Float | ElemType::Bool | ElemType::Char
        )
    }

    fn clone_handle_value(&mut self, value: Value, arena: bool) -> Result<Value, LowerError> {
        let Some((kind, _, adt)) = self.handle_info(value.ty) else {
            return Ok(value);
        };
        let Some(reg) = value.reg else {
            return Ok(value);
        };
        let block = self.alloc_reg(Type::Int);
        self.emit(Inst::FieldLoad {
            dst: block,
            base: reg,
            offset: 8,
            ty: ElemType::Int,
        });
        if kind != 4 {
            self.emit(Inst::HandleClone {
                handle: block,
                kind,
            });
        }
        let cloned = self.alloc_reg(value.ty);
        self.emit(Inst::HandleWrap {
            dst: cloned,
            block,
            adt,
            arena,
        });
        Ok(Value::scalar(value.ty, cloned))
    }

    fn free_list_dropped(
        &mut self,
        list: Reg,
        elem: ElemType,
        count: Reg,
        keep_after: bool,
    ) -> Result<(), LowerError> {
        if !Self::owns_memory(elem.ty()) {
            return Ok(());
        }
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
        let one = self.const_int(1);
        let head = self.fresh_label();
        let body = self.fresh_label();
        let drop_label = self.fresh_label();
        let next_label = self.fresh_label();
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
            then_label: body,
            else_label: end,
        });
        self.emit(Inst::Label(body));
        let item = self.alloc_reg(elem.ty());
        self.emit(Inst::ListIndex {
            dst: item,
            list,
            index,
            elem,
        });
        let dropped = self.alloc_reg(Type::Bool);
        self.emit(Inst::Binary {
            dst: dropped,
            op: if keep_after {
                BinaryOp::Lt
            } else {
                BinaryOp::Le
            },
            lhs: if keep_after { index } else { count },
            rhs: if keep_after { count } else { index },
        });
        self.emit(Inst::BrIf {
            cond: dropped,
            then_label: drop_label,
            else_label: next_label,
        });
        self.emit(Inst::Label(drop_label));
        self.deep_free(Value::scalar(elem.ty(), item), 0, false)?;
        self.emit(Inst::Label(next_label));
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

    fn free_owned_ref(
        &mut self,
        ptr: Reg,
        inner_ty: Type,
        owns_inner: bool,
    ) -> Result<(), LowerError> {
        if owns_inner && Self::owns_memory(inner_ty) {
            let inner = self.alloc_reg(inner_ty);
            self.emit(Inst::LoadRef {
                dst: inner,
                ptr,
                ty: inner_ty,
            });
            self.deep_free(Value::scalar(inner_ty, inner), 0, false)?;
        }
        let size = self.const_int(8);
        self.emit(Inst::Free { ptr, size });
        Ok(())
    }

    fn flush_pending_temps(&mut self) -> Result<(), LowerError> {
        let pending = std::mem::take(&mut self.pending_temp_frees);
        self.pending_temp_regs.clear();
        for value in pending {
            self.deep_free(value, 0, false)?;
        }
        let refs = std::mem::take(&mut self.pending_owned_refs);
        for (ptr, inner_ty, owns_inner) in refs {
            if self.owned_refs.remove(&ptr).is_some() {
                self.claimed_refs.remove(&ptr);
                self.free_owned_ref(ptr, inner_ty, owns_inner)?;
            }
        }
        Ok(())
    }

    fn free_temp_value(&mut self, value: Value) -> Result<(), LowerError> {
        let Some(reg) = value.reg else {
            return Ok(());
        };
        if self.owned_regs.contains_key(&reg) || self.borrowed_regs.contains(&reg) {
            return Ok(());
        }
        self.deep_free(value, 0, false)?;
        self.moved_regs.insert(reg);
        Ok(())
    }

    fn release_handles_only(&mut self, value: Value, depth: usize) -> Result<(), LowerError> {
        if depth > 16 || (!Self::owns_memory(value.ty) && !matches!(value.ty, Type::Ref(_))) {
            return Ok(());
        }
        let Some(src) = value.reg else {
            return Ok(());
        };
        if let Some((kind, elem, id)) = self.handle_info(value.ty) {
            if kind == 4 {
                return Ok(());
            }
            let block = self.alloc_reg(Type::Int);
            self.emit(Inst::FieldLoad {
                dst: block,
                base: src,
                offset: 8,
                ty: ElemType::Int,
            });
            let zero = self.alloc_reg(Type::Bool);
            self.emit(Inst::HandleUnref {
                dst: zero,
                handle: block,
                kind,
            });
            let free_label = self.fresh_label();
            let end_label = self.fresh_label();
            self.emit(Inst::BrIf {
                cond: zero,
                then_label: free_label,
                else_label: end_label,
            });
            self.emit(Inst::Label(free_label));
            match kind {
                0 => {
                    let stored = self.alloc_reg(elem.ty());
                    self.emit(Inst::FieldLoad {
                        dst: stored,
                        base: block,
                        offset: 0,
                        ty: elem,
                    });
                    self.deep_free(Value::scalar(elem.ty(), stored), 0, true)?;
                }
                1 | 2 => {
                    let stored = self.alloc_reg(elem.ty());
                    self.emit(Inst::FieldLoad {
                        dst: stored,
                        base: block,
                        offset: 8,
                        ty: elem,
                    });
                    self.deep_free(Value::scalar(elem.ty(), stored), 0, true)?;
                }
                _ => {}
            }
            let size = self.const_int(if kind == 3 {
                560
            } else if kind == 0 {
                16
            } else {
                24
            });
            self.emit(Inst::ArenaFree { ptr: block, size });
            self.emit(Inst::Label(end_label));
            let _ = id;
            return Ok(());
        }
        match value.ty {
            Type::List(_) | Type::NestedList(_) => {
                let elem = match value.ty {
                    Type::List(elem) => elem,
                    Type::NestedList(id) => self.layouts.list_elems[id as usize],
                    _ => unreachable!(),
                };
                let len = self.alloc_reg(Type::Int);
                self.emit(Inst::ListLen { dst: len, src });
                let index = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: index,
                    value: 0,
                });
                let one = self.const_int(1);
                let head = self.fresh_label();
                let body = self.fresh_label();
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
                    then_label: body,
                    else_label: end,
                });
                self.emit(Inst::Label(body));
                let item = self.alloc_reg(elem.ty());
                self.emit(Inst::ListIndex {
                    dst: item,
                    list: src,
                    index,
                    elem,
                });
                self.release_handles_only(Value::scalar(elem.ty(), item), depth + 1)?;
                self.emit(Inst::Binary {
                    dst: index,
                    op: BinaryOp::Add,
                    lhs: index,
                    rhs: one,
                });
                self.emit(Inst::Jump(head));
                self.emit(Inst::Label(end));
            }
            Type::Record(id) => {
                let layout = self.layouts.records[id.0 as usize].clone();
                for (index, field) in layout.fields.iter().enumerate() {
                    let field_reg = self.alloc_reg(field.ty.ty());
                    self.emit(Inst::FieldLoad {
                        dst: field_reg,
                        base: src,
                        offset: (index as u32) * 8,
                        ty: field.ty,
                    });
                    self.release_handles_only(Value::scalar(field.ty.ty(), field_reg), depth + 1)?;
                }
            }
            Type::Adt(id) => {
                let layout = self.layouts.adts[id.0 as usize].clone();
                let tag = self.alloc_reg(Type::Int);
                self.emit(Inst::AdtTag { dst: tag, src });
                let end = self.fresh_label();
                for (variant_index, variant) in layout.variants.iter().enumerate() {
                    let body = self.fresh_label();
                    let next = self.fresh_label();
                    let number = self.const_int(variant_index as i64);
                    let equal = self.alloc_reg(Type::Bool);
                    self.emit(Inst::Binary {
                        dst: equal,
                        op: BinaryOp::Eq,
                        lhs: tag,
                        rhs: number,
                    });
                    self.emit(Inst::BrIf {
                        cond: equal,
                        then_label: body,
                        else_label: next,
                    });
                    self.emit(Inst::Label(body));
                    for (index, field) in variant.fields.iter().enumerate() {
                        let field_reg = self.alloc_reg(field.ty());
                        self.emit(Inst::FieldLoad {
                            dst: field_reg,
                            base: src,
                            offset: 8 + (index as u32) * 8,
                            ty: *field,
                        });
                        self.release_handles_only(Value::scalar(field.ty(), field_reg), depth + 1)?;
                    }
                    self.emit(Inst::Jump(end));
                    self.emit(Inst::Label(next));
                }
                self.emit(Inst::Label(end));
            }
            _ => {}
        }
        Ok(())
    }

    fn free_handle_value(&mut self, wrapper: Reg, ty: Type, arena: bool) -> Result<(), LowerError> {
        let Some((kind, elem, id)) = self.handle_info(ty) else {
            return Ok(());
        };
        let wrapper_size = 8 + self.layouts.adts[id.0 as usize].max_fields as i64 * 8;
        if kind == 4 {
            let size = self.const_int(wrapper_size);
            self.emit(Inst::Free { ptr: wrapper, size });
            return Ok(());
        }
        let block = self.alloc_reg(Type::Int);
        self.emit(Inst::FieldLoad {
            dst: block,
            base: wrapper,
            offset: 8,
            ty: ElemType::Int,
        });
        let zero = self.alloc_reg(Type::Bool);
        self.emit(Inst::HandleUnref {
            dst: zero,
            handle: block,
            kind,
        });
        let free_label = self.fresh_label();
        let end_label = self.fresh_label();
        self.emit(Inst::BrIf {
            cond: zero,
            then_label: free_label,
            else_label: end_label,
        });
        self.emit(Inst::Label(free_label));
        match kind {
            0 => {
                let value = self.alloc_reg(elem.ty());
                self.emit(Inst::FieldLoad {
                    dst: value,
                    base: block,
                    offset: 0,
                    ty: elem,
                });
                self.deep_free(Value::scalar(elem.ty(), value), 0, true)?;
            }
            1 | 2 => {
                let value = self.alloc_reg(elem.ty());
                self.emit(Inst::FieldLoad {
                    dst: value,
                    base: block,
                    offset: 8,
                    ty: elem,
                });
                self.deep_free(Value::scalar(elem.ty(), value), 0, true)?;
            }
            _ => {}
        }
        let block_size = match kind {
            0 => 16,
            1 | 2 => 24,
            _ => 560,
        };
        let size = self.const_int(block_size);
        self.emit(Inst::ArenaFree { ptr: block, size });
        self.emit(Inst::Label(end_label));
        let wrapper_size = self.const_int(wrapper_size);
        if arena {
            self.emit(Inst::ArenaFree {
                ptr: wrapper,
                size: wrapper_size,
            });
        } else {
            self.emit(Inst::Free {
                ptr: wrapper,
                size: wrapper_size,
            });
        }
        Ok(())
    }

    fn deep_free(&mut self, value: Value, depth: usize, arena: bool) -> Result<(), LowerError> {
        if depth > 16 || (!Self::owns_memory(value.ty) && !matches!(value.ty, Type::Ref(_))) {
            return Ok(());
        }
        let Some(src) = value.reg else {
            return Ok(());
        };
        if self.is_handle_type(value.ty) {
            return self.free_handle_value(src, value.ty, arena);
        }
        if let Type::Ref(id) = value.ty {
            let info = self.layouts.refs[id.0 as usize];
            if info.mutable {
                return Ok(());
            }
            let inner = self.alloc_reg(info.inner);
            self.emit(Inst::LoadRef {
                dst: inner,
                ptr: src,
                ty: info.inner,
            });
            self.deep_free(Value::scalar(info.inner, inner), depth + 1, arena)?;
            let size = self.const_int(8);
            if arena {
                self.emit(Inst::ArenaFree { ptr: src, size });
            } else {
                self.emit(Inst::Free { ptr: src, size });
            }
            return Ok(());
        }
        match value.ty {
            Type::Str | Type::Bytes => {
                let len = self.alloc_reg(Type::Int);
                self.emit(Inst::StrLen { dst: len, src });
                let header = self.const_int(8);
                let size = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: size,
                    op: BinaryOp::Add,
                    lhs: len,
                    rhs: header,
                });
                if arena {
                    self.emit(Inst::ArenaFree { ptr: src, size });
                } else {
                    self.emit(Inst::Free { ptr: src, size });
                }
            }
            Type::List(_) | Type::NestedList(_) => {
                let elem = match value.ty {
                    Type::List(elem) => elem,
                    Type::NestedList(id) => self.layouts.list_elems[id as usize],
                    _ => unreachable!(),
                };
                let len = self.alloc_reg(Type::Int);
                self.emit(Inst::ListLen { dst: len, src });
                let index = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: index,
                    value: 0,
                });
                let one = self.const_int(1);
                let head = self.fresh_label();
                let body = self.fresh_label();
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
                    then_label: body,
                    else_label: end,
                });
                self.emit(Inst::Label(body));
                let item = self.alloc_reg(elem.ty());
                self.emit(Inst::ListIndex {
                    dst: item,
                    list: src,
                    index,
                    elem,
                });
                self.deep_free(Value::scalar(elem.ty(), item), depth + 1, arena)?;
                self.emit(Inst::Binary {
                    dst: index,
                    op: BinaryOp::Add,
                    lhs: index,
                    rhs: one,
                });
                self.emit(Inst::Jump(head));
                self.emit(Inst::Label(end));
                let eight = self.const_int(8);
                let bytes = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: bytes,
                    op: BinaryOp::Mul,
                    lhs: len,
                    rhs: eight,
                });
                let header = self.const_int(8);
                let size = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: size,
                    op: BinaryOp::Add,
                    lhs: bytes,
                    rhs: header,
                });
                if arena {
                    self.emit(Inst::ArenaFree { ptr: src, size });
                } else {
                    self.emit(Inst::Free { ptr: src, size });
                }
            }
            Type::Record(id) => {
                let layout = self.layouts.records[id.0 as usize].clone();
                for (index, field) in layout.fields.iter().enumerate() {
                    let field_reg = self.alloc_reg(field.ty.ty());
                    self.emit(Inst::FieldLoad {
                        dst: field_reg,
                        base: src,
                        offset: (index as u32) * 8,
                        ty: field.ty,
                    });
                    self.deep_free(Value::scalar(field.ty.ty(), field_reg), depth + 1, arena)?;
                }
                let size = self.const_int((layout.fields.len() as i64 * 8).max(8));
                if arena {
                    self.emit(Inst::ArenaFree { ptr: src, size });
                } else {
                    self.emit(Inst::Free { ptr: src, size });
                }
            }
            Type::Adt(id) => {
                let layout = self.layouts.adts[id.0 as usize].clone();
                let tag = self.alloc_reg(Type::Int);
                self.emit(Inst::AdtTag { dst: tag, src });
                let end = self.fresh_label();
                for (variant_index, variant) in layout.variants.iter().enumerate() {
                    let body = self.fresh_label();
                    let next = self.fresh_label();
                    let number = self.const_int(variant_index as i64);
                    let equal = self.alloc_reg(Type::Bool);
                    self.emit(Inst::Binary {
                        dst: equal,
                        op: BinaryOp::Eq,
                        lhs: tag,
                        rhs: number,
                    });
                    self.emit(Inst::BrIf {
                        cond: equal,
                        then_label: body,
                        else_label: next,
                    });
                    self.emit(Inst::Label(body));
                    for (index, field) in variant.fields.iter().enumerate() {
                        let field_reg = self.alloc_reg(field.ty());
                        self.emit(Inst::FieldLoad {
                            dst: field_reg,
                            base: src,
                            offset: 8 + (index as u32) * 8,
                            ty: *field,
                        });
                        self.deep_free(Value::scalar(field.ty(), field_reg), depth + 1, arena)?;
                    }
                    self.emit(Inst::Jump(end));
                    self.emit(Inst::Label(next));
                }
                self.emit(Inst::Label(end));
                let size = self.const_int(8 + layout.max_fields as i64 * 8);
                if arena {
                    self.emit(Inst::ArenaFree { ptr: src, size });
                } else {
                    self.emit(Inst::Free { ptr: src, size });
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn shallow_free_container(&mut self, ty: Type, value: Reg) -> Result<(), LowerError> {
        match ty {
            Type::List(_) | Type::NestedList(_) => self.shallow_free_list(value),
            Type::Record(id) => {
                let size = (self.layouts.records[id.0 as usize].fields.len() as i64 * 8).max(8);
                let size = self.const_int(size);
                self.emit(Inst::Free { ptr: value, size });
                Ok(())
            }
            Type::Adt(id) if !self.is_handle_type(ty) => {
                let size =
                    self.const_int(8 + self.layouts.adts[id.0 as usize].max_fields as i64 * 8);
                self.emit(Inst::Free { ptr: value, size });
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn shallow_free_list(&mut self, list: Reg) -> Result<(), LowerError> {
        let len = self.alloc_reg(Type::Int);
        self.emit(Inst::ListLen {
            dst: len,
            src: list,
        });
        let eight = self.const_int(8);
        let bytes = self.alloc_reg(Type::Int);
        self.emit(Inst::Binary {
            dst: bytes,
            op: BinaryOp::Mul,
            lhs: len,
            rhs: eight,
        });
        let header = self.const_int(8);
        let size = self.alloc_reg(Type::Int);
        self.emit(Inst::Binary {
            dst: size,
            op: BinaryOp::Add,
            lhs: bytes,
            rhs: header,
        });
        self.emit(Inst::Free { ptr: list, size });
        Ok(())
    }

    fn drop_values(&mut self, scope: &HashMap<String, Value>) -> Result<(), LowerError> {
        if self.box_locals {
            let mut boxed = BTreeSet::new();
            for value in scope.values() {
                if let Some(reg) = value.reg {
                    if self.boxed_regs.contains_key(&reg) {
                        boxed.insert(reg);
                    }
                }
            }
            for reg in boxed {
                let Some(ty) = self.boxed_regs.remove(&reg) else {
                    continue;
                };
                if self.moved_boxed.remove(&reg) {
                    let size = self.const_int(8);
                    self.emit(Inst::Free { ptr: reg, size });
                    continue;
                }
                let loaded = self.alloc_reg(ty);
                self.emit(Inst::LoadRef {
                    dst: loaded,
                    ptr: reg,
                    ty,
                });
                if let Some((inner_ty, owns_inner)) = self.owned_boxed_refs.remove(&reg) {
                    self.free_owned_ref(loaded, inner_ty, owns_inner)?;
                } else if Self::owns_memory(ty) {
                    self.deep_free(Value::scalar(ty, loaded), 0, false)?;
                }
                let size = self.const_int(8);
                self.emit(Inst::Free { ptr: reg, size });
            }
            return Ok(());
        }
        let mut ref_regs = BTreeSet::new();
        for value in scope.values() {
            if let Some(reg) = value.reg {
                if matches!(value.ty, Type::Ref(_)) && self.owned_refs.contains_key(&reg) {
                    ref_regs.insert(reg);
                }
            }
        }
        for reg in ref_regs {
            if let Some((inner_ty, owns_inner)) = self.owned_refs.remove(&reg) {
                self.claimed_refs.remove(&reg);
                self.free_owned_ref(reg, inner_ty, owns_inner)?;
            }
        }
        let mut regs = BTreeSet::new();
        for value in scope.values() {
            if let Some(reg) = value.reg {
                if self.owned_regs.contains_key(&reg) && !self.moved_regs.contains(&reg) {
                    regs.insert(reg);
                }
            }
        }
        for reg in regs {
            if let Some(ty) = self.owned_regs.remove(&reg) {
                self.moved_regs.remove(&reg);
                if self.is_handle_type(ty) {
                    if self.escaped_regs.contains(&reg) {
                        continue;
                    }
                    self.free_handle_value(reg, ty, false)?;
                } else {
                    self.deep_free(Value::scalar(ty, reg), 0, false)?;
                }
            }
        }
        Ok(())
    }

    fn drop_current_scope(&mut self) -> Result<(), LowerError> {
        let scope = self.locals.last().cloned().unwrap_or_default();
        self.drop_values(&scope)
    }

    fn restore_expr_ident(&mut self, expr: &Expr) {
        if let Expr::Ident(ident) = expr {
            if let Some(value) = self.try_lookup(&ident.name) {
                if let Some(reg) = value.reg {
                    self.moved_regs.remove(&reg);
                    self.moved_boxed.remove(&reg);
                }
            }
        }
    }

    fn restore_direct_args(&mut self, args: &[Expr]) {
        for arg in args {
            self.restore_expr_ident(arg);
        }
    }

    fn mark_moved(&mut self, value: Value) {
        if self.box_locals {
            return;
        }
        if let Some(reg) = value.reg {
            if self.owned_regs.contains_key(&reg) {
                self.moved_regs.insert(reg);
            }
        }
    }

    fn alloc_shared(&mut self, size: Reg) -> Reg {
        let dst = self.alloc_reg(Type::Int);
        self.emit(Inst::AllocShared { dst, size });
        dst
    }

    fn const_int(&mut self, value: i64) -> Reg {
        let dst = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt { dst, value });
        dst
    }

    fn alloc_value(&mut self, size: Reg, arena: bool) -> Reg {
        if arena {
            return self.alloc_shared(size);
        }
        let dst = self.alloc_reg(Type::Int);
        self.emit(Inst::AllocHeap { dst, size });
        dst
    }

    fn deep_copy_to_arena(
        &mut self,
        value: Value,
        depth: usize,
        span: Span,
    ) -> Result<Value, LowerError> {
        self.deep_copy(value, depth, true, span)
    }

    fn deep_copy_to_heap(
        &mut self,
        value: Value,
        depth: usize,
        span: Span,
    ) -> Result<Value, LowerError> {
        self.deep_copy(value, depth, false, span)
    }

    fn deep_copy(
        &mut self,
        value: Value,
        depth: usize,
        arena: bool,
        span: Span,
    ) -> Result<Value, LowerError> {
        if depth > 16 {
            return Ok(value);
        }
        if self.is_handle_type(value.ty) {
            return self.clone_handle_value(value, arena);
        }
        match value.ty {
            Type::Int | Type::Float | Type::Bool | Type::Char | Type::Unit | Type::Function(_) => {
                Ok(value)
            }
            Type::Str | Type::Bytes => {
                let Some(src) = value.reg else {
                    return Err(LowerError::new("value has no register", span));
                };
                let dst = self.alloc_reg(value.ty);
                if arena {
                    self.emit(Inst::ArenaStrClone { dst, src });
                } else {
                    self.emit(Inst::HeapStrClone { dst, src });
                }
                Ok(Value::scalar(value.ty, dst))
            }
            Type::Ref(id) => {
                let info = self.layouts.refs[id.0 as usize];
                let Some(ptr) = value.reg else {
                    return Err(LowerError::new("reference has no register", span));
                };
                let inner = self.alloc_reg(info.inner);
                self.emit(Inst::LoadRef {
                    dst: inner,
                    ptr,
                    ty: info.inner,
                });
                let copied =
                    self.deep_copy(Value::scalar(info.inner, inner), depth + 1, arena, span)?;
                let Some(copied) = copied.reg else {
                    return Err(LowerError::new("reference has no value", span));
                };
                let size = self.const_int(8);
                let box_ptr = self.alloc_value(size, arena);
                self.emit(Inst::FieldStore {
                    base: box_ptr,
                    offset: 0,
                    value: copied,
                    ty: ElemType::Int,
                });
                Ok(Value::scalar(Type::Ref(id), box_ptr))
            }
            Type::List(_) | Type::NestedList(_) => {
                let elem = match value.ty {
                    Type::List(elem) => elem,
                    Type::NestedList(id) => self.layouts.list_elems[id as usize],
                    _ => unreachable!(),
                };
                let Some(src) = value.reg else {
                    return Err(LowerError::new("list has no register", span));
                };
                let len = self.alloc_reg(Type::Int);
                self.emit(Inst::ListLen { dst: len, src });
                let eight = self.const_int(8);
                let bytes = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: bytes,
                    op: BinaryOp::Mul,
                    lhs: len,
                    rhs: eight,
                });
                let header = self.const_int(8);
                let size = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: size,
                    op: BinaryOp::Add,
                    lhs: bytes,
                    rhs: header,
                });
                let dst = self.alloc_value(size, arena);
                self.emit(Inst::FieldStore {
                    base: dst,
                    offset: 0,
                    value: len,
                    ty: ElemType::Int,
                });
                let index = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: index,
                    value: 0,
                });
                let one = self.const_int(1);
                let head = self.fresh_label();
                let body = self.fresh_label();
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
                    then_label: body,
                    else_label: end,
                });
                self.emit(Inst::Label(body));
                let item = self.alloc_reg(elem.ty());
                self.emit(Inst::ListIndex {
                    dst: item,
                    list: src,
                    index,
                    elem,
                });
                let copied =
                    self.deep_copy(Value::scalar(elem.ty(), item), depth + 1, arena, span)?;
                let Some(copied) = copied.reg else {
                    return Err(LowerError::new("element has no value", span));
                };
                let eight = self.const_int(8);
                let scaled = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: scaled,
                    op: BinaryOp::Mul,
                    lhs: index,
                    rhs: eight,
                });
                let header = self.const_int(8);
                let offset = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: offset,
                    op: BinaryOp::Add,
                    lhs: scaled,
                    rhs: header,
                });
                let slot = self.alloc_reg(Type::Int);
                self.emit(Inst::Binary {
                    dst: slot,
                    op: BinaryOp::Add,
                    lhs: dst,
                    rhs: offset,
                });
                self.emit(Inst::StoreRef {
                    ptr: slot,
                    value: copied,
                    ty: elem.ty(),
                });
                self.emit(Inst::Binary {
                    dst: index,
                    op: BinaryOp::Add,
                    lhs: index,
                    rhs: one,
                });
                self.emit(Inst::Jump(head));
                self.emit(Inst::Label(end));
                Ok(Value::scalar(value.ty, dst))
            }
            Type::Record(id) => {
                let Some(src) = value.reg else {
                    return Err(LowerError::new("record has no register", span));
                };
                let layout = self.layouts.records[id.0 as usize].clone();
                let size = self.const_int((layout.fields.len() as i64 * 8).max(8));
                let dst = self.alloc_value(size, arena);
                for (index, field) in layout.fields.iter().enumerate() {
                    let field_reg = self.alloc_reg(field.ty.ty());
                    self.emit(Inst::FieldLoad {
                        dst: field_reg,
                        base: src,
                        offset: (index as u32) * 8,
                        ty: field.ty,
                    });
                    let copied = self.deep_copy(
                        Value::scalar(field.ty.ty(), field_reg),
                        depth + 1,
                        arena,
                        span,
                    )?;
                    let Some(copied) = copied.reg else {
                        return Err(LowerError::new("field has no value", span));
                    };
                    self.emit(Inst::FieldStore {
                        base: dst,
                        offset: (index as u32) * 8,
                        value: copied,
                        ty: field.ty,
                    });
                }
                Ok(Value::scalar(Type::Record(id), dst))
            }
            Type::Adt(id) => {
                let Some(src) = value.reg else {
                    return Err(LowerError::new("ADT has no register", span));
                };
                let layout = self.layouts.adts[id.0 as usize].clone();
                let size = self.const_int(8 + layout.max_fields as i64 * 8);
                let dst = self.alloc_value(size, arena);
                let tag = self.alloc_reg(Type::Int);
                self.emit(Inst::AdtTag { dst: tag, src });
                self.emit(Inst::FieldStore {
                    base: dst,
                    offset: 0,
                    value: tag,
                    ty: ElemType::Int,
                });
                let end = self.fresh_label();
                for (variant_index, variant) in layout.variants.iter().enumerate() {
                    let body = self.fresh_label();
                    let next = self.fresh_label();
                    let number = self.const_int(variant_index as i64);
                    let equal = self.alloc_reg(Type::Bool);
                    self.emit(Inst::Binary {
                        dst: equal,
                        op: BinaryOp::Eq,
                        lhs: tag,
                        rhs: number,
                    });
                    self.emit(Inst::BrIf {
                        cond: equal,
                        then_label: body,
                        else_label: next,
                    });
                    self.emit(Inst::Label(body));
                    for (index, field) in variant.fields.iter().enumerate() {
                        let field_reg = self.alloc_reg(field.ty());
                        self.emit(Inst::FieldLoad {
                            dst: field_reg,
                            base: src,
                            offset: 8 + (index as u32) * 8,
                            ty: *field,
                        });
                        let copied = self.deep_copy(
                            Value::scalar(field.ty(), field_reg),
                            depth + 1,
                            arena,
                            span,
                        )?;
                        let Some(copied) = copied.reg else {
                            return Err(LowerError::new("variant field has no value", span));
                        };
                        self.emit(Inst::FieldStore {
                            base: dst,
                            offset: 8 + (index as u32) * 8,
                            value: copied,
                            ty: *field,
                        });
                    }
                    self.emit(Inst::Jump(end));
                    self.emit(Inst::Label(next));
                }
                self.emit(Inst::Label(end));
                Ok(Value::scalar(Type::Adt(id), dst))
            }
        }
    }

    fn concat_str(&mut self, left: Reg, right: Reg) -> Reg {
        let dst = self.alloc_reg(Type::Str);
        self.emit(Inst::StrConcat {
            dst,
            lhs: left,
            rhs: right,
        });
        dst
    }

    fn const_str(&mut self, value: &str) -> Reg {
        let dst = self.alloc_reg(Type::Str);
        self.emit(Inst::ConstStr {
            dst,
            value: value.to_string(),
        });
        dst
    }

    fn value_to_str(
        &mut self,
        value: Value,
        depth: usize,
        span: Span,
    ) -> Result<Value, LowerError> {
        if depth > 8 {
            let reg = self.const_str("...");
            return Ok(Value::scalar(Type::Str, reg));
        }
        if value.ty == Type::Str {
            return Ok(value);
        }
        if value.ty == Type::Unit {
            let reg = self.const_str("()");
            return Ok(Value::scalar(Type::Str, reg));
        }
        if value.ty == Type::Int {
            if let Some(reg) = value.reg {
                if self.task_types.contains_key(&reg) {
                    let text = self.const_str("<task>");
                    return Ok(Value::scalar(Type::Str, text));
                }
            }
        }
        let Some(src) = value.reg else {
            return Err(LowerError::new("value has no register", span));
        };
        let dst = self.alloc_reg(Type::Str);
        match value.ty {
            Type::Int => self.emit(Inst::IntToStr { dst, src }),
            Type::Float => self.emit(Inst::FloatToStr { dst, src }),
            Type::Bool => self.emit(Inst::BoolToStr { dst, src }),
            Type::Char => self.emit(Inst::CharToStr { dst, src }),
            Type::Bytes => self.emit(Inst::BytesToDisplayStr { dst, src }),
            Type::Ref(id) => {
                let info = self.layouts.refs[id.0 as usize];
                self.emit(Inst::ConstStr {
                    dst,
                    value: if info.mutable {
                        "<mut ref>".to_string()
                    } else {
                        "<ref>".to_string()
                    },
                });
            }
            Type::Record(id) => {
                let layout = self.layouts.records[id.0 as usize].clone();
                let tuple = !layout.fields.is_empty()
                    && layout
                        .fields
                        .iter()
                        .all(|field| field.name.parse::<usize>().is_ok());
                let mut text = self.const_str(if tuple { "(" } else { "%{" });
                for (position, name) in layout.display_order.iter().enumerate() {
                    let Some((index, field)) = layout
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, field)| field.name == *name)
                    else {
                        continue;
                    };
                    if position > 0 {
                        let comma = self.const_str(", ");
                        text = self.concat_str(text, comma);
                    }
                    if !tuple {
                        let label = self.const_str(&format!("{}: ", field.name));
                        text = self.concat_str(text, label);
                    }
                    let field_reg = self.alloc_reg(field.ty.ty());
                    self.emit(Inst::FieldLoad {
                        dst: field_reg,
                        base: src,
                        offset: (index as u32) * 8,
                        ty: field.ty,
                    });
                    let field_str = self.value_to_str(
                        Value::scalar(field.ty.ty(), field_reg),
                        depth + 1,
                        span,
                    )?;
                    let Some(field_str) = field_str.reg else {
                        return Err(LowerError::new("field has no string", span));
                    };
                    text = self.concat_str(text, field_str);
                }
                let close = self.const_str(if tuple { ")" } else { "}" });
                text = self.concat_str(text, close);
                self.emit(Inst::Copy { dst, src: text });
            }
            Type::List(_) | Type::NestedList(_) => {
                let elem = match value.ty {
                    Type::List(elem) => elem,
                    Type::NestedList(id) => self.layouts.list_elems[id as usize],
                    _ => unreachable!(),
                };
                let out_ty = Type::List(ElemType::Str);
                let out = self.alloc_reg(out_ty);
                self.emit(Inst::ListMake {
                    dst: out,
                    elem: ElemType::Str,
                    elems: Vec::new(),
                });
                let (len, index, one, head, body, end) = self.lower_list_loop_setup(src, elem);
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
                    then_label: body,
                    else_label: end,
                });
                self.emit(Inst::Label(body));
                let item = self.alloc_reg(elem.ty());
                self.emit(Inst::ListIndex {
                    dst: item,
                    list: src,
                    index,
                    elem,
                });
                let item_str =
                    self.value_to_str(Value::scalar(elem.ty(), item), depth + 1, span)?;
                let Some(item_str) = item_str.reg else {
                    return Err(LowerError::new("element has no string", span));
                };
                let pushed = self.alloc_reg(out_ty);
                self.emit(Inst::ListPush {
                    dst: pushed,
                    list: out,
                    value: item_str,
                    elem: ElemType::Str,
                });
                self.emit(Inst::Copy {
                    dst: out,
                    src: pushed,
                });
                self.emit(Inst::Binary {
                    dst: index,
                    op: BinaryOp::Add,
                    lhs: index,
                    rhs: one,
                });
                self.emit(Inst::Jump(head));
                self.emit(Inst::Label(end));
                let separator = self.const_str(", ");
                let joined = self.alloc_reg(Type::Str);
                self.emit(Inst::StrJoin {
                    dst: joined,
                    list: out,
                    separator,
                });
                let open = self.const_str("[");
                let with_open = self.concat_str(open, joined);
                let close = self.const_str("]");
                let finished = self.concat_str(with_open, close);
                self.emit(Inst::Copy { dst, src: finished });
            }
            Type::Adt(id) => {
                let layout = self.layouts.adts[id.0 as usize].clone();
                let handle = match layout.name.as_str() {
                    "Chan" => Some("<chan>"),
                    "Mutex" => Some("<mutex>"),
                    "RwLock" => Some("<rwlock>"),
                    "Shared" => Some("<shared>"),
                    "TcpListener" => Some("<tcp-listener>"),
                    "TcpStream" => Some("<tcp-stream>"),
                    _ => None,
                };
                if let Some(handle) = handle {
                    let text = self.const_str(handle);
                    self.emit(Inst::Copy { dst, src: text });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                if layout.name == "File" {
                    let content = self.alloc_reg(Type::Str);
                    self.emit(Inst::FieldLoad {
                        dst: content,
                        base: src,
                        offset: 8,
                        ty: ElemType::Str,
                    });
                    let path = self.alloc_reg(Type::Str);
                    self.emit(Inst::FieldLoad {
                        dst: path,
                        base: src,
                        offset: 32,
                        ty: ElemType::Str,
                    });
                    let len = self.alloc_reg(Type::Int);
                    self.emit(Inst::StrLen {
                        dst: len,
                        src: content,
                    });
                    let len_str = self.alloc_reg(Type::Str);
                    self.emit(Inst::IntToStr {
                        dst: len_str,
                        src: len,
                    });
                    let mut text = self.const_str("<file:");
                    text = self.concat_str(text, path);
                    let colon = self.const_str(":");
                    text = self.concat_str(text, colon);
                    text = self.concat_str(text, len_str);
                    let tail = self.const_str(" bytes>");
                    text = self.concat_str(text, tail);
                    self.emit(Inst::Copy { dst, src: text });
                    return Ok(Value::scalar(Type::Str, dst));
                }
                let tag = self.alloc_reg(Type::Int);
                self.emit(Inst::AdtTag { dst: tag, src });
                let result = self.alloc_reg(Type::Str);
                let end = self.fresh_label();
                for (variant_index, variant) in layout.variants.iter().enumerate() {
                    let body = self.fresh_label();
                    let next = self.fresh_label();
                    let number = self.alloc_reg(Type::Int);
                    self.emit(Inst::ConstInt {
                        dst: number,
                        value: variant_index as i64,
                    });
                    let equal = self.alloc_reg(Type::Bool);
                    self.emit(Inst::Binary {
                        dst: equal,
                        op: BinaryOp::Eq,
                        lhs: tag,
                        rhs: number,
                    });
                    self.emit(Inst::BrIf {
                        cond: equal,
                        then_label: body,
                        else_label: next,
                    });
                    self.emit(Inst::Label(body));
                    let mut text = self.const_str(&variant.name);
                    let open = self.const_str("(");
                    text = self.concat_str(text, open);
                    for (index, field) in variant.fields.iter().enumerate() {
                        if index > 0 {
                            let comma = self.const_str(", ");
                            text = self.concat_str(text, comma);
                        }
                        let field_reg = self.alloc_reg(field.ty());
                        self.emit(Inst::FieldLoad {
                            dst: field_reg,
                            base: src,
                            offset: 8 + (index as u32) * 8,
                            ty: *field,
                        });
                        let field_str = self.value_to_str(
                            Value::scalar(field.ty(), field_reg),
                            depth + 1,
                            span,
                        )?;
                        let Some(field_str) = field_str.reg else {
                            return Err(LowerError::new("variant field has no string", span));
                        };
                        text = self.concat_str(text, field_str);
                    }
                    let close = self.const_str(")");
                    text = self.concat_str(text, close);
                    self.emit(Inst::Copy {
                        dst: result,
                        src: text,
                    });
                    self.emit(Inst::Jump(end));
                    self.emit(Inst::Label(next));
                }
                let fallback = self.const_str("<variant>");
                self.emit(Inst::Copy {
                    dst: result,
                    src: fallback,
                });
                self.emit(Inst::Label(end));
                self.emit(Inst::Copy { dst, src: result });
            }
            other => {
                return Err(LowerError::new(
                    format!("show does not support {}", other.name()),
                    span,
                ));
            }
        }
        Ok(Value::scalar(Type::Str, dst))
    }

    fn print_value_no_newline(&mut self, value: Value, span: Span) -> Result<(), LowerError> {
        match value.ty {
            Type::Unit => Ok(()),
            Type::Int | Type::Float | Type::Bool | Type::Str | Type::Char | Type::Bytes => {
                let Some(reg) = value.reg else {
                    return Err(LowerError::new("value has no register", span));
                };
                self.emit(Inst::PrintValue { reg, ty: value.ty });
                Ok(())
            }
            Type::Record(id) => {
                let Some(base) = value.reg else {
                    return Err(LowerError::new("record has no register", span));
                };
                let layout = self.layouts.records[id.0 as usize].clone();
                let tuple = !layout.fields.is_empty()
                    && layout
                        .fields
                        .iter()
                        .all(|field| field.name.parse::<usize>().is_ok());
                self.emit(Inst::PrintStr(if tuple { "(".into() } else { "%{".into() }));
                for (position, name) in layout.display_order.iter().enumerate() {
                    let Some((index, field)) = layout
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, field)| field.name == *name)
                    else {
                        continue;
                    };
                    if position > 0 {
                        self.emit(Inst::PrintStr(", ".into()));
                    }
                    if !tuple {
                        self.emit(Inst::PrintStr(format!("{}: ", field.name)));
                    }
                    let field_reg = self.alloc_reg(field.ty.ty());
                    self.emit(Inst::FieldLoad {
                        dst: field_reg,
                        base,
                        offset: (index as u32) * 8,
                        ty: field.ty,
                    });
                    self.print_value_no_newline(Value::scalar(field.ty.ty(), field_reg), span)?;
                }
                self.emit(Inst::PrintStr(if tuple { ")".into() } else { "}".into() }));
                Ok(())
            }
            Type::List(_) | Type::NestedList(_) => {
                let elem = match value.ty {
                    Type::List(elem) => elem,
                    Type::NestedList(id) => self.layouts.list_elems[id as usize],
                    _ => unreachable!(),
                };
                let Some(list) = value.reg else {
                    return Err(LowerError::new("list has no register", span));
                };
                self.emit(Inst::PrintStr("[".into()));
                let (len, index, one, head, body, end) = self.lower_list_loop_setup(list, elem);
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
                    then_label: body,
                    else_label: end,
                });
                self.emit(Inst::Label(body));
                let zero = self.alloc_reg(Type::Int);
                self.emit(Inst::ConstInt {
                    dst: zero,
                    value: 0,
                });
                let has_previous = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: has_previous,
                    op: BinaryOp::Gt,
                    lhs: index,
                    rhs: zero,
                });
                let comma_label = self.fresh_label();
                let item_label = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: has_previous,
                    then_label: comma_label,
                    else_label: item_label,
                });
                self.emit(Inst::Label(comma_label));
                self.emit(Inst::PrintStr(", ".into()));
                self.emit(Inst::Jump(item_label));
                self.emit(Inst::Label(item_label));
                let item = self.alloc_reg(elem.ty());
                self.emit(Inst::ListIndex {
                    dst: item,
                    list,
                    index,
                    elem,
                });
                self.print_value_no_newline(Value::scalar(elem.ty(), item), span)?;
                self.emit(Inst::Binary {
                    dst: index,
                    op: BinaryOp::Add,
                    lhs: index,
                    rhs: one,
                });
                self.emit(Inst::Jump(head));
                self.emit(Inst::Label(end));
                self.emit(Inst::PrintStr("]".into()));
                Ok(())
            }
            other => {
                let text = self.value_to_str(value, 0, span)?;
                let Some(reg) = text.reg else {
                    return Err(LowerError::new("print has no string", span));
                };
                self.emit(Inst::PrintValue { reg, ty: Type::Str });
                let _ = other;
                Ok(())
            }
        }
    }

    fn lower_print(&mut self, args: &[Expr], span: Span) -> Result<Value, LowerError> {
        match args {
            [] => Ok(Value::unit()),
            [arg] => {
                if let Expr::Str { value, .. } = arg {
                    if !value.contains('{') && !value.contains('}') {
                        self.emit(Inst::PrintStr(value.clone()));
                        return Ok(Value::unit());
                    }
                }
                let value = self.lower_expr(arg)?;
                self.print_value_no_newline(value, span)?;
                self.free_temp_value(value)?;
                self.restore_direct_args(args);
                Ok(Value::unit())
            }
            _ => Err(LowerError::new("print accepts at most one argument", span)),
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
                    (
                        Type::Record(_)
                        | Type::List(_)
                        | Type::NestedList(_)
                        | Type::Adt(_)
                        | Type::Ref(_),
                        _,
                    ) => {
                        self.print_value_no_newline(value, span)?;
                        self.emit(Inst::PrintStr("\n".to_string()));
                    }
                    (ty, _) => {
                        return Err(LowerError::new(
                            format!("println cannot print {} yet", ty.name()),
                            span,
                        ));
                    }
                }
                self.free_temp_value(value)?;
                self.restore_direct_args(args);
                Ok(Value::unit())
            }
            _ => Err(LowerError::new(
                "println accepts at most one argument",
                span,
            )),
        }
    }

    fn lower_if_expected(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&Expr>,
        expected: Type,
        span: Span,
    ) -> Result<Value, LowerError> {
        let cond = self.lower_expr(cond)?;
        if cond.ty != Type::Bool {
            return Err(LowerError::new("if condition must be Bool", span));
        }
        let Some(cond) = cond.reg else {
            return Err(LowerError::new("if condition has no register", span));
        };
        let then_label = self.fresh_label();
        let else_label = self.fresh_label();
        let end_label = self.fresh_label();
        self.emit(Inst::BrIf {
            cond,
            then_label,
            else_label,
        });
        let result = self.alloc_reg(expected);
        self.emit(Inst::Label(then_label));
        let then_value = self.lower_block_expected(then_block, Some(expected))?;
        if let Some(then_reg) = then_value.reg {
            self.emit(Inst::Copy {
                dst: result,
                src: then_reg,
            });
            self.transfer_if_owned(then_value, result, expected);
        } else if !block_diverges(then_block) {
            return Err(LowerError::new("if branch has no value", span));
        }
        self.emit(Inst::Jump(end_label));
        self.emit(Inst::Label(else_label));
        let Some(branch) = else_branch else {
            return Err(LowerError::new(
                "an if without else cannot return a value",
                span,
            ));
        };
        let else_value = self.lower_expr_expected(branch, expected)?;
        if let Some(else_reg) = else_value.reg {
            self.emit(Inst::Copy {
                dst: result,
                src: else_reg,
            });
            self.transfer_if_owned(else_value, result, expected);
        } else if !expr_diverges(branch) {
            return Err(LowerError::new("if branch has no value", branch.span()));
        }
        self.emit(Inst::Jump(end_label));
        self.emit(Inst::Label(end_label));
        Ok(Value::scalar(expected, result))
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
            return Err(LowerError::new("if condition must be Bool", span));
        }
        let Some(cond) = cond.reg else {
            return Err(LowerError::new("if condition has no register", span));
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
        let then_diverges = then_value.ty == Type::Unit && block_diverges(then_block);
        let mut result = if then_value.ty == Type::Unit {
            None
        } else {
            Some(self.alloc_reg(then_value.ty))
        };
        if let (Some(dst), Some(src)) = (result, then_value.reg) {
            self.emit(Inst::Copy { dst, src });
            self.transfer_if_owned(then_value, dst, then_value.ty);
        }
        self.emit(Inst::Jump(end_label));

        self.emit(Inst::Label(else_label));
        let else_value = match else_branch {
            Some(branch) => {
                let value = self.lower_expr(branch)?;
                if then_diverges {
                    if value.ty != Type::Unit {
                        let dst = self.alloc_reg(value.ty);
                        if let Some(src) = value.reg {
                            self.emit(Inst::Copy { dst, src });
                        }
                        result = Some(dst);
                    }
                } else if value.ty != then_value.ty
                    && !self.types_compatible(then_value.ty, value.ty)
                    && !(value.ty == Type::Unit && expr_diverges(branch))
                {
                    return Err(LowerError::new(
                        "if branches have incompatible types",
                        branch.span(),
                    ));
                }
                if !then_diverges {
                    if let (Some(dst), Some(src)) = (result, value.reg) {
                        self.emit(Inst::Copy { dst, src });
                        self.transfer_if_owned(value, dst, value.ty);
                    }
                }
                value
            }
            None => {
                if result.is_some() {
                    return Err(LowerError::new(
                        "an if without else cannot return a value",
                        span,
                    ));
                }
                Value::unit()
            }
        };
        self.emit(Inst::Jump(end_label));

        self.emit(Inst::Label(end_label));

        let out_ty = if then_diverges {
            else_value.ty
        } else {
            then_value.ty
        };
        if out_ty == Type::Unit {
            Ok(Value::unit())
        } else {
            let Some(reg) = result else {
                return Err(LowerError::new("if has no result", span));
            };
            Ok(Value::scalar(out_ty, reg))
        }
    }

    fn elem_type(&mut self, ty: Type, span: Span) -> Result<ElemType, LowerError> {
        match ty {
            Type::Int => Ok(ElemType::Int),
            Type::Float => Ok(ElemType::Float),
            Type::Bool => Ok(ElemType::Bool),
            Type::Str => Ok(ElemType::Str),
            Type::Char => Ok(ElemType::Char),
            Type::Bytes => Ok(ElemType::Bytes),
            Type::List(inner) => Ok(ElemType::List(self.layouts.intern_list_elem(inner))),
            Type::NestedList(id) => Ok(ElemType::List(id)),
            Type::Adt(id) => Ok(ElemType::Adt(id)),
            Type::Record(id) => Ok(ElemType::Record(id)),
            Type::Ref(id) => Ok(ElemType::Ref(id)),
            other => Err(LowerError::new(
                format!("a value of type {} is not yet supported here", other.name()),
                span,
            )),
        }
    }

    fn infer_generic_param(
        &mut self,
        field: &TypeExpr,
        actual: Type,
        params: &[String],
        subst: &mut HashMap<String, Type>,
        span: Span,
    ) -> Result<(), LowerError> {
        match field {
            TypeExpr::Named { path, args, .. } if args.is_empty() => {
                let Some(name) = path.last() else {
                    return Ok(());
                };
                if !params.iter().any(|param| param == &name.name) {
                    return Ok(());
                }
                match subst.get(&name.name) {
                    Some(existing) if *existing != actual => Err(LowerError::new(
                        format!(
                            "type parameter `{}` was inferred as both {} and {}",
                            name.name,
                            existing.name(),
                            actual.name()
                        ),
                        span,
                    )),
                    Some(_) => Ok(()),
                    None => {
                        subst.insert(name.name.clone(), actual);
                        Ok(())
                    }
                }
            }
            TypeExpr::List { inner, .. } => {
                let inner_ty = match actual {
                    Type::List(elem) => elem.ty(),
                    Type::NestedList(id) => Type::List(self.layouts.list_elems[id as usize]),
                    _ => return Ok(()),
                };
                self.infer_generic_param(inner, inner_ty, params, subst, span)
            }
            TypeExpr::Record {
                fields,
                open: true,
                tail: Some(tail),
                ..
            } => {
                let Type::Record(id) = actual else {
                    return Ok(());
                };
                let layout = self.layouts.records[id.0 as usize].clone();
                for (name, field_ty) in fields {
                    if let Some(field) = layout.fields.iter().find(|f| f.name == name.name) {
                        self.infer_generic_param(field_ty, field.ty.ty(), params, subst, span)?;
                    }
                }
                if params.iter().any(|param| param == &tail.name) {
                    let rest: Vec<(String, ElemType)> = layout
                        .fields
                        .iter()
                        .filter(|field| !fields.iter().any(|(name, _)| name.name == field.name))
                        .map(|field| (field.name.clone(), field.ty))
                        .collect();
                    let rest_id = self.layouts.intern_record(rest);
                    subst.insert(tail.name.clone(), Type::Record(rest_id));
                }
                Ok(())
            }
            TypeExpr::Ref { inner, .. } => {
                let Type::Ref(id) = actual else {
                    return Ok(());
                };
                let info = self.layouts.refs[id.0 as usize];
                self.infer_generic_param(inner, info.inner, params, subst, span)
            }
            TypeExpr::Tuple { items, .. } => {
                let Type::Record(id) = actual else {
                    return Ok(());
                };
                let layout = self.layouts.records[id.0 as usize].clone();
                for (item, field) in items.iter().zip(layout.fields.iter()) {
                    self.infer_generic_param(item, field.ty.ty(), params, subst, span)?;
                }
                Ok(())
            }
            TypeExpr::Named { path, args, .. } if !args.is_empty() => {
                let Type::Adt(id) = actual else {
                    return Ok(());
                };
                let found = self
                    .layouts
                    .builtin_adts
                    .iter()
                    .find(|(_, value)| **value == id)
                    .map(|(key, _)| (key.0.clone(), key.1.clone()));
                let Some((name, elems)) = found else {
                    return Ok(());
                };
                let Some(field_name) = path.last() else {
                    return Ok(());
                };
                if field_name.name != name || args.len() != elems.len() {
                    return Ok(());
                }
                for (arg, elem) in args.iter().zip(elems.iter()) {
                    self.infer_generic_param(arg, elem.ty(), params, subst, span)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn lower_generic_constructor(
        &mut self,
        info: &GenericConstructor,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, LowerError> {
        if args.len() != info.fields.len() {
            return Err(LowerError::new(
                format!(
                    "constructor expects {} arguments, got {}",
                    info.fields.len(),
                    args.len()
                ),
                span,
            ));
        }
        let params: Vec<String> = self
            .layouts
            .generic_adts
            .get(&info.adt_name)
            .map(|decl| decl.params.iter().map(|param| param.name.clone()).collect())
            .ok_or_else(|| LowerError::new("unknown generic ADT", span))?;
        let mut subst = HashMap::new();
        let mut values = Vec::new();
        for (arg, field) in args.iter().zip(info.fields.iter()) {
            let value = self.lower_expr(arg)?;
            self.infer_generic_param(field, value.ty, &params, &mut subst, arg.span())?;
            values.push(value);
        }
        let mut resolved = Vec::new();
        for param in &params {
            let Some(ty) = subst.get(param) else {
                return Err(LowerError::new(
                    format!("could not infer type argument `{param}`"),
                    span,
                ));
            };
            resolved.push(*ty);
        }
        let ty = self
            .layouts
            .instantiate_generic(&info.adt_name, resolved, span)?;
        let Type::Adt(adt) = ty else {
            return Err(LowerError::new("generic ADT is not an ADT", span));
        };
        let layout = self.layouts.adts[adt.0 as usize].clone();
        let variant = layout
            .variants
            .get(info.variant as usize)
            .ok_or_else(|| LowerError::new("unknown generic ADT variant", span))?
            .clone();
        let mut regs = Vec::new();
        for ((value, expected), arg) in values.iter().zip(variant.fields.iter()).zip(args.iter()) {
            if !self.types_compatible(expected.ty(), value.ty) {
                return Err(LowerError::new(
                    format!(
                        "constructor argument expects {}, got {}",
                        expected.ty().name(),
                        value.ty.name()
                    ),
                    arg.span(),
                ));
            }
            let Some(reg) = value.reg else {
                return Err(LowerError::new(
                    "constructor argument has no register",
                    arg.span(),
                ));
            };
            regs.push(reg);
        }
        let dst = self.alloc_reg(Type::Adt(adt));
        self.emit(Inst::AdtMake {
            dst,
            adt,
            variant: info.variant,
            values: regs,
        });
        Ok(Value::scalar(Type::Adt(adt), dst))
    }

    fn lower_builtin_constructor(
        &mut self,
        adt: AdtId,
        variant: u32,
        values: Vec<Value>,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, LowerError> {
        let layout = self.layouts.adts[adt.0 as usize].clone();
        let variant_layout = layout
            .variants
            .get(variant as usize)
            .ok_or_else(|| LowerError::new("unknown builtin ADT variant", span))?;
        if values.len() != variant_layout.fields.len() {
            return Err(LowerError::new("builtin ADT field mismatch", span));
        }
        let mut regs = Vec::new();
        for ((value, expected), arg) in values
            .iter()
            .zip(variant_layout.fields.iter())
            .zip(args.iter())
        {
            if !self.types_compatible(expected.ty(), value.ty) {
                return Err(LowerError::new(
                    format!(
                        "argument expects {}, got {}",
                        expected.ty().name(),
                        value.ty.name()
                    ),
                    arg.span(),
                ));
            }
            regs.push(self.aggregate_value_reg(*value, Some(arg), arg.span())?);
        }
        let dst = self.alloc_reg(Type::Adt(adt));
        self.emit(Inst::AdtMake {
            dst,
            adt,
            variant,
            values: regs,
        });
        Ok(Value::scalar(Type::Adt(adt), dst))
    }

    fn aggregate_value_reg(
        &mut self,
        value: Value,
        expr: Option<&Expr>,
        span: Span,
    ) -> Result<Reg, LowerError> {
        let Some(reg) = value.reg else {
            return Err(LowerError::new("aggregate value has no register", span));
        };
        let owned = self.owned_regs.contains_key(&reg);
        let borrowed = self.borrowed_regs.contains(&reg);
        if let Type::Ref(id) = value.ty {
            let info = self.layouts.refs[id.0 as usize];
            if info.mutable {
                if self.owned_refs.contains_key(&reg) {
                    return Err(LowerError::new(
                        "a temporary `&mut` reference cannot be stored in an aggregate",
                        span,
                    ));
                }
                return Ok(reg);
            }
            if !info.mutable {
                let copied = self.deep_copy_to_heap(value, 0, span)?;
                if let Some((inner, owns_inner)) = self.owned_refs.remove(&reg) {
                    self.claimed_refs.remove(&reg);
                    self.free_owned_ref(reg, inner, owns_inner)?;
                }
                return copied
                    .reg
                    .ok_or_else(|| LowerError::new("reference copy has no register", span));
            }
        }
        if borrowed && Self::owns_memory(value.ty) {
            let copied = self.deep_copy_to_heap(value, 0, span)?;
            return copied
                .reg
                .ok_or_else(|| LowerError::new("value copy has no register", span));
        }
        if self.is_handle_type(value.ty) && owned {
            let cloned = self.clone_handle_value(value, false)?;
            if let Some(expr) = expr {
                self.restore_expr_ident(expr);
            } else {
                self.moved_regs.remove(&reg);
            }
            return cloned
                .reg
                .ok_or_else(|| LowerError::new("handle clone has no register", span));
        }
        Ok(reg)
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
                    "constructor expects {} arguments, got {}",
                    info.fields.len(),
                    args.len()
                ),
                span,
            ));
        }
        let mut values = Vec::new();
        for (arg, expected) in args.iter().zip(info.fields.iter()) {
            let value = self.lower_expr(arg)?;
            if !self.types_compatible(expected.ty(), value.ty) {
                return Err(LowerError::new(
                    format!(
                        "constructor argument expects {}, got {}",
                        expected.ty().name(),
                        value.ty.name()
                    ),
                    arg.span(),
                ));
            }
            values.push(self.aggregate_value_reg(value, Some(arg), arg.span())?);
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
            Type::Function(_) => self.emit(Inst::ConstInt { dst, value: 0 }),
            Type::List(elem) => self.emit(Inst::ListMake {
                dst,
                elem,
                elems: Vec::new(),
            }),
            Type::NestedList(id) => {
                let elem = self.layouts.list_elems[id as usize];
                self.emit(Inst::ListMake {
                    dst,
                    elem,
                    elems: Vec::new(),
                });
            }
            Type::Record(_) | Type::Adt(_) | Type::Ref(_) => {
                self.emit(Inst::ConstInt { dst, value: 0 });
            }
            Type::Unit => {
                return Err(LowerError::new("() has no default value", span));
            }
        }
        Ok(dst)
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_constructor_pattern(
        &mut self,
        info: &ConstructorInfo,
        args: &[Pattern],
        source: Reg,
        source_ty: Type,
        cond: &mut Option<Reg>,
        span: Span,
        owns: bool,
    ) -> Result<(), LowerError> {
        let Type::Adt(adt) = source_ty else {
            return Err(LowerError::new("constructor pattern expects an ADT", span));
        };
        if adt != info.adt {
            return Err(LowerError::new(
                "constructor belongs to a different ADT",
                span,
            ));
        }
        if args.len() != info.fields.len() {
            return Err(LowerError::new("constructor field count mismatch", span));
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
            self.lower_pattern(arg, field_reg, field.ty(), cond, owns)?;
        }
        Ok(())
    }

    fn lower_pattern(
        &mut self,
        pattern: &Pattern,
        source: Reg,
        source_ty: Type,
        cond: &mut Option<Reg>,
        owns: bool,
    ) -> Result<(), LowerError> {
        match pattern {
            Pattern::Wildcard { .. } => Ok(()),
            Pattern::Ident(ident) => {
                if ident.name == "None" {
                    if let Type::Adt(adt) = source_ty {
                        let layout = self.layouts.adts[adt.0 as usize].clone();
                        if layout.name == "Option" {
                            let info = ConstructorInfo {
                                adt,
                                variant: 0,
                                fields: Vec::new(),
                            };
                            return self.lower_constructor_pattern(
                                &info,
                                &[],
                                source,
                                source_ty,
                                cond,
                                ident.span,
                                owns,
                            );
                        }
                    }
                }
                if let Type::Adt(adt) = source_ty {
                    let layout = self.layouts.adts[adt.0 as usize].clone();
                    if let Some((variant, _)) =
                        layout.variants.iter().enumerate().find(|(_, variant)| {
                            variant.name == ident.name && variant.fields.is_empty()
                        })
                    {
                        let info = ConstructorInfo {
                            adt,
                            variant: variant as u32,
                            fields: Vec::new(),
                        };
                        return self.lower_constructor_pattern(
                            &info,
                            &[],
                            source,
                            source_ty,
                            cond,
                            ident.span,
                            owns,
                        );
                    }
                }
                if let Some(info) = self.layouts.constructors.get(&ident.name).cloned() {
                    if info.fields.is_empty() {
                        return self.lower_constructor_pattern(
                            &info,
                            &[],
                            source,
                            source_ty,
                            cond,
                            ident.span,
                            owns,
                        );
                    }
                    return Err(LowerError::new(
                        format!(
                            "constructor `{}` requires {} arguments",
                            ident.name,
                            info.fields.len()
                        ),
                        ident.span,
                    ));
                }
                if owns {
                    self.define_owned(ident.name.clone(), Value::scalar(source_ty, source));
                } else {
                    self.define_borrowed(ident.name.clone(), Value::scalar(source_ty, source));
                }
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
                            "literal pattern does not match the match type",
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
                    return Err(LowerError::new("empty constructor in pattern", *span));
                };
                let Type::Adt(adt) = source_ty else {
                    return Err(LowerError::new("constructor pattern expects an ADT", *span));
                };
                let layout = self.layouts.adts[adt.0 as usize].clone();
                let variant = match (layout.name.as_str(), name.name.as_str()) {
                    ("Option", "None") => Some(0),
                    ("Option", "Some") => Some(1),
                    ("Result", "Ok") => Some(0),
                    ("Result", "Err") => Some(1),
                    _ => None,
                };
                if let Some(variant) = variant {
                    let info = ConstructorInfo {
                        adt,
                        variant,
                        fields: layout.variants[variant as usize].fields.clone(),
                    };
                    return self.lower_constructor_pattern(
                        &info, args, source, source_ty, cond, *span, owns,
                    );
                }
                if let Some((variant, variant_layout)) = layout
                    .variants
                    .iter()
                    .enumerate()
                    .find(|(_, variant)| variant.name == name.name)
                {
                    let info = ConstructorInfo {
                        adt,
                        variant: variant as u32,
                        fields: variant_layout.fields.clone(),
                    };
                    return self.lower_constructor_pattern(
                        &info, args, source, source_ty, cond, *span, owns,
                    );
                }
                let Some(info) = self.layouts.constructors.get(&name.name).cloned() else {
                    return Err(LowerError::new(
                        format!("unknown constructor `{}`", name.name),
                        *span,
                    ));
                };
                self.lower_constructor_pattern(&info, args, source, source_ty, cond, *span, owns)
            }
            Pattern::Record { fields, span } => {
                let Type::Record(id) = source_ty else {
                    return Err(LowerError::new("record pattern expects a record", *span));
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
                            format!("record has no field `{}`", name.name),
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
                            self.lower_pattern(pattern, field_reg, field.ty.ty(), cond, owns)?;
                        }
                        None => {
                            self.define(name.name.clone(), Value::scalar(field.ty.ty(), field_reg))
                        }
                    }
                }
                Ok(())
            }
            Pattern::Or { span, .. } => Err(LowerError::new(
                "or patterns are not yet supported in native",
                *span,
            )),
            Pattern::List { items, rest, span } => {
                let elem = match source_ty {
                    Type::List(elem) => elem,
                    Type::NestedList(id) => self.layouts.list_elems[id as usize],
                    _ => {
                        return Err(LowerError::new("list pattern expects a list", *span));
                    }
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
                let body_label = self.fresh_label();
                let skip_label = self.fresh_label();
                let merge_label = self.fresh_label();
                let element_ok = self.alloc_reg(Type::Bool);
                let true_reg = self.alloc_reg(Type::Bool);
                self.emit(Inst::ConstBool {
                    dst: true_reg,
                    value: true,
                });
                let false_reg = self.alloc_reg(Type::Bool);
                self.emit(Inst::ConstBool {
                    dst: false_reg,
                    value: false,
                });
                self.emit(Inst::BrIf {
                    cond: check,
                    then_label: body_label,
                    else_label: skip_label,
                });
                self.emit(Inst::Label(body_label));
                let mut body_cond = None;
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
                    self.lower_pattern(pattern, item, elem.ty(), &mut body_cond, owns)?;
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
                                "rest pattern in native must be a name or `_`",
                                other.span(),
                            ));
                        }
                    }
                }
                let body_result = body_cond.unwrap_or(true_reg);
                self.emit(Inst::Copy {
                    dst: element_ok,
                    src: body_result,
                });
                self.emit(Inst::Jump(merge_label));
                self.emit(Inst::Label(skip_label));
                self.emit(Inst::Copy {
                    dst: element_ok,
                    src: false_reg,
                });
                self.emit(Inst::Label(merge_label));
                let combined = self.alloc_reg(Type::Bool);
                self.emit(Inst::Binary {
                    dst: combined,
                    op: BinaryOp::And,
                    lhs: check,
                    rhs: element_ok,
                });
                self.combine_cond(cond, combined);
                Ok(())
            }
            Pattern::Tuple { items, span } => {
                let Type::Record(id) = source_ty else {
                    return Err(LowerError::new("tuple pattern expects a tuple", *span));
                };
                let layout = self.layouts.records[id.0 as usize].clone();
                if items.len() != layout.fields.len() {
                    return Err(LowerError::new("tuple pattern length mismatch", *span));
                }
                for (index, item) in items.iter().enumerate() {
                    let name = index.to_string();
                    let Some((field_index, field)) = layout
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, field)| field.name == name)
                    else {
                        return Err(LowerError::new("tuple field was lost", *span));
                    };
                    let field_reg = self.alloc_reg(field.ty.ty());
                    self.emit(Inst::FieldLoad {
                        dst: field_reg,
                        base: source,
                        offset: (field_index as u32) * 8,
                        ty: field.ty,
                    });
                    self.lower_pattern(item, field_reg, field.ty.ty(), cond, owns)?;
                }
                Ok(())
            }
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
                            "or patterns in native require identical bindings",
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
        expected: Option<Type>,
    ) -> Result<Value, LowerError> {
        let expanded = self.expand_or_arms(arms, span)?;
        let arms = expanded.as_slice();
        let value = self.lower_expr(scrutinee)?;
        let Some(source) = value.reg else {
            return Err(LowerError::new("match on a value has no register", span));
        };
        let source_ty = value.ty;
        let source_owned = self.owned_regs.contains_key(&source);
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
            self.lower_pattern(&arm.pattern, source, source_ty, &mut cond, source_owned)?;
            let arm_claimed = self
                .locals
                .last()
                .is_some_and(|scope| scope.values().any(|value| value.reg == Some(source)));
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
                    return Err(LowerError::new("guard must be Bool", arm.span));
                }
                let Some(guard) = guard.reg else {
                    return Err(LowerError::new("guard has no register", arm.span));
                };
                let ok = self.fresh_label();
                self.emit(Inst::BrIf {
                    cond: guard,
                    then_label: ok,
                    else_label: fail,
                });
                self.emit(Inst::Label(ok));
            }
            let body = match expected {
                Some(expected) => self.lower_expr_expected(&arm.body, expected)?,
                None => self.lower_expr(&arm.body)?,
            };
            if body.ty != Type::Unit {
                match &result {
                    None => {
                        let dst = self.alloc_reg(body.ty);
                        result = Some((body.ty, dst));
                    }
                    Some((ty, _)) if self.types_compatible(*ty, body.ty) => {}
                    Some((ty, _)) => {
                        return Err(LowerError::new(
                            format!(
                                "match arms have different types: {} and {}",
                                ty.name(),
                                body.ty.name()
                            ),
                            arm.body.span(),
                        ));
                    }
                }
                let (_, dst) = result.expect("result allocated");
                let Some(src) = body.reg else {
                    return Err(LowerError::new(
                        "match arm has no register",
                        arm.body.span(),
                    ));
                };
                self.emit(Inst::Copy { dst, src });
            }
            if source_owned && !arm_claimed {
                self.shallow_free_container(source_ty, source)?;
            }
            self.drop_current_scope()?;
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

    fn lower_tuple(&mut self, items: &[Expr], span: Span) -> Result<Value, LowerError> {
        let mut lowered = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let value = self.lower_expr(item)?;
            let elem = self.elem_type(value.ty, item.span())?;
            let reg = self.aggregate_value_reg(value, Some(item), item.span())?;
            lowered.push((index.to_string(), elem, reg));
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
                return Err(LowerError::new("tuple: field was lost", span));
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

    fn lower_record(
        &mut self,
        fields: &[(pl_ast::Ident, Expr)],
        span: Span,
    ) -> Result<Value, LowerError> {
        let mut lowered = Vec::new();
        for (name, expr) in fields {
            let value = self.lower_expr(expr)?;
            let elem = self.elem_type(value.ty, expr.span())?;
            let reg = self.aggregate_value_reg(value, Some(expr), expr.span())?;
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
                    format!("record has no field `{}`", field.name),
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

    fn ptr_offset(&mut self, base: Reg, offset: i64) -> Result<Reg, LowerError> {
        let offset_reg = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt {
            dst: offset_reg,
            value: offset,
        });
        let dst = self.alloc_reg(Type::Int);
        self.emit(Inst::Binary {
            dst,
            op: BinaryOp::Add,
            lhs: base,
            rhs: offset_reg,
        });
        Ok(dst)
    }

    fn ptr_offset_reg(&mut self, base: Reg, offset: Reg) -> Result<Reg, LowerError> {
        let dst = self.alloc_reg(Type::Int);
        self.emit(Inst::Binary {
            dst,
            op: BinaryOp::Add,
            lhs: base,
            rhs: offset,
        });
        Ok(dst)
    }

    fn deref_value(&mut self, value: Value, span: Span) -> Result<Value, LowerError> {
        let Type::Ref(id) = value.ty else {
            return Err(LowerError::new(
                format!("`*` is not applicable to {}", value.ty.name()),
                span,
            ));
        };
        let info = self.layouts.refs[id.0 as usize];
        let Some(ptr) = value.reg else {
            return Err(LowerError::new("reference has no register", span));
        };
        let dst = self.alloc_reg(info.inner);
        self.emit(Inst::LoadRef {
            dst,
            ptr,
            ty: info.inner,
        });
        Ok(Value::scalar(info.inner, dst))
    }

    fn lower_ref_arg(&mut self, expr: &Expr) -> Result<Value, LowerError> {
        if let Expr::Ref { expr: inner, .. } = expr {
            let value = self.lower_expr_borrow(inner)?;
            if let Some(reg) = value.reg {
                if !self.owned_regs.contains_key(&reg)
                    && !self.borrowed_regs.contains(&reg)
                    && self.pending_temp_regs.insert(reg)
                {
                    self.pending_temp_frees.push(value);
                }
            }
            return Ok(value);
        }
        let value = self.lower_expr(expr)?;
        self.deref_value(value, expr.span())
    }

    fn lower_maybe_ref_arg(&mut self, expr: &Expr) -> Result<Value, LowerError> {
        let value = self.lower_expr(expr)?;
        if matches!(value.ty, Type::Ref(_)) {
            self.deref_value(value, expr.span())
        } else {
            Ok(value)
        }
    }

    fn lower_auto_deref(&mut self, expr: &Expr) -> Result<Value, LowerError> {
        let mut value = self.lower_expr(expr)?;
        while let Type::Ref(_) = value.ty {
            value = self.deref_value(value, expr.span())?;
        }
        Ok(value)
    }

    fn lower_expr_borrow(&mut self, expr: &Expr) -> Result<Value, LowerError> {
        if let Expr::Ident(ident) = expr {
            if let Some(value) = self.try_lookup(&ident.name) {
                let loaded = self.load_local(value)?;
                if let Some(reg) = loaded.reg {
                    if !self.owned_regs.contains_key(&reg) && !self.borrowed_regs.contains(&reg) {
                        self.borrowed_regs.insert(reg);
                    }
                }
                return Ok(loaded);
            }
        }
        self.lower_expr(expr)
    }

    fn lower_auto_deref_borrow(&mut self, expr: &Expr) -> Result<Value, LowerError> {
        let mut value = self.lower_expr_borrow(expr)?;
        while let Type::Ref(_) = value.ty {
            value = self.deref_value(value, expr.span())?;
        }
        Ok(value)
    }

    fn lower_lvalue_list(
        &mut self,
        base_reg: Reg,
        elem: ElemType,
        index: &Expr,
        span: Span,
    ) -> Result<(Reg, Type), LowerError> {
        let index_value = self.lower_expr(index)?;
        if index_value.ty != Type::Int {
            return Err(LowerError::new("list index must be Int", span));
        }
        let Some(index_reg) = index_value.reg else {
            return Err(LowerError::new("index has no register", span));
        };
        let eight = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt {
            dst: eight,
            value: 8,
        });
        let scaled = self.alloc_reg(Type::Int);
        self.emit(Inst::Binary {
            dst: scaled,
            op: BinaryOp::Mul,
            lhs: index_reg,
            rhs: eight,
        });
        let base_off = self.alloc_reg(Type::Int);
        self.emit(Inst::ConstInt {
            dst: base_off,
            value: 8,
        });
        let offset = self.ptr_offset_reg(scaled, base_off)?;
        let ptr = self.ptr_offset_reg(base_reg, offset)?;
        Ok((ptr, elem.ty()))
    }

    fn lower_lvalue(
        &mut self,
        expr: &Expr,
        mutable: bool,
        span: Span,
    ) -> Result<(Reg, Type, bool, bool), LowerError> {
        match expr {
            Expr::Ident(ident) => {
                let value = self.lookup(&ident.name, ident.span)?;
                let Some(reg) = value.reg else {
                    return Err(LowerError::new("variable has no value", ident.span));
                };
                if self.boxed_regs.contains_key(&reg) {
                    return Ok((reg, value.ty, false, false));
                }
                if mutable {
                    return Err(LowerError::new(
                        "`&mut` requires a mutable local variable",
                        span,
                    ));
                }
                let box_reg = self.alloc_reg(Type::Int);
                self.emit(Inst::BoxNew {
                    dst: box_reg,
                    value: Some(reg),
                    ty: value.ty,
                });
                Ok((box_reg, value.ty, true, false))
            }
            Expr::Field { base, field, .. } => {
                let base = self.lower_auto_deref(base)?;
                let Type::Record(id) = base.ty else {
                    return Err(LowerError::new(
                        "field addresses are only supported for records",
                        span,
                    ));
                };
                let Some(base_reg) = base.reg else {
                    return Err(LowerError::new("record has no register", span));
                };
                let layout = self.layouts.records[id.0 as usize].clone();
                let Some((index, field_layout)) = layout
                    .fields
                    .iter()
                    .enumerate()
                    .find(|(_, item)| item.name == field.name)
                else {
                    return Err(LowerError::new(
                        format!("record has no field `{}`", field.name),
                        field.span,
                    ));
                };
                let ptr = self.ptr_offset(base_reg, (index as i64) * 8)?;
                Ok((ptr, field_layout.ty.ty(), false, false))
            }
            Expr::Index { base, index, .. } => {
                let base_value = self.lower_auto_deref(base)?;
                let Some(base_reg) = base_value.reg else {
                    return Err(LowerError::new("index base has no register", span));
                };
                match base_value.ty {
                    Type::Record(id) => {
                        let Expr::Int { value, .. } = index.as_ref() else {
                            return Err(LowerError::new(
                                "tuple index must be a literal",
                                index.span(),
                            ));
                        };
                        let layout = self.layouts.records[id.0 as usize].clone();
                        let name = value.to_string();
                        let Some((field_index, field)) = layout
                            .fields
                            .iter()
                            .enumerate()
                            .find(|(_, field)| field.name == name)
                        else {
                            return Err(LowerError::new("tuple index out of range", span));
                        };
                        let ptr = self.ptr_offset(base_reg, (field_index as i64) * 8)?;
                        Ok((ptr, field.ty.ty(), false, false))
                    }
                    Type::List(elem) => self
                        .lower_lvalue_list(base_reg, elem, index, span)
                        .map(|(ptr, ty)| (ptr, ty, false, false)),
                    Type::NestedList(id) => {
                        let elem = self.layouts.list_elems[id as usize];
                        self.lower_lvalue_list(base_reg, elem, index, span)
                            .map(|(ptr, ty)| (ptr, ty, false, false))
                    }
                    Type::Str => {
                        let value = self.lower_index(base, index, span)?;
                        let Some(reg) = value.reg else {
                            return Err(LowerError::new("character has no register", span));
                        };
                        let box_reg = self.alloc_reg(Type::Int);
                        self.emit(Inst::BoxNew {
                            dst: box_reg,
                            value: Some(reg),
                            ty: Type::Char,
                        });
                        Ok((box_reg, Type::Char, true, false))
                    }
                    Type::Bytes => {
                        let value = self.lower_index(base, index, span)?;
                        let Some(reg) = value.reg else {
                            return Err(LowerError::new("byte has no register", span));
                        };
                        let box_reg = self.alloc_reg(Type::Int);
                        self.emit(Inst::BoxNew {
                            dst: box_reg,
                            value: Some(reg),
                            ty: Type::Int,
                        });
                        Ok((box_reg, Type::Int, true, false))
                    }
                    other => Err(LowerError::new(
                        format!("index address is not supported for {}", other.name()),
                        span,
                    )),
                }
            }
            Expr::Unary {
                op: UnOp::Deref,
                expr,
                ..
            } => {
                let value = self.lower_expr(expr)?;
                let Type::Ref(id) = value.ty else {
                    return Err(LowerError::new("`&*` expects a reference", span));
                };
                let info = self.layouts.refs[id.0 as usize];
                let Some(ptr) = value.reg else {
                    return Err(LowerError::new("reference has no register", span));
                };
                Ok((ptr, info.inner, false, false))
            }
            other => {
                let value = self.lower_expr(other)?;
                let Some(reg) = value.reg else {
                    return Err(LowerError::new("value has no register", span));
                };
                let box_reg = self.alloc_reg(Type::Int);
                self.emit(Inst::BoxNew {
                    dst: box_reg,
                    value: Some(reg),
                    ty: value.ty,
                });
                Ok((box_reg, value.ty, true, true))
            }
        }
    }

    fn lower_field(
        &mut self,
        base: &Expr,
        field: &pl_ast::Ident,
        span: Span,
    ) -> Result<Value, LowerError> {
        let base = self.lower_auto_deref_borrow(base)?;
        let Type::Record(id) = base.ty else {
            return Err(LowerError::new(
                "native field access currently supports only records",
                span,
            ));
        };
        let Some(base) = base.reg else {
            return Err(LowerError::new("record has no register", span));
        };
        let layout = self.layouts.records[id.0 as usize].clone();
        let Some((index, field_layout)) = layout
            .fields
            .iter()
            .enumerate()
            .find(|(_, item)| item.name == field.name)
        else {
            return Err(LowerError::new(
                format!("record has no field `{}`", field.name),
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

    fn lower_lambda_value(
        &mut self,
        params: &[Ident],
        body: &Expr,
        id: FunctionSigId,
        span: Span,
    ) -> Result<Value, LowerError> {
        let signature = self.layouts.function_sigs[id.0 as usize].clone();
        if params.len() != signature.params.len() {
            return Err(LowerError::new(
                format!(
                    "lambda expects {} arguments, got {}",
                    signature.params.len(),
                    params.len()
                ),
                span,
            ));
        }
        let name = format!("__lambda{}", self.generic.next);
        self.generic.next += 1;
        let params: Vec<Param> = params
            .iter()
            .zip(signature.params.iter())
            .map(|(param, ty)| Param {
                name: param.clone(),
                ty: type_to_expr(*ty, self.layouts),
                span: param.span,
            })
            .collect();
        let block = Block {
            stmts: vec![Stmt::Expr(body.clone())],
            span: body.span(),
        };
        let decl = FnDecl {
            attributes: Vec::new(),
            is_pub: false,
            is_async: false,
            name: Ident::new(name.clone(), span),
            lifetimes: Vec::new(),
            type_params: Vec::new(),
            params,
            ret: Some(type_to_expr(signature.ret, self.layouts)),
            body: block,
            span,
        };
        self.generic.lifted.push(LiftedFunction {
            decl,
            signature: Signature {
                params: signature.params,
                ret: signature.ret,
                is_async: false,
            },
        });
        let dst = self.alloc_reg(Type::Function(id));
        self.emit(Inst::FuncAddr {
            dst,
            function: name,
        });
        Ok(Value::scalar(Type::Function(id), dst))
    }

    fn lower_expr_expected(&mut self, expr: &Expr, expected: Type) -> Result<Value, LowerError> {
        let expected = match expected {
            Type::NestedList(id) => Type::List(self.layouts.list_elems[id as usize]),
            other => other,
        };
        if let Expr::Lambda { params, body, span } = expr {
            if let Type::Function(id) = expected {
                return self.lower_lambda_value(params, body, id, *span);
            }
        }
        if let Expr::Block(block) = expr {
            return self.lower_block_expected(block, Some(expected));
        }
        if let Expr::If {
            cond,
            then_block,
            else_branch,
            span,
        } = expr
        {
            return self.lower_if_expected(
                cond,
                then_block,
                else_branch.as_deref(),
                expected,
                *span,
            );
        }
        if let Type::Adt(id) = expected {
            let layout = self.layouts.adts[id.0 as usize].clone();
            if layout.name == "Option" || layout.name == "Result" {
                match expr {
                    Expr::Ident(ident) if ident.name == "None" && layout.name == "Option" => {
                        let dst = self.alloc_reg(Type::Adt(id));
                        self.emit(Inst::AdtMake {
                            dst,
                            adt: id,
                            variant: 0,
                            values: Vec::new(),
                        });
                        return Ok(Value::scalar(Type::Adt(id), dst));
                    }
                    Expr::Path { segments, .. }
                        if layout.name == "Option"
                            && segments
                                .last()
                                .is_some_and(|segment| segment.name == "None") =>
                    {
                        let dst = self.alloc_reg(Type::Adt(id));
                        self.emit(Inst::AdtMake {
                            dst,
                            adt: id,
                            variant: 0,
                            values: Vec::new(),
                        });
                        return Ok(Value::scalar(Type::Adt(id), dst));
                    }
                    Expr::Call { callee, args, .. } => {
                        let name = match callee.as_ref() {
                            Expr::Ident(ident) => Some(ident.name.as_str()),
                            Expr::Path { segments, .. } => {
                                segments.last().map(|segment| segment.name.as_str())
                            }
                            _ => None,
                        };
                        if let Some(name) = name {
                            let variant = match (layout.name.as_str(), name) {
                                ("Option", "Some") => Some(1),
                                ("Result", "Ok") => Some(0),
                                ("Result", "Err") => Some(1),
                                ("Option", "None") => None,
                                _ => None,
                            };
                            if name == "None" && layout.name == "Option" && args.is_empty() {
                                let dst = self.alloc_reg(Type::Adt(id));
                                self.emit(Inst::AdtMake {
                                    dst,
                                    adt: id,
                                    variant: 0,
                                    values: Vec::new(),
                                });
                                return Ok(Value::scalar(Type::Adt(id), dst));
                            }
                            if let Some(variant) = variant {
                                if args.len() == 1 {
                                    let value = self.lower_expr(&args[0])?;
                                    return self.lower_builtin_constructor(
                                        id,
                                        variant,
                                        vec![value],
                                        args,
                                        expr.span(),
                                    );
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Type::Adt(id) = expected {
            let layout = self.layouts.adts[id.0 as usize].clone();
            if layout.name == "Chan" {
                if let Expr::Call { callee, args, .. } = expr {
                    let is_chan = match callee.as_ref() {
                        Expr::Ident(ident) => ident.name == "chan",
                        Expr::Path { segments, .. } => segments
                            .last()
                            .is_some_and(|segment| segment.name == "chan"),
                        _ => false,
                    };
                    if is_chan && args.is_empty() {
                        let dst = self.alloc_reg(Type::Int);
                        self.emit(Inst::HandleNew {
                            dst,
                            value: None,
                            kind: 3,
                        });
                        return Ok(self.wrap_handle(id, dst));
                    }
                }
            }
        }
        if let Type::Adt(id) = expected {
            let layout = self.layouts.adts[id.0 as usize].clone();
            let expr_name = match expr {
                Expr::Ident(ident) => Some(ident.name.as_str()),
                Expr::Path { segments, .. } => segments.last().map(|segment| segment.name.as_str()),
                Expr::Call { callee, .. } => match callee.as_ref() {
                    Expr::Ident(ident) => Some(ident.name.as_str()),
                    Expr::Path { segments, .. } => {
                        segments.last().map(|segment| segment.name.as_str())
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(name) = expr_name {
                if let Some((variant, variant_layout)) = layout
                    .variants
                    .iter()
                    .enumerate()
                    .find(|(_, variant)| variant.name == name)
                {
                    let args: &[Expr] = match expr {
                        Expr::Call { args, .. } => args,
                        _ => &[],
                    };
                    if args.len() == variant_layout.fields.len() {
                        let mut values = Vec::new();
                        for (arg, field) in args.iter().zip(variant_layout.fields.iter()) {
                            let value = self.lower_expr_expected(arg, field.ty())?;
                            let Some(reg) = value.reg else {
                                return Err(LowerError::new(
                                    "constructor argument has no register",
                                    arg.span(),
                                ));
                            };
                            values.push(reg);
                        }
                        let dst = self.alloc_reg(Type::Adt(id));
                        self.emit(Inst::AdtMake {
                            dst,
                            adt: id,
                            variant: variant as u32,
                            values,
                        });
                        return Ok(Value::scalar(Type::Adt(id), dst));
                    }
                }
            }
        }
        if let Expr::Match {
            scrutinee,
            arms,
            span,
        } = expr
        {
            return self.lower_match(scrutinee, arms, *span, Some(expected));
        }
        if let Expr::Call { callee, args, .. } = expr {
            if let Some(name) = Self::call_name(callee) {
                if !self.signatures.contains_key(&name) {
                    if let Some(decl) = self.generic.functions.get(&name).cloned() {
                        return self.lower_generic_call(
                            &name,
                            &decl,
                            args,
                            Some(expected),
                            expr.span(),
                        );
                    }
                }
            }
        }
        if let Expr::Tuple { items, span } = expr {
            let Type::Record(id) = expected else {
                return Err(LowerError::new("tuple requires a record layout", *span));
            };
            let layout = self.layouts.records[id.0 as usize].clone();
            if items.len() != layout.fields.len() {
                return Err(LowerError::new("tuple length mismatch", *span));
            }
            let mut values = Vec::new();
            for (item, field) in items.iter().zip(layout.fields.iter()) {
                let value = self.lower_expr_expected(item, field.ty.ty())?;
                let Some(reg) = value.reg else {
                    return Err(LowerError::new(
                        "tuple element has no register",
                        item.span(),
                    ));
                };
                values.push(reg);
            }
            let dst = self.alloc_reg(Type::Record(id));
            self.emit(Inst::RecordMake {
                dst,
                record: id,
                values,
            });
            return Ok(Value::scalar(Type::Record(id), dst));
        }
        if let Expr::List { items, span } = expr {
            if items.is_empty() {
                let Type::List(elem) = expected else {
                    return Err(LowerError::new("empty list requires type [T]", *span));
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
        if !self.types_compatible(expected, value.ty)
            && !(value.ty == Type::Unit && expr_diverges(expr))
        {
            return Err(LowerError::new(
                format!("expected type {}, got {}", expected.name(), value.ty.name()),
                expr.span(),
            ));
        }
        Ok(value)
    }

    fn lower_list(&mut self, items: &[Expr], span: Span) -> Result<Value, LowerError> {
        let Some(first) = items.first() else {
            return Err(LowerError::new(
                "an empty list in native requires an explicit annotation (M4b.2b)",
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
            Type::List(inner) => ElemType::List(self.layouts.intern_list_elem(inner)),
            Type::NestedList(id) => ElemType::List(id),
            Type::Adt(id) => ElemType::Adt(id),
            Type::Record(id) => ElemType::Record(id),
            Type::Ref(id) => ElemType::Ref(id),
            other => {
                return Err(LowerError::new(
                    format!("a list of {} is not yet supported", other.name()),
                    span,
                ));
            }
        };
        let mut elems = Vec::new();
        let reg = self.aggregate_value_reg(first, Some(&items[0]), span)?;
        elems.push(reg);
        for item in &items[1..] {
            let value = self.lower_expr(item)?;
            let matches = match elem {
                ElemType::List(id) => match value.ty {
                    Type::List(inner) => inner == self.layouts.list_elems[id as usize],
                    Type::NestedList(value_id) => value_id == id,
                    _ => false,
                },
                _ => value.ty == elem.ty(),
            };
            if !matches {
                return Err(LowerError::new(
                    format!(
                        "list elements have different types: {} and {}",
                        elem.name(),
                        value.ty.name()
                    ),
                    item.span(),
                ));
            }
            let reg = self.aggregate_value_reg(value, Some(item), item.span())?;
            elems.push(reg);
        }
        let dst = self.alloc_reg(Type::List(elem));
        self.emit(Inst::ListMake { dst, elem, elems });
        Ok(Value::scalar(Type::List(elem), dst))
    }

    fn lower_index(&mut self, base: &Expr, index: &Expr, span: Span) -> Result<Value, LowerError> {
        let base = self.lower_auto_deref_borrow(base)?;
        if let Type::Record(id) = base.ty {
            let Expr::Int {
                value,
                span: index_span,
                ..
            } = index
            else {
                return Err(LowerError::new(
                    "tuple index must be a literal",
                    index.span(),
                ));
            };
            let layout = self.layouts.records[id.0 as usize].clone();
            let name = value.to_string();
            let Some((field_index, field)) = layout
                .fields
                .iter()
                .enumerate()
                .find(|(_, field)| field.name == name)
            else {
                return Err(LowerError::new("tuple index out of range", *index_span));
            };
            let Some(base_reg) = base.reg else {
                return Err(LowerError::new("tuple has no register", span));
            };
            let dst = self.alloc_reg(field.ty.ty());
            self.emit(Inst::FieldLoad {
                dst,
                base: base_reg,
                offset: (field_index as u32) * 8,
                ty: field.ty,
            });
            return Ok(Value::scalar(field.ty.ty(), dst));
        }
        if let Type::NestedList(id) = base.ty {
            let elem = self.layouts.list_elems[id as usize];
            let Some(list) = base.reg else {
                return Err(LowerError::new("list has no register", span));
            };
            let index_value = self.lower_expr(index)?;
            if index_value.ty != Type::Int {
                return Err(LowerError::new("list index must be Int", index.span()));
            }
            let Some(index_reg) = index_value.reg else {
                return Err(LowerError::new("index has no register", index.span()));
            };
            let ty = elem.ty();
            let dst = self.alloc_reg(ty);
            self.emit(Inst::ListIndex {
                dst,
                list,
                index: index_reg,
                elem,
            });
            return Ok(Value::scalar(ty, dst));
        }
        if base.ty == Type::Str {
            let Some(src) = base.reg else {
                return Err(LowerError::new("Str has no register", span));
            };
            let index_value = self.lower_expr(index)?;
            if index_value.ty != Type::Int {
                return Err(LowerError::new("string index must be Int", index.span()));
            }
            let Some(index_reg) = index_value.reg else {
                return Err(LowerError::new("index has no register", index.span()));
            };
            let chars_ty = Type::List(ElemType::Char);
            let chars = self.alloc_reg(chars_ty);
            self.emit(Inst::StrChars { dst: chars, src });
            let dst = self.alloc_reg(Type::Char);
            self.emit(Inst::ListIndex {
                dst,
                list: chars,
                index: index_reg,
                elem: ElemType::Char,
            });
            return Ok(Value::scalar(Type::Char, dst));
        }
        if base.ty == Type::Bytes {
            let Some(src) = base.reg else {
                return Err(LowerError::new("Bytes has no register", span));
            };
            let index_value = self.lower_expr(index)?;
            if index_value.ty != Type::Int {
                return Err(LowerError::new("Bytes index must be Int", index.span()));
            }
            let Some(index_reg) = index_value.reg else {
                return Err(LowerError::new("index has no register", index.span()));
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
                "native indexing currently supports only lists",
                span,
            ));
        };
        let Some(list) = base.reg else {
            return Err(LowerError::new("list has no register", span));
        };
        let index_value = self.lower_expr(index)?;
        if index_value.ty != Type::Int {
            return Err(LowerError::new("list index must be Int", index.span()));
        }
        let Some(index_reg) = index_value.reg else {
            return Err(LowerError::new("index has no register", index.span()));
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
        let (Some(left_elem), Some(right_elem)) =
            (self.list_elem_type(left.ty), self.list_elem_type(right.ty))
        else {
            return Err(LowerError::new("both operands must be lists", span));
        };
        if left_elem != right_elem {
            return Err(LowerError::new(
                format!(
                    "lists have different types: [{}] and [{}]",
                    left_elem.name(),
                    right_elem.name()
                ),
                span,
            ));
        }
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new("list has no register", span));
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
                if !self.borrowed_regs.contains(&lhs) {
                    self.shallow_free_list(lhs)?;
                }
                if rhs != lhs && !self.borrowed_regs.contains(&rhs) {
                    self.shallow_free_list(rhs)?;
                }
                Ok(Value::scalar(Type::List(left_elem), dst))
            }
            _ => Err(LowerError::new(
                "only `+` is supported for lists in native",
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
                    "byte operator is not applicable to {} and {}",
                    left.ty.name(),
                    right.ty.name()
                ),
                span,
            ));
        }
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new("Bytes has no register", span));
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
                "only `==` and `!=` are supported for Bytes",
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
                    format!("`{name}` expects {count} arguments, got {}", args.len()),
                    span,
                ));
            }
            Ok(())
        };
        match name {
            "bytes_len" => {
                expect(args, 1)?;
                let value = self.lower_ref_arg(&args[0])?;
                if value.ty != Type::Bytes {
                    return Err(LowerError::new("bytes_len expects Bytes", args[0].span()));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Bytes has no register", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::BytesLen { dst, src });
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            "bytes_get" => {
                expect(args, 2)?;
                let value = self.lower_ref_arg(&args[0])?;
                let index = self.lower_expr(&args[1])?;
                if value.ty != Type::Bytes || index.ty != Type::Int {
                    return Err(LowerError::new("bytes_get expects Bytes and Int", span));
                }
                let (Some(src), Some(index)) = (value.reg, index.reg) else {
                    return Err(LowerError::new("bytes_get has no register", span));
                };
                let dst = self.alloc_reg(Type::Int);
                self.emit(Inst::BytesGet { dst, src, index });
                Ok(Some(Value::scalar(Type::Int, dst)))
            }
            "read_stdin_bytes" => {
                expect(args, 0)?;
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::Call {
                    dst: Some(dst),
                    function: "pl_read_stdin".to_string(),
                    args: Vec::new(),
                });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_slice" => {
                expect(args, 3)?;
                let value = self.lower_ref_arg(&args[0])?;
                let start = self.lower_expr(&args[1])?;
                let end = self.lower_expr(&args[2])?;
                if value.ty != Type::Bytes || start.ty != Type::Int || end.ty != Type::Int {
                    return Err(LowerError::new(
                        "bytes_slice expects Bytes, Int and Int",
                        span,
                    ));
                }
                let (Some(src), Some(start), Some(end)) = (value.reg, start.reg, end.reg) else {
                    return Err(LowerError::new("bytes_slice has no register", span));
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
                let left = self.lower_ref_arg(&args[0])?;
                let right = self.lower_ref_arg(&args[1])?;
                if left.ty != Type::Bytes || right.ty != Type::Bytes {
                    return Err(LowerError::new("bytes_concat expects two Bytes", span));
                }
                let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
                    return Err(LowerError::new("bytes_concat has no register", span));
                };
                let dst = self.alloc_reg(Type::Bytes);
                self.emit(Inst::BytesConcat { dst, lhs, rhs });
                Ok(Some(Value::scalar(Type::Bytes, dst)))
            }
            "bytes_patch" => {
                expect(args, 3)?;
                let value = self.lower_ref_arg(&args[0])?;
                let offset = self.lower_expr(&args[1])?;
                let replacement = self.lower_expr(&args[2])?;
                if value.ty != Type::Bytes
                    || offset.ty != Type::Int
                    || replacement.ty != Type::Bytes
                {
                    return Err(LowerError::new(
                        "bytes_patch expects Bytes, Int and Bytes",
                        span,
                    ));
                }
                let (Some(src), Some(offset), Some(replacement)) =
                    (value.reg, offset.reg, replacement.reg)
                else {
                    return Err(LowerError::new("bytes_patch has no register", span));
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
                let value = self.lower_ref_arg(&args[0])?;
                if value.ty != Type::Bytes {
                    return Err(LowerError::new(
                        "bytes_to_str expects Bytes",
                        args[0].span(),
                    ));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Bytes has no register", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::BytesToStr { dst, src });
                Ok(Some(Value::scalar(Type::Str, dst)))
            }
            "read_file" | "read_file_bytes" => {
                expect(args, 1)?;
                let path = self.lower_expr(&args[0])?;
                self.restore_direct_args(args);
                if path.ty != Type::Str {
                    return Err(LowerError::new(
                        format!("{name} expects a Str path"),
                        args[0].span(),
                    ));
                }
                let Some(path) = path.reg else {
                    return Err(LowerError::new("path has no register", args[0].span()));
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
                self.restore_direct_args(args);
                let expected = if name == "write_file" {
                    Type::Str
                } else {
                    Type::Bytes
                };
                if path.ty != Type::Str || content.ty != expected {
                    return Err(LowerError::new(
                        format!(
                            "{name} expects a Str path and {expected}",
                            expected = expected.name()
                        ),
                        span,
                    ));
                }
                let (Some(path), Some(content)) = (path.reg, content.reg) else {
                    return Err(LowerError::new("write_file has no register", span));
                };
                self.emit(Inst::WriteFile { path, content });
                Ok(Some(Value::unit()))
            }
            "os_raise" => {
                expect(args, 1)?;
                let signal = self.lower_expr(&args[0])?;
                if signal.ty != Type::Int {
                    return Err(LowerError::new(
                        "os_raise expects an Int signal number",
                        args[0].span(),
                    ));
                }
                let Some(signal) = signal.reg else {
                    return Err(LowerError::new("signal has no register", args[0].span()));
                };
                self.emit(Inst::Raise { signal });
                Ok(Some(Value::unit()))
            }
            "os_env" => {
                expect(args, 1)?;
                let name = self.lower_expr(&args[0])?;
                if name.ty != Type::Str {
                    return Err(LowerError::new("os_env expects a Str name", args[0].span()));
                }
                let Some(name) = name.reg else {
                    return Err(LowerError::new("name has no register", args[0].span()));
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
                        "file_exists expects a Str path",
                        args[0].span(),
                    ));
                }
                let Some(path) = path.reg else {
                    return Err(LowerError::new("path has no register", args[0].span()));
                };
                let dst = self.alloc_reg(Type::Bool);
                self.emit(Inst::FileExists { dst, path });
                Ok(Some(Value::scalar(Type::Bool, dst)))
            }
            "str_bytes" => {
                expect(args, 1)?;
                let value = self.lower_expr(&args[0])?;
                self.restore_direct_args(args);
                if value.ty != Type::Str {
                    return Err(LowerError::new("str_bytes expects Str", args[0].span()));
                }
                let Some(src) = value.reg else {
                    return Err(LowerError::new("Str has no register", args[0].span()));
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
                    "string operator is not applicable to {} and {}",
                    left.ty.name(),
                    right.ty.name()
                ),
                span,
            ));
        }
        let (Some(lhs), Some(rhs)) = (left.reg, right.reg) else {
            return Err(LowerError::new("Str has no register", span));
        };
        match op {
            AstBinOp::Add => {
                let dst = self.alloc_reg(Type::Str);
                self.emit(Inst::StrConcat { dst, lhs, rhs });
                self.free_temp_value(left)?;
                if rhs != lhs {
                    self.free_temp_value(right)?;
                }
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
                "only `+`, `==` and `!=` are supported for Str",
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
            return Err(LowerError::new("logical operator expects Bool", span));
        }
        let Some(left) = left.reg else {
            return Err(LowerError::new("Bool has no register", span));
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
            return Err(LowerError::new("logical operator expects Bool", rhs.span()));
        }
        let Some(right) = right.reg else {
            return Err(LowerError::new("Bool has no register", rhs.span()));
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
        let iterable_ty = iterable.ty;
        let elem = match iterable.ty {
            Type::List(elem) => elem,
            Type::NestedList(id) => self.layouts.list_elems[id as usize],
            other => {
                return Err(LowerError::new(
                    format!("native `for` does not support {}", other.name()),
                    span,
                ));
            }
        };
        let Some(list) = iterable.reg else {
            return Err(LowerError::new("list has no register", span));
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
        self.drop_current_scope()?;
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
        if Self::is_copy_elem(elem) {
            self.deep_free(Value::scalar(iterable_ty, list), 0, false)?;
        }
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
            return Err(LowerError::new("while condition must be Bool", span));
        }
        let Some(condition) = condition.reg else {
            return Err(LowerError::new("while condition has no register", span));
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
            format!(
                "operator is not applicable to {} and {}",
                left.name(),
                right.name()
            ),
            span,
        ));
    }
    if matches!(
        op,
        BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::Shl | BinaryOp::Shr
    ) && left != Type::Int
    {
        return Err(LowerError::new(
            format!(
                "operator is not applicable to {} and {}",
                left.name(),
                right.name()
            ),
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
        let module = lower_src("fn main() {\n  println(\"hello, native skein\")\n}");
        assert_eq!(module.functions.len(), 1);
        let main = &module.functions[0];
        assert_eq!(main.name, "main");
        assert_eq!(main.ret, Type::Unit);
        assert!(
            main.body.iter().any(
                |inst| matches!(inst, Inst::PrintStr(text) if text == "hello, native skein\n")
            )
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

#[cfg(test)]
mod lambda_tests {
    use pl_parser::parse_source;

    #[test]
    fn rejects_capturing_lambdas() {
        let program = parse_source(
            "fn apply(f: fn(Int) -> Int, x: Int) -> Int { f(x) }\n\
             fn main() {\n\
             \x20 let n = 2\n\
             \x20 println(apply((y -> y + n), 1))\n\
             }",
        )
        .expect("parse");
        let error = super::lower(&program).expect_err("capturing lambda must fail");
        assert!(error.message.contains("capturing lambdas"), "{error:?}");
    }
}
