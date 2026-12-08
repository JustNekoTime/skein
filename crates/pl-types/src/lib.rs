//! M2: type inference for the Skein core.
//!
//! Implements HM inference with unification, ADTs/records/aliases, polymorphic
//! builtins, and value-threaded pipeline typing. Full row-polymorphic
//! stack effects are the next step; for now a pipeline is treated as "the value
//! is passed as the first argument of the next stage", which matches the semantics
//! of the interpreter.

use std::collections::{HashMap, HashSet};
use std::fmt;

use pl_ast::{
    Attribute, BinOp, Block, Expr, FnDecl, Item, Literal, LogicGoal, LogicTerm, MatchArm, Pattern,
    Program, Stmt, TypeExpr, UnOp,
};
use pl_diagnostics::{Diagnostic, ErrorCode, Span};
use pl_lexer::IntSuffix;

// ----------------------------------------------------------------------
// Types
// ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeVar(u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntWidth {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntWidth {
    fn from_suffix(suffix: IntSuffix) -> Self {
        match suffix {
            IntSuffix::I8 => IntWidth::I8,
            IntSuffix::I16 => IntWidth::I16,
            IntSuffix::I32 => IntWidth::I32,
            IntSuffix::I64 => IntWidth::I64,
            IntSuffix::U8 => IntWidth::U8,
            IntSuffix::U16 => IntWidth::U16,
            IntSuffix::U32 => IntWidth::U32,
            IntSuffix::U64 => IntWidth::U64,
        }
    }

    fn name(self) -> &'static str {
        match self {
            IntWidth::I8 => "i8",
            IntWidth::I16 => "i16",
            IntWidth::I32 => "i32",
            IntWidth::I64 => "Int",
            IntWidth::U8 => "u8",
            IntWidth::U16 => "u16",
            IntWidth::U32 => "u32",
            IntWidth::U64 => "u64",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Var(TypeVar),
    Int(IntWidth),
    Float,
    Bool,
    Str,
    Char,
    Bytes,
    Unit,
    Never,
    List(Box<Type>),
    Tuple(Vec<Type>),
    Record {
        fields: Vec<(String, Type)>,
        /// `Some(var)` marks an open record with a row variable.
        tail: Option<TypeVar>,
    },
    Ref {
        mutable: bool,
        lifetime: Option<String>,
        inner: Box<Type>,
    },
    Linear {
        name: String,
        inner: Box<Type>,
    },
    Function(Vec<Type>, Box<Type>),
    Adt(String, Vec<Type>),
}

impl Type {
    fn free_vars(&self, out: &mut HashSet<TypeVar>) {
        match self {
            Type::Var(var) => {
                out.insert(*var);
            }
            Type::List(inner) => inner.free_vars(out),
            Type::Tuple(items) => {
                for item in items {
                    item.free_vars(out);
                }
            }
            Type::Record { fields, tail } => {
                for (_, ty) in fields {
                    ty.free_vars(out);
                }
                if let Some(var) = tail {
                    out.insert(*var);
                }
            }
            Type::Ref { inner, .. } => inner.free_vars(out),
            Type::Linear { inner, .. } => inner.free_vars(out),
            Type::Function(args, result) => {
                for arg in args {
                    arg.free_vars(out);
                }
                result.free_vars(out);
            }
            Type::Adt(_, args) => {
                for arg in args {
                    arg.free_vars(out);
                }
            }
            _ => {}
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Var(var) => write!(f, "t{}", var.0),
            Type::Int(width) => write!(f, "{}", width.name()),
            Type::Float => write!(f, "Float"),
            Type::Bool => write!(f, "Bool"),
            Type::Str => write!(f, "Str"),
            Type::Char => write!(f, "Char"),
            Type::Bytes => write!(f, "Bytes"),
            Type::Unit => write!(f, "()"),
            Type::Never => write!(f, "Never"),
            Type::List(inner) => write!(f, "[{inner}]"),
            Type::Tuple(items) => {
                write!(f, "(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, ")")
            }
            Type::Record { fields, tail } => {
                write!(f, "%{{")?;
                for (index, (name, ty)) in fields.iter().enumerate() {
                    if index > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{name}: {ty}")?;
                }
                if let Some(tail) = tail {
                    if !fields.is_empty() {
                        write!(f, ", ")?;
                    }
                    write!(f, "..t{}", tail.0)?;
                }
                write!(f, "}}")
            }
            Type::Ref {
                mutable,
                lifetime,
                inner,
            } => {
                write!(f, "&")?;
                if let Some(lifetime) = lifetime {
                    write!(f, "'{lifetime} ")?;
                }
                if *mutable {
                    write!(f, "mut ")?;
                }
                write!(f, "{inner}")
            }
            Type::Linear { inner, .. } => write!(f, "Linear<{inner}>"),
            Type::Function(args, result) => {
                write!(f, "(")?;
                for (index, arg) in args.iter().enumerate() {
                    if index > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                write!(f, ") -> {result}")
            }
            Type::Adt(name, args) => {
                write!(f, "{name}")?;
                if !args.is_empty() {
                    write!(f, "[")?;
                    for (index, arg) in args.iter().enumerate() {
                        if index > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{arg}")?;
                    }
                    write!(f, "]")?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone)]
struct Scheme {
    vars: Vec<TypeVar>,
    ty: Type,
    /// Trait bounds: the index of a variable in `vars` and the trait names.
    bounds: Vec<(usize, Vec<String>)>,
}

impl Scheme {
    fn mono(ty: Type) -> Self {
        Self {
            vars: Vec::new(),
            ty,
            bounds: Vec::new(),
        }
    }
}

// ----------------------------------------------------------------------
// Errors and results
// ----------------------------------------------------------------------

/// The type checker's diagnostic type.
///
/// `TypeError::new` (now `Diagnostic::type_error`) keeps the generic `SKN0100`
/// code; the checks that can say something more specific attach it with
/// `with_code`.
pub type TypeError = pl_diagnostics::Diagnostic;

/// One checked function: its rendered signature and its stack effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedFunction {
    pub name: String,
    /// Rendered signature, e.g. `[T](Int) -> Int`.
    pub signature: String,
    /// Stack effect in the form `(..a Inputs -- ..a Output)`.
    pub effect: String,
}

#[derive(Debug, Clone, Default)]
pub struct CheckOutput {
    pub functions: Vec<CheckedFunction>,
}

#[derive(Debug, Clone)]
pub struct CheckReport {
    pub output: CheckOutput,
    pub errors: Vec<TypeError>,
}

pub fn check_all(program: &Program) -> CheckReport {
    Checker::new().check_program_all(program)
}

pub fn check(program: &Program) -> Result<CheckOutput, TypeError> {
    let report = check_all(program);
    if let Some(error) = report.errors.into_iter().next() {
        Err(error)
    } else {
        Ok(report.output)
    }
}

// ----------------------------------------------------------------------
// Checker
// ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TypeKind {
    Adt,
    Record,
    Alias,
}

#[derive(Debug, Clone)]
enum TypeBody {
    Pending,
    Alias(Type),
    Record {
        fields: Vec<(String, Type)>,
        tail: Option<TypeVar>,
    },
    Adt(Vec<VariantDef>),
}

#[derive(Debug, Clone)]
struct VariantDef {
    name: String,
    fields: Vec<Type>,
}

#[derive(Debug, Clone)]
struct TypeDef {
    params: Vec<TypeVar>,
    param_names: Vec<String>,
    kind: TypeKind,
    body: TypeBody,
    expr: Option<TypeExpr>,
    attributes: Vec<Attribute>,
}

#[derive(Clone)]
struct TraitDef {
    param_var: TypeVar,
    methods: Vec<TraitMethodDef>,
}

#[derive(Clone)]
struct TraitMethodDef {
    name: String,
    params: Vec<Type>,
    ret: Type,
    has_default: bool,
}

#[derive(Clone)]
struct ImplDef {
    trait_name: String,
    ty: Type,
    type_vars: Vec<TypeVar>,
    bounds: Vec<(usize, Vec<String>)>,
}

#[derive(Clone)]
struct RelationInfo {
    params: Vec<Type>,
    param_names: Vec<Option<String>>,
    tabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OwnerState {
    Available,
    Moved,
    Shared(usize),
    MutBorrowed,
}

#[derive(Clone)]
struct OwnedVar {
    ty: Type,
    state: OwnerState,
    linear: bool,
    span: Span,
    borrow_token: Option<u64>,
    release_at: Option<usize>,
    field_shared: HashMap<Vec<String>, usize>,
    field_mut: HashSet<Vec<String>>,
}

#[derive(Clone)]
struct BorrowRecord {
    id: u64,
    target: String,
    path: Vec<String>,
    mutable: bool,
    persistent: bool,
    owners: usize,
}

#[derive(Clone)]
struct RefParam {
    name: String,
    lifetime: Option<String>,
}

#[derive(Default)]
struct Coverage {
    wildcard: bool,
    irrefutable: bool,
    bool_true: bool,
    bool_false: bool,
    variants: HashSet<String>,
    list_empty: bool,
    list_nonempty: bool,
    list_any: bool,
}

#[derive(Clone)]
struct FunctionVisibility {
    module: Vec<String>,
    qualified: String,
    is_pub: bool,
}

#[derive(Clone)]
struct TypeVisibility {
    module: Vec<String>,
    qualified: String,
    is_pub: bool,
}

#[derive(Clone)]
struct TraitVisibility {
    module: Vec<String>,
    qualified: String,
    is_pub: bool,
}

#[derive(Clone)]
struct FunctionInfo {
    name: String,
    module: Vec<String>,
    type_vars: Vec<TypeVar>,
    bounds: Vec<(usize, Vec<String>)>,
    params: Vec<Type>,
    ret: Type,
    span: Span,
    decl: FnDecl,
}

struct Checker {
    next_var: u32,
    subst: HashMap<TypeVar, Type>,
    type_defs: HashMap<String, TypeDef>,
    type_order: Vec<String>,
    globals: HashMap<String, Scheme>,
    locals: Vec<HashMap<String, Scheme>>,
    current_return: Vec<Type>,
    borrow_only: bool,
    functions: Vec<FunctionInfo>,
    resolving_types: HashSet<String>,
    rigid: HashSet<TypeVar>,
    var_bounds: HashMap<TypeVar, HashSet<String>>,
    var_names: HashMap<TypeVar, String>,
    constraints: Vec<(TypeVar, Vec<String>, Span)>,
    traits: HashMap<String, TraitDef>,
    trait_method_names: HashSet<String>,
    impls: Vec<ImplDef>,
    relations: HashMap<String, RelationInfo>,
    linear_types: HashSet<String>,
    owners: Vec<HashMap<String, OwnedVar>>,
    borrows: Vec<Vec<BorrowRecord>>,
    current_ref_params: Vec<Vec<RefParam>>,
    function_modules: HashMap<String, FunctionVisibility>,
    qualified_functions: HashMap<String, FunctionVisibility>,
    type_modules: HashMap<String, TypeVisibility>,
    qualified_types: HashMap<String, TypeVisibility>,
    variant_types: HashMap<String, TypeVisibility>,
    trait_modules: HashMap<String, TraitVisibility>,
    qualified_traits: HashMap<String, TraitVisibility>,
    module_imports: HashMap<Vec<String>, HashMap<String, String>>,
    module_type_imports: HashMap<Vec<String>, HashMap<String, String>>,
    module_trait_imports: HashMap<Vec<String>, HashMap<String, String>>,
    current_module: Vec<String>,
    current_block_tail: Vec<Stmt>,
    next_borrow_id: u64,
    last_borrow_id: Option<u64>,
    current_stmt_index: usize,
    direct_lambda: bool,
}

/// Why two types failed to unify.
///
/// The message is still formatted at the failure site (it carries the two types),
/// but the *kind* is typed, so the diagnostic gets a code from the fact rather
/// than from a substring of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum UnifyError {
    /// Same shape, different number of parts (function arguments, ADT arguments).
    Arity(String),
    /// Everything else: incompatible types, kinds, lifetimes, record fields.
    Mismatch(String),
}

impl UnifyError {
    fn mismatch(message: impl Into<String>) -> Self {
        Self::Mismatch(message.into())
    }
    fn code(&self) -> ErrorCode {
        match self {
            UnifyError::Arity(_) => ErrorCode::Arity,
            UnifyError::Mismatch(_) => ErrorCode::TypeMismatch,
        }
    }

    fn message(&self) -> &str {
        match self {
            UnifyError::Arity(message) | UnifyError::Mismatch(message) => message,
        }
    }
}

/// A bare message carries no kind, so it is treated as a mismatch.
impl From<&str> for UnifyError {
    fn from(message: &str) -> Self {
        UnifyError::Mismatch(message.to_string())
    }
}

impl From<String> for UnifyError {
    fn from(message: String) -> Self {
        UnifyError::Mismatch(message)
    }
}

impl Checker {
    fn new() -> Self {
        Self {
            next_var: 0,
            subst: HashMap::new(),
            type_defs: HashMap::new(),
            type_order: Vec::new(),
            globals: HashMap::new(),
            locals: Vec::new(),
            current_return: Vec::new(),
            borrow_only: false,
            functions: Vec::new(),
            resolving_types: HashSet::new(),
            rigid: HashSet::new(),
            var_bounds: HashMap::new(),
            var_names: HashMap::new(),
            constraints: Vec::new(),
            traits: HashMap::new(),
            trait_method_names: HashSet::new(),
            impls: Vec::new(),
            relations: HashMap::new(),
            linear_types: ["File".to_string(), "Task".to_string()]
                .into_iter()
                .collect(),
            owners: Vec::new(),
            borrows: Vec::new(),
            current_ref_params: Vec::new(),
            function_modules: HashMap::new(),
            qualified_functions: HashMap::new(),
            type_modules: HashMap::new(),
            qualified_types: HashMap::new(),
            variant_types: HashMap::new(),
            trait_modules: HashMap::new(),
            qualified_traits: HashMap::new(),
            module_imports: HashMap::new(),
            module_type_imports: HashMap::new(),
            module_trait_imports: HashMap::new(),
            current_module: Vec::new(),
            current_block_tail: Vec::new(),
            next_borrow_id: 1,
            last_borrow_id: None,
            current_stmt_index: 0,
            direct_lambda: false,
        }
    }

    fn check_program_all(mut self, program: &Program) -> CheckReport {
        let mut errors = Vec::new();
        macro_rules! phase {
            ($expr:expr) => {
                if let Err(error) = $expr {
                    errors.push(error);
                    return CheckReport {
                        output: CheckOutput::default(),
                        errors,
                    };
                }
            };
        }
        phase!(self.collect_type_defs(program));
        phase!(self.resolve_all_type_defs());
        self.check_type_attributes(&mut errors);
        self.install_builtins();
        phase!(self.install_constructors());
        phase!(self.collect_traits(program));
        phase!(self.collect_functions(program));
        phase!(self.collect_impls(program));
        phase!(self.collect_relations(program));
        self.check_functions(&mut errors);
        if let Err(error) = self.solve_bounds() {
            errors.push(error);
        }
        CheckReport {
            output: self.output(),
            errors,
        }
    }

    fn output(&self) -> CheckOutput {
        let mut functions = Vec::new();
        for function in &self.functions {
            let names: HashMap<TypeVar, String> = function
                .type_vars
                .iter()
                .zip(function.decl.type_params.iter())
                .map(|(var, param)| (*var, param.name.name.clone()))
                .collect();
            let rendered_params = function
                .params
                .iter()
                .map(|ty| self.display_type(&self.resolve(ty), &names))
                .collect::<Vec<_>>();
            let params = rendered_params.join(", ");
            let inner_ret = self.display_type(&self.resolve(&function.ret), &names);
            let ret = if function.decl.is_async {
                format!("Task[{inner_ret}]")
            } else {
                inner_ret
            };
            let mut generic_parts = function
                .decl
                .lifetimes
                .iter()
                .map(|lifetime| format!("'{lifetime}"))
                .collect::<Vec<_>>();
            generic_parts.extend(function.decl.type_params.iter().map(|param| {
                if param.bounds.is_empty() {
                    param.name.name.clone()
                } else {
                    format!(
                        "{}: {}",
                        param.name.name,
                        param
                            .bounds
                            .iter()
                            .map(|bound| bound.name.as_str())
                            .collect::<Vec<_>>()
                            .join(" + ")
                    )
                }
            }));
            let generics = if generic_parts.is_empty() {
                String::new()
            } else {
                format!("[{}]", generic_parts.join(", "))
            };
            let inputs = rendered_params.join(" ");
            functions.push(CheckedFunction {
                name: function.name.clone(),
                signature: format!("{generics}({params}) -> {ret}"),
                effect: if inputs.is_empty() {
                    format!("(..a -- ..a {ret})")
                } else {
                    format!("(..a {inputs} -- ..a {ret})")
                },
            });
        }
        CheckOutput { functions }
    }

    fn display_type(&self, ty: &Type, names: &HashMap<TypeVar, String>) -> String {
        match ty {
            Type::Var(var) => names
                .get(var)
                .cloned()
                .unwrap_or_else(|| format!("t{}", var.0)),
            Type::Int(width) => width.name().to_string(),
            Type::Float => "Float".into(),
            Type::Bool => "Bool".into(),
            Type::Str => "Str".into(),
            Type::Char => "Char".into(),
            Type::Bytes => "Bytes".into(),
            Type::Unit => "()".into(),
            Type::Never => "Never".into(),
            Type::List(inner) => format!("[{}]", self.display_type(inner, names)),
            Type::Tuple(items) => format!(
                "({})",
                items
                    .iter()
                    .map(|item| self.display_type(item, names))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Type::Record { fields, tail } => {
                let mut parts = fields
                    .iter()
                    .map(|(name, ty)| format!("{name}: {}", self.display_type(ty, names)))
                    .collect::<Vec<_>>();
                if let Some(tail) = tail {
                    let label = names
                        .get(tail)
                        .cloned()
                        .unwrap_or_else(|| format!("t{}", tail.0));
                    parts.push(format!("..{label}"));
                }
                format!("%{{{}}}", parts.join(", "))
            }
            Type::Ref {
                mutable,
                lifetime,
                inner,
            } => format!(
                "&{}{}{}",
                lifetime
                    .as_ref()
                    .map(|lifetime| format!("'{lifetime} "))
                    .unwrap_or_default(),
                if *mutable { "mut " } else { "" },
                self.display_type(inner, names)
            ),
            Type::Linear { inner, .. } => {
                format!("Linear<{}>", self.display_type(inner, names))
            }
            Type::Function(args, result) => format!(
                "({}) -> {}",
                args.iter()
                    .map(|arg| self.display_type(arg, names))
                    .collect::<Vec<_>>()
                    .join(", "),
                self.display_type(result, names)
            ),
            Type::Adt(name, args) => {
                if args.is_empty() {
                    name.clone()
                } else {
                    format!(
                        "{name}[{}]",
                        args.iter()
                            .map(|arg| self.display_type(arg, names))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Types: collection and resolution
    // ------------------------------------------------------------------

    fn collect_type_defs(&mut self, program: &Program) -> Result<(), TypeError> {
        let mut decls = Vec::new();
        collect_type_decls_with_modules(&program.items, &mut Vec::new(), &mut decls);

        for (decl, module) in decls {
            let name = decl.name.name.clone();
            if self.type_defs.contains_key(&name) {
                return Err(Diagnostic::duplicate(
                    format!("type `{name}` is already declared"),
                    decl.name.span,
                ));
            }

            let params = decl
                .params
                .iter()
                .map(|_| self.fresh_var())
                .collect::<Vec<_>>();
            let param_names = decl.params.iter().map(|p| p.name.clone()).collect();

            let kind = match &decl.value {
                TypeExpr::Sum { .. } => TypeKind::Adt,
                TypeExpr::Named { path, .. }
                    if path
                        .last()
                        .is_some_and(|segment| segment.name == decl.name.name) =>
                {
                    TypeKind::Adt
                }
                TypeExpr::Record { .. } => TypeKind::Record,
                _ => TypeKind::Alias,
            };

            if decl.is_linear {
                self.linear_types.insert(name.clone());
            }

            self.type_defs.insert(
                name.clone(),
                TypeDef {
                    params,
                    param_names,
                    kind,
                    body: TypeBody::Pending,
                    expr: Some(decl.value.clone()),
                    attributes: decl.attributes.clone(),
                },
            );
            let qualified = if module.is_empty() {
                name.clone()
            } else {
                format!("{}::{}", module.join("::"), name)
            };
            let visibility = TypeVisibility {
                module: module.clone(),
                qualified: qualified.clone(),
                is_pub: decl.is_pub,
            };
            self.type_modules.insert(name.clone(), visibility.clone());
            self.qualified_types.insert(qualified, visibility.clone());
            let variants: Vec<String> = match &decl.value {
                TypeExpr::Sum { variants, .. } => variants
                    .iter()
                    .filter_map(|variant| match variant {
                        TypeExpr::Named { path, .. } => {
                            path.last().map(|segment| segment.name.clone())
                        }
                        _ => None,
                    })
                    .collect(),
                TypeExpr::Named { path, .. }
                    if path.last().is_some_and(|segment| segment.name == name) =>
                {
                    vec![name.clone()]
                }
                _ => Vec::new(),
            };
            for variant in variants {
                self.variant_types.insert(variant, visibility.clone());
            }
            self.type_order.push(name);
        }

        let mut uses = HashMap::new();
        collect_use_decls(&program.items, &mut Vec::new(), &mut uses);
        self.resolve_type_uses(uses)?;
        Ok(())
    }

    fn resolve_type_uses(
        &mut self,
        uses: HashMap<Vec<String>, Vec<pl_ast::UseDecl>>,
    ) -> Result<(), TypeError> {
        for (module, declarations) in uses {
            let mut imports = HashMap::new();
            for use_decl in declarations {
                let segments: Vec<String> = use_decl
                    .path
                    .iter()
                    .map(|segment| segment.name.clone())
                    .collect();
                if use_decl.glob {
                    let target_module = segments;
                    for (qualified, item) in &self.qualified_types {
                        if item.module == target_module && item.is_pub {
                            let alias = qualified
                                .rsplit("::")
                                .next()
                                .unwrap_or(qualified)
                                .to_string();
                            imports.insert(alias, qualified.clone());
                        }
                    }
                    continue;
                }
                let Some((name, _)) = segments.split_last() else {
                    continue;
                };
                let qualified = segments.join("::");
                let Some(item) = self.qualified_types.get(&qualified) else {
                    continue;
                };
                if !item.is_pub && item.module != module {
                    return Err(Diagnostic::visibility(
                        format!("`{qualified}` is not a public type"),
                        use_decl.span,
                    ));
                }
                let local = use_decl
                    .alias
                    .as_ref()
                    .map(|alias| alias.name.clone())
                    .unwrap_or_else(|| name.clone());
                imports.insert(local, qualified);
            }
            self.module_type_imports.insert(module, imports);
        }
        Ok(())
    }

    fn variant_visible_from(&self, name: &str, qualified: bool) -> bool {
        let Some(parent) = self.variant_types.get(name) else {
            return true;
        };
        if parent.module.is_empty()
            || parent.module == self.current_module
            || self.current_module.starts_with(&parent.module)
        {
            return true;
        }
        if !parent.is_pub {
            return false;
        }
        if qualified {
            return true;
        }
        self.module_type_imports
            .get(&self.current_module)
            .is_some_and(|imports| {
                imports
                    .values()
                    .any(|qualified| qualified == &parent.qualified)
            })
    }

    fn type_visible_from(&self, name: &str, full: &str) -> bool {
        let visibility = self
            .qualified_types
            .get(full)
            .or_else(|| self.type_modules.get(name));
        let Some(visibility) = visibility else {
            return true;
        };
        if visibility.module.is_empty() {
            return true;
        }
        if visibility.module == self.current_module
            || self.current_module.starts_with(&visibility.module)
        {
            return true;
        }
        if !visibility.is_pub {
            return false;
        }
        if full == visibility.qualified && full.contains("::") {
            return true;
        }
        self.module_type_imports
            .get(&self.current_module)
            .is_some_and(|imports| {
                imports
                    .values()
                    .any(|qualified| qualified == &visibility.qualified)
            })
    }

    fn resolve_all_type_defs(&mut self) -> Result<(), TypeError> {
        for name in self.type_order.clone() {
            if let Some(visibility) = self.type_modules.get(&name) {
                self.current_module = visibility.module.clone();
            }
            self.resolve_type_body(&name)?;
        }
        Ok(())
    }

    fn resolve_type_body(&mut self, name: &str) -> Result<Type, TypeError> {
        let (kind, expr, params, param_names, cached) = {
            let def = self.type_defs.get(name).ok_or_else(|| {
                Diagnostic::unknown_name(format!("unknown type `{name}`"), Span::default())
                    .with_code(ErrorCode::UnknownName)
            })?;
            (
                def.kind,
                def.expr.clone(),
                def.params.clone(),
                def.param_names.clone(),
                def.body.clone(),
            )
        };

        match cached {
            TypeBody::Pending => {}
            TypeBody::Alias(ty) => return Ok(ty),
            TypeBody::Record { fields, tail } => {
                return Ok(Type::Record { fields, tail });
            }
            TypeBody::Adt(_) => {
                return Ok(Type::Adt(
                    name.to_string(),
                    params.into_iter().map(Type::Var).collect(),
                ));
            }
        }

        if !self.resolving_types.insert(name.to_string()) {
            return Err(Diagnostic::declaration(
                format!("cyclic type `{name}`"),
                Span::default(),
            ));
        }

        let Some(expr) = expr else {
            self.resolving_types.remove(name);
            return Err(Diagnostic::declaration(
                format!("type `{name}` has no body"),
                Span::default(),
            ));
        };

        let param_map: HashMap<String, TypeVar> = param_names
            .iter()
            .cloned()
            .zip(params.iter().copied())
            .collect();

        let result = match kind {
            TypeKind::Adt => {
                let variants: Vec<TypeExpr> = match &expr {
                    TypeExpr::Sum { variants, .. } => variants.clone(),
                    TypeExpr::Named { .. } => vec![expr.clone()],
                    _ => {
                        self.resolving_types.remove(name);
                        return Err(Diagnostic::declaration(
                            "an ADT must be a sum of variants",
                            expr.span(),
                        ));
                    }
                };
                let mut defs = Vec::new();
                for variant in &variants {
                    let TypeExpr::Named { path, args, .. } = variant else {
                        self.resolving_types.remove(name);
                        return Err(Diagnostic::declaration(
                            "an ADT variant must have a name",
                            variant.span(),
                        ));
                    };
                    let Some(variant_name) = path.last().map(|p| p.name.clone()) else {
                        self.resolving_types.remove(name);
                        return Err(Diagnostic::declaration(
                            "empty variant name",
                            variant.span(),
                        ));
                    };
                    let mut fields = Vec::new();
                    for arg in args {
                        fields.push(self.resolve_type_expr(arg, &param_map)?);
                    }
                    defs.push(VariantDef {
                        name: variant_name,
                        fields,
                    });
                }
                self.type_defs.get_mut(name).unwrap().body = TypeBody::Adt(defs.clone());
                Type::Adt(
                    name.to_string(),
                    params.iter().copied().map(Type::Var).collect(),
                )
            }
            TypeKind::Record => {
                let TypeExpr::Record {
                    fields, open, tail, ..
                } = &expr
                else {
                    self.resolving_types.remove(name);
                    return Err(Diagnostic::type_mismatch("expected a record", expr.span()));
                };
                let mut resolved = Vec::new();
                for (field, ty) in fields {
                    resolved.push((field.name.clone(), self.resolve_type_expr(ty, &param_map)?));
                }
                let tail = if *open {
                    match tail {
                        Some(ident) => Some(*param_map.get(&ident.name).ok_or_else(|| {
                            Diagnostic::declaration(
                                format!("row variable `{}` is not declared", ident.name),
                                ident.span,
                            )
                        })?),
                        None => Some(self.fresh_var()),
                    }
                } else {
                    None
                };
                self.type_defs.get_mut(name).unwrap().body = TypeBody::Record {
                    fields: resolved.clone(),
                    tail,
                };
                Type::Record {
                    fields: resolved,
                    tail,
                }
            }
            TypeKind::Alias => {
                let ty = self.resolve_type_expr(&expr, &param_map)?;
                self.type_defs.get_mut(name).unwrap().body = TypeBody::Alias(ty.clone());
                ty
            }
        };

        self.resolving_types.remove(name);
        Ok(result)
    }

    fn resolve_type_expr(
        &mut self,
        expr: &TypeExpr,
        params: &HashMap<String, TypeVar>,
    ) -> Result<Type, TypeError> {
        match expr {
            TypeExpr::Function {
                params: fn_params,
                ret,
                ..
            } => {
                let param_types = fn_params
                    .iter()
                    .map(|param| self.resolve_type_expr(param, params))
                    .collect::<Result<Vec<_>, _>>()?;
                let ret = self.resolve_type_expr(ret, params)?;
                Ok(Type::Function(param_types, Box::new(ret)))
            }
            TypeExpr::Named { path, args, span } => {
                let Some(name) = path.last().map(|p| p.name.clone()) else {
                    return Err(Diagnostic::declaration("empty type name", *span));
                };
                let full = path
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect::<Vec<_>>()
                    .join("::");
                if !self.type_visible_from(&name, &full) {
                    return Err(Diagnostic::visibility(
                        format!("type `{full}` is not visible from the current module"),
                        *span,
                    ));
                }

                if let Some(def) = self.type_defs.get(&name) {
                    if def.params.len() != args.len() {
                        return Err(Diagnostic::arity(
                            format!(
                                "type `{name}` expects {} parameters, got {}",
                                def.params.len(),
                                args.len()
                            ),
                            *span,
                        ));
                    }
                    let kind = def.kind;
                    let def_params = def.params.clone();

                    let mut resolved_args = Vec::new();
                    for arg in args {
                        resolved_args.push(self.resolve_type_expr(arg, params)?);
                    }

                    if kind == TypeKind::Adt {
                        return Ok(Type::Adt(name, resolved_args));
                    }

                    let body = self.resolve_type_body(&name)?;
                    let map: HashMap<TypeVar, Type> =
                        def_params.into_iter().zip(resolved_args).collect();
                    let substituted = subst_type(&body, &map);
                    if self.linear_types.contains(&name) {
                        return Ok(Type::Linear {
                            name,
                            inner: Box::new(substituted),
                        });
                    }
                    return Ok(substituted);
                }

                if !args.is_empty() {
                    let mut resolved = Vec::new();
                    for arg in args {
                        resolved.push(self.resolve_type_expr(arg, params)?);
                    }
                    return match name.as_str() {
                        "List" | "Vec" if resolved.len() == 1 => {
                            Ok(Type::List(Box::new(resolved.remove(0))))
                        }
                        "Option" if resolved.len() == 1 => Ok(Type::Adt("Option".into(), resolved)),
                        "Result" if resolved.len() == 2 => Ok(Type::Adt("Result".into(), resolved)),
                        "Task" if resolved.len() == 1 => Ok(Type::Adt("Task".into(), resolved)),
                        "Chan" if resolved.len() == 1 => Ok(Type::Adt("Chan".into(), resolved)),
                        "Mutex" if resolved.len() == 1 => Ok(Type::Adt("Mutex".into(), resolved)),
                        "RwLock" if resolved.len() == 1 => Ok(Type::Adt("RwLock".into(), resolved)),
                        "Shared" if resolved.len() == 1 => Ok(Type::Adt("Shared".into(), resolved)),
                        "TcpListener" if resolved.is_empty() => {
                            Ok(Type::Adt("TcpListener".into(), Vec::new()))
                        }
                        "TcpStream" if resolved.is_empty() => {
                            Ok(Type::Adt("TcpStream".into(), Vec::new()))
                        }
                        _ => {
                            let mut message = format!("unknown type `{name}`");
                            if let Some(suggestion) = self.suggest_type(&name) {
                                message.push_str(&format!("; did you mean `{suggestion}`?"));
                            }
                            Err(Diagnostic::unknown_name(message, *span)
                                .with_code(ErrorCode::UnknownName))
                        }
                    };
                }

                if let Some(var) = params.get(&name) {
                    return Ok(Type::Var(*var));
                }

                match name.as_str() {
                    "Int" => Ok(Type::Int(IntWidth::I64)),
                    "i8" => Ok(Type::Int(IntWidth::I8)),
                    "i16" => Ok(Type::Int(IntWidth::I16)),
                    "i32" => Ok(Type::Int(IntWidth::I32)),
                    "i64" => Ok(Type::Int(IntWidth::I64)),
                    "u8" => Ok(Type::Int(IntWidth::U8)),
                    "u16" => Ok(Type::Int(IntWidth::U16)),
                    "u32" => Ok(Type::Int(IntWidth::U32)),
                    "u64" => Ok(Type::Int(IntWidth::U64)),
                    "Float" | "f64" => Ok(Type::Float),
                    "Bool" => Ok(Type::Bool),
                    "Str" => Ok(Type::Str),
                    "Char" => Ok(Type::Char),
                    "Bytes" => Ok(Type::Bytes),
                    "Unit" => Ok(Type::Unit),
                    "Error" => Ok(Type::Adt("Error".into(), Vec::new())),
                    "File" => Ok(Type::Adt("File".into(), Vec::new())),
                    "Option" => Ok(Type::Adt("Option".into(), Vec::new())),
                    "Result" => Ok(Type::Adt("Result".into(), Vec::new())),
                    _ => {
                        let mut message = format!("unknown type `{name}`");
                        if let Some(suggestion) = self.suggest_type(&name) {
                            message.push_str(&format!("; did you mean `{suggestion}`?"));
                        }
                        Err(Diagnostic::unknown_name(message, *span)
                            .with_code(ErrorCode::UnknownName))
                    }
                }
            }
            TypeExpr::List { inner, .. } => {
                Ok(Type::List(Box::new(self.resolve_type_expr(inner, params)?)))
            }
            TypeExpr::Record {
                fields, open, tail, ..
            } => {
                let mut resolved = Vec::new();
                for (name, ty) in fields {
                    resolved.push((name.name.clone(), self.resolve_type_expr(ty, params)?));
                }
                let tail = if *open {
                    match tail {
                        Some(ident) => Some(*params.get(&ident.name).ok_or_else(|| {
                            Diagnostic::declaration(
                                format!("row variable `{}` is not declared", ident.name),
                                ident.span,
                            )
                        })?),
                        None => Some(self.fresh_var()),
                    }
                } else {
                    None
                };
                Ok(Type::Record {
                    fields: resolved,
                    tail,
                })
            }
            TypeExpr::Tuple { items, .. } => {
                let mut resolved = Vec::new();
                for item in items {
                    resolved.push(self.resolve_type_expr(item, params)?);
                }
                Ok(Type::Tuple(resolved))
            }
            TypeExpr::Unit { .. } => Ok(Type::Unit),
            TypeExpr::Sum { span, .. } => Err(Diagnostic::declaration(
                "type sums are only allowed in a `type` declaration",
                *span,
            )),
            TypeExpr::Ref {
                mutable,
                lifetime,
                inner,
                ..
            } => Ok(Type::Ref {
                mutable: *mutable,
                lifetime: lifetime.clone(),
                inner: Box::new(self.resolve_type_expr(inner, params)?),
            }),
        }
    }

    // ------------------------------------------------------------------
    // Constructors, builtins, functions
    // ------------------------------------------------------------------

    fn install_constructors(&mut self) -> Result<(), TypeError> {
        // Built-in Option/Result unless the user has redefined them.
        self.install_builtin_constructor("None", 0, "Option", 1, 0);
        self.install_builtin_constructor("Some", 1, "Option", 1, 0);
        self.install_builtin_constructor("Ok", 1, "Result", 2, 0);
        self.install_builtin_constructor("Err", 1, "Result", 2, 1);

        for name in self.type_order.clone() {
            let (params, body) = {
                let def = self.type_defs.get(&name).unwrap();
                (def.params.clone(), def.body.clone())
            };
            let TypeBody::Adt(variants) = body else {
                continue;
            };

            let result = Type::Adt(name, params.iter().copied().map(Type::Var).collect());
            for variant in variants {
                let ty = if variant.fields.is_empty() {
                    result.clone()
                } else {
                    Type::Function(variant.fields, Box::new(result.clone()))
                };
                self.globals.insert(
                    variant.name,
                    Scheme {
                        vars: params.clone(),
                        ty,
                        bounds: Vec::new(),
                    },
                );
            }
        }

        Ok(())
    }

    fn install_builtin_constructor(
        &mut self,
        name: &str,
        arity: usize,
        adt: &str,
        adt_arity: usize,
        arg_index: usize,
    ) {
        if self.globals.contains_key(name) {
            return;
        }
        let params = (0..adt_arity).map(|_| self.fresh_var()).collect::<Vec<_>>();
        let result = Type::Adt(
            adt.to_string(),
            params.iter().copied().map(Type::Var).collect(),
        );
        let ty = if arity == 0 {
            result
        } else {
            let args = (0..arity)
                .map(|offset| Type::Var(params[arg_index + offset]))
                .collect::<Vec<_>>();
            Type::Function(args, Box::new(result))
        };
        self.globals.insert(
            name.to_string(),
            Scheme {
                vars: params,
                ty,
                bounds: Vec::new(),
            },
        );
    }

    fn install_builtins(&mut self) {
        self.install_poly("println", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Unit))
        });
        self.install_poly("print", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Unit))
        });
        self.install_poly("len", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Int(IntWidth::I64)))
        });
        self.install_poly("clone", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Var(vars[0])))
        });
        self.install_poly("each", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Unit)),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("cancel", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("Task".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("chan", 1, |_, vars| {
            Type::Function(
                Vec::new(),
                Box::new(Type::Adt("Chan".into(), vec![Type::Var(vars[0])])),
            )
        });
        self.install_poly("send", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::Adt("Chan".into(), vec![Type::Var(vars[0])]),
                    Type::Var(vars[0]),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("recv", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("Chan".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("mutex", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0])],
                Box::new(Type::Adt("Mutex".into(), vec![Type::Var(vars[0])])),
            )
        });
        self.install_poly("mutex_get", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("Mutex".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("mutex_set", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::Adt("Mutex".into(), vec![Type::Var(vars[0])]),
                    Type::Var(vars[0]),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("mutex_update", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::Adt("Mutex".into(), vec![Type::Var(vars[0])]),
                    Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Var(vars[0]))),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("rwlock", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0])],
                Box::new(Type::Adt("RwLock".into(), vec![Type::Var(vars[0])])),
            )
        });
        self.install_poly("rw_read", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("RwLock".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("rw_write", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::Adt("RwLock".into(), vec![Type::Var(vars[0])]),
                    Type::Var(vars[0]),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("shared", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0])],
                Box::new(Type::Adt("Shared".into(), vec![Type::Var(vars[0])])),
            )
        });
        self.install_poly("shared_get", 1, |_, vars| {
            Type::Function(
                vec![Type::Adt("Shared".into(), vec![Type::Var(vars[0])])],
                Box::new(Type::Var(vars[0])),
            )
        });
        for (name, params, ret) in [
            (
                "tcp_listen",
                vec![Type::Str],
                Type::Adt("TcpListener".into(), Vec::new()),
            ),
            (
                "tcp_accept",
                vec![Type::Adt("TcpListener".into(), Vec::new())],
                Type::Adt("TcpStream".into(), Vec::new()),
            ),
            (
                "tcp_read",
                vec![Type::Adt("TcpStream".into(), Vec::new())],
                Type::Str,
            ),
            (
                "tcp_read_line",
                vec![Type::Adt("TcpStream".into(), Vec::new())],
                Type::Str,
            ),
            (
                "tcp_write",
                vec![Type::Adt("TcpStream".into(), Vec::new()), Type::Str],
                Type::Unit,
            ),
            (
                "tcp_local_addr",
                vec![Type::Adt("TcpListener".into(), Vec::new())],
                Type::Str,
            ),
            (
                "tcp_listener_nonblocking",
                vec![Type::Adt("TcpListener".into(), Vec::new()), Type::Bool],
                Type::Unit,
            ),
            (
                "tcp_stream_nonblocking",
                vec![Type::Adt("TcpStream".into(), Vec::new()), Type::Bool],
                Type::Unit,
            ),
            (
                "tcp_accept_opt",
                vec![Type::Adt("TcpListener".into(), Vec::new())],
                Type::Adt(
                    "Option".into(),
                    vec![Type::Adt("TcpStream".into(), Vec::new())],
                ),
            ),
            (
                "tcp_read_opt",
                vec![Type::Adt("TcpStream".into(), Vec::new())],
                Type::Adt("Option".into(), vec![Type::Str]),
            ),
            ("os_env", vec![Type::Str], Type::Str),
        ] {
            self.install_poly(name, 0, |_, _| {
                Type::Function(params.clone(), Box::new(ret.clone()))
            });
        }
        self.install_poly("tcp_close", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Unit))
        });
        self.install_poly("map", 2, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Var(vars[1]))),
                ],
                Box::new(Type::List(Box::new(Type::Var(vars[1])))),
            )
        });
        self.install_poly("where", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Bool)),
                ],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        // `filter` is an alias of `where`; add it separately with the same type.
        if let Some(where_scheme) = self.globals.get("where").cloned() {
            self.globals.insert("filter".into(), where_scheme);
        }
        self.install_poly("fold", 2, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Var(vars[1]),
                    Type::Function(
                        vec![Type::Var(vars[1]), Type::Var(vars[0])],
                        Box::new(Type::Var(vars[1])),
                    ),
                ],
                Box::new(Type::Var(vars[1])),
            )
        });
        self.install_poly("sum", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0])))],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("sum", vec![(0, vec!["Sum"])]);
        self.install_poly("odd", 0, |_, _| {
            Type::Function(vec![Type::Int(IntWidth::I64)], Box::new(Type::Bool))
        });
        self.install_poly("even", 0, |_, _| {
            Type::Function(vec![Type::Int(IntWidth::I64)], Box::new(Type::Bool))
        });
        self.install_poly("push", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0]))), Type::Var(vars[0])],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        self.install_poly("range", 0, |_, _| {
            Type::Function(
                vec![Type::Int(IntWidth::I64), Type::Int(IntWidth::I64)],
                Box::new(Type::List(Box::new(Type::Int(IntWidth::I64)))),
            )
        });
        self.install_poly("str", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Str))
        });
        if let Some(str_scheme) = self.globals.get("str").cloned() {
            self.globals.insert("show".into(), str_scheme);
        }
        self.install_poly("int", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Int(IntWidth::I64)))
        });
        self.set_bounds("int", vec![(0, vec!["ToInt"])]);
        self.install_poly("float", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Float))
        });
        self.set_bounds("float", vec![(0, vec!["ToFloat"])]);
        self.install_poly("head", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0])))],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("last", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0])))],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("reverse", 1, |_, vars| {
            Type::Function(
                vec![Type::List(Box::new(Type::Var(vars[0])))],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        self.install_poly("take", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Int(IntWidth::I64),
                ],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        self.install_poly("drop", 1, |_, vars| {
            Type::Function(
                vec![
                    Type::List(Box::new(Type::Var(vars[0]))),
                    Type::Int(IntWidth::I64),
                ],
                Box::new(Type::List(Box::new(Type::Var(vars[0])))),
            )
        });
        self.install_poly("join", 0, |_, _| {
            Type::Function(
                vec![Type::List(Box::new(Type::Str)), Type::Str],
                Box::new(Type::Str),
            )
        });
        self.install_poly("chars", 0, |_, _| {
            Type::Function(
                vec![Type::Ref {
                    mutable: false,
                    lifetime: None,
                    inner: Box::new(Type::Str),
                }],
                Box::new(Type::List(Box::new(Type::Char))),
            )
        });
        self.install_poly("sleep", 0, |_, _| {
            Type::Function(vec![Type::Int(IntWidth::I64)], Box::new(Type::Unit))
        });
        self.install_poly("assert", 0, |_, _| {
            Type::Function(vec![Type::Bool], Box::new(Type::Unit))
        });
        self.install_poly("panic", 0, |_, _| {
            Type::Function(vec![Type::Str], Box::new(Type::Never))
        });
        self.install_poly("exit", 0, |_, _| {
            Type::Function(vec![Type::Int(IntWidth::I64)], Box::new(Type::Never))
        });
        self.install_poly("assert_eq", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("min", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("max", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.install_poly("abs", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Var(vars[0])))
        });
        self.set_bounds("abs", vec![(0, vec!["Num"])]);
        self.install_poly("type_of", 1, |_, vars| {
            Type::Function(vec![Type::Var(vars[0])], Box::new(Type::Str))
        });

        let shared = |inner: Type| Type::Ref {
            mutable: false,
            lifetime: None,
            inner: Box::new(inner),
        };
        let i64_ty = || Type::Int(IntWidth::I64);
        let fixed: Vec<(&str, Vec<Type>, Type)> = vec![
            ("read_file_bytes", vec![Type::Str], Type::Bytes),
            ("read_stdin_bytes", vec![], Type::Bytes),
            ("write_file_bytes", vec![Type::Str, Type::Bytes], Type::Unit),
            ("read_file", vec![Type::Str], Type::Str),
            ("write_file", vec![Type::Str, Type::Str], Type::Unit),
            ("file_exists", vec![Type::Str], Type::Bool),
            ("os_env", vec![Type::Str], Type::Str),
            ("os_raise", vec![i64_ty()], Type::Unit),
            ("bytes_len", vec![shared(Type::Bytes)], i64_ty()),
            ("bytes_get", vec![shared(Type::Bytes), i64_ty()], i64_ty()),
            (
                "bytes_slice",
                vec![shared(Type::Bytes), i64_ty(), i64_ty()],
                Type::Bytes,
            ),
            (
                "bytes_concat",
                vec![shared(Type::Bytes), shared(Type::Bytes)],
                Type::Bytes,
            ),
            (
                "bytes_patch",
                vec![shared(Type::Bytes), i64_ty(), Type::Bytes],
                Type::Bytes,
            ),
            ("bytes_to_str", vec![shared(Type::Bytes)], Type::Str),
            ("str_bytes", vec![Type::Str], Type::Bytes),
            ("read_u32_le", vec![shared(Type::Bytes), i64_ty()], i64_ty()),
            (
                "write_u32_le",
                vec![shared(Type::Bytes), i64_ty(), i64_ty()],
                Type::Bytes,
            ),
            ("read_u64_le", vec![shared(Type::Bytes), i64_ty()], i64_ty()),
            (
                "write_u64_le",
                vec![shared(Type::Bytes), i64_ty(), i64_ty()],
                Type::Bytes,
            ),
            (
                "elf_section_offset",
                vec![shared(Type::Bytes), shared(Type::Str)],
                i64_ty(),
            ),
            (
                "elf_section_size",
                vec![shared(Type::Bytes), shared(Type::Str)],
                i64_ty(),
            ),
            (
                "elf_section_addr",
                vec![shared(Type::Bytes), shared(Type::Str)],
                i64_ty(),
            ),
            ("elf_is_valid", vec![shared(Type::Bytes)], Type::Bool),
            (
                "elf_section_exists",
                vec![shared(Type::Bytes), shared(Type::Str)],
                Type::Bool,
            ),
            (
                "split",
                vec![shared(Type::Str), Type::Str],
                Type::List(Box::new(Type::Str)),
            ),
            ("trim", vec![shared(Type::Str)], Type::Str),
            (
                "starts_with",
                vec![shared(Type::Str), Type::Str],
                Type::Bool,
            ),
            ("ends_with", vec![shared(Type::Str), Type::Str], Type::Bool),
            (
                "replace",
                vec![shared(Type::Str), Type::Str, Type::Str],
                Type::Str,
            ),
            (
                "slice",
                vec![shared(Type::Str), i64_ty(), i64_ty()],
                Type::Str,
            ),
            ("parse_int", vec![shared(Type::Str)], i64_ty()),
            ("parse_float", vec![shared(Type::Str)], Type::Float),
            (
                "split_whitespace",
                vec![shared(Type::Str)],
                Type::List(Box::new(Type::Str)),
            ),
            ("fmt_hex", vec![i64_ty()], Type::Str),
            ("fmt_bin", vec![i64_ty()], Type::Str),
            ("fmt_fixed", vec![Type::Float, i64_ty()], Type::Str),
        ];
        for (name, params, ret) in fixed {
            self.install_poly(name, 0, |_, _| {
                Type::Function(params.clone(), Box::new(ret.clone()))
            });
        }

        self.install_poly("open", 0, |_, _| {
            Type::Function(
                vec![Type::Str],
                Box::new(Type::Adt("File".into(), Vec::new())),
            )
        });
        self.install_poly("read", 0, |_, _| {
            Type::Function(
                vec![Type::Ref {
                    mutable: false,
                    lifetime: None,
                    inner: Box::new(Type::Adt("File".into(), Vec::new())),
                }],
                Box::new(Type::Str),
            )
        });
        self.install_poly("create", 0, |_, _| {
            Type::Function(
                vec![Type::Str],
                Box::new(Type::Adt("File".into(), Vec::new())),
            )
        });
        self.install_poly("write", 0, |_, _| {
            Type::Function(
                vec![
                    Type::Ref {
                        mutable: true,
                        lifetime: None,
                        inner: Box::new(Type::Adt("File".into(), Vec::new())),
                    },
                    Type::Str,
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("read_line", 0, |_, _| {
            Type::Function(
                vec![Type::Ref {
                    mutable: true,
                    lifetime: None,
                    inner: Box::new(Type::Adt("File".into(), Vec::new())),
                }],
                Box::new(Type::Str),
            )
        });
        self.install_poly("read_bytes", 0, |_, _| {
            Type::Function(
                vec![
                    Type::Ref {
                        mutable: true,
                        lifetime: None,
                        inner: Box::new(Type::Adt("File".into(), Vec::new())),
                    },
                    Type::Int(IntWidth::I64),
                ],
                Box::new(Type::Str),
            )
        });
        self.install_poly("seek", 0, |_, _| {
            Type::Function(
                vec![
                    Type::Ref {
                        mutable: true,
                        lifetime: None,
                        inner: Box::new(Type::Adt("File".into(), Vec::new())),
                    },
                    Type::Int(IntWidth::I64),
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("truncate", 0, |_, _| {
            Type::Function(
                vec![Type::Ref {
                    mutable: true,
                    lifetime: None,
                    inner: Box::new(Type::Adt("File".into(), Vec::new())),
                }],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("append", 0, |_, _| {
            Type::Function(
                vec![
                    Type::Ref {
                        mutable: true,
                        lifetime: None,
                        inner: Box::new(Type::Adt("File".into(), Vec::new())),
                    },
                    Type::Str,
                ],
                Box::new(Type::Unit),
            )
        });
        self.install_poly("close", 0, |_, _| {
            Type::Function(
                vec![Type::Adt("File".into(), Vec::new())],
                Box::new(Type::Unit),
            )
        });

        // Built-in traits: methods and bounds.
        self.install_poly("eq", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Bool),
            )
        });
        self.set_bounds("eq", vec![(0, vec!["Eq"])]);

        self.install_poly("compare", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Int(IntWidth::I64)),
            )
        });
        self.set_bounds("compare", vec![(0, vec!["Ord"])]);

        self.install_poly("add", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("add", vec![(0, vec!["Add"])]);

        self.install_poly("sub", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("sub", vec![(0, vec!["Sub"])]);

        self.install_poly("mul", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("mul", vec![(0, vec!["Mul"])]);

        self.install_poly("div", 1, |_, vars| {
            Type::Function(
                vec![Type::Var(vars[0]), Type::Var(vars[0])],
                Box::new(Type::Var(vars[0])),
            )
        });
        self.set_bounds("div", vec![(0, vec!["Div"])]);

        self.set_bounds("assert_eq", vec![(0, vec!["Eq"])]);
        self.set_bounds("min", vec![(0, vec!["Ord"])]);
        self.set_bounds("max", vec![(0, vec!["Ord"])]);
        self.set_bounds("str", vec![(0, vec!["Show"])]);
        self.set_bounds("show", vec![(0, vec!["Show"])]);
    }

    fn install_poly(
        &mut self,
        name: &str,
        count: usize,
        build: impl FnOnce(&mut Self, &[TypeVar]) -> Type,
    ) {
        let vars = (0..count).map(|_| self.fresh_var()).collect::<Vec<_>>();
        let ty = build(self, &vars);
        self.globals.insert(
            name.to_string(),
            Scheme {
                vars,
                ty,
                bounds: Vec::new(),
            },
        );
    }

    fn set_bounds(&mut self, name: &str, bounds: Vec<(usize, Vec<&'static str>)>) {
        if let Some(scheme) = self.globals.get_mut(name) {
            scheme.bounds = bounds
                .into_iter()
                .map(|(index, traits)| {
                    (
                        index,
                        traits.into_iter().map(str::to_string).collect::<Vec<_>>(),
                    )
                })
                .collect();
        }
    }

    fn collect_traits(&mut self, program: &Program) -> Result<(), TypeError> {
        let mut decls = Vec::new();
        collect_trait_decls_with_modules(&program.items, &mut Vec::new(), &mut decls);

        for (decl, module) in decls {
            self.current_module = module.clone();
            let name = decl.name.name.clone();
            if self.traits.contains_key(&name) {
                return Err(Diagnostic::duplicate(
                    format!("trait `{name}` is already declared"),
                    decl.name.span,
                ));
            }
            if decl.params.len() != 1 {
                return Err(Diagnostic::declaration(
                    "in v1, a trait must have exactly one type parameter",
                    decl.name.span,
                ));
            }

            let param_var = self.fresh_var();
            let param_name = decl.params[0].name.clone();
            let param_map: HashMap<String, TypeVar> =
                [(param_name, param_var)].into_iter().collect();
            let mut methods = Vec::new();

            for method in &decl.methods {
                let method_name = method.name.name.clone();
                if self.globals.contains_key(&method_name) {
                    return Err(Diagnostic::duplicate(
                        format!("method `{method_name}` conflicts with an existing name"),
                        method.name.span,
                    ));
                }
                if !self.trait_method_names.insert(method_name.clone()) {
                    return Err(Diagnostic::duplicate(
                        format!("trait method `{method_name}` is already declared"),
                        method.name.span,
                    ));
                }

                let mut params = Vec::new();
                for param in &method.params {
                    params.push(self.resolve_type_expr(&param.ty, &param_map)?);
                }
                let ret = match &method.ret {
                    Some(ty) => self.resolve_type_expr(ty, &param_map)?,
                    None => Type::Unit,
                };

                self.globals.insert(
                    method_name.clone(),
                    Scheme {
                        vars: vec![param_var],
                        ty: Type::Function(params.clone(), Box::new(ret.clone())),
                        bounds: vec![(0, vec![name.clone()])],
                    },
                );
                methods.push(TraitMethodDef {
                    name: method_name,
                    params,
                    ret,
                    has_default: method.body.is_some(),
                });
            }

            self.rigid.insert(param_var);
            self.var_bounds
                .entry(param_var)
                .or_default()
                .insert(name.clone());
            for method in &decl.methods {
                if let Some(body) = &method.body {
                    let mut params = Vec::new();
                    for param in &method.params {
                        params.push(self.resolve_type_expr(&param.ty, &param_map)?);
                    }
                    let ret = match &method.ret {
                        Some(ty) => self.resolve_type_expr(ty, &param_map)?,
                        None => Type::Unit,
                    };
                    self.check_trait_default_body(body, &method.params, &params, &ret)?;
                }
            }

            let qualified = if module.is_empty() {
                name.clone()
            } else {
                format!("{}::{}", module.join("::"), name)
            };
            let visibility = TraitVisibility {
                module,
                qualified: qualified.clone(),
                is_pub: decl.is_pub,
            };
            self.trait_modules.insert(name.clone(), visibility.clone());
            self.qualified_traits.insert(qualified, visibility);
            self.traits.insert(name, TraitDef { param_var, methods });
        }

        let mut uses = HashMap::new();
        collect_use_decls(&program.items, &mut Vec::new(), &mut uses);
        self.resolve_trait_uses(uses)?;
        Ok(())
    }

    fn resolve_trait_uses(
        &mut self,
        uses: HashMap<Vec<String>, Vec<pl_ast::UseDecl>>,
    ) -> Result<(), TypeError> {
        for (module, declarations) in uses {
            let mut imports = HashMap::new();
            for use_decl in declarations {
                let segments: Vec<String> = use_decl
                    .path
                    .iter()
                    .map(|segment| segment.name.clone())
                    .collect();
                if use_decl.glob {
                    let target_module = segments;
                    for (qualified, item) in &self.qualified_traits {
                        if item.module == target_module && item.is_pub {
                            let alias = qualified
                                .rsplit("::")
                                .next()
                                .unwrap_or(qualified)
                                .to_string();
                            imports.insert(alias, qualified.clone());
                        }
                    }
                    continue;
                }
                let Some((name, _)) = segments.split_last() else {
                    continue;
                };
                let qualified = segments.join("::");
                let Some(item) = self.qualified_traits.get(&qualified) else {
                    continue;
                };
                if !item.is_pub && item.module != module {
                    return Err(Diagnostic::visibility(
                        format!("`{qualified}` is not a public trait"),
                        use_decl.span,
                    ));
                }
                let local = use_decl
                    .alias
                    .as_ref()
                    .map(|alias| alias.name.clone())
                    .unwrap_or_else(|| name.clone());
                imports.insert(local, qualified);
            }
            self.module_trait_imports.insert(module, imports);
        }
        Ok(())
    }

    fn trait_visible_from(&self, name: &str) -> bool {
        let Some(visibility) = self.trait_modules.get(name) else {
            return true;
        };
        if visibility.module.is_empty()
            || visibility.module == self.current_module
            || self.current_module.starts_with(&visibility.module)
        {
            return true;
        }
        if !visibility.is_pub {
            return false;
        }
        self.module_trait_imports
            .get(&self.current_module)
            .is_some_and(|imports| {
                imports
                    .values()
                    .any(|qualified| qualified == &visibility.qualified)
            })
    }

    fn check_trait_default_body(
        &mut self,
        body: &Block,
        params: &[pl_ast::Param],
        param_types: &[Type],
        ret: &Type,
    ) -> Result<(), TypeError> {
        self.push_scope();
        for (param, ty) in params.iter().zip(param_types.iter()) {
            self.insert_local(param.name.name.clone(), Scheme::mono(ty.clone()));
        }
        self.current_return.push(ret.clone());
        self.current_ref_params.push(Vec::new());
        let body_ty = self.infer_block(body);
        let result = match body_ty {
            Ok(ty) => self.unify_or(&ty, ret, body.span),
            Err(error) => Err(error),
        };
        self.current_ref_params.pop();
        self.current_return.pop();
        let exit = self.pop_scope();
        result?;
        exit
    }

    fn collect_impls(&mut self, program: &Program) -> Result<(), TypeError> {
        let mut decls = Vec::new();
        collect_impl_decls_with_modules(&program.items, &mut Vec::new(), &mut decls);

        for (decl, module) in decls {
            self.current_module = module;
            let trait_name = decl.trait_name.name.clone();
            if !self.trait_visible_from(&trait_name) {
                return Err(Diagnostic::visibility(
                    format!("trait `{trait_name}` is not visible from the current module"),
                    decl.trait_name.span,
                ));
            }
            let Some(trait_def) = self.traits.get(&trait_name).cloned() else {
                return Err(Diagnostic::unknown_name(
                    format!("unknown trait `{trait_name}`"),
                    decl.trait_name.span,
                ));
            };
            if decl.trait_args.len() != 1 {
                return Err(Diagnostic::arity(
                    "in v1, an impl must specify exactly one type argument",
                    decl.span,
                ));
            }

            let mut type_vars = Vec::new();
            let mut type_map = HashMap::new();
            let mut bounds = Vec::new();
            for (index, param) in decl.type_params.iter().enumerate() {
                let var = self.fresh_var();
                type_vars.push(var);
                type_map.insert(param.name.name.clone(), var);
                self.var_names.insert(var, param.name.name.clone());
                self.rigid.insert(var);
                if !param.bounds.is_empty() {
                    let names: Vec<String> = param
                        .bounds
                        .iter()
                        .map(|bound| bound.name.clone())
                        .collect();
                    self.var_bounds
                        .entry(var)
                        .or_default()
                        .extend(names.iter().cloned());
                    bounds.push((index, names));
                }
            }

            let impl_ty = self.resolve_type_expr(&decl.trait_args[0], &type_map)?;
            if type_vars.is_empty() {
                if !is_concrete_impl_type(&impl_ty) {
                    return Err(Diagnostic::declaration(
                        "impl currently supports only concrete primitive/ADT types \
                         or generic parameters via `impl[T]`",
                        decl.trait_args[0].span(),
                    ));
                }
            } else {
                let mut used = HashSet::new();
                impl_ty.free_vars(&mut used);
                if !type_vars.iter().any(|var| used.contains(var)) {
                    return Err(Diagnostic::declaration(
                        "generic impl does not use its type parameters",
                        decl.span,
                    ));
                }
            }
            if self
                .impls
                .iter()
                .any(|existing| existing.trait_name == trait_name && existing.ty == impl_ty)
            {
                return Err(Diagnostic::duplicate(
                    "duplicate impl for this type",
                    decl.span,
                ));
            }

            let subst: HashMap<TypeVar, Type> = [(trait_def.param_var, impl_ty.clone())]
                .into_iter()
                .collect();
            let mut method_names = HashSet::new();

            for trait_method in &trait_def.methods {
                let Some(function) = decl
                    .methods
                    .iter()
                    .find(|function| function.name.name == trait_method.name)
                else {
                    if trait_method.has_default {
                        continue;
                    }
                    return Err(Diagnostic::declaration(
                        format!("impl is missing method `{}`", trait_method.name),
                        decl.span,
                    ));
                };
                if !function.type_params.is_empty() {
                    return Err(Diagnostic::declaration(
                        "generic methods in impls are not supported yet",
                        function.span,
                    ));
                }
                if function.is_async {
                    return Err(Diagnostic::declaration(
                        "async methods in impls are not supported yet",
                        function.span,
                    ));
                }
                method_names.insert(function.name.name.clone());

                let expected_params: Vec<Type> = trait_method
                    .params
                    .iter()
                    .map(|ty| subst_type(ty, &subst))
                    .collect();
                let expected_ret = subst_type(&trait_method.ret, &subst);

                if function.params.len() != expected_params.len() {
                    return Err(Diagnostic::arity(
                        format!(
                            "method `{}` expects {} parameters",
                            trait_method.name,
                            expected_params.len()
                        ),
                        function.span,
                    ));
                }

                let mut actual_params = Vec::new();
                for param in &function.params {
                    actual_params.push(self.resolve_type_expr(&param.ty, &type_map)?);
                }
                for (actual, expected) in actual_params.iter().zip(expected_params.iter()) {
                    self.unify_or(actual, expected, function.span)?;
                }
                let actual_ret = match &function.ret {
                    Some(ty) => self.resolve_type_expr(ty, &type_map)?,
                    None => self.fresh(),
                };
                self.unify_or(&actual_ret, &expected_ret, function.span)?;

                let ref_params: Vec<RefParam> = function
                    .params
                    .iter()
                    .zip(actual_params.iter())
                    .filter_map(|(param, ty)| {
                        if let Type::Ref { lifetime, .. } = self.resolve(ty) {
                            Some(RefParam {
                                name: param.name.name.clone(),
                                lifetime,
                            })
                        } else {
                            None
                        }
                    })
                    .collect();

                self.push_scope();
                for (param, ty) in function.params.iter().zip(actual_params.iter()) {
                    self.insert_local(param.name.name.clone(), Scheme::mono(ty.clone()));
                }
                self.current_return.push(actual_ret.clone());
                self.current_ref_params.push(ref_params);
                let body_ty = self.infer_block(&function.body);
                let result = match body_ty {
                    Ok(ty) => self.unify_or(&ty, &actual_ret, function.body.span),
                    Err(error) => Err(error),
                };
                if contains_ref(&self.resolve(&actual_ret)) {
                    if let Err(error) = self.check_ref_return_block(&function.body) {
                        self.current_ref_params.pop();
                        self.current_return.pop();
                        let _ = self.pop_scope();
                        return Err(error);
                    }
                }
                self.current_ref_params.pop();
                self.current_return.pop();
                let exit = self.pop_scope();
                result?;
                exit?;
            }

            for function in &decl.methods {
                if !method_names.contains(&function.name.name) {
                    return Err(Diagnostic::declaration(
                        format!(
                            "method `{}` is not declared in trait `{trait_name}`",
                            function.name.name
                        ),
                        function.name.span,
                    ));
                }
            }

            self.impls.push(ImplDef {
                trait_name,
                ty: impl_ty,
                type_vars,
                bounds,
            });
        }

        Ok(())
    }

    fn collect_relations(&mut self, program: &Program) -> Result<(), TypeError> {
        let mut decls = Vec::new();
        collect_rel_decls(&program.items, &mut decls);
        for decl in &decls {
            let params = decl
                .params
                .iter()
                .map(|param| self.resolve_type_expr(&param.ty, &HashMap::new()))
                .collect::<Result<Vec<_>, _>>()?;
            let param_names = decl
                .params
                .iter()
                .map(|param| param.name.as_ref().map(|name| name.name.clone()))
                .collect();
            if self
                .relations
                .insert(
                    decl.name.name.clone(),
                    RelationInfo {
                        params,
                        param_names,
                        tabled: false,
                    },
                )
                .is_some()
            {
                return Err(Diagnostic::duplicate(
                    format!("relation `{}` is already declared", decl.name.name),
                    decl.name.span,
                ));
            }
        }

        let mut facts = Vec::new();
        collect_fact_decls(&program.items, &mut facts);
        for fact in facts {
            let Some(relation) = self.relations.get(&fact.name.name).cloned() else {
                return Err(Diagnostic::unknown_name(
                    format!("fact for unknown relation `{}`", fact.name.name),
                    fact.name.span,
                ));
            };
            if relation.params.len() != fact.args.len() {
                return Err(Diagnostic::arity(
                    format!(
                        "fact `{}` expects {} arguments, got {}",
                        fact.name.name,
                        relation.params.len(),
                        fact.args.len()
                    ),
                    fact.span,
                ));
            }
            let mut vars = HashMap::new();
            for (term, expected) in fact.args.iter().zip(relation.params.iter()) {
                let actual = self.logic_term_type(term, &mut vars)?;
                self.unify_or(&actual, expected, term.span())?;
            }
        }

        let mut tables = Vec::new();
        collect_table_decls(&program.items, &mut tables);
        for table in tables {
            let Some(relation) = self.relations.get_mut(&table.name.name) else {
                return Err(Diagnostic::unknown_name(
                    format!("table for unknown relation `{}`", table.name.name),
                    table.name.span,
                ));
            };
            if relation.params.len() != table.arity {
                return Err(Diagnostic::arity(
                    format!(
                        "table `{}` expects arity {}, the relation has {}",
                        table.name.name,
                        table.arity,
                        relation.params.len()
                    ),
                    table.span,
                ));
            }
            relation.tabled = true;
        }

        for decl in &decls {
            let Some(relation) = self.relations.get(&decl.name.name).cloned() else {
                continue;
            };
            let mut vars = HashMap::new();
            for (name, ty) in relation.param_names.iter().zip(relation.params.iter()) {
                if let Some(name) = name {
                    vars.insert(name.clone(), ty.clone());
                }
            }
            for clause in &decl.clauses {
                self.check_logic_goal(clause, &mut vars, None)?;
            }
        }
        Ok(())
    }

    fn infer_solve(&mut self, goal: &LogicGoal, span: Span) -> Result<Type, TypeError> {
        let mut vars = HashMap::new();
        let mut fields = Vec::new();
        self.check_logic_goal(goal, &mut vars, Some(&mut fields))?;
        let mut record_fields = Vec::new();
        for name in fields {
            let Some(ty) = vars.get(&name) else {
                return Err(Diagnostic::logic_clause(
                    format!("could not infer the type of logic variable `?{name}`"),
                    span,
                ));
            };
            if !record_fields.iter().any(|(field, _)| field == &name) {
                record_fields.push((name, self.resolve(ty)));
            }
        }
        Ok(Type::List(Box::new(Type::Record {
            fields: record_fields,
            tail: None,
        })))
    }

    fn check_logic_goal(
        &mut self,
        goal: &LogicGoal,
        vars: &mut HashMap<String, Type>,
        mut query_fields: Option<&mut Vec<String>>,
    ) -> Result<(), TypeError> {
        match goal {
            LogicGoal::True { .. } | LogicGoal::Cut { .. } => Ok(()),
            LogicGoal::Atom { name, args, span } => {
                let Some(relation) = self.relations.get(name).cloned() else {
                    return Err(Diagnostic::unknown_name(
                        format!("unknown relation `{name}`"),
                        *span,
                    ));
                };
                if relation.params.len() != args.len() {
                    return Err(Diagnostic::arity(
                        format!(
                            "relation `{name}` expects {} arguments, got {}",
                            relation.params.len(),
                            args.len()
                        ),
                        *span,
                    ));
                }
                let mut query = query_fields;
                for (term, expected) in args.iter().zip(relation.params.iter()) {
                    let actual = self.logic_term_type(term, vars)?;
                    self.unify_or(&actual, expected, term.span())?;
                    if let Some(fields) = query.as_deref_mut() {
                        if let LogicTerm::Var {
                            name, query: true, ..
                        } = term
                        {
                            if !fields.contains(name) {
                                fields.push(name.clone());
                            }
                        }
                    }
                }
                Ok(())
            }
            LogicGoal::And { goals, .. } => {
                for goal in goals {
                    self.check_logic_goal(goal, vars, query_fields.as_deref_mut())?;
                }
                Ok(())
            }
            LogicGoal::Or { goals, span } => {
                let base = vars.clone();
                let mut merged: Option<HashMap<String, Type>> = None;
                let mut merged_fields: Option<Vec<String>> = None;
                for branch in goals {
                    let mut branch_vars = base.clone();
                    let mut branch_fields = Vec::new();
                    self.check_logic_goal(branch, &mut branch_vars, Some(&mut branch_fields))?;
                    match &merged {
                        None => {
                            merged = Some(branch_vars);
                            merged_fields = Some(branch_fields);
                        }
                        Some(existing) => {
                            for (name, ty) in &branch_vars {
                                if let Some(other) = existing.get(name) {
                                    self.unify_or(ty, other, *span)?;
                                }
                            }
                            if let Some(existing_fields) = &merged_fields {
                                let mut sorted = existing_fields.clone();
                                sorted.sort();
                                let mut branch_sorted = branch_fields.clone();
                                branch_sorted.sort();
                                if sorted != branch_sorted {
                                    return Err(Diagnostic::logic_clause(
                                        "or branches bind different ?variables",
                                        *span,
                                    ));
                                }
                            }
                        }
                    }
                }
                if let Some(merged) = merged {
                    for (name, ty) in merged {
                        vars.insert(name, self.resolve(&ty));
                    }
                }
                if let (Some(fields), Some(out)) = (merged_fields, query_fields) {
                    for field in fields {
                        if !out.contains(&field) {
                            out.push(field);
                        }
                    }
                }
                Ok(())
            }
            LogicGoal::Not { goal, span } => {
                let mut inner_vars = vars.clone();
                self.check_logic_goal(goal, &mut inner_vars, None)?;
                for name in logic_goal_vars(goal) {
                    if !vars.contains_key(&name) {
                        return Err(Diagnostic::logic_clause(
                            format!("`not`: variable `{name}` must be bound before not"),
                            *span,
                        ));
                    }
                }
                Ok(())
            }
            LogicGoal::Is { target, expr, span } => {
                let ty = self.logic_arith_type(expr, vars, *span)?;
                let LogicTerm::Var { name, .. } = target else {
                    return Err(Diagnostic::logic_clause(
                        "`is` expects a variable on the left",
                        *span,
                    ));
                };
                let existing = vars.get(name).cloned();
                if let Some(existing) = existing {
                    self.unify_or(&existing, &ty, *span)?;
                } else {
                    vars.insert(name.clone(), ty);
                }
                Ok(())
            }
        }
    }

    fn logic_term_type(
        &mut self,
        term: &LogicTerm,
        vars: &mut HashMap<String, Type>,
    ) -> Result<Type, TypeError> {
        match term {
            LogicTerm::Var { name, span, .. } => {
                if let Some(ty) = vars.get(name) {
                    Ok(ty.clone())
                } else {
                    let ty = self.fresh();
                    vars.insert(name.clone(), ty.clone());
                    let _ = span;
                    Ok(ty)
                }
            }
            LogicTerm::Atom { .. } | LogicTerm::Str { .. } => Ok(Type::Str),
            LogicTerm::Int { .. } => Ok(Type::Int(IntWidth::I64)),
            LogicTerm::Float { .. } => Ok(Type::Float),
            LogicTerm::Bool { .. } => Ok(Type::Bool),
            LogicTerm::Unit { .. } => Ok(Type::Unit),
            LogicTerm::List { items, span } => {
                let element = self.fresh();
                for item in items {
                    let ty = self.logic_term_type(item, vars)?;
                    self.unify_or(&element, &ty, *span)?;
                }
                Ok(Type::List(Box::new(self.resolve(&element))))
            }
            LogicTerm::Record { fields, span: _ } => {
                let mut resolved = Vec::new();
                for (name, value) in fields {
                    resolved.push((name.name.clone(), self.logic_term_type(value, vars)?));
                }
                Ok(Type::Record {
                    fields: resolved,
                    tail: None,
                })
            }
        }
    }

    fn logic_arith_type(
        &mut self,
        expr: &Expr,
        vars: &HashMap<String, Type>,
        span: Span,
    ) -> Result<Type, TypeError> {
        match expr {
            Expr::Int { .. } => Ok(Type::Int(IntWidth::I64)),
            Expr::Float { .. } => Ok(Type::Float),
            Expr::Ident(ident) => vars.get(&ident.name).cloned().ok_or_else(|| {
                Diagnostic::logic_clause(
                    format!("`is`: variable `{}` must be bound", ident.name),
                    span,
                )
            }),
            Expr::Unary {
                op: UnOp::Neg,
                expr,
                ..
            } => {
                let ty = self.logic_arith_type(expr, vars, span)?;
                self.unify_or(&ty, &Type::Int(IntWidth::I64), span)?;
                Ok(ty)
            }
            Expr::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod,
                lhs,
                rhs,
                ..
            } => {
                let left = self.logic_arith_type(lhs, vars, span)?;
                let right = self.logic_arith_type(rhs, vars, span)?;
                if matches!(self.resolve(&left), Type::Float)
                    || matches!(self.resolve(&right), Type::Float)
                {
                    Ok(Type::Float)
                } else {
                    self.unify_or(&left, &Type::Int(IntWidth::I64), span)?;
                    self.unify_or(&right, &Type::Int(IntWidth::I64), span)?;
                    Ok(Type::Int(IntWidth::I64))
                }
            }
            other => Err(Diagnostic::logic_clause(
                format!("`is`: unsupported expression {}", other.span().start),
                span,
            )),
        }
    }

    fn collect_functions(&mut self, program: &Program) -> Result<(), TypeError> {
        let mut decls = Vec::new();
        collect_fn_decls_with_modules(&program.items, &mut Vec::new(), &mut decls);
        let mut uses = HashMap::new();
        collect_use_decls(&program.items, &mut Vec::new(), &mut uses);

        for (decl, module) in decls {
            self.current_module = module.clone();
            let type_vars = decl
                .type_params
                .iter()
                .map(|_| self.fresh_var())
                .collect::<Vec<_>>();
            let type_map: HashMap<String, TypeVar> = decl
                .type_params
                .iter()
                .zip(type_vars.iter().copied())
                .map(|(param, var)| (param.name.name.clone(), var))
                .collect();
            for (param, var) in decl.type_params.iter().zip(type_vars.iter()) {
                self.var_names.insert(*var, param.name.name.clone());
            }

            if type_map.len() != decl.type_params.len() {
                return Err(Diagnostic::declaration(
                    "type parameters must have distinct names",
                    decl.name.span,
                ));
            }

            let mut bounds = Vec::new();
            for (index, param) in decl.type_params.iter().enumerate() {
                if param.bounds.is_empty() {
                    continue;
                }
                let mut traits = Vec::new();
                for bound in &param.bounds {
                    if !self.is_known_trait(&bound.name) {
                        return Err(Diagnostic::unknown_name(
                            format!("unknown trait `{}`", bound.name),
                            bound.span,
                        ));
                    }
                    if !self.trait_visible_from(&bound.name) {
                        return Err(Diagnostic::visibility(
                            format!(
                                "trait `{}` is not visible from the current module",
                                bound.name
                            ),
                            bound.span,
                        ));
                    }
                    traits.push(bound.name.clone());
                }
                bounds.push((index, traits));
            }

            let mut params = Vec::new();
            for param in &decl.params {
                params.push(self.resolve_type_expr(&param.ty, &type_map)?);
            }
            let ret = match &decl.ret {
                Some(ty) => self.resolve_type_expr(ty, &type_map)?,
                None => self.fresh(),
            };
            if self.trait_method_names.contains(&decl.name.name) {
                return Err(Diagnostic::duplicate(
                    format!(
                        "function name `{}` conflicts with a trait method",
                        decl.name.name
                    ),
                    decl.name.span,
                ));
            }

            let public_ret = if decl.is_async {
                Type::Adt("Task".into(), vec![ret.clone()])
            } else {
                ret.clone()
            };
            let scheme = Scheme {
                vars: type_vars.clone(),
                ty: Type::Function(params.clone(), Box::new(public_ret)),
                bounds: bounds.clone(),
            };
            self.globals.insert(decl.name.name.clone(), scheme);
            let qualified = if module.is_empty() {
                decl.name.name.clone()
            } else {
                format!("{}::{}", module.join("::"), decl.name.name)
            };
            let visibility = FunctionVisibility {
                module: module.clone(),
                qualified: qualified.clone(),
                is_pub: decl.is_pub,
            };
            if let Some(previous) = self.function_modules.get(&decl.name.name) {
                if previous.module != module {
                    return Err(Diagnostic::duplicate(
                        format!(
                            "function `{}` is declared both as `{}` and as `{}`",
                            decl.name.name, previous.qualified, qualified
                        ),
                        decl.name.span,
                    ));
                }
            }
            self.function_modules
                .insert(decl.name.name.clone(), visibility.clone());
            self.qualified_functions.insert(qualified, visibility);

            self.functions.push(FunctionInfo {
                name: decl.name.name.clone(),
                module,
                type_vars,
                bounds,
                params,
                ret,
                span: decl.span,
                decl: decl.clone(),
            });
        }

        self.resolve_module_uses(uses)?;
        Ok(())
    }

    fn resolve_module_uses(
        &mut self,
        uses: HashMap<Vec<String>, Vec<pl_ast::UseDecl>>,
    ) -> Result<(), TypeError> {
        for (module, declarations) in uses {
            let mut imports = HashMap::new();
            for use_decl in declarations {
                let segments: Vec<String> = use_decl
                    .path
                    .iter()
                    .map(|segment| segment.name.clone())
                    .collect();
                if use_decl.glob {
                    let target_module = segments;
                    for (qualified, item) in &self.qualified_functions {
                        if item.module == target_module && item.is_pub {
                            let alias = qualified
                                .rsplit("::")
                                .next()
                                .unwrap_or(qualified)
                                .to_string();
                            imports.insert(alias, qualified.clone());
                        }
                    }
                    continue;
                }
                let Some((name, _)) = segments.split_last() else {
                    continue;
                };
                let qualified = segments.join("::");
                let Some(item) = self.qualified_functions.get(&qualified) else {
                    // This may be a type/trait/relation; functions are checked here,
                    // other namespace checks will come separately.
                    continue;
                };
                if !item.is_pub && item.module != module {
                    return Err(Diagnostic::visibility(
                        format!("`{qualified}` is not a public function"),
                        use_decl.span,
                    ));
                }
                let local = use_decl
                    .alias
                    .as_ref()
                    .map(|alias| alias.name.clone())
                    .unwrap_or_else(|| name.clone());
                imports.insert(local, qualified);
            }
            self.module_imports.insert(module, imports);
        }
        Ok(())
    }

    fn function_visible_from(&self, visibility: &FunctionVisibility) -> bool {
        if visibility.module.is_empty() {
            return true;
        }
        if visibility.module == self.current_module
            || self.current_module.starts_with(&visibility.module)
        {
            return true;
        }
        if !visibility.is_pub {
            return false;
        }
        self.module_imports
            .get(&self.current_module)
            .is_some_and(|imports| {
                imports
                    .values()
                    .any(|qualified| qualified == &visibility.qualified)
            })
    }

    fn check_type_attributes(&mut self, errors: &mut Vec<TypeError>) {
        let defs: Vec<(String, TypeDef)> = self
            .type_defs
            .iter()
            .map(|(name, def)| (name.clone(), def.clone()))
            .collect();
        for (name, def) in defs {
            if def.attributes.is_empty() {
                continue;
            }
            let Some(expr) = &def.expr else {
                continue;
            };
            let param_map: HashMap<String, TypeVar> = def
                .param_names
                .iter()
                .cloned()
                .zip(def.params.iter().copied())
                .collect();
            let ty = match self.resolve_type_expr(expr, &param_map) {
                Ok(ty) => ty,
                Err(error) => {
                    errors.push(error);
                    continue;
                }
            };
            for attribute in &def.attributes {
                let name_attr = attribute.name.name.as_str();
                let trait_name = match name_attr {
                    "send" => "Send",
                    "sync" => "Sync",
                    other => {
                        errors.push(
                            Diagnostic::unknown_attribute(
                                format!("unknown attribute `@{other}`"),
                                attribute.span,
                            )
                            .with_code(ErrorCode::UnknownAttribute),
                        );
                        continue;
                    }
                };
                if !self.type_decl_supports_trait(&ty, trait_name) {
                    errors.push(
                        Diagnostic::trait_bound(
                            format!(
                                "`@{name_attr}`: type `{name}` has fields that do not implement {trait_name}"
                            ),
                            attribute.span,
                        )
                        .with_code(ErrorCode::AttributeMismatch),
                    );
                    continue;
                }
                let bounds = def
                    .params
                    .iter()
                    .enumerate()
                    .map(|(index, _)| (index, vec![trait_name.to_string()]))
                    .collect();
                self.impls.push(ImplDef {
                    trait_name: trait_name.to_string(),
                    ty: ty.clone(),
                    type_vars: def.params.clone(),
                    bounds,
                });
            }
        }
    }

    fn type_decl_supports_trait(&self, ty: &Type, trait_name: &str) -> bool {
        match ty {
            Type::Adt(name, args) if args.is_empty() => {
                if let Some(def) = self.type_defs.get(name) {
                    if let TypeBody::Adt(variants) = &def.body {
                        return variants.iter().all(|variant| {
                            variant
                                .fields
                                .iter()
                                .all(|field| self.type_decl_supports_trait(field, trait_name))
                        });
                    }
                }
                self.type_supports_trait(ty, trait_name)
            }
            Type::Record { fields, .. } => fields
                .iter()
                .all(|(_, field)| self.type_decl_supports_trait(field, trait_name)),
            Type::Tuple(items) => items
                .iter()
                .all(|item| self.type_decl_supports_trait(item, trait_name)),
            Type::List(inner) => self.type_decl_supports_trait(inner, trait_name),
            Type::Var(_) => true,
            _ => self.type_supports_trait(ty, trait_name),
        }
    }

    fn check_functions(&mut self, errors: &mut Vec<TypeError>) {
        for function in self.functions.clone() {
            self.current_module = function.module.clone();
            if function.name == "main" {
                if function.params.len() > 1 {
                    errors.push(Diagnostic::arity(
                        "`main` may take 0 or 1 arguments",
                        function.span,
                    ));
                    continue;
                }
                if let Some(param) = function.params.first() {
                    if let Err(error) =
                        self.unify_or(param, &Type::List(Box::new(Type::Str)), function.span)
                    {
                        errors.push(error);
                        continue;
                    }
                }
            }

            for var in &function.type_vars {
                self.rigid.insert(*var);
            }
            for (index, traits) in &function.bounds {
                if let Some(var) = function.type_vars.get(*index) {
                    self.var_bounds
                        .entry(*var)
                        .or_default()
                        .extend(traits.iter().cloned());
                }
            }

            for attribute in &function.decl.attributes {
                let name = attribute.name.name.as_str();
                let trait_name = match name {
                    "send" => "Send",
                    "sync" => "Sync",
                    other => {
                        errors.push(
                            Diagnostic::unknown_attribute(
                                format!("unknown attribute `@{other}`"),
                                attribute.span,
                            )
                            .with_code(ErrorCode::UnknownAttribute),
                        );
                        continue;
                    }
                };
                let mut all_ok = true;
                for param in &function.params {
                    let ty = self.resolve(param);
                    if !self.type_satisfies_attribute(&ty, trait_name) {
                        errors.push(
                            Diagnostic::trait_bound(
                                format!("`@{name}`: type {ty} is not {trait_name}"),
                                attribute.span,
                            )
                            .with_code(ErrorCode::AttributeMismatch),
                        );
                        all_ok = false;
                    }
                }
                let ret = self.resolve(&function.ret);
                if !self.type_satisfies_attribute(&ret, trait_name) {
                    errors.push(
                        Diagnostic::trait_bound(
                            format!("`@{name}`: return type {ret} is not {trait_name}"),
                            attribute.span,
                        )
                        .with_code(ErrorCode::AttributeMismatch),
                    );
                    all_ok = false;
                }
                let _ = all_ok;
            }

            let ref_params: Vec<RefParam> = function
                .decl
                .params
                .iter()
                .zip(function.params.iter())
                .filter_map(|(param, ty)| {
                    if let Type::Ref { lifetime, .. } = self.resolve(ty) {
                        Some(RefParam {
                            name: param.name.name.clone(),
                            lifetime,
                        })
                    } else {
                        None
                    }
                })
                .collect();

            self.push_scope();
            for (param, ty) in function.decl.params.iter().zip(function.params.iter()) {
                self.insert_local(param.name.name.clone(), Scheme::mono(ty.clone()));
            }
            self.current_return.push(function.ret.clone());
            self.current_ref_params.push(ref_params);

            let body_errors_start = errors.len();
            let body_ty = self.infer_block_collect(&function.decl.body, errors);
            let body_clean = errors.len() == body_errors_start;
            let result = if body_clean {
                self.unify_or(&body_ty, &function.ret, function.decl.body.span)
            } else {
                Ok(())
            };
            let ref_result = if body_clean && contains_ref(&self.resolve(&function.ret)) {
                self.check_ref_return_block(&function.decl.body)
            } else {
                Ok(())
            };

            self.current_ref_params.pop();
            self.current_return.pop();
            let exit = self.pop_scope();
            for var in &function.type_vars {
                self.rigid.remove(var);
            }
            if let Err(error) = result {
                errors.push(error);
            }
            if let Err(error) = ref_result {
                errors.push(error);
            }
            if let Err(error) = exit {
                errors.push(error);
            }
        }
    }

    // ------------------------------------------------------------------
    // Environment
    // ------------------------------------------------------------------

    fn push_scope(&mut self) {
        self.locals.push(HashMap::new());
        self.owners.push(HashMap::new());
        self.borrows.push(Vec::new());
    }

    fn pop_scope(&mut self) -> Result<(), TypeError> {
        let tokens = self
            .owners
            .last()
            .map(|scope| {
                scope
                    .values()
                    .filter_map(|owner| owner.borrow_token)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for token in tokens {
            self.release_token(token);
        }

        let borrows = self.borrows.pop().unwrap_or_default();
        for borrow in borrows {
            self.release_borrow(&borrow);
        }

        let owners = self.owners.pop().unwrap_or_default();
        self.locals.pop();

        for (name, owner) in owners {
            if owner.linear && owner.state != OwnerState::Moved {
                return Err(Diagnostic::linearity(
                    format!("linear value `{name}` is not consumed"),
                    owner.span,
                ));
            }
        }
        Ok(())
    }

    fn lambda_captures_ref(&self, body: &Expr) -> bool {
        self.owners.iter().any(|scope| {
            scope.iter().any(|(name, owner)| {
                owner.borrow_token.is_some() && count_uses_expr(body, name, false).0 > 0
            })
        })
    }

    fn extend_lambda_captures(&mut self, body: &Expr, lambda_release: usize) {
        let current_scope = self.owners.len().saturating_sub(1);
        let mut captured = Vec::new();
        for (scope_index, scope) in self.owners.iter().enumerate() {
            for (name, owner) in scope {
                if owner.borrow_token.is_some() && count_uses_expr(body, name, false).0 > 0 {
                    captured.push((name.clone(), scope_index == current_scope));
                }
            }
        }

        for (name, same_scope) in captured {
            let target = if same_scope {
                lambda_release
            } else {
                usize::MAX
            };
            if let Some(owner) = self.find_owner_mut(&name) {
                owner.release_at = Some(
                    owner
                        .release_at
                        .map_or(target, |current| current.max(target)),
                );
            }
        }
    }

    fn ensure_no_live_linear(&self, span: Span) -> Result<(), TypeError> {
        for scope in &self.owners {
            for (name, owner) in scope {
                if owner.linear && owner.state != OwnerState::Moved {
                    return Err(Diagnostic::linearity(
                        format!("linear value `{name}` is not consumed before return"),
                        span,
                    ));
                }
            }
        }
        Ok(())
    }

    fn release_due_in_scope(&mut self, scope_index: usize, stmt_index: usize) {
        let tokens = {
            let Some(scope) = self.owners.get(scope_index) else {
                return;
            };
            scope
                .values()
                .filter(|owner| owner.release_at == Some(stmt_index))
                .filter_map(|owner| owner.borrow_token)
                .collect::<Vec<_>>()
        };

        if let Some(scope) = self.owners.get_mut(scope_index) {
            for owner in scope.values_mut() {
                if owner.release_at == Some(stmt_index) {
                    owner.release_at = None;
                    owner.borrow_token = None;
                }
            }
        }

        for token in tokens {
            self.release_token(token);
        }
    }

    fn release_temporary_borrows(&mut self) {
        let release = {
            let Some(borrows) = self.borrows.last_mut() else {
                return;
            };
            let mut keep = Vec::new();
            let mut release = Vec::new();
            for borrow in borrows.drain(..) {
                if borrow.persistent || borrow.owners > 0 {
                    keep.push(borrow);
                } else {
                    release.push(borrow);
                }
            }
            *borrows = keep;
            release
        };

        for borrow in release {
            self.release_borrow(&borrow);
        }
    }

    fn release_borrow(&mut self, borrow: &BorrowRecord) {
        for scope in self.owners.iter_mut().rev() {
            if let Some(owner) = scope.get_mut(&borrow.target) {
                if borrow.path.is_empty() {
                    match (borrow.mutable, owner.state) {
                        (true, OwnerState::MutBorrowed) => owner.state = OwnerState::Available,
                        (false, OwnerState::Shared(1)) => owner.state = OwnerState::Available,
                        (false, OwnerState::Shared(count)) => {
                            owner.state = OwnerState::Shared(count - 1)
                        }
                        _ => {}
                    }
                } else if borrow.mutable {
                    owner.field_mut.remove(&borrow.path);
                } else if let Some(count) = owner.field_shared.get_mut(&borrow.path) {
                    if *count > 1 {
                        *count -= 1;
                    } else {
                        owner.field_shared.remove(&borrow.path);
                    }
                }
                return;
            }
        }
    }

    fn insert_local(&mut self, name: String, scheme: Scheme) {
        let ty = self.resolve(&scheme.ty);
        let linear = self.is_linear_type(&ty);
        if let Some(owners) = self.owners.last_mut() {
            owners.insert(
                name.clone(),
                OwnedVar {
                    ty,
                    state: OwnerState::Available,
                    linear,
                    span: Span::default(),
                    borrow_token: None,
                    release_at: None,
                    field_shared: HashMap::new(),
                    field_mut: HashSet::new(),
                },
            );
        }
        if let Some(scope) = self.locals.last_mut() {
            scope.insert(name, scheme);
        }
    }

    fn snapshot_owners(&self) -> Vec<HashMap<String, OwnedVar>> {
        self.owners.clone()
    }

    fn restore_owners(&mut self, snapshot: Vec<HashMap<String, OwnedVar>>) {
        self.owners = snapshot;
    }

    fn merge_owner_snapshots(
        &self,
        base: &[HashMap<String, OwnedVar>],
        a: &[HashMap<String, OwnedVar>],
        b: &[HashMap<String, OwnedVar>],
        span: Span,
    ) -> Result<Vec<HashMap<String, OwnedVar>>, TypeError> {
        let mut merged = base.to_vec();

        for (scope_index, scope) in base.iter().enumerate() {
            for (name, owner) in scope {
                let state_a = a
                    .get(scope_index)
                    .and_then(|scope| scope.get(name))
                    .map(|owner| owner.state)
                    .unwrap_or(owner.state);
                let state_b = b
                    .get(scope_index)
                    .and_then(|scope| scope.get(name))
                    .map(|owner| owner.state)
                    .unwrap_or(owner.state);

                let state = if state_a == state_b {
                    state_a
                } else {
                    let moved = state_a == OwnerState::Moved || state_b == OwnerState::Moved;
                    if moved {
                        if owner.linear {
                            return Err(Diagnostic::linearity(
                                format!("linear value `{name}` is not consumed in all branches"),
                                span,
                            ));
                        }
                        OwnerState::Moved
                    } else {
                        // Borrows inside a branch end together with its block.
                        OwnerState::Available
                    }
                };

                if let Some(owner) = merged
                    .get_mut(scope_index)
                    .and_then(|scope| scope.get_mut(name))
                {
                    owner.state = state;
                }
            }
        }

        Ok(merged)
    }

    fn is_linear_type(&self, ty: &Type) -> bool {
        match self.resolve(ty) {
            Type::Linear { .. } => true,
            Type::Adt(name, args) => {
                self.linear_types.contains(&name) || args.iter().any(|arg| self.is_linear_type(arg))
            }
            Type::List(inner) => self.is_linear_type(&inner),
            Type::Tuple(items) => items.iter().any(|item| self.is_linear_type(item)),
            Type::Record { fields, .. } => {
                fields.iter().any(|(_, field)| self.is_linear_type(field))
            }
            _ => false,
        }
    }

    fn is_copy_type(ty: &Type) -> bool {
        match ty {
            Type::Int(_)
            | Type::Float
            | Type::Bool
            | Type::Char
            | Type::Unit
            | Type::Never
            | Type::Ref { .. }
            | Type::Function(_, _)
            // For generic code, M3 assumes Copy behavior for an unknown T.
            | Type::Var(_) => true,
            Type::Adt(name, _)
                if matches!(
                    name.as_str(),
                    "Chan" | "Mutex" | "RwLock" | "Shared" | "TcpListener" | "TcpStream"
                ) =>
            {
                true
            }
            _ => false,
        }
    }

    fn find_owner(&self, name: &str) -> Option<&OwnedVar> {
        self.owners.iter().rev().find_map(|scope| scope.get(name))
    }

    fn find_owner_mut(&mut self, name: &str) -> Option<&mut OwnedVar> {
        self.owners
            .iter_mut()
            .rev()
            .find_map(|scope| scope.get_mut(name))
    }

    fn check_ref_return_block(&self, block: &Block) -> Result<(), TypeError> {
        match block.stmts.last() {
            Some(Stmt::Expr(expr)) => self.ensure_ref_return(expr, expr.span()),
            Some(Stmt::Return {
                value: Some(expr), ..
            }) => self.ensure_ref_return(expr, expr.span()),
            _ => Err(Diagnostic::linearity(
                "a reference return must be a direct ref-parameter expression (M3c)",
                block.span,
            )),
        }
    }

    fn ensure_ref_return(&self, expr: &Expr, span: Span) -> Result<(), TypeError> {
        let return_lifetime = match self.current_return.last().map(|ty| self.resolve(ty)) {
            Some(Type::Ref { lifetime, .. }) => lifetime,
            _ => None,
        };

        if let Expr::Ident(ident) = expr {
            if let Some(param) = self
                .current_ref_params
                .last()
                .and_then(|params| params.iter().find(|param| param.name == ident.name))
            {
                return match (&return_lifetime, &param.lifetime) {
                    (Some(ret), Some(param_life)) if ret == param_life => Ok(()),
                    (Some(ret), Some(param_life)) => Err(Diagnostic::linearity(
                        format!("lifetime mismatch: returning '{ret}, parameter is '{param_life}"),
                        span,
                    )),
                    (Some(ret), None) => Err(Diagnostic::linearity(
                        format!("returning &'{ret} requires an explicit lifetime on the parameter"),
                        span,
                    )),
                    (None, _) => Ok(()),
                };
            }
        }

        Err(Diagnostic::linearity(
            "a reference return is only allowed directly from a ref parameter (M3d)",
            span,
        ))
    }

    fn check_owner_borrow(&self, name: &str, span: Span) -> Result<(), TypeError> {
        let Some(owner) = self.find_owner(name) else {
            return Ok(());
        };
        match owner.state {
            OwnerState::Moved => Err(Diagnostic::linearity(
                format!("value `{name}` has already been moved"),
                span,
            )),
            OwnerState::MutBorrowed => Err(Diagnostic::linearity(
                format!("`{name}` is borrowed as `&mut`"),
                span,
            )),
            OwnerState::Shared(_) if !Self::is_copy_type(&owner.ty) => Err(Diagnostic::linearity(
                format!("cannot move `{name}`: it is borrowed"),
                span,
            )),
            _ => Ok(()),
        }
    }

    fn use_owner(&mut self, name: &str, span: Span) -> Result<(), TypeError> {
        let Some(owner) = self.find_owner_mut(name) else {
            return Ok(());
        };
        match owner.state {
            OwnerState::Moved => Err(Diagnostic::linearity(
                format!("value `{name}` has already been moved"),
                span,
            )),
            OwnerState::MutBorrowed => Err(Diagnostic::linearity(
                format!("`{name}` is borrowed as `&mut`"),
                span,
            )),
            OwnerState::Shared(_) if !Self::is_copy_type(&owner.ty) => Err(Diagnostic::linearity(
                format!("cannot move `{name}`: it is borrowed"),
                span,
            )),
            _ => {
                if !Self::is_copy_type(&owner.ty)
                    && (!owner.field_shared.is_empty() || !owner.field_mut.is_empty())
                {
                    return Err(Diagnostic::linearity(
                        format!("cannot move `{name}`: its fields are borrowed"),
                        span,
                    ));
                }
                if !Self::is_copy_type(&owner.ty) {
                    owner.state = OwnerState::Moved;
                }
                Ok(())
            }
        }
    }

    fn release_token(&mut self, id: u64) {
        let mut record = None;
        for scope in self.borrows.iter_mut().rev() {
            if let Some(index) = scope.iter().position(|borrow| borrow.id == id) {
                if scope[index].owners > 1 {
                    scope[index].owners -= 1;
                    return;
                }
                record = Some(scope.remove(index));
                break;
            }
        }
        if let Some(record) = record {
            self.release_borrow(&record);
        }
    }

    fn infer_ref(&mut self, mutable: bool, expr: &Expr, span: Span) -> Result<Type, TypeError> {
        let Some((root, path)) = borrow_place(expr) else {
            // Reference to a temporary: the owner is not tracked, but
            // the runtime keeps the value in Rc<RefCell<...>> while the reference lives.
            let inner = self.infer_expr(expr)?;
            return Ok(Type::Ref {
                mutable,
                lifetime: None,
                inner: Box::new(inner),
            });
        };
        let inner = self.infer_place_type(expr)?;

        let root_is_str = self
            .find_owner(&root)
            .map(|owner| matches!(self.resolve(&owner.ty), Type::Str))
            .unwrap_or(false);
        if mutable && !path.is_empty() && root_is_str {
            return Err(Diagnostic::linearity(
                "cannot take `&mut` of a string index: UTF-8",
                span,
            ));
        }

        let Some(owner) = self.find_owner_mut(&root) else {
            return Err(Diagnostic::linearity(
                format!("cannot borrow `{root}`"),
                span,
            ));
        };

        let place = if path.is_empty() {
            root.clone()
        } else {
            format!("{root}.{}", path.join("."))
        };

        if path.is_empty() {
            if !owner.field_shared.is_empty() || !owner.field_mut.is_empty() {
                return Err(Diagnostic::linearity(
                    format!("cannot borrow `{root}` as a whole: its fields are borrowed"),
                    span,
                ));
            }
            if mutable {
                match owner.state {
                    OwnerState::Available => owner.state = OwnerState::MutBorrowed,
                    OwnerState::Moved => {
                        return Err(Diagnostic::linearity(
                            format!("value `{root}` has already been moved"),
                            span,
                        ));
                    }
                    _ => {
                        return Err(Diagnostic::linearity(
                            format!("cannot take `&mut {root}`"),
                            span,
                        ));
                    }
                }
            } else {
                match owner.state {
                    OwnerState::Available => owner.state = OwnerState::Shared(1),
                    OwnerState::Shared(count) => owner.state = OwnerState::Shared(count + 1),
                    OwnerState::Moved => {
                        return Err(Diagnostic::linearity(
                            format!("value `{root}` has already been moved"),
                            span,
                        ));
                    }
                    OwnerState::MutBorrowed => {
                        return Err(Diagnostic::linearity(
                            format!("cannot take `&{root}`: there is already a `&mut`"),
                            span,
                        ));
                    }
                }
            }
        } else {
            if owner.state != OwnerState::Available {
                return Err(Diagnostic::linearity(
                    format!("cannot borrow `{place}`: the record is borrowed"),
                    span,
                ));
            }
            if mutable {
                let conflict = owner
                    .field_mut
                    .iter()
                    .chain(owner.field_shared.keys())
                    .any(|existing| paths_conflict(existing, &path));
                if conflict {
                    return Err(Diagnostic::linearity(
                        format!("`{place}` is already borrowed"),
                        span,
                    ));
                }
                owner.field_mut.insert(path.clone());
            } else {
                let conflict = owner
                    .field_mut
                    .iter()
                    .any(|existing| paths_conflict(existing, &path));
                if conflict {
                    return Err(Diagnostic::linearity(
                        format!("cannot take `&{place}`: there is already a `&mut`"),
                        span,
                    ));
                }
                *owner.field_shared.entry(path.clone()).or_insert(0) += 1;
            }
        }

        let id = self.next_borrow_id;
        self.next_borrow_id += 1;
        self.last_borrow_id = Some(id);
        if let Some(borrows) = self.borrows.last_mut() {
            borrows.push(BorrowRecord {
                id,
                target: root,
                path,
                mutable,
                persistent: false,
                owners: 0,
            });
        }
        Ok(Type::Ref {
            mutable,
            lifetime: None,
            inner: Box::new(inner),
        })
    }

    fn check_path_read(&self, expr: &Expr, span: Span) -> Result<(), TypeError> {
        if let Some((root, path)) = borrow_place(expr) {
            if let Some(owner) = self.find_owner(&root) {
                if owner
                    .field_mut
                    .iter()
                    .any(|existing| paths_conflict(existing, &path))
                {
                    let place = if path.is_empty() {
                        root
                    } else {
                        format!("{root}.{}", path.join("."))
                    };
                    return Err(Diagnostic::linearity(
                        format!("`{place}` is borrowed as `&mut`"),
                        span,
                    ));
                }
            }
        }
        Ok(())
    }

    fn infer_place_type(&mut self, expr: &Expr) -> Result<Type, TypeError> {
        match expr {
            Expr::Ident(ident) => {
                if let Some(owner) = self.find_owner(&ident.name) {
                    match owner.state {
                        OwnerState::Moved => Err(Diagnostic::linearity(
                            format!("value `{}` has already been moved", ident.name),
                            ident.span,
                        )),
                        OwnerState::MutBorrowed => Err(Diagnostic::linearity(
                            format!("`{}` is borrowed as `&mut`", ident.name),
                            ident.span,
                        )),
                        _ => Ok(owner.ty.clone()),
                    }
                } else {
                    self.infer_expr(expr)
                }
            }
            Expr::Field { base, field, span } => {
                let base_ty = self.infer_place_type(base)?;
                self.field_type(&base_ty, field, *span)
            }
            Expr::Index { base, index, span } => {
                let base_ty = self.infer_place_type(base)?;
                self.index_type(&base_ty, index, *span)
            }
            Expr::Unary {
                op: UnOp::Deref,
                expr,
                span,
            } => {
                let reference = self.infer_expr(expr)?;
                match self.resolve(&reference) {
                    Type::Ref { inner, .. } => Ok(*inner),
                    other => Err(Diagnostic::linearity(
                        format!("cannot dereference {other}"),
                        *span,
                    )),
                }
            }
            _ => self.infer_expr(expr),
        }
    }

    fn field_type(
        &mut self,
        base_ty: &Type,
        field: &pl_ast::Ident,
        span: Span,
    ) -> Result<Type, TypeError> {
        match self.resolve(base_ty) {
            Type::Linear { inner, .. } => self.field_type(&inner, field, span),
            Type::Record { fields, tail } => {
                if let Some((_, ty)) = fields.iter().find(|(name, _)| name == &field.name) {
                    return Ok(ty.clone());
                }
                let Some(tail) = tail else {
                    return Err(Diagnostic::unknown_name(
                        format!("record has no field `{}`", field.name),
                        span,
                    ));
                };
                let field_ty = self.fresh();
                let new_tail = self.fresh_var();
                self.unify_or(
                    &Type::Var(tail),
                    &Type::Record {
                        fields: vec![(field.name.clone(), field_ty.clone())],
                        tail: Some(new_tail),
                    },
                    span,
                )?;
                Ok(field_ty)
            }
            Type::Var(_) => {
                let field_ty = self.fresh();
                let tail = self.fresh();
                self.unify_or(
                    base_ty,
                    &Type::Record {
                        fields: vec![(field.name.clone(), field_ty.clone())],
                        tail: Some(match tail {
                            Type::Var(var) => var,
                            _ => unreachable!(),
                        }),
                    },
                    span,
                )?;
                Ok(field_ty)
            }
            other => Err(Diagnostic::type_mismatch(
                format!("cannot access a field on {other}"),
                span,
            )),
        }
    }

    fn index_type(&mut self, base_ty: &Type, index: &Expr, span: Span) -> Result<Type, TypeError> {
        let index_ty = self.infer_expr(index)?;
        self.unify_or(&index_ty, &Type::Int(IntWidth::I64), index.span())?;
        let resolved = self.resolve(base_ty);
        match resolved {
            Type::Linear { inner, .. } => self.index_type(&inner, index, span),
            Type::List(inner) => Ok(*inner),
            Type::Bytes => Ok(Type::Int(IntWidth::I64)),
            Type::Str => Ok(Type::Char),
            Type::Tuple(items) => {
                if let Expr::Int { value, .. } = index {
                    let index = *value;
                    if index >= 0 && (index as usize) < items.len() {
                        Ok(items[index as usize].clone())
                    } else {
                        Err(Diagnostic::arity("tuple index out of range", span))
                    }
                } else {
                    Err(Diagnostic::arity("tuple index must be a literal", span))
                }
            }
            Type::Var(_) => {
                let inner = self.fresh();
                self.unify_or(base_ty, &Type::List(Box::new(inner.clone())), span)?;
                Ok(inner)
            }
            other => Err(Diagnostic::type_mismatch(
                format!("indexing is not applicable to {other}"),
                span,
            )),
        }
    }

    fn check_interpolation(&mut self, text: &str, span: Span) -> Result<(), TypeError> {
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '{' if chars.peek() == Some(&'{') => {
                    chars.next();
                }
                '{' => {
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
                        return Err(Diagnostic::declaration(
                            "unterminated interpolation in string",
                            span,
                        ));
                    }
                    let name = inner.split(':').next().unwrap_or("").trim();
                    if name.is_empty()
                        || !name.chars().enumerate().all(|(index, ch)| {
                            // The lexer's rule, so an interpolated name is an
                            // identifier by the same definition: `_` or a Unicode
                            // letter first, then letters, digits and `_`.
                            if index == 0 {
                                ch == '_' || ch.is_alphabetic()
                            } else {
                                ch == '_' || ch.is_alphanumeric()
                            }
                        })
                    {
                        return Err(Diagnostic::type_mismatch(
                            format!("expected a variable name in interpolation, got `{name}`"),
                            span,
                        ));
                    }
                    let scheme = self.lookup(name).ok_or_else(|| {
                        let mut message = format!("unknown variable `{name}` in string");
                        if let Some(suggestion) = self.suggest_name(name) {
                            message.push_str(&format!("; did you mean `{suggestion}`?"));
                        }
                        Diagnostic::unknown_name(message, span)
                    })?;
                    let ty = self.instantiate(&scheme);
                    let resolved = self.resolve(&ty);
                    if !builtin_type_supports_trait(&resolved, "Show") {
                        return Err(Diagnostic::trait_bound(
                            format!("value `{name}` cannot be interpolated: no Show"),
                            span,
                        ));
                    }
                }
                '}' if chars.peek() == Some(&'}') => {
                    chars.next();
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn suggest_name(&self, name: &str) -> Option<String> {
        let mut candidates: Vec<&str> = self.globals.keys().map(String::as_str).collect();
        for scope in &self.locals {
            candidates.extend(scope.keys().map(String::as_str));
        }
        closest_match(name, candidates)
    }

    fn suggest_type(&self, name: &str) -> Option<String> {
        let mut candidates: Vec<&str> = self.type_defs.keys().map(String::as_str).collect();
        candidates.extend(BUILTIN_TYPE_NAMES.iter().copied());
        closest_match(name, candidates)
    }

    fn lookup(&self, name: &str) -> Option<Scheme> {
        for scope in self.locals.iter().rev() {
            if let Some(scheme) = scope.get(name) {
                return Some(scheme.clone());
            }
        }
        if let Some(imports) = self.module_imports.get(&self.current_module) {
            if let Some(qualified) = imports.get(name) {
                let bare = qualified.rsplit("::").next().unwrap_or(qualified);
                if let Some(scheme) = self.globals.get(bare) {
                    return Some(scheme.clone());
                }
            }
        }
        if let Some((_, bare)) = name.rsplit_once("::") {
            if let Some(scheme) = self.globals.get(bare) {
                return Some(scheme.clone());
            }
        }
        self.globals.get(name).cloned()
    }

    // ------------------------------------------------------------------
    // Unification and substitution
    // ------------------------------------------------------------------

    fn fresh_var(&mut self) -> TypeVar {
        let var = TypeVar(self.next_var);
        self.next_var += 1;
        var
    }

    fn fresh(&mut self) -> Type {
        Type::Var(self.fresh_var())
    }

    fn var_label(&self, var: TypeVar) -> String {
        self.var_names
            .get(&var)
            .cloned()
            .unwrap_or_else(|| format!("t{}", var.0))
    }

    fn is_known_trait(&self, name: &str) -> bool {
        is_builtin_trait(name) || self.traits.contains_key(name)
    }

    fn type_supports_trait(&self, ty: &Type, trait_name: &str) -> bool {
        self.type_supports_trait_depth(ty, trait_name, 0)
    }

    fn type_satisfies_attribute(&self, ty: &Type, trait_name: &str) -> bool {
        match ty {
            Type::Var(var) => self
                .var_bounds
                .get(var)
                .is_some_and(|bounds| bounds.contains(trait_name)),
            _ => self.type_supports_trait(ty, trait_name),
        }
    }

    fn type_supports_trait_depth(&self, ty: &Type, trait_name: &str, depth: usize) -> bool {
        if depth > 32 {
            return false;
        }
        if self.traits.contains_key(trait_name) {
            self.impls.iter().any(|impl_def| {
                impl_def.trait_name == trait_name
                    && (impl_def.ty == *ty
                        || (!impl_def.type_vars.is_empty()
                            && self.generic_impl_matches(impl_def, ty, depth + 1)))
            })
        } else {
            builtin_type_supports_trait(ty, trait_name)
        }
    }

    fn generic_impl_matches(&self, impl_def: &ImplDef, ty: &Type, depth: usize) -> bool {
        let mut subst = HashMap::new();
        if !match_impl_pattern(&impl_def.ty, ty, &mut subst) {
            return false;
        }
        for (index, traits) in &impl_def.bounds {
            let Some(var) = impl_def.type_vars.get(*index) else {
                return false;
            };
            let Some(matched) = subst.get(var) else {
                return false;
            };
            for trait_name in traits {
                if !self.type_supports_trait_depth(matched, trait_name, depth + 1) {
                    return false;
                }
            }
        }
        true
    }

    fn resolve(&self, ty: &Type) -> Type {
        match ty {
            Type::Var(var) => match self.subst.get(var) {
                Some(ty) => self.resolve(ty),
                None => Type::Var(*var),
            },
            Type::List(inner) => Type::List(Box::new(self.resolve(inner))),
            Type::Tuple(items) => {
                Type::Tuple(items.iter().map(|item| self.resolve(item)).collect())
            }
            Type::Record { fields, tail } => {
                let mut resolved: Vec<(String, Type)> = fields
                    .iter()
                    .map(|(name, ty)| (name.clone(), self.resolve(ty)))
                    .collect();
                let mut tail = *tail;
                if let Some(var) = tail {
                    match self.resolve(&Type::Var(var)) {
                        Type::Record {
                            fields: more,
                            tail: more_tail,
                        } => {
                            for (name, ty) in more {
                                if !resolved.iter().any(|(field, _)| field == &name) {
                                    resolved.push((name, ty));
                                }
                            }
                            tail = more_tail;
                        }
                        Type::Var(next) => tail = Some(next),
                        _ => tail = Some(var),
                    }
                }
                Type::Record {
                    fields: resolved,
                    tail,
                }
            }
            Type::Ref {
                mutable,
                lifetime,
                inner,
            } => Type::Ref {
                mutable: *mutable,
                lifetime: lifetime.clone(),
                inner: Box::new(self.resolve(inner)),
            },
            Type::Linear { name, inner } => Type::Linear {
                name: name.clone(),
                inner: Box::new(self.resolve(inner)),
            },
            Type::Function(args, result) => Type::Function(
                args.iter().map(|arg| self.resolve(arg)).collect(),
                Box::new(self.resolve(result)),
            ),
            Type::Adt(name, args) => Type::Adt(
                name.clone(),
                args.iter().map(|arg| self.resolve(arg)).collect(),
            ),
            other => other.clone(),
        }
    }

    fn occurs(&self, var: TypeVar, ty: &Type) -> bool {
        match self.resolve(ty) {
            Type::Var(other) => var == other,
            Type::List(inner) => self.occurs(var, &inner),
            Type::Tuple(items) => items.iter().any(|item| self.occurs(var, item)),
            Type::Record { fields, tail } => {
                tail == Some(var) || fields.iter().any(|(_, ty)| self.occurs(var, ty))
            }
            Type::Ref { inner, .. } => self.occurs(var, &inner),
            Type::Linear { inner, .. } => self.occurs(var, &inner),
            Type::Function(args, result) => {
                args.iter().any(|arg| self.occurs(var, arg)) || self.occurs(var, &result)
            }
            Type::Adt(_, args) => args.iter().any(|arg| self.occurs(var, arg)),
            _ => false,
        }
    }

    fn unify(&mut self, left: &Type, right: &Type) -> Result<(), UnifyError> {
        let left = self.resolve(left);
        let right = self.resolve(right);

        if left == right {
            return Ok(());
        }

        match (&left, &right) {
            (Type::Never, _) | (_, Type::Never) => Ok(()),
            (Type::Var(a), Type::Var(b)) => {
                if a == b {
                    return Ok(());
                }
                if self.rigid.contains(a) && self.rigid.contains(b) {
                    return Err(UnifyError::mismatch(format!(
                        "cannot equate type parameters {} and {}",
                        self.var_label(*a),
                        self.var_label(*b)
                    )));
                }
                if self.rigid.contains(a) {
                    self.subst.insert(*b, Type::Var(*a));
                } else {
                    self.subst.insert(*a, Type::Var(*b));
                }
                Ok(())
            }
            (Type::Var(var), ty) => {
                if self.rigid.contains(var) {
                    return Err(UnifyError::mismatch(format!(
                        "type parameter {} cannot be specialized to {ty}",
                        self.var_label(*var)
                    )));
                }
                if self.occurs(*var, ty) {
                    return Err(UnifyError::mismatch(format!(
                        "recursive type: {} = {ty}",
                        self.var_label(*var)
                    )));
                }
                self.subst.insert(*var, ty.clone());
                Ok(())
            }
            (ty, Type::Var(var)) => {
                if self.rigid.contains(var) {
                    return Err(UnifyError::mismatch(format!(
                        "type parameter {} cannot be specialized to {ty}",
                        self.var_label(*var)
                    )));
                }
                if self.occurs(*var, ty) {
                    return Err(UnifyError::mismatch(format!(
                        "recursive type: {} = {ty}",
                        self.var_label(*var)
                    )));
                }
                self.subst.insert(*var, ty.clone());
                Ok(())
            }
            (Type::Int(a), Type::Int(b)) if a == b => Ok(()),
            (Type::Float, Type::Float)
            | (Type::Bool, Type::Bool)
            | (Type::Str, Type::Str)
            | (Type::Char, Type::Char)
            | (Type::Bytes, Type::Bytes)
            | (Type::Unit, Type::Unit) => Ok(()),
            (Type::List(a), Type::List(b)) => self.unify(a, b),
            (Type::Tuple(a), Type::Tuple(b)) => {
                if a.len() != b.len() {
                    return Err(UnifyError::mismatch(format!(
                        "tuple lengths differ: {left} and {right}"
                    )));
                }
                for (a, b) in a.iter().zip(b.iter()) {
                    self.unify(a, b)?;
                }
                Ok(())
            }
            (
                Type::Record {
                    fields: a_fields,
                    tail: a_tail,
                },
                Type::Record {
                    fields: b_fields,
                    tail: b_tail,
                },
            ) => self.unify_records(a_fields, *a_tail, b_fields, *b_tail),
            (Type::Linear { inner, .. }, other) => self.unify(inner, other),
            (other, Type::Linear { inner, .. }) => self.unify(other, inner),
            (
                Type::Ref {
                    mutable: a_mutable,
                    lifetime: a_lifetime,
                    inner: a_inner,
                },
                Type::Ref {
                    mutable: b_mutable,
                    lifetime: b_lifetime,
                    inner: b_inner,
                },
            ) => {
                if a_mutable != b_mutable {
                    return Err(UnifyError::mismatch(format!(
                        "different reference kinds: {left} and {right}"
                    )));
                }
                if let (Some(a), Some(b)) = (a_lifetime, b_lifetime) {
                    if a != b {
                        return Err(UnifyError::mismatch(format!(
                            "different lifetimes: '{a} and '{b}"
                        )));
                    }
                }
                self.unify(a_inner, b_inner)
            }
            (Type::Function(a_args, a_ret), Type::Function(b_args, b_ret)) => {
                if a_args.len() != b_args.len() {
                    return Err(UnifyError::Arity(format!(
                        "function arities differ: {left} and {right}"
                    )));
                }
                for (a, b) in a_args.iter().zip(b_args.iter()) {
                    self.unify(a, b)?;
                }
                self.unify(a_ret, b_ret)
            }
            (Type::Adt(a_name, a_args), Type::Adt(b_name, b_args)) => {
                if a_name != b_name || a_args.len() != b_args.len() {
                    return Err(UnifyError::mismatch(format!(
                        "different types: {left} and {right}"
                    )));
                }
                for (a, b) in a_args.iter().zip(b_args.iter()) {
                    self.unify(a, b)?;
                }
                Ok(())
            }
            _ => Err(UnifyError::mismatch(format!(
                "incompatible types: {left} and {right}"
            ))),
        }
    }

    fn unify_records(
        &mut self,
        a_fields: &[(String, Type)],
        a_tail: Option<TypeVar>,
        b_fields: &[(String, Type)],
        b_tail: Option<TypeVar>,
    ) -> Result<(), UnifyError> {
        for (name, ty) in a_fields {
            if let Some((_, other)) = b_fields.iter().find(|(field, _)| field == name) {
                self.unify(ty, other)?;
            }
        }

        let extra_a: Vec<(String, Type)> = a_fields
            .iter()
            .filter(|(name, _)| !b_fields.iter().any(|(other, _)| other == name))
            .cloned()
            .collect();
        let extra_b: Vec<(String, Type)> = b_fields
            .iter()
            .filter(|(name, _)| !a_fields.iter().any(|(other, _)| other == name))
            .cloned()
            .collect();

        match (a_tail, b_tail) {
            (None, None) => {
                if extra_a.is_empty() && extra_b.is_empty() {
                    Ok(())
                } else {
                    Err("incompatible closed records".into())
                }
            }
            (Some(var), None) => {
                if let Some((name, _)) = extra_a.first() {
                    return Err(UnifyError::mismatch(format!(
                        "record is missing field `{name}`"
                    )));
                }
                self.unify(
                    &Type::Var(var),
                    &Type::Record {
                        fields: extra_b,
                        tail: None,
                    },
                )
            }
            (None, Some(var)) => {
                if let Some((name, _)) = extra_b.first() {
                    return Err(UnifyError::mismatch(format!(
                        "record is missing field `{name}`"
                    )));
                }
                self.unify(
                    &Type::Var(var),
                    &Type::Record {
                        fields: extra_a,
                        tail: None,
                    },
                )
            }
            (Some(a), Some(b)) => {
                if !extra_a.is_empty() || !extra_b.is_empty() {
                    return Err("cannot yet merge open records with different fields".into());
                }
                self.unify(&Type::Var(a), &Type::Var(b))
            }
        }
    }

    fn unify_or(&mut self, left: &Type, right: &Type, span: Span) -> Result<(), TypeError> {
        self.unify(left, right)
            .map_err(|error| Diagnostic::new(error.code(), error.message(), span))
    }

    fn instantiate(&mut self, scheme: &Scheme) -> Type {
        let mut map = HashMap::new();
        for var in &scheme.vars {
            map.insert(*var, self.fresh());
        }
        for (index, traits) in &scheme.bounds {
            if let Some(Type::Var(fresh)) = map.get(&scheme.vars[*index]) {
                self.constraints
                    .push((*fresh, traits.clone(), Span::default()));
            }
        }
        subst_type(&scheme.ty, &map)
    }

    fn generalize(&self, ty: &Type) -> Scheme {
        let mut vars = HashSet::new();
        self.resolve(ty).free_vars(&mut vars);
        let mut vars: Vec<_> = vars.into_iter().collect();
        vars.sort();
        Scheme {
            vars,
            ty: self.resolve(ty),
            bounds: Vec::new(),
        }
    }

    fn solve_bounds(&self) -> Result<(), TypeError> {
        for (var, traits, span) in &self.constraints {
            let resolved = self.resolve(&Type::Var(*var));
            match resolved {
                Type::Var(unresolved) => {
                    let declared = self.var_bounds.get(&unresolved);
                    for trait_name in traits {
                        if !declared.is_some_and(|set| set.contains(trait_name)) {
                            let name = self
                                .var_names
                                .get(&unresolved)
                                .cloned()
                                .unwrap_or_else(|| format!("t{}", unresolved.0));
                            return Err(Diagnostic::trait_bound(
                                format!("could not prove bound `{trait_name}` for {name}"),
                                *span,
                            ));
                        }
                    }
                }
                ty => {
                    for trait_name in traits {
                        if !self.type_supports_trait(&ty, trait_name) {
                            return Err(Diagnostic::trait_bound(
                                format!("type {ty} does not implement `{trait_name}`"),
                                *span,
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Expression inference
    // ------------------------------------------------------------------

    fn infer_block(&mut self, block: &Block) -> Result<Type, TypeError> {
        self.push_scope();
        let scope_index = self.owners.len() - 1;
        let mut last = Type::Unit;
        let mut error = None;

        for (index, stmt) in block.stmts.iter().enumerate() {
            let saved_tail = std::mem::replace(
                &mut self.current_block_tail,
                block.stmts[index + 1..].to_vec(),
            );
            let saved_index = self.current_stmt_index;
            self.current_stmt_index = index;
            let result = self.infer_stmt(stmt);
            self.current_block_tail = saved_tail;
            self.current_stmt_index = saved_index;
            self.release_due_in_scope(scope_index, index);
            self.release_temporary_borrows();
            match result {
                Ok(ty) => last = ty,
                Err(err) => {
                    error = Some(err);
                    break;
                }
            }
        }

        let exit = self.pop_scope();
        match (error, exit) {
            (Some(error), _) => Err(error),
            (None, Err(error)) => Err(error),
            (None, Ok(())) => Ok(last),
        }
    }

    fn infer_block_collect(&mut self, block: &Block, errors: &mut Vec<TypeError>) -> Type {
        self.push_scope();
        let scope_index = self.owners.len() - 1;
        let mut last = Type::Unit;
        let mut had_error = false;

        for (index, stmt) in block.stmts.iter().enumerate() {
            let saved_tail = std::mem::replace(
                &mut self.current_block_tail,
                block.stmts[index + 1..].to_vec(),
            );
            let saved_index = self.current_stmt_index;
            self.current_stmt_index = index;
            let result = self.infer_stmt(stmt);
            self.current_block_tail = saved_tail;
            self.current_stmt_index = saved_index;
            self.release_due_in_scope(scope_index, index);
            self.release_temporary_borrows();
            match result {
                Ok(ty) => last = ty,
                Err(error) => {
                    errors.push(error);
                    had_error = true;
                    if let Stmt::Let { name, ty, .. } = stmt {
                        let binding = ty
                            .as_ref()
                            .and_then(|ty| self.resolve_type_expr(ty, &HashMap::new()).ok())
                            .unwrap_or_else(|| self.fresh());
                        self.insert_local(name.name.clone(), Scheme::mono(binding));
                    }
                    last = Type::Unit;
                }
            }
        }

        if let Err(error) = self.pop_scope() {
            errors.push(error);
        }
        if had_error { Type::Unit } else { last }
    }

    fn infer_stmt(&mut self, stmt: &Stmt) -> Result<Type, TypeError> {
        match stmt {
            Stmt::Let {
                name, ty, value, ..
            } => {
                let borrow_start = self
                    .borrows
                    .last()
                    .map(|borrows| borrows.len())
                    .unwrap_or(0);
                let saved_direct = self.direct_lambda;
                self.direct_lambda = matches!(value, Expr::Lambda { .. });
                let inferred = self.infer_expr(value);
                self.direct_lambda = saved_direct;
                let inferred = inferred?;
                if contains_ref(&self.resolve(&inferred)) {
                    if let Some(borrows) = self.borrows.last_mut() {
                        for borrow in borrows.iter_mut().skip(borrow_start) {
                            borrow.persistent = true;
                        }
                    }
                }
                let scheme = if let Some(annotation) = ty {
                    let annotated = self.resolve_type_expr(annotation, &HashMap::new())?;
                    self.unify_or(&annotated, &inferred, value.span())?;
                    Scheme::mono(annotated)
                } else {
                    self.generalize(&inferred)
                };
                self.insert_local(name.name.clone(), scheme);

                let token = match value {
                    Expr::Ref { .. } => self.last_borrow_id,
                    Expr::Ident(source) => self
                        .find_owner(&source.name)
                        .and_then(|owner| owner.borrow_token),
                    _ => None,
                };

                let last_use = last_use_stmt_index(&self.current_block_tail, &name.name);
                let release_at = last_use
                    .map(|index| self.current_stmt_index + 1 + index)
                    .unwrap_or(self.current_stmt_index);

                if let Some(token) = token {
                    for scope in self.borrows.iter_mut().rev() {
                        if let Some(borrow) = scope.iter_mut().find(|borrow| borrow.id == token) {
                            borrow.owners += 1;
                            break;
                        }
                    }

                    if let Some(owner) = self.find_owner_mut(&name.name) {
                        owner.borrow_token = Some(token);
                        owner.release_at = Some(release_at);
                    }
                }

                if let Expr::Lambda { body, .. } = value {
                    self.extend_lambda_captures(body, release_at);
                }

                Ok(Type::Unit)
            }
            Stmt::Assign { target, value, .. } => {
                let value_ty = self.infer_expr(value)?;
                match target {
                    Expr::Ident(ident) => {
                        let scheme = self.lookup(&ident.name).ok_or_else(|| {
                            Diagnostic::unknown_name(
                                format!("unknown variable `{}`", ident.name),
                                ident.span,
                            )
                        })?;
                        let target_ty = self.instantiate(&scheme);
                        self.unify_or(&target_ty, &value_ty, target.span())?;

                        let Some(owner) = self.find_owner_mut(&ident.name) else {
                            return Err(Diagnostic::unknown_name(
                                format!("unknown variable `{}`", ident.name),
                                ident.span,
                            ));
                        };
                        if !owner.field_shared.is_empty() || !owner.field_mut.is_empty() {
                            return Err(Diagnostic::linearity(
                                format!(
                                    "cannot assign to `{}`: its fields are borrowed",
                                    ident.name
                                ),
                                ident.span,
                            ));
                        }
                        match owner.state {
                            OwnerState::Moved => Err(Diagnostic::linearity(
                                format!("value `{}` has already been moved", ident.name),
                                ident.span,
                            )),
                            OwnerState::MutBorrowed | OwnerState::Shared(_) => {
                                Err(Diagnostic::linearity(
                                    format!("cannot assign to `{}`: it is borrowed", ident.name),
                                    ident.span,
                                ))
                            }
                            OwnerState::Available => {
                                if owner.linear {
                                    Err(Diagnostic::linearity(
                                        "cannot reassign a linear value; consume it first",
                                        ident.span,
                                    ))
                                } else {
                                    Ok(Type::Unit)
                                }
                            }
                        }
                    }
                    Expr::Unary {
                        op: UnOp::Deref,
                        expr,
                        span,
                    } => {
                        let target_ty = self.infer_place_type(target)?;
                        let reference = self.infer_expr(expr)?;
                        match self.resolve(&reference) {
                            Type::Ref { mutable: true, .. } => {}
                            Type::Ref { mutable: false, .. } => {
                                return Err(Diagnostic::linearity(
                                    "cannot write through `&T`; `&mut T` is required",
                                    *span,
                                ));
                            }
                            other => {
                                return Err(Diagnostic::linearity(
                                    format!("cannot dereference {other}"),
                                    *span,
                                ));
                            }
                        }
                        self.unify_or(&target_ty, &value_ty, *span)?;
                        Ok(Type::Unit)
                    }
                    other => Err(Diagnostic::declaration(
                        "assignment is only supported for variables",
                        other.span(),
                    )),
                }
            }
            Stmt::Expr(expr) => self.infer_expr(expr),
            Stmt::Return { value, span } => {
                if let Some(Expr::Lambda { body, .. }) = value {
                    if self.lambda_captures_ref(body) {
                        return Err(Diagnostic::linearity(
                            "cannot return a closure that captures a reference (M3g)",
                            *span,
                        ));
                    }
                }
                let value_ty = match value {
                    Some(expr) => self.infer_expr(expr)?,
                    None => Type::Unit,
                };
                let ret =
                    self.current_return.last().cloned().ok_or_else(|| {
                        Diagnostic::declaration("`return` outside a function", *span)
                    })?;
                if contains_ref(&value_ty) {
                    let Some(expr) = value else {
                        return Err(Diagnostic::linearity(
                            "reference return without an expression",
                            *span,
                        ));
                    };
                    self.ensure_ref_return(expr, *span)?;
                }
                self.unify_or(&value_ty, &ret, *span)?;
                self.ensure_no_live_linear(*span)?;
                Ok(Type::Never)
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => Ok(Type::Never),
            Stmt::While { cond, body, span } => {
                let cond_ty = self.infer_expr(cond)?;
                self.unify_or(&cond_ty, &Type::Bool, cond.span())?;

                let before = self.snapshot_owners();
                let body_result = self.infer_block(body);
                let after = self.snapshot_owners();
                // `while true { ...; break }` runs at most once,
                // so the state after the body can be used as the exit state.
                let single_pass = matches!(cond, Expr::Bool { value: true, .. })
                    && block_exits_after_single_pass(body);
                let merged = if single_pass {
                    after
                } else {
                    self.merge_owner_snapshots(&before, &before, &after, *span)?
                };
                self.restore_owners(merged);
                body_result?;
                Ok(Type::Unit)
            }
            Stmt::For {
                name,
                iterable,
                body,
                span,
            } => {
                let iter_ty = self.infer_expr(iterable)?;
                let resolved = self.resolve(&iter_ty);
                let element = match resolved {
                    Type::List(inner) => *inner,
                    Type::Str => Type::Char,
                    Type::Bytes => Type::Int(IntWidth::I64),
                    Type::Var(_) => {
                        let inner = self.fresh();
                        self.unify_or(
                            &iter_ty,
                            &Type::List(Box::new(inner.clone())),
                            iterable.span(),
                        )?;
                        inner
                    }
                    other => {
                        return Err(Diagnostic::type_mismatch(
                            format!("`for` cannot iterate over {other}"),
                            *span,
                        ));
                    }
                };

                let before = self.snapshot_owners();
                self.push_scope();
                self.insert_local(name.name.clone(), Scheme::mono(element));
                let body_result = self.infer_block(body);
                let exit = self.pop_scope();
                let after = self.snapshot_owners();
                let merged = self.merge_owner_snapshots(&before, &before, &after, *span)?;
                self.restore_owners(merged);
                body_result?;
                exit?;
                Ok(Type::Unit)
            }
        }
    }

    fn infer_expr_borrowed(&mut self, expr: &Expr) -> Result<Type, TypeError> {
        let saved = self.borrow_only;
        self.borrow_only = matches!(expr, Expr::Ident(_));
        let result = self.infer_expr(expr);
        self.borrow_only = saved;
        result
    }

    fn infer_expr(&mut self, expr: &Expr) -> Result<Type, TypeError> {
        match expr {
            Expr::Int { suffix, .. } => Ok(Type::Int(
                (*suffix)
                    .map(IntWidth::from_suffix)
                    .unwrap_or(IntWidth::I64),
            )),
            Expr::Float { .. } => Ok(Type::Float),
            Expr::Bool { .. } => Ok(Type::Bool),
            Expr::Str { value, span } => {
                self.check_interpolation(value, *span)?;
                Ok(Type::Str)
            }
            Expr::Char { .. } => Ok(Type::Char),
            Expr::Bytes { .. } => Ok(Type::Bytes),
            Expr::Unit { .. } => Ok(Type::Unit),
            Expr::Ident(ident) => {
                let is_local = self
                    .locals
                    .iter()
                    .rev()
                    .any(|scope| scope.contains_key(&ident.name));
                if !is_local && !self.variant_visible_from(&ident.name, false) {
                    return Err(Diagnostic::visibility(
                        format!(
                            "variant `{}` is not visible from the current module",
                            ident.name
                        ),
                        ident.span,
                    ));
                }
                if !is_local {
                    if let Some(visibility) = self.function_modules.get(&ident.name) {
                        if !self.function_visible_from(visibility) {
                            let from = if self.current_module.is_empty() {
                                "the top level".to_string()
                            } else {
                                format!("module `{}`", self.current_module.join("::"))
                            };
                            return Err(Diagnostic::visibility(
                                format!(
                                    "function `{}` is not visible from {from}; add `use {}`",
                                    ident.name, visibility.qualified
                                ),
                                ident.span,
                            ));
                        }
                    }
                }
                if self.borrow_only {
                    self.check_owner_borrow(&ident.name, ident.span)?;
                } else {
                    self.use_owner(&ident.name, ident.span)?;
                }
                let scheme = self.lookup(&ident.name).ok_or_else(|| {
                    let mut message = format!("unknown name `{}`", ident.name);
                    if let Some(suggestion) = self.suggest_name(&ident.name) {
                        message.push_str(&format!("; did you mean `{suggestion}`?"));
                    }
                    Diagnostic::unknown_name(message, ident.span)
                })?;
                Ok(self.instantiate(&scheme))
            }
            Expr::Path { segments, span } => {
                let full = segments
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect::<Vec<_>>()
                    .join("::");
                let last_name = segments
                    .last()
                    .map(|segment| segment.name.as_str())
                    .unwrap_or("");
                if !self.variant_visible_from(last_name, segments.len() > 1) {
                    return Err(Diagnostic::visibility(
                        format!("variant `{last_name}` is not visible from the current module"),
                        *span,
                    ));
                }
                if let Some(visibility) = self.qualified_functions.get(&full) {
                    if !visibility.is_pub
                        && visibility.module != self.current_module
                        && !self.current_module.starts_with(&visibility.module)
                    {
                        return Err(Diagnostic::visibility(
                            format!("function `{full}` is not public"),
                            *span,
                        ));
                    }
                }
                if let Some(scheme) = self.lookup(&full) {
                    return Ok(self.instantiate(&scheme));
                }
                let last = segments.last().unwrap();
                let scheme = self.lookup(&last.name).ok_or_else(|| {
                    let mut message = format!("unknown path `{full}`");
                    let suggestion = self
                        .suggest_name(&full)
                        .or_else(|| self.suggest_name(&last.name));
                    if let Some(suggestion) = suggestion {
                        message.push_str(&format!("; did you mean `{suggestion}`?"));
                    }
                    Diagnostic::unknown_name(message, *span)
                })?;
                Ok(self.instantiate(&scheme))
            }
            Expr::List { items, .. } => {
                let element = self.fresh();
                for item in items {
                    let ty = self.infer_expr(item)?;
                    self.unify_or(&element, &ty, item.span())?;
                }
                Ok(Type::List(Box::new(self.resolve(&element))))
            }
            Expr::Tuple { items, .. } => {
                let mut types = Vec::new();
                for item in items {
                    types.push(self.infer_expr(item)?);
                }
                Ok(Type::Tuple(types))
            }
            Expr::Record { fields, .. } => {
                let mut types = Vec::new();
                for (name, value) in fields {
                    types.push((name.name.clone(), self.infer_expr(value)?));
                }
                Ok(Type::Record {
                    fields: types,
                    tail: None,
                })
            }
            Expr::Unary { op, expr, span } => {
                let ty = self.infer_expr(expr)?;
                self.infer_unary(*op, ty, *span)
            }
            Expr::Binary { op, lhs, rhs, span } => {
                let comparison = matches!(
                    op,
                    BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge
                );
                let (left, right) = if comparison {
                    (
                        self.infer_expr_borrowed(lhs)?,
                        self.infer_expr_borrowed(rhs)?,
                    )
                } else {
                    (self.infer_expr(lhs)?, self.infer_expr(rhs)?)
                };
                self.infer_binary(*op, left, right, *span)
            }
            Expr::Pipeline { stages, span } => self.infer_pipeline(stages, *span),
            Expr::Call { callee, args, span } => {
                let callee_ty = self.infer_expr(callee)?;
                let borrowing = matches!(
                    callee.as_ref(),
                    Expr::Ident(ident) if matches!(
                        ident.name.as_str(),
                        "len" | "clone" | "str" | "println" | "print" | "type_of" | "assert_eq"
                    )
                ) || matches!(
                    callee.as_ref(),
                    Expr::Path { segments, .. } if segments.last().is_some_and(|segment| matches!(
                        segment.name.as_str(),
                        "len" | "clone" | "str" | "println" | "print" | "type_of" | "assert_eq"
                    ))
                );
                let mut arg_types = Vec::new();
                for arg in args {
                    arg_types.push(if borrowing {
                        self.infer_expr_borrowed(arg)?
                    } else {
                        self.infer_expr(arg)?
                    });
                }
                self.apply_function(callee_ty, arg_types, *span)
            }
            Expr::Field { base, field, span } => {
                self.check_path_read(expr, *span)?;
                let base_ty = self.infer_place_type(base)?;
                self.field_type(&base_ty, field, *span)
            }
            Expr::Index { base, index, span } => {
                self.check_path_read(expr, *span)?;
                let base_ty = self.infer_place_type(base)?;
                self.index_type(&base_ty, index, *span)
            }
            Expr::Lambda { params, body, .. } => {
                let direct = std::mem::replace(&mut self.direct_lambda, false);
                self.push_scope();
                let mut param_types = Vec::new();
                for param in params {
                    let ty = self.fresh();
                    self.insert_local(param.name.clone(), Scheme::mono(ty.clone()));
                    param_types.push(ty);
                }
                let body_ty = self.infer_expr(body);
                let exit = self.pop_scope();
                self.direct_lambda = direct;
                if !direct {
                    self.extend_lambda_captures(body, usize::MAX);
                }
                let body_ty = body_ty?;
                exit?;
                Ok(Type::Function(param_types, Box::new(body_ty)))
            }
            Expr::Ref {
                mutable,
                expr,
                span,
            } => self.infer_ref(*mutable, expr, *span),
            Expr::Question { expr, span } => {
                let inner = self.infer_expr(expr)?;
                self.infer_question(inner, *span)
            }
            Expr::If {
                cond,
                then_block,
                else_branch,
                span,
            } => {
                let cond_ty = self.infer_expr(cond)?;
                self.unify_or(&cond_ty, &Type::Bool, cond.span())?;

                let before = self.snapshot_owners();
                let then_ty = self.infer_block(then_block)?;
                let after_then = self.snapshot_owners();

                self.restore_owners(before.clone());
                let else_ty = match else_branch {
                    Some(branch) => self.infer_expr(branch)?,
                    None => Type::Unit,
                };
                let after_else = self.snapshot_owners();

                let merged =
                    self.merge_owner_snapshots(&before, &after_then, &after_else, *span)?;
                self.restore_owners(merged);

                self.unify_or(&then_ty, &else_ty, *span)?;
                let then_resolved = self.resolve(&then_ty);
                if then_resolved == Type::Never {
                    Ok(self.resolve(&else_ty))
                } else {
                    Ok(then_resolved)
                }
            }
            Expr::Match {
                scrutinee,
                arms,
                span,
            } => {
                let subject_ty = self.infer_expr(scrutinee)?;
                if arms.is_empty() {
                    return Err(Diagnostic::declaration("`match` with no arms", *span));
                }

                let before = self.snapshot_owners();
                let mut merged = before.clone();

                let mut result_ty = None;
                for arm in arms {
                    self.restore_owners(before.clone());
                    self.push_scope();
                    let pattern_result = self.infer_pattern(&arm.pattern, &subject_ty);
                    if let Err(error) = pattern_result {
                        let _ = self.pop_scope();
                        return Err(error);
                    }

                    let body_result = (|| {
                        if let Some(guard) = &arm.guard {
                            let guard_ty = self.infer_expr(guard)?;
                            self.unify_or(&guard_ty, &Type::Bool, guard.span())?;
                        }
                        self.infer_expr(&arm.body)
                    })();
                    let exit = self.pop_scope();
                    let after_arm = self.snapshot_owners();

                    let body_ty = body_result?;
                    exit?;
                    merged = self.merge_owner_snapshots(&before, &merged, &after_arm, *span)?;
                    let resolved = self.resolve(&body_ty);
                    if resolved == Type::Never {
                        continue;
                    }
                    match &result_ty {
                        Some(existing) => {
                            self.unify_or(existing, &body_ty, arm.body.span())?;
                        }
                        None => result_ty = Some(body_ty),
                    }
                }

                self.restore_owners(merged);
                self.check_match_exhaustive(&subject_ty, arms, *span)?;
                Ok(result_ty.unwrap_or(Type::Never))
            }
            Expr::Block(block) => self.infer_block(block),
            Expr::SectionLeft { op, lhs, span } => {
                let left = self.infer_expr(lhs)?;
                let right = self.fresh();
                let result = self.infer_binary(*op, left, right.clone(), *span)?;
                Ok(Type::Function(vec![right], Box::new(result)))
            }
            Expr::SectionRight { op, rhs, span } => {
                let right = self.infer_expr(rhs)?;
                let left = self.fresh();
                let result = self.infer_binary(*op, left.clone(), right, *span)?;
                Ok(Type::Function(vec![left], Box::new(result)))
            }
            Expr::Quote { name, span } => {
                let scheme = self.lookup(&name.name).ok_or_else(|| {
                    let mut message = format!("unknown word `{}`", name.name);
                    if let Some(suggestion) = self.suggest_name(&name.name) {
                        message.push_str(&format!("; did you mean `{suggestion}`?"));
                    }
                    Diagnostic::unknown_name(message, *span)
                })?;
                Ok(self.instantiate(&scheme))
            }
            Expr::Solve { goal, span } => self.infer_solve(goal, *span),
            Expr::Spawn { block, span } => {
                for scope in &self.owners {
                    for (name, owner) in scope {
                        let used = block
                            .stmts
                            .iter()
                            .any(|stmt| count_uses_stmt(stmt, name, false).0 > 0);
                        if used && !self.type_supports_trait(&owner.ty, "Send") {
                            return Err(Diagnostic::trait_bound(
                                format!(
                                    "spawn: captured value `{name}` of type {} is not Send",
                                    owner.ty
                                ),
                                *span,
                            ));
                        }
                    }
                }
                let ty = self.infer_block(block)?;
                if !self.type_supports_trait(&ty, "Send") {
                    return Err(Diagnostic::trait_bound(
                        format!("spawn: result of type {ty} is not Send"),
                        *span,
                    ));
                }
                Ok(Type::Adt("Task".into(), vec![ty]))
            }
            Expr::Await { expr, span } => {
                let ty = self.infer_expr(expr)?;
                match self.resolve(&ty) {
                    Type::Adt(name, args) if name == "Task" && args.len() == 1 => {
                        Ok(args[0].clone())
                    }
                    other => Err(Diagnostic::type_mismatch(
                        format!("await expects Task[T], got {other}"),
                        *span,
                    )),
                }
            }
        }
    }

    fn apply_function(
        &mut self,
        callee: Type,
        args: Vec<Type>,
        span: Span,
    ) -> Result<Type, TypeError> {
        let result = self.fresh();
        let expected = Type::Function(args, Box::new(result.clone()));
        self.unify_or(&callee, &expected, span)?;
        Ok(self.resolve(&result))
    }

    fn infer_pipeline(&mut self, stages: &[Expr], span: Span) -> Result<Type, TypeError> {
        // A pipeline is typed as a stack effect over an unknown row variable
        // `..a`: values above the row are consumed and produced by the stages,
        // while the row itself stays untouched (row polymorphism).
        let Some(first) = stages.first() else {
            return Err(Diagnostic::effect("empty pipeline", span));
        };
        let mut stack = vec![self.infer_expr(first)?];

        for stage in &stages[1..] {
            if let Expr::Call { callee, args, .. } = stage {
                let callee_ty = self.infer_expr(callee)?;
                let (params, ret) = self.stage_signature(&callee_ty, stage.span())?;
                if args.len() > params.len() {
                    return Err(Diagnostic::arity(
                        format!(
                            "stage receives {} explicit arguments but the function takes {}",
                            args.len(),
                            params.len()
                        ),
                        stage.span(),
                    ));
                }
                for arg in args {
                    let ty = self.infer_expr(arg)?;
                    stack.push(ty);
                }
                self.apply_stack_stage(stage, &params, &ret, &mut stack)?;
            } else {
                let stage_ty = self.infer_expr(stage)?;
                match self.resolve(&stage_ty) {
                    Type::Function(params, ret) => {
                        self.apply_stack_stage(stage, &params, &ret, &mut stack)?;
                    }
                    _ => stack.push(stage_ty),
                }
            }
        }

        if stack.len() != 1 {
            return Err(Diagnostic::effect(
                format!(
                    "pipeline leaves {} values on the stack; exactly one result is required",
                    stack.len()
                ),
                span,
            ));
        }
        Ok(stack.pop().expect("pipeline result"))
    }

    fn stage_signature(&self, ty: &Type, span: Span) -> Result<(Vec<Type>, Type), TypeError> {
        match self.resolve(ty) {
            Type::Function(params, ret) => Ok((params, *ret)),
            other => Err(Diagnostic::type_mismatch(
                format!("a pipeline stage must be a function, got {other}"),
                span,
            )),
        }
    }

    fn apply_stack_stage(
        &mut self,
        stage: &Expr,
        params: &[Type],
        ret: &Type,
        stack: &mut Vec<Type>,
    ) -> Result<(), TypeError> {
        if stack.len() < params.len() {
            let available = stack.iter().map(ToString::to_string).collect::<Vec<_>>();
            let available = if available.is_empty() {
                "empty".to_string()
            } else {
                available.join(" ")
            };
            return Err(Diagnostic::effect(
                format!(
                    "not enough values on the stack for the stage: need {}, available {} [{available}] (effect {})",
                    params.len(),
                    stack.len(),
                    self.effect_string(params, ret)
                ),
                stage.span(),
            ));
        }
        let start = stack.len() - params.len();
        for (expected, actual) in params.iter().zip(stack[start..].iter()) {
            self.unify(expected, actual).map_err(|error| {
                Diagnostic::effect(
                    format!(
                        "{} (stage effect {})",
                        error.message(),
                        self.effect_string(params, ret)
                    ),
                    stage.span(),
                )
            })?;
        }
        stack.truncate(start);
        stack.push(ret.clone());
        Ok(())
    }

    fn effect_string(&self, params: &[Type], ret: &Type) -> String {
        let inputs = params
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        if inputs.is_empty() {
            format!("(..a -- ..a {ret})")
        } else {
            format!("(..a {inputs} -- ..a {ret})")
        }
    }

    fn infer_question(&mut self, inner: Type, span: Span) -> Result<Type, TypeError> {
        let resolved = self.resolve(&inner);
        let ret = self
            .current_return
            .last()
            .cloned()
            .ok_or_else(|| Diagnostic::declaration("`?` outside a function", span))?;

        match resolved {
            Type::Adt(name, args) if name == "Result" && args.len() == 2 => {
                let ok = args[0].clone();
                let error = args[1].clone();
                let expected = Type::Adt("Result".into(), vec![self.fresh(), error]);
                self.unify_or(&ret, &expected, span)?;
                Ok(ok)
            }
            Type::Adt(name, args) if name == "Option" && args.len() == 1 => {
                let value = args[0].clone();
                let expected = Type::Adt("Option".into(), vec![self.fresh()]);
                self.unify_or(&ret, &expected, span)?;
                Ok(value)
            }
            Type::Var(_) => Err(Diagnostic::inference(
                "could not infer Result/Option for `?`",
                span,
            )),
            other => Err(Diagnostic::type_mismatch(
                format!("`?` is only applicable to Result/Option, got {other}"),
                span,
            )),
        }
    }

    fn check_match_exhaustive(
        &self,
        subject: &Type,
        arms: &[MatchArm],
        span: Span,
    ) -> Result<(), TypeError> {
        let mut resolved = self.resolve(subject);
        while let Type::Linear { inner, .. } = resolved {
            resolved = self.resolve(&inner);
        }
        if matches!(resolved, Type::Var(_) | Type::Never) {
            return Ok(());
        }

        let mut coverage = Coverage::default();
        for arm in arms {
            if arm.guard.is_some() {
                continue;
            }
            self.collect_coverage(&arm.pattern, &mut coverage);
        }

        if coverage.wildcard || coverage.irrefutable {
            return Ok(());
        }

        match &resolved {
            Type::Bool => {
                let mut missing = Vec::new();
                if !coverage.bool_true {
                    missing.push("`true`");
                }
                if !coverage.bool_false {
                    missing.push("`false`");
                }
                if missing.is_empty() {
                    Ok(())
                } else {
                    Err(Diagnostic::pattern(
                        format!("non-exhaustive match: missing {}", missing.join(", ")),
                        span,
                    ))
                }
            }
            Type::Adt(name, _) => {
                let variants = self.adt_variant_names(name);
                if variants.is_empty() {
                    return Err(Diagnostic::pattern(
                        "non-exhaustive match: add `_` or an arm for every variant",
                        span,
                    ));
                }
                let missing: Vec<_> = variants
                    .into_iter()
                    .filter(|variant| !coverage.variants.contains(variant))
                    .collect();
                if missing.is_empty() {
                    Ok(())
                } else {
                    Err(Diagnostic::pattern(
                        format!(
                            "non-exhaustive match: missing variant {}",
                            missing
                                .iter()
                                .map(|name| format!("`{name}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        span,
                    ))
                }
            }
            Type::List(_) => {
                if coverage.list_any {
                    return Ok(());
                }
                let mut missing = Vec::new();
                if !coverage.list_empty {
                    missing.push("`[]`");
                }
                if !coverage.list_nonempty {
                    missing.push("non-empty list (`[h, ..t]`)");
                }
                if missing.is_empty() {
                    Ok(())
                } else {
                    Err(Diagnostic::pattern(
                        format!("non-exhaustive match: missing {}", missing.join(", ")),
                        span,
                    ))
                }
            }
            _ => Err(Diagnostic::pattern(
                "non-exhaustive match: add a `_` arm",
                span,
            )),
        }
    }

    fn collect_coverage(&self, pattern: &Pattern, coverage: &mut Coverage) {
        match pattern {
            Pattern::Wildcard { .. } => coverage.wildcard = true,
            Pattern::Ident(ident) => {
                let uppercase = ident
                    .name
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_uppercase());
                if uppercase && self.lookup(&ident.name).is_some() {
                    coverage.variants.insert(ident.name.clone());
                } else {
                    coverage.wildcard = true;
                }
            }
            Pattern::Literal {
                value: Literal::Bool(value),
                ..
            } => {
                if *value {
                    coverage.bool_true = true;
                } else {
                    coverage.bool_false = true;
                }
            }
            Pattern::Literal { .. } => {}
            Pattern::Constructor { path, args, .. } => {
                if args.iter().all(|arg| self.is_irrefutable(arg)) {
                    if let Some(name) = path.last() {
                        coverage.variants.insert(name.name.clone());
                    }
                }
            }
            Pattern::List { items, rest, .. } => match rest {
                Some(_) if items.is_empty() => coverage.list_any = true,
                Some(_) if items.len() == 1 => coverage.list_nonempty = true,
                Some(_) => {}
                None if items.is_empty() => coverage.list_empty = true,
                None => {}
            },
            Pattern::Or { left, right, .. } => {
                self.collect_coverage(left, coverage);
                self.collect_coverage(right, coverage);
            }
            Pattern::Tuple { items, .. } => {
                if items.iter().all(|item| self.is_irrefutable(item)) {
                    coverage.irrefutable = true;
                }
            }
            Pattern::Record { fields, .. } => {
                if fields.iter().all(|(_, pattern)| {
                    pattern
                        .as_ref()
                        .is_none_or(|pattern| self.is_irrefutable(pattern))
                }) {
                    coverage.irrefutable = true;
                }
            }
        }
    }

    fn is_irrefutable(&self, pattern: &Pattern) -> bool {
        match pattern {
            Pattern::Wildcard { .. } => true,
            Pattern::Ident(ident) => {
                let uppercase = ident
                    .name
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_uppercase());
                !(uppercase && self.lookup(&ident.name).is_some())
            }
            Pattern::Tuple { items, .. } => items.iter().all(|item| self.is_irrefutable(item)),
            Pattern::Record { fields, .. } => fields.iter().all(|(_, pattern)| {
                pattern
                    .as_ref()
                    .is_none_or(|pattern| self.is_irrefutable(pattern))
            }),
            Pattern::Or { left, right, .. } => {
                self.is_irrefutable(left) || self.is_irrefutable(right)
            }
            _ => false,
        }
    }

    fn adt_variant_names(&self, name: &str) -> Vec<String> {
        if let Some(def) = self.type_defs.get(name) {
            if let TypeBody::Adt(variants) = &def.body {
                return variants
                    .iter()
                    .map(|variant| variant.name.clone())
                    .collect();
            }
        }
        match name {
            "Option" => vec!["None".into(), "Some".into()],
            "Result" => vec!["Ok".into(), "Err".into()],
            _ => Vec::new(),
        }
    }

    fn infer_pattern(&mut self, pattern: &Pattern, expected: &Type) -> Result<(), TypeError> {
        match pattern {
            Pattern::Wildcard { .. } => Ok(()),
            Pattern::Ident(ident) => {
                if !self.variant_visible_from(&ident.name, false) {
                    return Err(Diagnostic::visibility(
                        format!(
                            "variant `{}` is not visible from the current module",
                            ident.name
                        ),
                        ident.span,
                    ));
                }
                let uppercase = ident
                    .name
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_uppercase());
                if uppercase {
                    if let Some(scheme) = self.lookup(&ident.name) {
                        let ty = self.instantiate(&scheme);
                        let resolved = self.resolve(&ty);
                        if let Type::Function(_, _) = resolved {
                            return Err(Diagnostic::arity(
                                format!("constructor `{}` requires arguments", ident.name),
                                ident.span,
                            ));
                        }
                        return self.unify_or(expected, &ty, ident.span);
                    }
                }
                self.insert_local(ident.name.clone(), Scheme::mono(expected.clone()));
                Ok(())
            }
            Pattern::Literal { value, span } => {
                let ty = self.literal_type(value, *span)?;
                self.unify_or(expected, &ty, *span)
            }
            Pattern::List { items, rest, span } => {
                let element = self.fresh();
                self.unify_or(expected, &Type::List(Box::new(element.clone())), *span)?;
                for item in items {
                    self.infer_pattern(item, &element)?;
                }
                if let Some(rest) = rest {
                    match rest.as_ref() {
                        Pattern::Wildcard { .. } => {}
                        Pattern::Ident(ident) => {
                            self.insert_local(
                                ident.name.clone(),
                                Scheme::mono(Type::List(Box::new(element))),
                            );
                        }
                        other => {
                            self.infer_pattern(other, &Type::List(Box::new(element)))?;
                        }
                    }
                }
                Ok(())
            }
            Pattern::Tuple { items, span } => {
                let resolved = self.resolve(expected);
                let types = match resolved {
                    Type::Tuple(types) => types,
                    Type::Var(_) => {
                        let types = (0..items.len()).map(|_| self.fresh()).collect::<Vec<_>>();
                        self.unify_or(expected, &Type::Tuple(types.clone()), *span)?;
                        types
                    }
                    other => {
                        return Err(Diagnostic::pattern(
                            format!("tuple pattern does not match {other}"),
                            *span,
                        ));
                    }
                };
                if types.len() != items.len() {
                    return Err(Diagnostic::pattern("tuple length mismatch", *span));
                }
                for (pattern, ty) in items.iter().zip(types.iter()) {
                    self.infer_pattern(pattern, ty)?;
                }
                Ok(())
            }
            Pattern::Record { fields, span } => {
                let mut resolved = self.resolve(expected);
                while let Type::Linear { inner, .. } = resolved {
                    resolved = self.resolve(&inner);
                }
                let field_types = match resolved {
                    Type::Record { fields, .. } => fields,
                    Type::Var(_) => {
                        let mut types = Vec::new();
                        for (name, _) in fields {
                            types.push((name.name.clone(), self.fresh()));
                        }
                        self.unify_or(
                            expected,
                            &Type::Record {
                                fields: types.clone(),
                                tail: None,
                            },
                            *span,
                        )?;
                        types
                    }
                    other => {
                        return Err(Diagnostic::pattern(
                            format!("record pattern does not match {other}"),
                            *span,
                        ));
                    }
                };

                for (name, pattern) in fields {
                    let Some((_, ty)) = field_types.iter().find(|(field, _)| field == &name.name)
                    else {
                        return Err(Diagnostic::unknown_name(
                            format!("record has no field `{}`", name.name),
                            *span,
                        ));
                    };
                    match pattern {
                        Some(pattern) => self.infer_pattern(pattern, ty)?,
                        None => self.insert_local(name.name.clone(), Scheme::mono(ty.clone())),
                    }
                }
                Ok(())
            }
            Pattern::Constructor { path, args, span } => {
                let name = path.last().map(|p| p.name.clone()).unwrap_or_default();
                let scheme = self.lookup(&name).ok_or_else(|| {
                    Diagnostic::unknown_name(format!("unknown constructor `{name}`"), *span)
                })?;
                let constructor_ty = self.instantiate(&scheme);
                let resolved = self.resolve(&constructor_ty);

                if args.is_empty() {
                    return self.unify_or(expected, &constructor_ty, *span);
                }

                let Type::Function(fields, result) = resolved else {
                    return Err(Diagnostic::arity(
                        format!("constructor `{name}` takes no arguments"),
                        *span,
                    ));
                };
                if fields.len() != args.len() {
                    return Err(Diagnostic::arity(
                        format!("constructor `{name}` expects {} arguments", fields.len()),
                        *span,
                    ));
                }
                self.unify_or(expected, &result, *span)?;
                for (pattern, ty) in args.iter().zip(fields.iter()) {
                    self.infer_pattern(pattern, ty)?;
                }
                Ok(())
            }
            Pattern::Or { left, right, span } => {
                let before_names: HashSet<String> = self
                    .locals
                    .last()
                    .map(|scope| scope.keys().cloned().collect())
                    .unwrap_or_default();
                let locals_before = self.locals.last().cloned();
                let owners_before = self.owners.last().cloned();
                let borrows_before = self.borrows.last().cloned();

                self.infer_pattern(left, expected)?;
                let left_names: HashSet<String> = self
                    .locals
                    .last()
                    .map(|scope| scope.keys().cloned().collect())
                    .unwrap_or_default();
                let left_bindings: HashSet<String> =
                    left_names.difference(&before_names).cloned().collect();

                if let (Some(scope), Some(before)) = (self.locals.last_mut(), locals_before) {
                    *scope = before;
                }
                if let (Some(scope), Some(before)) = (self.owners.last_mut(), owners_before) {
                    *scope = before;
                }
                if let (Some(scope), Some(before)) = (self.borrows.last_mut(), borrows_before) {
                    *scope = before;
                }

                self.infer_pattern(right, expected)?;
                let right_names: HashSet<String> = self
                    .locals
                    .last()
                    .map(|scope| scope.keys().cloned().collect())
                    .unwrap_or_default();
                let right_bindings: HashSet<String> =
                    right_names.difference(&before_names).cloned().collect();

                if left_bindings != right_bindings {
                    return Err(Diagnostic::pattern(
                        "or-pattern branches must bind the same names",
                        *span,
                    ));
                }
                Ok(())
            }
        }
    }

    fn literal_type(&mut self, literal: &Literal, _span: Span) -> Result<Type, TypeError> {
        match literal {
            Literal::Int(_) => Ok(Type::Int(IntWidth::I64)),
            Literal::Bool(_) => Ok(Type::Bool),
            Literal::Str(_) => Ok(Type::Str),
            Literal::Char(_) => Ok(Type::Char),
        }
    }

    fn infer_unary(&mut self, op: UnOp, ty: Type, span: Span) -> Result<Type, TypeError> {
        match op {
            UnOp::Neg => {
                let resolved = self.resolve(&ty);
                match resolved {
                    Type::Int(width) => Ok(Type::Int(width)),
                    Type::Float => Ok(Type::Float),
                    Type::Var(_) => {
                        self.unify_or(&ty, &Type::Int(IntWidth::I64), span)?;
                        Ok(Type::Int(IntWidth::I64))
                    }
                    other => Err(Diagnostic::type_mismatch(
                        format!("`-` is not applicable to {other}"),
                        span,
                    )),
                }
            }
            UnOp::Not => {
                self.unify_or(&ty, &Type::Bool, span)?;
                Ok(Type::Bool)
            }
            UnOp::Deref => {
                let resolved = self.resolve(&ty);
                match resolved {
                    Type::Ref { inner, .. } => {
                        if !Self::is_copy_type(&inner) {
                            return Err(Diagnostic::linearity(
                                "cannot move a value out from behind a reference",
                                span,
                            ));
                        }
                        Ok(*inner)
                    }
                    other => Err(Diagnostic::type_mismatch(
                        format!("`*` is not applicable to {other}"),
                        span,
                    )),
                }
            }
        }
    }

    fn infer_binary(
        &mut self,
        op: BinOp,
        left: Type,
        right: Type,
        span: Span,
    ) -> Result<Type, TypeError> {
        match op {
            BinOp::Add => self.infer_add(left, right, span),
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                self.infer_numeric(left, right, span)
            }
            BinOp::Eq | BinOp::NotEq => {
                self.unify_or(&left, &right, span)?;
                Ok(Type::Bool)
            }
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                self.unify_or(&left, &right, span)?;
                let resolved = self.resolve(&left);
                match resolved {
                    Type::Int(_) | Type::Float | Type::Str | Type::Char => {}
                    Type::Var(_) => {
                        self.unify_or(&left, &Type::Int(IntWidth::I64), span)?;
                    }
                    other => {
                        return Err(Diagnostic::type_mismatch(
                            format!("comparison is not applicable to {other}"),
                            span,
                        ));
                    }
                }
                Ok(Type::Bool)
            }
            BinOp::And | BinOp::Or => {
                self.unify_or(&left, &Type::Bool, span)?;
                self.unify_or(&right, &Type::Bool, span)?;
                Ok(Type::Bool)
            }
            BinOp::BitAnd | BinOp::BitOr | BinOp::Shl | BinOp::Shr => {
                self.unify_or(&left, &Type::Int(IntWidth::I64), span)?;
                self.unify_or(&right, &Type::Int(IntWidth::I64), span)?;
                Ok(Type::Int(IntWidth::I64))
            }
        }
    }

    fn infer_add(&mut self, left: Type, right: Type, span: Span) -> Result<Type, TypeError> {
        let left_resolved = self.resolve(&left);
        let right_resolved = self.resolve(&right);

        match (&left_resolved, &right_resolved) {
            (Type::Int(a), Type::Int(b)) if a == b => Ok(Type::Int(*a)),
            (Type::Int(_), Type::Float)
            | (Type::Float, Type::Int(_))
            | (Type::Float, Type::Float) => Ok(Type::Float),
            (Type::Str, Type::Str) => Ok(Type::Str),
            (Type::List(a), Type::List(b)) => {
                self.unify_or(a, b, span)?;
                Ok(Type::List(Box::new(self.resolve(a))))
            }
            (Type::Var(_), _) | (_, Type::Var(_)) => {
                self.unify_or(&left, &right, span)?;
                let resolved = self.resolve(&left);
                if matches!(resolved, Type::Var(_)) {
                    self.unify_or(&left, &Type::Int(IntWidth::I64), span)?;
                    Ok(Type::Int(IntWidth::I64))
                } else {
                    Ok(resolved)
                }
            }
            _ => Err(Diagnostic::type_mismatch(
                format!("`+` is not applicable to {left_resolved} and {right_resolved}"),
                span,
            )),
        }
    }

    fn infer_numeric(&mut self, left: Type, right: Type, span: Span) -> Result<Type, TypeError> {
        let left_resolved = self.resolve(&left);
        let right_resolved = self.resolve(&right);

        match (&left_resolved, &right_resolved) {
            (Type::Int(a), Type::Int(b)) if a == b => Ok(Type::Int(*a)),
            (Type::Int(_), Type::Float)
            | (Type::Float, Type::Int(_))
            | (Type::Float, Type::Float) => Ok(Type::Float),
            (Type::Var(_), _) | (_, Type::Var(_)) => {
                self.unify_or(&left, &right, span)?;
                let resolved = self.resolve(&left);
                if matches!(resolved, Type::Var(_)) {
                    self.unify_or(&left, &Type::Int(IntWidth::I64), span)?;
                    Ok(Type::Int(IntWidth::I64))
                } else {
                    Ok(resolved)
                }
            }
            _ => Err(Diagnostic::type_mismatch(
                format!("arithmetic is not applicable to {left_resolved} and {right_resolved}"),
                span,
            )),
        }
    }
}

// ----------------------------------------------------------------------
// Helpers
// ----------------------------------------------------------------------

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for (i, left) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            let cost = usize::from(left != right);
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

fn closest_match<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let limit = (name.chars().count() / 3).clamp(1, 3);
    let mut best: Option<(usize, &'a str)> = None;
    for candidate in candidates {
        if candidate == name {
            continue;
        }
        let distance = edit_distance(name, candidate);
        if distance > limit {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_distance, best_name)) => {
                distance < best_distance || (distance == best_distance && candidate < best_name)
            }
        };
        if better {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, candidate)| candidate.to_string())
}

const BUILTIN_TYPE_NAMES: &[&str] = &[
    "Int",
    "i8",
    "i16",
    "i32",
    "i64",
    "u8",
    "u16",
    "u32",
    "u64",
    "Float",
    "f64",
    "Bool",
    "Str",
    "Char",
    "Bytes",
    "Unit",
    "Error",
    "File",
    "Option",
    "Result",
    "Task",
    "Chan",
    "Mutex",
    "RwLock",
    "Shared",
    "TcpListener",
    "TcpStream",
    "List",
    "Vec",
];

fn collect_type_decls_with_modules<'a>(
    items: &'a [Item],
    module: &mut Vec<String>,
    out: &mut Vec<(&'a pl_ast::TypeDecl, Vec<String>)>,
) {
    for item in items {
        match item {
            Item::Type(decl) => out.push((decl, module.clone())),
            Item::Mod(decl) => {
                module.push(decl.name.name.clone());
                collect_type_decls_with_modules(&decl.items, module, out);
                module.pop();
            }
            _ => {}
        }
    }
}

fn collect_fn_decls_with_modules<'a>(
    items: &'a [Item],
    module: &mut Vec<String>,
    out: &mut Vec<(&'a FnDecl, Vec<String>)>,
) {
    for item in items {
        match item {
            Item::Fn(decl) => out.push((decl, module.clone())),
            Item::Mod(decl) => {
                module.push(decl.name.name.clone());
                collect_fn_decls_with_modules(&decl.items, module, out);
                module.pop();
            }
            _ => {}
        }
    }
}

fn collect_use_decls(
    items: &[Item],
    module: &mut Vec<String>,
    out: &mut HashMap<Vec<String>, Vec<pl_ast::UseDecl>>,
) {
    for item in items {
        match item {
            Item::Use(use_decl) => out
                .entry(module.clone())
                .or_default()
                .push(use_decl.clone()),
            Item::UseGroup(use_decls) => out
                .entry(module.clone())
                .or_default()
                .extend(use_decls.iter().cloned()),
            Item::Mod(decl) => {
                module.push(decl.name.name.clone());
                collect_use_decls(&decl.items, module, out);
                module.pop();
            }
            _ => {}
        }
    }
}

fn collect_trait_decls_with_modules<'a>(
    items: &'a [Item],
    module: &mut Vec<String>,
    out: &mut Vec<(&'a pl_ast::TraitDecl, Vec<String>)>,
) {
    for item in items {
        match item {
            Item::Trait(decl) => out.push((decl, module.clone())),
            Item::Mod(decl) => {
                module.push(decl.name.name.clone());
                collect_trait_decls_with_modules(&decl.items, module, out);
                module.pop();
            }
            _ => {}
        }
    }
}

fn collect_rel_decls<'a>(items: &'a [Item], out: &mut Vec<&'a pl_ast::RelDecl>) {
    for item in items {
        match item {
            Item::Rel(decl) => out.push(decl),
            Item::Mod(module) => collect_rel_decls(&module.items, out),
            _ => {}
        }
    }
}

fn collect_fact_decls<'a>(items: &'a [Item], out: &mut Vec<&'a pl_ast::FactDecl>) {
    for item in items {
        match item {
            Item::Fact(decl) => out.push(decl),
            Item::Mod(module) => collect_fact_decls(&module.items, out),
            _ => {}
        }
    }
}

fn collect_table_decls<'a>(items: &'a [Item], out: &mut Vec<&'a pl_ast::TableDecl>) {
    for item in items {
        match item {
            Item::Table(decl) => out.push(decl),
            Item::Mod(module) => collect_table_decls(&module.items, out),
            _ => {}
        }
    }
}

fn logic_goal_vars(goal: &LogicGoal) -> Vec<String> {
    fn term_vars(term: &LogicTerm, out: &mut Vec<String>) {
        match term {
            LogicTerm::Var { name, .. } => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
            LogicTerm::List { items, .. } => {
                for item in items {
                    term_vars(item, out);
                }
            }
            LogicTerm::Record { fields, .. } => {
                for (_, value) in fields {
                    term_vars(value, out);
                }
            }
            _ => {}
        }
    }
    fn visit(goal: &LogicGoal, out: &mut Vec<String>) {
        match goal {
            LogicGoal::Atom { args, .. } => {
                for arg in args {
                    term_vars(arg, out);
                }
            }
            LogicGoal::And { goals, .. } | LogicGoal::Or { goals, .. } => {
                for goal in goals {
                    visit(goal, out);
                }
            }
            LogicGoal::Not { goal, .. } => visit(goal, out),
            LogicGoal::Is { target, expr, .. } => {
                term_vars(target, out);
                if let Expr::Ident(ident) = expr.as_ref() {
                    if !out.contains(&ident.name) {
                        out.push(ident.name.clone());
                    }
                }
            }
            LogicGoal::Cut { .. } | LogicGoal::True { .. } => {}
        }
    }
    let mut out = Vec::new();
    visit(goal, &mut out);
    out
}

fn collect_impl_decls_with_modules<'a>(
    items: &'a [Item],
    module: &mut Vec<String>,
    out: &mut Vec<(&'a pl_ast::ImplDecl, Vec<String>)>,
) {
    for item in items {
        match item {
            Item::Impl(decl) => out.push((decl, module.clone())),
            Item::Mod(decl) => {
                module.push(decl.name.name.clone());
                collect_impl_decls_with_modules(&decl.items, module, out);
                module.pop();
            }
            _ => {}
        }
    }
}

fn borrow_place(expr: &Expr) -> Option<(String, Vec<String>)> {
    match expr {
        Expr::Ident(ident) => Some((ident.name.clone(), Vec::new())),
        Expr::Field { base, field, .. } => {
            let (root, mut path) = borrow_place(base)?;
            path.push(field.name.clone());
            Some((root, path))
        }
        Expr::Index { base, index, .. } => {
            let component = if let Expr::Int { value, .. } = index.as_ref() {
                format!("[{value}]")
            } else {
                "[?]".to_string()
            };
            let (root, mut path) = borrow_place(base)?;
            path.push(component);
            Some((root, path))
        }
        _ => None,
    }
}

fn path_component_matches(a: &str, b: &str) -> bool {
    a == b || a == "[?]" || b == "[?]"
}

fn path_is_prefix(prefix: &[String], path: &[String]) -> bool {
    prefix.len() <= path.len()
        && prefix
            .iter()
            .zip(path.iter())
            .all(|(a, b)| path_component_matches(a, b))
}

fn paths_conflict(a: &[String], b: &[String]) -> bool {
    path_is_prefix(a, b) || path_is_prefix(b, a)
}

fn last_use_stmt_index(stmts: &[Stmt], name: &str) -> Option<usize> {
    let mut last = None;
    for (index, stmt) in stmts.iter().enumerate() {
        if count_uses_stmt(stmt, name, false).0 > 0 {
            last = Some(index);
        }
    }
    last
}

fn expr_has_loop_escape(expr: &Expr) -> bool {
    match expr {
        Expr::Block(block) => block.stmts.iter().any(stmt_has_loop_escape),
        Expr::If {
            then_block,
            else_branch,
            ..
        } => {
            then_block.stmts.iter().any(stmt_has_loop_escape)
                || else_branch.as_deref().is_some_and(expr_has_loop_escape)
        }
        Expr::Match { arms, .. } => arms.iter().any(|arm| expr_has_loop_escape(&arm.body)),
        Expr::List { items, .. } | Expr::Tuple { items, .. } => {
            items.iter().any(expr_has_loop_escape)
        }
        Expr::Record { fields, .. } => fields.iter().any(|(_, value)| expr_has_loop_escape(value)),
        Expr::Unary { expr, .. }
        | Expr::Question { expr, .. }
        | Expr::Ref { expr, .. }
        | Expr::Await { expr, .. } => expr_has_loop_escape(expr),
        Expr::Binary { lhs, rhs, .. } => expr_has_loop_escape(lhs) || expr_has_loop_escape(rhs),
        Expr::Pipeline { stages, .. } => stages.iter().any(expr_has_loop_escape),
        Expr::Call { callee, args, .. } => {
            expr_has_loop_escape(callee) || args.iter().any(expr_has_loop_escape)
        }
        Expr::Field { base, .. } => expr_has_loop_escape(base),
        Expr::Index { base, index, .. } => {
            expr_has_loop_escape(base) || expr_has_loop_escape(index)
        }
        Expr::SectionLeft { lhs, .. } => expr_has_loop_escape(lhs),
        Expr::SectionRight { rhs, .. } => expr_has_loop_escape(rhs),
        Expr::Spawn { block, .. } => block.stmts.iter().any(stmt_has_loop_escape),
        Expr::Ident(_)
        | Expr::Path { .. }
        | Expr::Lambda { .. }
        | Expr::Quote { .. }
        | Expr::Solve { .. }
        | Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Bool { .. }
        | Expr::Str { .. }
        | Expr::Char { .. }
        | Expr::Bytes { .. }
        | Expr::Unit { .. } => false,
    }
}

fn stmt_has_loop_escape(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Break { .. } | Stmt::Continue { .. } => true,
        Stmt::Let { value, .. } => expr_has_loop_escape(value),
        Stmt::Assign { target, value, .. } => {
            expr_has_loop_escape(target) || expr_has_loop_escape(value)
        }
        Stmt::Expr(expr) => expr_has_loop_escape(expr),
        Stmt::Return { value, .. } => value.as_ref().is_some_and(expr_has_loop_escape),
        Stmt::While { cond, .. } => expr_has_loop_escape(cond),
        Stmt::For { iterable, .. } => expr_has_loop_escape(iterable),
    }
}

fn block_exits_after_single_pass(block: &Block) -> bool {
    let Some((last, rest)) = block.stmts.split_last() else {
        return false;
    };
    matches!(last, Stmt::Break { .. }) && !rest.iter().any(stmt_has_loop_escape)
}

fn count_uses_stmt(stmt: &Stmt, name: &str, in_loop: bool) -> (usize, bool) {
    match stmt {
        Stmt::Let { value, .. } => count_uses_expr(value, name, in_loop),
        Stmt::Assign { target, value, .. } => {
            let (mut count, mut unsafe_context) = count_uses_expr(value, name, in_loop);
            let (target_count, target_unsafe) = count_uses_expr(target, name, in_loop);
            count += target_count;
            unsafe_context |= target_unsafe;
            (count, unsafe_context)
        }
        Stmt::Expr(expr) => count_uses_expr(expr, name, in_loop),
        Stmt::Return { value, .. } => value
            .as_ref()
            .map(|expr| count_uses_expr(expr, name, in_loop))
            .unwrap_or((0, false)),
        Stmt::Break { .. } | Stmt::Continue { .. } => (0, false),
        Stmt::While { cond, body, .. } => {
            let (mut count, mut unsafe_context) = count_uses_expr(cond, name, in_loop);
            for stmt in &body.stmts {
                let (body_count, body_unsafe) = count_uses_stmt(stmt, name, true);
                count += body_count;
                unsafe_context |= body_unsafe;
            }
            (count, unsafe_context)
        }
        Stmt::For { iterable, body, .. } => {
            let (mut count, mut unsafe_context) = count_uses_expr(iterable, name, in_loop);
            for stmt in &body.stmts {
                let (body_count, body_unsafe) = count_uses_stmt(stmt, name, true);
                count += body_count;
                unsafe_context |= body_unsafe;
            }
            (count, unsafe_context)
        }
    }
}

fn count_uses_expr(expr: &Expr, name: &str, in_loop: bool) -> (usize, bool) {
    match expr {
        Expr::Ident(ident) => {
            if ident.name == name {
                (1, in_loop)
            } else {
                (0, false)
            }
        }
        Expr::Path { segments, .. } => {
            if segments.iter().any(|segment| segment.name == name) {
                (1, in_loop)
            } else {
                (0, false)
            }
        }
        Expr::List { items, .. } | Expr::Tuple { items, .. } => {
            let mut count = 0;
            let mut unsafe_context = false;
            for item in items {
                let (item_count, item_unsafe) = count_uses_expr(item, name, in_loop);
                count += item_count;
                unsafe_context |= item_unsafe;
            }
            (count, unsafe_context)
        }
        Expr::Record { fields, .. } => {
            let mut count = 0;
            let mut unsafe_context = false;
            for (_, value) in fields {
                let (value_count, value_unsafe) = count_uses_expr(value, name, in_loop);
                count += value_count;
                unsafe_context |= value_unsafe;
            }
            (count, unsafe_context)
        }
        Expr::Unary { expr, .. } | Expr::Question { expr, .. } | Expr::Ref { expr, .. } => {
            count_uses_expr(expr, name, in_loop)
        }
        Expr::Binary { lhs, rhs, .. } => {
            let (mut count, mut unsafe_context) = count_uses_expr(lhs, name, in_loop);
            let (rhs_count, rhs_unsafe) = count_uses_expr(rhs, name, in_loop);
            count += rhs_count;
            unsafe_context |= rhs_unsafe;
            (count, unsafe_context)
        }
        Expr::Pipeline { stages, .. } => {
            let mut count = 0;
            let mut unsafe_context = false;
            for stage in stages {
                let (stage_count, stage_unsafe) = count_uses_expr(stage, name, in_loop);
                count += stage_count;
                unsafe_context |= stage_unsafe;
            }
            (count, unsafe_context)
        }
        Expr::Call { callee, args, .. } => {
            let (mut count, mut unsafe_context) = count_uses_expr(callee, name, in_loop);
            for arg in args {
                let (arg_count, arg_unsafe) = count_uses_expr(arg, name, in_loop);
                count += arg_count;
                unsafe_context |= arg_unsafe;
            }
            (count, unsafe_context)
        }
        Expr::Field { base, .. } => count_uses_expr(base, name, in_loop),
        Expr::Index { base, index, .. } => {
            let (mut count, mut unsafe_context) = count_uses_expr(base, name, in_loop);
            let (index_count, index_unsafe) = count_uses_expr(index, name, in_loop);
            count += index_count;
            unsafe_context |= index_unsafe;
            (count, unsafe_context)
        }
        Expr::Lambda { body, .. } => count_uses_expr(body, name, true),
        Expr::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            let (mut count, mut unsafe_context) = count_uses_expr(cond, name, in_loop);
            for stmt in &then_block.stmts {
                let (body_count, body_unsafe) = count_uses_stmt(stmt, name, in_loop);
                count += body_count;
                unsafe_context |= body_unsafe;
            }
            if let Some(branch) = else_branch {
                let (branch_count, branch_unsafe) = count_uses_expr(branch, name, in_loop);
                count += branch_count;
                unsafe_context |= branch_unsafe;
            }
            (count, unsafe_context)
        }
        Expr::Match {
            scrutinee, arms, ..
        } => {
            let (mut count, mut unsafe_context) = count_uses_expr(scrutinee, name, in_loop);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    let (guard_count, guard_unsafe) = count_uses_expr(guard, name, in_loop);
                    count += guard_count;
                    unsafe_context |= guard_unsafe;
                }
                let (body_count, body_unsafe) = count_uses_expr(&arm.body, name, in_loop);
                count += body_count;
                unsafe_context |= body_unsafe;
            }
            (count, unsafe_context)
        }
        Expr::Block(block) => {
            let mut count = 0;
            let mut unsafe_context = false;
            for stmt in &block.stmts {
                let (stmt_count, stmt_unsafe) = count_uses_stmt(stmt, name, in_loop);
                count += stmt_count;
                unsafe_context |= stmt_unsafe;
            }
            (count, unsafe_context)
        }
        Expr::SectionLeft { lhs, .. } => count_uses_expr(lhs, name, in_loop),
        Expr::SectionRight { rhs, .. } => count_uses_expr(rhs, name, in_loop),
        Expr::Quote { .. } => (0, false),
        Expr::Await { expr, .. } => count_uses_expr(expr, name, in_loop),
        Expr::Spawn { block, .. } => {
            let mut count = 0;
            let mut unsafe_context = false;
            for stmt in &block.stmts {
                let (stmt_count, stmt_unsafe) = count_uses_stmt(stmt, name, true);
                count += stmt_count;
                unsafe_context |= stmt_unsafe;
            }
            (count, unsafe_context)
        }
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Bool { .. }
        | Expr::Str { .. }
        | Expr::Char { .. }
        | Expr::Bytes { .. }
        | Expr::Unit { .. }
        | Expr::Solve { .. } => (0, false),
    }
}

fn contains_ref(ty: &Type) -> bool {
    match ty {
        Type::Ref { .. } => true,
        Type::Linear { inner, .. } => contains_ref(inner),
        Type::List(inner) => contains_ref(inner),
        Type::Tuple(items) => items.iter().any(contains_ref),
        Type::Record { fields, .. } => fields.iter().any(|(_, ty)| contains_ref(ty)),
        Type::Function(args, result) => args.iter().any(contains_ref) || contains_ref(result),
        Type::Adt(_, args) => args.iter().any(contains_ref),
        _ => false,
    }
}

fn match_impl_pattern(pattern: &Type, target: &Type, subst: &mut HashMap<TypeVar, Type>) -> bool {
    match pattern {
        Type::Var(var) => match subst.get(var) {
            Some(existing) => existing == target,
            None => {
                subst.insert(*var, target.clone());
                true
            }
        },
        Type::Int(width) => matches!(target, Type::Int(target_width) if target_width == width),
        Type::Float => matches!(target, Type::Float),
        Type::Bool => matches!(target, Type::Bool),
        Type::Str => matches!(target, Type::Str),
        Type::Char => matches!(target, Type::Char),
        Type::Bytes => matches!(target, Type::Bytes),
        Type::Unit => matches!(target, Type::Unit),
        Type::Never => matches!(target, Type::Never),
        Type::List(inner) => match target {
            Type::List(target_inner) => match_impl_pattern(inner, target_inner, subst),
            _ => false,
        },
        Type::Tuple(items) => match target {
            Type::Tuple(target_items) => {
                items.len() == target_items.len()
                    && items
                        .iter()
                        .zip(target_items.iter())
                        .all(|(pattern, target)| match_impl_pattern(pattern, target, subst))
            }
            _ => false,
        },
        Type::Record { fields, .. } => match target {
            Type::Record {
                fields: target_fields,
                ..
            } => fields.iter().all(|(name, pattern)| {
                target_fields
                    .iter()
                    .find(|(target_name, _)| target_name == name)
                    .is_some_and(|(_, target)| match_impl_pattern(pattern, target, subst))
            }),
            _ => false,
        },
        Type::Adt(name, args) => match target {
            Type::Adt(target_name, target_args) if name == target_name => {
                args.len() == target_args.len()
                    && args
                        .iter()
                        .zip(target_args.iter())
                        .all(|(pattern, target)| match_impl_pattern(pattern, target, subst))
            }
            _ => false,
        },
        Type::Function(params, ret) => match target {
            Type::Function(target_params, target_ret) => {
                params.len() == target_params.len()
                    && params
                        .iter()
                        .zip(target_params.iter())
                        .all(|(pattern, target)| match_impl_pattern(pattern, target, subst))
                    && match_impl_pattern(ret, target_ret, subst)
            }
            _ => false,
        },
        Type::Ref {
            mutable,
            inner,
            lifetime: _,
        } => match target {
            Type::Ref {
                mutable: target_mutable,
                inner: target_inner,
                ..
            } if mutable == target_mutable => match_impl_pattern(inner, target_inner, subst),
            _ => false,
        },
        Type::Linear { inner, .. } => match target {
            Type::Linear {
                inner: target_inner,
                ..
            } => match_impl_pattern(inner, target_inner, subst),
            _ => false,
        },
    }
}

fn is_concrete_impl_type(ty: &Type) -> bool {
    match ty {
        Type::Int(IntWidth::I64)
        | Type::Float
        | Type::Bool
        | Type::Str
        | Type::Char
        | Type::Bytes
        | Type::Unit => true,
        Type::Adt(_, args) if args.is_empty() => true,
        _ => false,
    }
}

fn subst_type(ty: &Type, map: &HashMap<TypeVar, Type>) -> Type {
    match ty {
        Type::Var(var) => map.get(var).cloned().unwrap_or(Type::Var(*var)),
        Type::List(inner) => Type::List(Box::new(subst_type(inner, map))),
        Type::Tuple(items) => Type::Tuple(items.iter().map(|item| subst_type(item, map)).collect()),
        Type::Record { fields, tail } => Type::Record {
            fields: fields
                .iter()
                .map(|(name, ty)| (name.clone(), subst_type(ty, map)))
                .collect(),
            tail: tail.map(|var| match map.get(&var) {
                Some(Type::Var(next)) => *next,
                _ => var,
            }),
        },
        Type::Ref {
            mutable,
            lifetime,
            inner,
        } => Type::Ref {
            mutable: *mutable,
            lifetime: lifetime.clone(),
            inner: Box::new(subst_type(inner, map)),
        },
        Type::Linear { name, inner } => Type::Linear {
            name: name.clone(),
            inner: Box::new(subst_type(inner, map)),
        },
        Type::Function(args, result) => Type::Function(
            args.iter().map(|arg| subst_type(arg, map)).collect(),
            Box::new(subst_type(result, map)),
        ),
        Type::Adt(name, args) => Type::Adt(
            name.clone(),
            args.iter().map(|arg| subst_type(arg, map)).collect(),
        ),
        other => other.clone(),
    }
}

fn is_builtin_trait(name: &str) -> bool {
    matches!(
        name,
        "Eq" | "Ord"
            | "Show"
            | "Add"
            | "Sub"
            | "Mul"
            | "Div"
            | "Num"
            | "Sum"
            | "ToInt"
            | "ToFloat"
            | "Index"
            | "Iter"
            | "Send"
            | "Sync"
    )
}

fn builtin_type_supports_trait(ty: &Type, trait_name: &str) -> bool {
    if let Type::Linear { inner, .. } = ty {
        return builtin_type_supports_trait(inner, trait_name);
    }
    match trait_name {
        "Show" => !matches!(ty, Type::Function(_, _) | Type::Never),
        "Eq" => match ty {
            Type::Int(_)
            | Type::Float
            | Type::Bool
            | Type::Str
            | Type::Char
            | Type::Bytes
            | Type::Unit
            | Type::Ref { .. } => true,
            Type::List(inner) => builtin_type_supports_trait(inner, "Eq"),
            Type::Tuple(items) => items
                .iter()
                .all(|item| builtin_type_supports_trait(item, "Eq")),
            Type::Record { fields, .. } => fields
                .iter()
                .all(|(_, field)| builtin_type_supports_trait(field, "Eq")),
            Type::Adt(_, args) => args
                .iter()
                .all(|arg| builtin_type_supports_trait(arg, "Eq")),
            _ => false,
        },
        "Ord" => match ty {
            Type::Int(_) | Type::Float | Type::Str | Type::Char => true,
            Type::List(inner) => builtin_type_supports_trait(inner, "Ord"),
            Type::Tuple(items) => items
                .iter()
                .all(|item| builtin_type_supports_trait(item, "Ord")),
            _ => false,
        },
        "Add" => matches!(ty, Type::Int(_) | Type::Float | Type::Str | Type::List(_)),
        "Sub" | "Mul" | "Div" | "Num" | "Sum" => {
            matches!(ty, Type::Int(_) | Type::Float)
        }
        "ToInt" => matches!(ty, Type::Int(_) | Type::Float | Type::Bool | Type::Str),
        "ToFloat" => matches!(ty, Type::Int(_) | Type::Float | Type::Str),
        "Index" | "Iter" => matches!(ty, Type::List(_) | Type::Str | Type::Bytes),
        "Send" | "Sync" => match ty {
            Type::Ref { .. } | Type::Function(_, _) | Type::Never => false,
            Type::List(inner) => builtin_type_supports_trait(inner, trait_name),
            Type::Tuple(items) => items
                .iter()
                .all(|item| builtin_type_supports_trait(item, trait_name)),
            Type::Record { fields, .. } => fields
                .iter()
                .all(|(_, field)| builtin_type_supports_trait(field, trait_name)),
            Type::Adt(_, args) => args
                .iter()
                .all(|arg| builtin_type_supports_trait(arg, trait_name)),
            _ => true,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pl_parser::parse_source;

    fn check_src(source: &str) -> Result<CheckOutput, TypeError> {
        let program = parse_source(source).expect("parse");
        check(&program)
    }

    fn expect_ok(source: &str) -> CheckOutput {
        check_src(source).unwrap_or_else(|error| panic!("{error:?}\n{source}"))
    }

    #[test]
    fn checks_hello() {
        let output = expect_ok("fn main() {\n  println(\"hello\")\n}");
        assert_eq!(output.functions[0].name, "main");
    }

    #[test]
    fn checks_type_attributes() {
        let program = parse_source(
            "@send type Job = %{ id: Int }\n\
             @send type Bad = %{ r: &Int }\n\
             @send type Generic[T] = %{ x: T }\n\
             fn main() {}",
        )
        .expect("parse");
        let report = check_all(&program);
        assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "SKN0106" && error.message.contains("Bad"))
        );

        let positive =
            parse_source("@send type Box[T] = %{ value: T }\nfn main() {}").expect("parse");
        assert!(check_all(&positive).errors.is_empty());

        let negative = parse_source(
            "@send type Box[T] = %{ value: T }\n\
             fn need_send[T: Send](x: T) -> T { x }\n\
             fn main() {\n\
             \x20 let x = 1\n\
             \x20 let b: Box[&Int] = %{ value: &x }\n\
             \x20 need_send(b)\n\
             }",
        )
        .expect("parse");
        let report = check_all(&negative);
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.message.contains("Send")),
            "{:?}",
            report.errors
        );
    }

    #[test]
    fn borrowing_builtins_do_not_move() {
        expect_ok(
            "fn main() {\n\
             \x20 let s = \"abc\"\n\
             \x20 let n = len(s)\n\
             \x20 println(n)\n\
             \x20 println(s)\n\
             \x20 let t = clone(s)\n\
             \x20 println(t)\n\
             \x20 println(s == \"abc\")\n\
             }",
        );
    }

    #[test]
    fn checks_function_types() {
        let output = expect_ok(
            "fn inc(x: Int) -> Int { x + 1 }\n\
             fn apply(f: fn(Int) -> Int, x: Int) -> Int { f(x) }\n\
             fn main() { println(apply(inc, 1)) }",
        );
        assert_eq!(output.functions[1].signature, "((Int) -> Int, Int) -> Int");

        let error = check_src(
            "fn inc(x: Int) -> Int { x + 1 }\n\
             fn main() { let f: fn(Int, Int) -> Int = inc }",
        )
        .unwrap_err();
        assert!(
            error.message.contains("type") || error.message.contains("function"),
            "{error:?}"
        );
    }

    #[test]
    fn checks_send_sync_attributes() {
        let program = parse_source(
            "@send fn bad(x: &Int) -> Int { *x }\n\
             @sync fn bad2(x: &mut Int) -> Int { *x }\n\
             @foo fn nope() {}\n\
             fn main() {}",
        )
        .expect("parse");
        let report = check_all(&program);
        assert_eq!(report.errors.len(), 3, "{:?}", report.errors);
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.code == "SKN0106" && error.message.contains("&Int"))
        );
        assert!(report.errors.iter().any(|error| error.code == "SKN0105"));

        let ok = parse_source(
            "@send fn good(x: Int) -> Int { x }\n\
             @send fn generic[T: Send](x: T) -> T { x }\n\
             fn main() {}",
        )
        .expect("parse");
        assert!(check_all(&ok).errors.is_empty());
    }

    #[test]
    fn collects_multiple_statement_errors() {
        let program = parse_source(
            "fn main() {\n\
             \x20 let a: Int = \"x\"\n\
             \x20 let b: Bool = 1\n\
             \x20 let c: Str = 2\n\
             }",
        )
        .expect("parse");
        let report = check_all(&program);
        assert_eq!(report.errors.len(), 3, "{:?}", report.errors);
        // The exact codes differ per error; what matters is that every one is a
        // type-checker diagnostic.
        assert!(
            report
                .errors
                .iter()
                .all(|error| error.code.as_str().starts_with("SKN01")),
            "{:?}",
            report.errors
        );
    }

    #[test]
    fn collects_multiple_function_errors() {
        let program = parse_source("fn a() -> Int { \"x\" }\nfn b() -> Bool { 1 }\nfn main() {}\n")
            .expect("parse");
        let report = check_all(&program);
        assert_eq!(report.errors.len(), 2, "{:?}", report.errors);
        // The exact codes differ per error; what matters is that every one is a
        // type-checker diagnostic.
        assert!(
            report
                .errors
                .iter()
                .all(|error| error.code.as_str().starts_with("SKN01")),
            "{:?}",
            report.errors
        );
        assert!(report.errors[0].span.start < report.errors[1].span.start);
    }

    #[test]
    fn checks_pipeline_signature() {
        let output = expect_ok(
            "fn total(xs: [Int]) -> Int {\n\
             \x20 xs | where \\odd | map (2 *) | sum\n\
             }",
        );
        assert_eq!(output.functions[0].signature, "([Int]) -> Int");
    }

    #[test]
    fn checks_adt() {
        let output = expect_ok(
            "type Shape = Circle(Int) | Rect(Int, Int)\n\
             fn area(shape: Shape) -> Int {\n\
             \x20 match shape {\n\
             \x20   Circle(r) => 3 * r * r\n\
             \x20   Rect(w, h) => w * h\n\
             \x20 }\n\
             }",
        );
        assert_eq!(output.functions[0].signature, "(Shape) -> Int");
    }

    #[test]
    fn checks_result_and_question() {
        let output = expect_ok(
            "type Result[T, E] = Ok(T) | Err(E)\n\
             fn parse(n: Int) -> Result[Int, Str] {\n\
             \x20 if n < 0 { Err(\"negative\") } else { Ok(n) }\n\
             }\n\
             fn doubled(n: Int) -> Result[Int, Str] {\n\
             \x20 let x = parse(n)?\n\
             \x20 Ok(x * 2)\n\
             }",
        );
        assert_eq!(output.functions[0].signature, "(Int) -> Result[Int, Str]");
        assert_eq!(output.functions[1].signature, "(Int) -> Result[Int, Str]");
    }

    #[test]
    fn checks_option_and_nullary_constructors() {
        expect_ok(
            "type Option[T] = None | Some(T)\n\
             fn find(xs: [Int], target: Int) -> Option[Int] {\n\
             \x20 for x in xs {\n\
             \x20   if x == target { return Some(x) }\n\
             \x20 }\n\
             \x20 None\n\
             }\n\
             fn main() {\n\
             \x20 match find([1, 2], 2) {\n\
             \x20   Some(value) => println(value)\n\
             \x20   None => println(\"none\")\n\
             \x20 }\n\
             }",
        );
    }

    #[test]
    fn checks_numeric_suffixes() {
        let output = expect_ok(
            "fn add(x: u8, y: u8) -> u8 { x + y }\n\
             fn main() { println(add(1u8, 2u8)) }",
        );
        assert_eq!(output.functions[0].signature, "(u8, u8) -> u8");
    }

    #[test]
    fn rejects_mixed_integer_widths() {
        let error = check_src("fn add(x: u8, y: u16) -> u8 { x + y }").unwrap_err();
        assert!(error.message.contains("not applicable"), "{error:?}");
    }

    #[test]
    fn rejects_return_type_mismatch() {
        let error = check_src("fn f() -> Int {\n  \"x\"\n}").unwrap_err();
        assert!(error.message.contains("incompatible types"), "{error:?}");
    }

    #[test]
    fn checks_module_trait_visibility() {
        expect_ok(
            r#"mod pretty {
  pub trait Pretty[T] {
    fn pretty(x: T) -> Str
  }
}
use pretty::Pretty
impl Pretty[Int] {
  fn pretty(x: Int) -> Str { "int:{x}" }
}
fn render[T: Pretty](value: T) -> Str { pretty(value) }
fn main() { println(render(42)) }"#,
        );

        let error = check_src(
            r#"mod pretty { pub trait Pretty[T] { fn pretty(x: T) -> Str } }
impl Pretty[Int] { fn pretty(x: Int) -> Str { "x" } }
fn main() { println(1) }"#,
        )
        .unwrap_err();
        assert!(
            error.message.contains("trait `Pretty` is not visible"),
            "{error:?}"
        );

        let error = check_src(
            r#"mod pretty { trait Pretty[T] { fn pretty(x: T) -> Str } }
impl Pretty[Int] { fn pretty(x: Int) -> Str { "x" } }
fn main() { println(1) }"#,
        )
        .unwrap_err();
        assert!(error.message.contains("not visible"), "{error:?}");

        let error = check_src(
            r#"mod pretty { trait Pretty[T] { fn pretty(x: T) -> Str } }
use pretty::Pretty
fn main() { println(1) }"#,
        )
        .unwrap_err();
        assert!(error.message.contains("is not a public"), "{error:?}");
    }

    #[test]
    fn checks_module_variant_visibility() {
        expect_ok(
            r#"mod types { pub type Color = Red | Blue }
use types::Color
fn main() {
  let c: Color = Red
  match c {
    Red => println("red")
    Blue => println("blue")
  }
  let q: types::Color = types::Blue
  println(q)
}"#,
        );

        let error = check_src(
            r#"mod types { pub type Color = Red | Blue }
fn main() { let c = Red; println(c) }"#,
        )
        .unwrap_err();
        assert!(
            error.message.contains("variant `Red` is not visible"),
            "{error:?}"
        );

        let error = check_src(
            r#"mod types { type Private = Hidden | Visible }
fn main() { let c = Hidden; println(c) }"#,
        )
        .unwrap_err();
        assert!(
            error.message.contains("variant `Hidden` is not visible"),
            "{error:?}"
        );
    }

    #[test]
    fn checks_module_type_visibility() {
        expect_ok(
            r#"mod types {
  type Hidden = Int
  pub type Header = %{magic: Hidden}
  pub type Public = Hidden
}
use types::Header
use types::Public
fn main() {
  let header: Header = %{magic: 7}
  let public: Public = 9
  let qualified: types::Public = 3
  println(header.magic)
  println(public)
  println(qualified)
}"#,
        );

        let error = check_src(
            r#"mod types { type Secret = Int }
fn main() { let x: types::Secret = 1; println(x) }"#,
        )
        .unwrap_err();
        assert!(error.message.contains("not visible"), "{error:?}");

        let error = check_src(
            r#"mod types { pub type Header = Int }
fn main() { let x: Header = 1; println(x) }"#,
        )
        .unwrap_err();
        assert!(error.message.contains("not visible"), "{error:?}");

        let error = check_src(
            r#"mod types { type Secret = Int }
use types::Secret
fn main() { let x: Secret = 1; println(x) }"#,
        )
        .unwrap_err();
        assert!(error.message.contains("is not a public"), "{error:?}");
    }

    #[test]
    fn checks_module_visibility_and_use() {
        expect_ok(
            r#"mod elf {
  fn secret() -> Int { 2 }
  pub fn public() -> Int { secret() }
}
use elf::*
fn main() {
  println(public())
  println(elf::public())
}"#,
        );

        let error = check_src(
            r#"mod elf { fn secret() -> Int { 2 } }
fn main() { println(elf::secret()) }"#,
        )
        .unwrap_err();
        assert!(error.message.contains("is not public"), "{error:?}");

        let error = check_src(
            r#"mod elf { pub fn public() -> Int { 1 } }
fn main() { println(public()) }"#,
        )
        .unwrap_err();
        assert!(
            error.message.contains("is not visible from the top level"),
            "{error:?}"
        );

        let error = check_src(
            r#"mod elf { fn secret() -> Int { 2 } }
use elf::secret
fn main() { println(secret()) }"#,
        )
        .unwrap_err();
        assert!(
            error.message.contains("is not a public function"),
            "{error:?}"
        );
    }

    #[test]
    fn checks_or_pattern_bindings() {
        expect_ok(
            r#"fn main() {
  match 1 {
    0 | 1 => println("small")
    _ => println("big")
  }
}"#,
        );

        let error = check_src(
            r#"fn main() {
  match Some(1) {
    Some(x) | None => println(x)
  }
}"#,
        )
        .unwrap_err();
        assert!(error.message.contains("or-pattern"), "{error:?}");
    }

    #[test]
    fn rejects_unknown_name() {
        let error = check_src("fn main() { println(nope) }").unwrap_err();
        assert!(error.message.contains("unknown name"), "{error:?}");
    }

    #[test]
    fn checks_interpolation_names() {
        expect_ok(
            r#"fn main() {
  let x = 1
  println("x = {x}")
  println("literal {{braces}}")
}"#,
        );
        let error = check_src(r#"fn main() { println("x = {pritnln}") }"#).unwrap_err();
        assert!(error.message.contains("unknown variable"), "{error:?}");
        assert!(error.message.contains("did you mean"), "{error:?}");
    }

    #[test]
    fn suggests_close_identifiers_and_types() {
        let error = check_src("fn main() { pritnln(1) }").unwrap_err();
        assert!(error.message.contains("did you mean"), "{error:?}");
        assert!(error.message.contains("println"), "{error:?}");

        let error = check_src("fn main() { let x: Innt = 1; println(x) }").unwrap_err();
        assert!(error.message.contains("did you mean"), "{error:?}");
        assert!(error.message.contains("Int"), "{error:?}");
    }

    #[test]
    fn rejects_question_in_wrong_return() {
        let error = check_src(
            "fn f() -> Int {\n\
             \x20 let x = Ok(1)?\n\
             \x20 x\n\
             }",
        )
        .unwrap_err();
        assert!(error.message.contains("incompatible types"), "{error:?}");
    }

    #[test]
    fn checks_for_and_assignment() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut total = 0\n\
             \x20 for x in [1, 2, 3] {\n\
             \x20   total := total + x\n\
             \x20 }\n\
             \x20 println(total)\n\
             }",
        );
    }

    #[test]
    fn checks_records_and_field_access() {
        let output = expect_ok(
            "type Header = %{ magic: u32, version: u16 }\n\
             fn magic(h: Header) -> u32 { h.magic }\n\
             fn main() { println(magic(%{magic: 1u32, version: 2u16})) }",
        );
        assert_eq!(
            output.functions[0].signature,
            "(%{magic: u32, version: u16}) -> u32"
        );
    }

    #[test]
    fn checks_inferred_map() {
        expect_ok(
            "fn main() {\n\
             \x20 let xs = [1, 2, 3]\n\
             \x20 let ys = xs | map (2 *)\n\
             \x20 println(ys)\n\
             }",
        );
    }

    #[test]
    fn checks_async_tasks() {
        let output = expect_ok(
            "async fn twice(x: Int) -> Int { x * 2 }\n\
             fn main() {\n\
             \x20 let base = 10\n\
             \x20 let a = spawn { base + 1 }\n\
             \x20 let b = spawn { 2 }\n\
             \x20 println(await a + await b)\n\
             \x20 println(await twice(21))\n\
             \x20 }",
        );
        assert!(output.functions.iter().any(|function| {
            function.name == "twice" && function.signature.contains("Task[Int]")
        }));
    }

    #[test]
    fn rejects_task_leak() {
        let error = check_src("fn main() { let t = spawn { 1 } }").unwrap_err();
        assert!(error.message.contains("not consumed"), "{error:?}");
    }

    #[test]
    fn rejects_spawn_reference_capture() {
        let error = check_src(
            "fn main() {\n\
             \x20 let x = 1\n\
             \x20 let r = &x\n\
             \x20 let t = spawn { *r }\n\
             \x20 println(await t)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("not Send"), "{error:?}");
    }

    #[test]
    fn checks_shared_primitives() {
        expect_ok(
            "fn main() {\n\
             \x20 let m: Mutex[Int] = mutex(0)\n\
             \x20 let a = spawn {\n\
             \x20   mutex_update(m, (x -> x + 1))\n\
             \x20   0\n\
             \x20 }\n\
             \x20 await a\n\
             \x20 println(mutex_get(m))\n\
             \x20 let rw: RwLock[Str] = rwlock(\"a\")\n\
             \x20 rw_write(rw, \"b\")\n\
             \x20 println(rw_read(rw))\n\
             \x20 let s: Shared[Str] = shared(\"c\")\n\
             \x20 println(shared_get(s))\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_nonblocking_tcp() {
        expect_ok(
            r#"fn main() {
  let listener = tcp_listen("127.0.0.1:0")
  tcp_listener_nonblocking(listener, true)
  match tcp_accept_opt(listener) {
    Some(stream) => {
      tcp_stream_nonblocking(stream, true)
      match tcp_read_opt(stream) {
        Some(text) => println(text)
        None => println("none")
      }
      tcp_close(stream)
    }
    None => println("none")
  }
  tcp_close(listener)
}"#,
        );
    }

    #[test]
    fn checks_task_cancellation() {
        expect_ok(
            "fn main() {\n\
             \x20 let t = spawn { 42 }\n\
             \x20 cancel(t)\n\
             \x20 }",
        );
        let error = check_src(
            "fn main() {\n\
             \x20 let t = spawn { 42 }\n\
             \x20 cancel(t)\n\
             \x20 println(await t)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("moved"), "{error:?}");
    }

    #[test]
    fn checks_channel_tasks() {
        expect_ok(
            "fn main() {
               let ch: Chan[Int] = chan()
               let t = spawn {
                 send(ch, 42)
                 0
               }
               println(recv(ch) + await t)
               }",
        );
    }

    #[test]
    fn checks_stdlib_bytes_text_and_fmt() {
        // A real temp dir: `/tmp` does not exist on every host (Android, Windows).
        let dir = std::env::temp_dir().join(format!("pl_m7_type_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let text_path = dir.join("text.txt");
        let bytes_path = dir.join("bytes.bin");
        expect_ok(&format!(
            r#"fn main() {{
  let data = b"ABCD"
  let patched = bytes_patch(&data, 1, b"xy")
  println(bytes_len(&data) + bytes_get(&data, 0))
  println(bytes_to_str(&patched))
  println(bytes_to_str(&bytes_concat(&data, &b"!")))
  println(fmt_hex(255) + " " + fmt_bin(5) + " " + fmt_fixed(2.5, 2))

  let text = "  a,b  "
  let trimmed = trim(&text)
  let parts = split(&trimmed, ",")
  println(trimmed)
  println(len(parts))
  println(starts_with(&text, "  a"))
  println(ends_with(&text, "  "))
  println(replace(&text, "a", "X"))
  println(slice(&text, 2, 3))
  println(parse_int(&" 42 "))
  println(parse_float(&" 2.5 "))

  write_file("{text}", "hello")
  println(read_file("{text}"))
  let bytes = str_bytes("payload")
  write_file_bytes("{bytes}", bytes)
  let readback = read_file_bytes("{bytes}")
  println(file_exists("{bytes}"))
  println(bytes_to_str(&bytes_slice(&readback, 0, 3)))
}}"#,
            text = text_path.display(),
            bytes = bytes_path.display()
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checks_elf_helpers_and_temporary_borrows() {
        expect_ok(
            r#"fn main() {
  let data = read_file_bytes("/proc/self/exe")
  println(elf_is_valid(&data))
  println(elf_section_exists(&data, &".text"))
  println(elf_section_offset(&data, &".text"))
  println(elf_section_size(&data, &".text"))
  println(elf_section_addr(&data, &".text"))
  println(bytes_to_str(&bytes_slice(&b"abcd", 1, 3)))
}"#,
        );
    }

    #[test]
    fn checks_logic_relations_and_typed_solutions() {
        expect_ok(
            "rel parent(Str, Str)\n\
             fact parent(\"Alice\", \"Bob\")\n\
             rel ancestor(A: Str, B: Str) {\n\
             \x20 parent(A, B)\n\
             \x20 or (parent(A, M) and ancestor(M, B))\n\
             }\n\
             table ancestor/2\n\
             fn main() {\n\
             \x20 solve ancestor(\"Alice\", ?who)\n\
             \x20   | each (sol -> println(sol.who))\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_unknown_logic_relation() {
        let error =
            check_src("fn main() { solve missing(1) | each (sol -> println(sol)) }").unwrap_err();
        assert!(error.message.contains("unknown relation"), "{error:?}");
    }

    #[test]
    fn rejects_logic_arity_mismatch() {
        let error = check_src(
            "rel parent(Str, Str)\n\
             fn main() { solve parent(\"Alice\") | each (sol -> println(sol)) }",
        )
        .unwrap_err();
        assert!(error.message.contains("expects 2"), "{error:?}");
    }

    #[test]
    fn checks_generic_impls_and_default_methods() {
        expect_ok(
            "trait Describe[T] {\n\
             \x20 fn describe(x: T) -> Str\n\
             \x20 fn greet(x: T) -> Str { \"hi \" + describe(x) }\n\
             }\n\
             impl Describe[Int] {\n\
             \x20 fn describe(x: Int) -> Str { \"int\" }\n\
             }\n\
             impl[T: Describe] Describe[[T]] {\n\
             \x20 fn describe(xs: [T]) -> Str { \"list\" }\n\
             }\n\
             fn main() {\n\
             \x20 println(greet(1))\n\
             \x20 println(describe([[1], [2]]))\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_generic_impl_without_bound() {
        let error = check_src(
            "trait Describe[T] { fn describe(x: T) -> Str }\n\
             impl Describe[Int] { fn describe(x: Int) -> Str { \"int\" } }\n\
             impl[T] Describe[[T]] { fn describe(xs: [T]) -> Str { describe(xs[0]) } }\n\
             fn main() { println(describe([[1], [2]])) }",
        )
        .unwrap_err();
        assert!(error.message.contains("Describe"), "{error:?}");
    }

    #[test]
    fn checks_numeric_overloading() {
        expect_ok(
            "fn magnitude[T: Num](x: T) -> T { abs(x) }\n\
             fn total[T: Sum](xs: [T]) -> T { sum(xs) }\n\
             fn main() {\n\
             \x20 println(abs(-3.5))\n\
             \x20 println(sum([1.5, 2.5]))\n\
             \x20 println(int(2.9))\n\
             \x20 println(float(2))\n\
             \x20 println(int(\"42\"))\n\
             \x20 println(magnitude(-7.5))\n\
             \x20 println(total([1, 2, 3]))\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_stack_effect_pipeline() {
        let output = expect_ok(
            "fn sub(a: Int, b: Int) -> Int { a - b }\n\
             fn main() {\n\
             \x20 println(1 | 2 | add | 4 | mul)\n\
             \x20 println(10 | 3 | sub)\n\
             \x20 println(10 | sub(3))\n\
             \x20 }",
        );
        let effect = output
            .functions
            .iter()
            .find(|function| function.name == "sub")
            .map(|function| function.effect.as_str())
            .unwrap();
        assert_eq!(effect, "(..a Int Int -- ..a Int)");
    }

    #[test]
    fn rejects_pipeline_leftover_values() {
        let error = check_src("fn main() { let x = 1 | 2 }").unwrap_err();
        assert!(error.message.contains("leaves"), "{error:?}");
    }

    #[test]
    fn rejects_pipeline_stack_underflow() {
        let error = check_src("fn main() { let x = 1 | add }").unwrap_err();
        assert!(error.message.contains("not enough"), "{error:?}");
        assert!(error.message.contains("..a"), "{error:?}");
    }

    #[test]
    fn rejects_pipeline_type_mismatch() {
        let error = check_src(
            "fn main() {\n\
             \x20 let xs = [1, 2]\n\
             \x20 xs | odd\n\
             }",
        )
        .unwrap_err();
        assert!(error.message.contains("incompatible types"), "{error:?}");
    }

    #[test]
    fn rejects_if_branch_mismatch() {
        let error = check_src("fn main() { let x = if true { 1 } else { \"a\" } }").unwrap_err();
        assert!(error.message.contains("incompatible types"), "{error:?}");
    }

    #[test]
    fn checks_generic_identity_and_pair() {
        expect_ok(
            "fn identity[T](x: T) -> T { x }\n\
             fn pair[A, B](a: A, b: B) -> (A, B) { (a, b) }\n\
             fn main() {\n\
             \x20 println(identity(42))\n\
             \x20 println(identity(\"hi\"))\n\
             \x20 println(pair(1, \"x\"))\n\
             }",
        );
    }

    #[test]
    fn checks_trait_bounds() {
        expect_ok(
            "fn max_of[T: Ord](a: T, b: T) -> T {\n\
             \x20 if compare(a, b) > 0 { a } else { b }\n\
             }\n\
             fn double[T: Add](x: T) -> T { add(x, x) }\n\
             fn same[T: Eq](a: T, b: T) -> Bool { eq(a, b) }\n\
             fn main() {\n\
             \x20 println(max_of(1, 2))\n\
             \x20 println(max_of(\"a\", \"b\"))\n\
             \x20 println(double(21))\n\
             \x20 println(double(\"ab\"))\n\
             \x20 println(same(1, 1))\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_missing_trait_bound() {
        let error = check_src(
            "fn bad[T](x: T) -> Bool { compare(x, x) > 0 }\n\
             fn main() { println(bad(1)) }",
        )
        .unwrap_err();
        assert!(error.message.contains("Ord"), "{error:?}");
    }

    #[test]
    fn rejects_unsupported_trait_impl() {
        let error = check_src(
            "fn max_of[T: Ord](a: T, b: T) -> T {\n\
             \x20 if compare(a, b) > 0 { a } else { b }\n\
             }\n\
             fn main() { println(max_of(println, println)) }",
        )
        .unwrap_err();
        assert!(error.message.contains("does not implement"), "{error:?}");
    }

    #[test]
    fn rejects_rigid_type_specialization() {
        let error = check_src("fn bad[T](x: T) -> T { 1 }").unwrap_err();
        assert!(
            error.message.contains("type parameter") || error.message.contains("incompatible"),
            "{error:?}"
        );
    }

    #[test]
    fn rejects_unknown_trait() {
        let error = check_src("fn f[T: Nope](x: T) -> T { x }").unwrap_err();
        assert!(error.message.contains("unknown trait"), "{error:?}");
    }

    #[test]
    fn checks_open_records() {
        let output = expect_ok(
            "fn name_of[R](r: %{name: Str, ..R}) -> Str { r.name }\n\
             fn main() {\n\
             \x20 println(name_of(%{name: \"Ada\", age: 36}))\n\
             \x20 println(name_of(%{name: \"Bob\"}))\n\
             \x20 }",
        );
        assert!(
            output.functions[0].signature.contains("..R"),
            "{:?}",
            output.functions[0]
        );
    }

    #[test]
    fn rejects_open_record_missing_field() {
        let error = check_src(
            "fn name_of[R](r: %{name: Str, ..R}) -> Str { r.name }\n\
             fn main() { println(name_of(%{age: 36})) }",
        )
        .unwrap_err();
        assert!(error.message.contains("record"), "{error:?}");
    }

    #[test]
    fn rejects_non_exhaustive_option() {
        let error = check_src(
            "fn f(value: Option[Int]) -> Int {\n\
             \x20 match value {\n\
             \x20   Some(number) => number\n\
             \x20 }\n\
             }",
        )
        .unwrap_err();
        assert!(error.message.contains("non-exhaustive"), "{error:?}");
        assert!(error.message.contains("None"), "{error:?}");
    }

    #[test]
    fn rejects_non_exhaustive_bool() {
        let error = check_src(
            "fn f(value: Bool) -> Int {\n\
             \x20 match value {\n\
             \x20   true => 1\n\
             \x20 }\n\
             }",
        )
        .unwrap_err();
        assert!(error.message.contains("false"), "{error:?}");
    }

    #[test]
    fn rejects_non_exhaustive_list() {
        let error = check_src(
            "fn f(xs: [Int]) -> Int {\n\
             \x20 match xs {\n\
             \x20   [] => 0\n\
             \x20 }\n\
             }",
        )
        .unwrap_err();
        assert!(error.message.contains("non-empty"), "{error:?}");
    }

    #[test]
    fn accepts_exhaustive_list_match() {
        expect_ok(
            "fn f(xs: [Int]) -> Int {\n\
             \x20 match xs {\n\
             \x20   [] => 0\n\
             \x20   [head, ..tail] => head\n\
             \x20 }\n\
             }",
        );
    }

    #[test]
    fn checks_user_traits() {
        expect_ok(
            "trait Pretty[T] { fn pretty(x: T) -> Str }\n\
             impl Pretty[Int] { fn pretty(x: Int) -> Str { \"int\" } }\n\
             impl Pretty[Str] { fn pretty(x: Str) -> Str { \"str\" } }\n\
             fn render[T: Pretty](value: T) -> Str { pretty(value) }\n\
             fn main() {\n\
             \x20 println(render(42))\n\
             \x20 println(render(\"hi\"))\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_user_trait_for_adt() {
        expect_ok(
            "trait Describe[T] { fn describe(x: T) -> Str }\n\
             type Color = Red | Green\n\
             impl Describe[Color] {\n\
             \x20 fn describe(color: Color) -> Str {\n\
             \x20   match color { Red => \"red\", Green => \"green\" }\n\
             \x20 }\n\
             }\n\
             fn main() { println(describe(Red)) }",
        );
    }

    #[test]
    fn rejects_missing_user_impl() {
        let error = check_src(
            "trait Pretty[T] { fn pretty(x: T) -> Str }\n\
             impl Pretty[Int] { fn pretty(x: Int) -> Str { \"int\" } }\n\
             fn render[T: Pretty](value: T) -> Str { pretty(value) }\n\
             fn main() { println(render(true)) }",
        )
        .unwrap_err();
        assert!(error.message.contains("Pretty"), "{error:?}");
    }

    #[test]
    fn rejects_missing_impl_method() {
        let error = check_src(
            "trait Pretty[T] { fn pretty(x: T) -> Str }\n\
             impl Pretty[Int] { fn wrong(x: Int) -> Str { \"x\" } }\n\
             fn main() { println(1) }",
        )
        .unwrap_err();
        assert!(error.message.contains("missing method"), "{error:?}");
    }

    #[test]
    fn rejects_impl_signature_mismatch() {
        let error = check_src(
            "trait Pretty[T] { fn pretty(x: T) -> Str }\n\
             impl Pretty[Int] { fn pretty(x: Str) -> Str { \"x\" } }\n\
             fn main() { println(1) }",
        )
        .unwrap_err();
        assert!(error.message.contains("incompatible types"), "{error:?}");
    }

    #[test]
    fn checks_borrowing() {
        let output = expect_ok(
            "fn add_one(x: &Int) -> Int { *x + 1 }\n\
             fn main() {\n\
             \x20 let x = 41\n\
             \x20 let r = &x\n\
             \x20 println(add_one(r))\n\
             \x20 }",
        );
        assert_eq!(output.functions[0].signature, "(&Int) -> Int");
    }

    #[test]
    fn checks_linear_consumption() {
        expect_ok(
            "linear type Token = Token(u64)\n\
             fn consume(token: Token) -> u64 {\n\
             \x20 match token { Token(id) => id }\n\
             }\n\
             fn main() {\n\
             \x20 let token = Token(7u64)\n\
             \x20 println(consume(token))\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_use_after_move() {
        let error = check_src(
            "fn main() {\n\
             \x20 let text = \"hello\"\n\
             \x20 let moved = text\n\
             \x20 println(text)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("moved"), "{error:?}");
    }

    #[test]
    fn rejects_move_while_borrowed() {
        let error = check_src(
            "fn main() {\n\
             \x20 let text = \"hello\"\n\
             \x20 let reference = &text\n\
             \x20 let moved = text\n\
             \x20 println(*reference)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("borrowed"), "{error:?}");
    }

    #[test]
    fn rejects_borrow_conflict() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let shared = &x\n\
             \x20 let exclusive = &mut x\n\
             \x20 println(*shared)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("&mut"), "{error:?}");
    }

    #[test]
    fn rejects_use_while_mutably_borrowed() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let reference = &mut x\n\
             \x20 println(x)\n\
             \x20 println(*reference)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("&mut"), "{error:?}");
    }

    #[test]
    fn checks_explicit_lifetimes() {
        let output = expect_ok(
            "fn identity['a](x: &'a Int) -> &'a Int { x }\n\
             fn main() {\n\
             \x20 let x = 41\n\
             \x20 let r = identity(&x)\n\
             \x20 println(*r)\n\
             \x20 }",
        );
        assert_eq!(output.functions[0].signature, "['a](&'a Int) -> &'a Int");
    }

    #[test]
    fn rejects_lifetime_mismatch() {
        let error = check_src("fn bad['a, 'b](x: &'a Int) -> &'b Int { x }").unwrap_err();
        assert!(error.message.contains("lifetime"), "{error:?}");
    }

    #[test]
    fn checks_file_api() {
        expect_ok(
            "fn main() {\n\
             \x20 let file = open(\"x\")\n\
             \x20 let data = read(&file)\n\
             \x20 println(len(data))\n\
             \x20 close(file)\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_unclosed_file() {
        let error = check_src(
            "fn main() {\n\
             \x20 let file = open(\"x\")\n\
             \x20 println(1)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("not consumed"), "{error:?}");
    }

    #[test]
    fn rejects_read_after_close() {
        let error = check_src(
            "fn main() {\n\
             \x20 let file = open(\"x\")\n\
             \x20 close(file)\n\
             \x20 let data = read(&file)\n\
             \x20 println(data)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("moved"), "{error:?}");
    }

    #[test]
    fn checks_file_write() {
        expect_ok(
            "fn main() {\n\
             \x20 let file = create(\"x\")\n\
             \x20 write(&mut file, \"hello\")\n\
             \x20 close(file)\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_write_after_close() {
        let error = check_src(
            "fn main() {\n\
             \x20 let file = create(\"x\")\n\
             \x20 close(file)\n\
             \x20 write(&mut file, \"hello\")\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("moved"), "{error:?}");
    }

    #[test]
    fn checks_borrow_splitting() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut point = %{x: 1, y: 2}\n\
             \x20 let x_ref = &mut point.x\n\
             \x20 let y_ref = &mut point.y\n\
             \x20 *x_ref := 10\n\
             \x20 *y_ref := 20\n\
             \x20 println(point.x)\n\
             \x20 println(point.y)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_nested_and_index_borrow_splitting() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut user = %{profile: %{name: \"Ada\", age: 1}}\n\
             \x20 let name = &mut user.profile.name\n\
             \x20 let age = &mut user.profile.age\n\
             \x20 *name := \"Bob\"\n\
             \x20 *age := 42\n\
             \x20 let mut xs = [1, 2]\n\
             \x20 let a = &mut xs[0]\n\
             \x20 let b = &mut xs[1]\n\
             \x20 *a := 10\n\
             \x20 *b := 20\n\
             \x20 println(user.profile.name)\n\
             \x20 println(xs[1])\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_nll_in_loops() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 for i in [1, 2] {\n\
             \x20   println(*r + i)\n\
             \x20 }\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_nll_ref_copy() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let a = &x\n\
             \x20 let b = a\n\
             \x20 println(*b)\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_nll_lambda_capture() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 let f = (n -> *r + n)\n\
             \x20 println(f(1))\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_mutation_before_lambda_last_use() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 let f = (n -> *r + n)\n\
             \x20 x := 2\n\
             \x20 println(f(1))\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("borrowed"), "{error:?}");
    }

    #[test]
    fn checks_file_write_at_cursor() {
        expect_ok(
            "fn main() {\n\
             \x20 let file = create(\"x\")\n\
             \x20 write(&mut file, \"abc\")\n\
             \x20 seek(&mut file, 1)\n\
             \x20 write(&mut file, \"X\")\n\
             \x20 append(&mut file, \"!\")\n\
             \x20 truncate(&mut file)\n\
             \x20 close(file)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_nll_borrow_in_if_branch() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 if true { println(*r) }\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_nll_ref_copy_used_in_loop() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let a = &x\n\
             \x20 let b = a\n\
             \x20 for i in [1, 2] { println(*b + i) }\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_dynamic_index_borrow() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut xs = [1, 2, 3]\n\
             \x20 let i = 1\n\
             \x20 let r = &mut xs[i]\n\
             \x20 *r := 9\n\
             \x20 println(xs[1])\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_dynamic_index_aliasing() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut xs = [1, 2, 3]\n\
             \x20 let i = 1\n\
             \x20 let a = &mut xs[i]\n\
             \x20 let b = &mut xs[i]\n\
             \x20 println(*a + *b)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("borrowed"), "{error:?}");
    }

    #[test]
    fn checks_string_index_reference() {
        expect_ok(
            "fn main() {\n\
             \x20 let text = \"abc\"\n\
             \x20 let c = &text[1]\n\
             \x20 println(*c)\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_mutable_string_index_reference() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut text = \"abc\"\n\
             \x20 let c = &mut text[1]\n\
             \x20 println(*c)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("UTF-8"), "{error:?}");
    }

    #[test]
    fn checks_linear_consumed_before_break() {
        expect_ok(
            "linear type Ticket = %{ id: u64 }\n\
             fn consume(ticket: Ticket) -> u64 { match ticket { %{id} => id } }\n\
             fn main() {\n\
             \x20 let t: Ticket = %{id: 1u64}\n\
             \x20 while true {\n\
             \x20   println(consume(t))\n\
             \x20   break\n\
             \x20 }\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_linear_consumed_in_conditional_loop() {
        let error = check_src(
            "linear type Ticket = %{ id: u64 }\n\
             fn consume(ticket: Ticket) -> u64 { match ticket { %{id} => id } }\n\
             fn main() {\n\
             \x20 let t: Ticket = %{id: 1u64}\n\
             \x20 let flag = true\n\
             \x20 while flag {\n\
             \x20   println(consume(t))\n\
             \x20   break\n\
             \x20 }\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(
            error.message.contains("not consumed in all branches"),
            "{error:?}"
        );
    }

    #[test]
    fn rejects_linear_leak_before_return() {
        let error = check_src(
            "linear type Ticket = %{ id: u64 }\n\
             fn leak(flag: Bool) -> u64 {\n\
             \x20 let t: Ticket = %{id: 1u64}\n\
             \x20 if flag { return 0u64 }\n\
             \x20 match t { %{id} => id }\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("before return"), "{error:?}");
    }

    #[test]
    fn rejects_stored_closure_keeping_reference() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 let box = %{f: (n -> *r + n)}\n\
             \x20 println(box.f(1))\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("borrowed"), "{error:?}");
    }

    #[test]
    fn rejects_escaping_closure_with_reference() {
        let error = check_src(
            "fn make() {\n\
             \x20 let x = 1\n\
             \x20 let r = &x\n\
             \x20 return (n -> *r + n)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("closure"), "{error:?}");
    }

    #[test]
    fn rejects_double_close() {
        let error = check_src(
            "fn main() {\n\
             \x20 let file = create(\"x\")\n\
             \x20 close(file)\n\
             \x20 close(file)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("moved"), "{error:?}");
    }

    #[test]
    fn rejects_same_field_double_borrow() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut point = %{x: 1, y: 2}\n\
             \x20 let a = &mut point.x\n\
             \x20 let b = &mut point.x\n\
             \x20 println(*a)\n\
             \x20 println(*b)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("borrowed"), "{error:?}");
    }

    #[test]
    fn rejects_move_whole_with_field_borrow() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut point = %{x: 1, y: 2}\n\
             \x20 let a = &mut point.x\n\
             \x20 let moved = point\n\
             \x20 println(*a)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("fields are borrowed"), "{error:?}");
    }

    #[test]
    fn checks_file_streaming() {
        expect_ok(
            "fn main() {\n\
             \x20 let file = create(\"x\")\n\
             \x20 write(&mut file, \"one\\ntwo\")\n\
             \x20 close(file)\n\
             \x20 let stream = open(\"x\")\n\
             \x20 println(read_line(&mut stream))\n\
             \x20 seek(&mut stream, 0)\n\
             \x20 println(read_bytes(&mut stream, 3))\n\
             \x20 close(stream)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_nll_stored_borrow() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 println(*r)\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_borrow_used_after_mutation() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 x := 2\n\
             \x20 println(*r)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("borrowed"), "{error:?}");
    }

    #[test]
    fn checks_nll_temporary_borrow() {
        expect_ok(
            "fn add_one(x: &Int) -> Int { *x + 1 }\n\
             fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 println(add_one(&x))\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_stored_borrow_blocking_mutation() {
        let error = check_src(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 x := 2\n\
             \x20 println(*r)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("borrowed"), "{error:?}");
    }

    #[test]
    fn checks_returning_reference_from_parameter() {
        let output = expect_ok(
            "fn identity_ref(x: &Int) -> &Int { x }\n\
             fn main() {\n\
             \x20 let x = 41\n\
             \x20 let r = identity_ref(&x)\n\
             \x20 println(*r)\n\
             \x20 }",
        );
        assert_eq!(output.functions[0].signature, "(&Int) -> &Int");
    }

    #[test]
    fn rejects_returning_reference() {
        let error = check_src("fn bad(x: Int) -> &Int { &x }").unwrap_err();
        assert!(error.message.contains("ref parameter"), "{error:?}");
    }

    #[test]
    fn rejects_unconsumed_linear() {
        let error = check_src(
            "linear type Token = Token(u64)\n\
             fn main() {\n\
             \x20 let token = Token(7u64)\n\
             \x20 println(1)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("not consumed"), "{error:?}");
    }

    #[test]
    fn rejects_double_consume_linear() {
        let error = check_src(
            "linear type Token = Token(u64)\n\
             fn consume(token: Token) -> u64 { match token { Token(id) => id } }\n\
             fn main() {\n\
             \x20 let token = Token(7u64)\n\
             \x20 println(consume(token))\n\
             \x20 println(consume(token))\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("moved"), "{error:?}");
    }

    #[test]
    fn checks_copy_values_are_reusable() {
        expect_ok(
            "fn main() {\n\
             \x20 let x = 41\n\
             \x20 println(x + 1)\n\
             \x20 println(x + 2)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_mutation_through_mut_ref() {
        expect_ok(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 {\n\
             \x20   let r = &mut x\n\
             \x20   *r := 42\n\
             \x20 }\n\
             \x20 println(x)\n\
             \x20 }",
        );
    }

    #[test]
    fn checks_branch_linear_consumption() {
        expect_ok(
            "linear type Token = Token(u64)\n\
             fn consume(token: Token) -> u64 { match token { Token(id) => id } }\n\
             fn main() {\n\
             \x20 let token = Token(1u64)\n\
             \x20 if true { println(consume(token)) } else { println(consume(token)) }\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_linear_consumed_in_one_branch() {
        let error = check_src(
            "linear type Token = Token(u64)\n\
             fn consume(token: Token) -> u64 { match token { Token(id) => id } }\n\
             fn main() {\n\
             \x20 let token = Token(1u64)\n\
             \x20 if true { println(consume(token)) }\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(
            error.message.contains("not consumed in all branches"),
            "{error:?}"
        );
    }

    #[test]
    fn checks_linear_record() {
        expect_ok(
            "linear type Ticket = %{ id: u64 }\n\
             fn consume(ticket: Ticket) -> u64 {\n\
             \x20 match ticket { %{id} => id }\n\
             }\n\
             fn main() {\n\
             \x20 let ticket: Ticket = %{id: 7u64}\n\
             \x20 println(consume(ticket))\n\
             \x20 }",
        );
    }

    #[test]
    fn rejects_unconsumed_linear_record() {
        let error = check_src(
            "linear type Ticket = %{ id: u64 }\n\
             fn main() {\n\
             \x20 let ticket: Ticket = %{id: 7u64}\n\
             \x20 println(1)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("not consumed"), "{error:?}");
    }

    #[test]
    fn rejects_move_in_one_branch() {
        let error = check_src(
            "fn main() {\n\
             \x20 let text = \"hello\"\n\
             \x20 if true { let moved = text }\n\
             \x20 println(text)\n\
             \x20 }",
        )
        .unwrap_err();
        assert!(error.message.contains("moved"), "{error:?}");
    }

    #[test]
    fn guards_do_not_make_match_exhaustive() {
        let error = check_src(
            "fn f(value: Bool) -> Int {\n\
             \x20 match value {\n\
             \x20   true if true => 1\n\
             \x20   false => 0\n\
             \x20 }\n\
             }",
        )
        .unwrap_err();
        assert!(error.message.contains("true"), "{error:?}");
    }

    #[test]
    fn diagnostics_use_specific_codes() {
        // The code is part of the interface: an editor or a CI script has to be
        // able to tell a linearity problem from a typo without parsing English.
        for (source, expected) in [
            ("fn main() { let x: Int = \"s\" }", ErrorCode::TypeMismatch),
            (
                "fn f(a: Int) -> Int { a }\nfn main() { println(f(1, 2)) }",
                ErrorCode::Arity,
            ),
            (
                "fn main() {\n  let t = spawn { 42 }\n  cancel(t)\n  println(await t)\n}",
                ErrorCode::Linearity,
            ),
            (
                "fn f(value: Option[Int]) -> Int {\n  match value {\n    Some(number) => number\n  }\n}",
                ErrorCode::Pattern,
            ),
            ("fn main() {\n  let x = 1 | 2\n}", ErrorCode::Effect),
            ("fn main() { let x = missing_name }", ErrorCode::UnknownName),
            (
                "type A = Int\ntype A = Str\nfn main() {}",
                ErrorCode::Duplicate,
            ),
            (
                "mod inner { fn hidden() -> Int { 1 } }\nfn main() { println(inner::hidden()) }",
                ErrorCode::Visibility,
            ),
            ("fn main() {\n  match 1 {}\n}", ErrorCode::Declaration),
            (
                "fn main() {\n  let f = (x -> x)\n  println(\"{f}\")\n}",
                ErrorCode::TraitBound,
            ),
        ] {
            let error = check_src(source).unwrap_err();
            assert_eq!(error.code, expected, "{source}\n{error:?}");
        }
    }
}
