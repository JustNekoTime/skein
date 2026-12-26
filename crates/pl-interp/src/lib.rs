//! M1: tree-walking interpreter for the Skein core.
//!
//! Supports literals, pipelines, functions, `let`/`:=`, `if`, `match`,
//! lists, records, lambdas, sections, string interpolation, and the basic stdlib.
//! Types, linearity, logic, async, and code generation are the next milestones.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
use std::sync::mpsc;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, RwLock, TryLockError};
use std::time::Duration;

mod executor;
use pl_logic as logic;

use executor::{Executor, TaskHandle, lock_or_recover};

use logic::LogicProgram;

use pl_ast::{
    BinOp, Block, Expr, Item, Literal, LogicTerm, MatchArm, Pattern, Program, Stmt, TypeExpr, UnOp,
    UseDecl,
};
use pl_diagnostics::ErrorCode;
use pl_lexer::Span;

const MAX_CALL_DEPTH: usize = 512;

/// How long a task waits between attempts to take a contended user lock.
///
/// `Mutex::lock` and `RwLock::write` block with no way to notice cancellation, so
/// a task queued behind a long callback could never be cancelled.
const LOCK_RETRY: Duration = Duration::from_micros(500);

/// How long a single channel or task wait may hold its lock.
///
/// Every wait is sliced so cancellation is noticed and so a second waiter is
/// never blocked for longer than one slice.
const WAIT_SLICE: Duration = Duration::from_millis(50);

/// How long `cancel` waits for the target to unwind before giving up.
///
/// `cancel` used to wait for the target indefinitely; a target stuck outside a
/// cancellation point could hang the caller forever.
const CANCEL_JOIN_TIMEOUT: Duration = Duration::from_millis(500);

/// Largest list `range` will build in one go.
const MAX_RANGE_ITEMS: i64 = 1_000_000;

/// Largest file a single `read_file`/`read_file_bytes` will load.
///
/// It has to stay above the size of a debug build of `skn` (about 100 MB), because
/// `examples/elf_patch.kn` reads `/proc/self/exe`; the ceiling only exists so that
/// a multi-gigabyte file or `/dev/zero` becomes an error instead of an abort.
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// Largest line `tcp_read_line` will accumulate before reporting an error.
const MAX_TCP_LINE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug)]
pub struct TraceFrame {
    pub function: String,
    pub span: Span,
}

#[derive(Clone)]
pub struct RuntimeError {
    pub message: String,
    pub code: ErrorCode,
    early_return: Option<Box<Value>>,
    exit_code: Option<i32>,
    trace: Vec<TraceFrame>,
    output: String,
}

impl fmt::Debug for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RuntimeError({})", self.message)
    }
}

impl RuntimeError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: ErrorCode::Runtime,
            early_return: None,
            exit_code: None,
            trace: Vec::new(),
            output: String::new(),
        }
    }

    fn early_return(value: Value) -> Self {
        Self {
            message: "early return from function".into(),
            code: ErrorCode::Runtime,
            early_return: Some(Box::new(value)),
            exit_code: None,
            trace: Vec::new(),
            output: String::new(),
        }
    }

    fn exit(code: i32) -> Self {
        Self {
            message: format!("exit({code})"),
            code: ErrorCode::Runtime,
            early_return: None,
            exit_code: Some(code),
            trace: Vec::new(),
            output: String::new(),
        }
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub fn trace(&self) -> &[TraceFrame] {
        &self.trace
    }

    pub fn output(&self) -> &str {
        &self.output
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RuntimeError {}

/// Convenient entry point: run a program and return the accumulated stdout.
pub fn run(program: &Program, args: &[String]) -> Result<String, RuntimeError> {
    let mut interpreter = Interpreter::new();
    match interpreter.run_program(program, args) {
        Ok(()) => Ok(interpreter.output),
        Err(mut error) => {
            error.output = std::mem::take(&mut interpreter.output);
            Err(error)
        }
    }
}

pub fn run_with_threads(
    program: &Program,
    args: &[String],
    threads: usize,
) -> Result<String, RuntimeError> {
    let mut interpreter = Interpreter::with_threads(threads);
    match interpreter.run_program(program, args) {
        Ok(()) => Ok(interpreter.output),
        Err(mut error) => {
            error.output = std::mem::take(&mut interpreter.output);
            Err(error)
        }
    }
}

pub(crate) struct Reactor {
    epoll: RawFd,
    next_token: AtomicU64,
}

impl Reactor {
    pub(crate) fn new() -> std::io::Result<Self> {
        let epoll = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if epoll < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self {
            epoll,
            next_token: AtomicU64::new(1),
        })
    }

    fn add(&self, fd: RawFd, events: u32, token: u64) -> std::io::Result<()> {
        let mut target = libc::epoll_event { events, u64: token };
        if unsafe { libc::epoll_ctl(self.epoll, libc::EPOLL_CTL_ADD, fd, &mut target) } == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::EEXIST) {
            return Err(error);
        }
        // A registration that outlived its waiter (a reused fd number, an early
        // return) used to make every later wait on that fd fail with EEXIST.
        // Re-registering updates the existing entry instead.
        let mut target = libc::epoll_event { events, u64: token };
        if unsafe { libc::epoll_ctl(self.epoll, libc::EPOLL_CTL_MOD, fd, &mut target) } == 0 {
            return Ok(());
        }
        Err(std::io::Error::last_os_error())
    }

    fn remove(&self, fd: RawFd) {
        unsafe {
            libc::epoll_ctl(self.epoll, libc::EPOLL_CTL_DEL, fd, std::ptr::null_mut());
        }
    }

    pub(crate) fn wait(
        &self,
        fd: RawFd,
        events: u32,
        cancel: Option<&CancelHandle>,
    ) -> Result<(), RuntimeError> {
        if cancel.is_some_and(CancelHandle::is_cancelled) {
            return Err(RuntimeError::new("task cancelled"));
        }
        // Every wait registers under fresh tokens, so an event left over from an
        // earlier wait can never be mistaken for this one.
        let token = self.next_token.fetch_add(2, AtomicOrdering::Relaxed);
        let cancel_token = token.wrapping_add(1);
        let target = Registration::new(self, fd, events, token)?;
        let cancellation = match cancel {
            Some(cancel) => Some(Registration::new(
                self,
                cancel.event,
                libc::EPOLLIN as u32,
                cancel_token,
            )?),
            None => None,
        };
        let result = self.poll(token, cancel_token, cancel);
        drop(cancellation);
        drop(target);
        result
    }

    fn poll(
        &self,
        token: u64,
        cancel_token: u64,
        cancel: Option<&CancelHandle>,
    ) -> Result<(), RuntimeError> {
        // Room for the target and the cancel eventfd at once. With a single slot
        // one always-ready fd could keep hiding the other.
        let mut ready = [libc::epoll_event { events: 0, u64: 0 }; 4];
        loop {
            if cancel.is_some_and(CancelHandle::is_cancelled) {
                return Err(RuntimeError::new("task cancelled"));
            }
            let count =
                unsafe { libc::epoll_wait(self.epoll, ready.as_mut_ptr(), ready.len() as i32, 50) };
            if count < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(RuntimeError::new(format!("epoll_wait: {error}")));
            }
            let mut target_ready = false;
            for event in ready.iter().take(count as usize) {
                if event.u64 == cancel_token {
                    return Err(RuntimeError::new("task cancelled"));
                }
                if event.u64 == token {
                    target_ready = true;
                }
            }
            if target_ready {
                if cancel.is_some_and(CancelHandle::is_cancelled) {
                    return Err(RuntimeError::new("task cancelled"));
                }
                return Ok(());
            }
        }
    }
}

/// Removes an fd from the reactor even when its waiter returns early or panics.
struct Registration<'a> {
    reactor: &'a Reactor,
    fd: RawFd,
}

impl<'a> Registration<'a> {
    fn new(reactor: &'a Reactor, fd: RawFd, events: u32, token: u64) -> Result<Self, RuntimeError> {
        reactor
            .add(fd, events, token)
            .map_err(|error| RuntimeError::new(format!("epoll_ctl: {error}")))?;
        Ok(Self { reactor, fd })
    }
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.reactor.remove(self.fd);
    }
}

thread_local! {
    /// One epoll instance per thread.
    ///
    /// The pool used to share a single instance between every task: two tasks
    /// waiting on different sockets could observe each other's readiness, and two
    /// waits for the same fd collided with EEXIST. Each task owns its OS thread,
    /// so a thread-local reactor gives every waiter its own set.
    static REACTOR: RefCell<Option<Rc<Reactor>>> = const { RefCell::new(None) };
}

fn thread_reactor() -> Result<Rc<Reactor>, RuntimeError> {
    REACTOR.with(|slot| {
        if let Some(reactor) = slot.borrow().as_ref() {
            return Ok(reactor.clone());
        }
        let reactor = Rc::new(
            Reactor::new().map_err(|error| RuntimeError::new(format!("reactor: {error}")))?,
        );
        *slot.borrow_mut() = Some(reactor.clone());
        Ok(reactor)
    })
}

impl Drop for Reactor {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.epoll);
        }
    }
}

pub(crate) struct CancelHandle {
    flag: AtomicBool,
    event: RawFd,
}

impl CancelHandle {
    pub(crate) fn new() -> std::io::Result<Self> {
        let event = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if event < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self {
            flag: AtomicBool::new(false),
            event,
        })
    }

    pub(crate) fn cancel(&self) {
        self.flag.store(true, AtomicOrdering::Relaxed);
        let value = 1u64;
        unsafe {
            libc::write(
                self.event,
                &value as *const u64 as *const libc::c_void,
                std::mem::size_of::<u64>(),
            );
        }
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.flag.load(AtomicOrdering::Relaxed)
    }
}

impl Drop for CancelHandle {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.event);
        }
    }
}

pub struct Interpreter {
    pub output: String,
    global: Env,
    call_depth: usize,
    variant_to_adt: HashMap<String, String>,
    trait_impls: HashMap<(String, String, String), Rc<UserFunction>>,
    generic_impls: Vec<GenericImpl>,
    default_methods: HashMap<(String, String), Rc<UserFunction>>,
    logic: LogicProgram,
    program: Option<Program>,
    executor: Arc<Executor>,
    cancel: Option<Arc<CancelHandle>>,
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpreter {
    pub fn new() -> Self {
        Self::with_threads(
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1),
        )
    }

    pub fn with_threads(threads: usize) -> Self {
        Self::with_executor(Arc::new(Executor::new(threads)))
    }

    fn with_executor(executor: Arc<Executor>) -> Self {
        let global = Env::new();
        for (name, builtin) in BUILTINS {
            global.define(*name, Value::Builtin(*builtin));
        }
        // Result/Option are available without explicit type declarations.
        global.define("None", Value::Variant("None".into(), Vec::new()));
        global.define("Some", constructor("Some", 1));
        global.define("Ok", constructor("Ok", 1));
        global.define("Err", constructor("Err", 1));

        let mut variant_to_adt = HashMap::new();
        variant_to_adt.insert("None".into(), "Option".into());
        variant_to_adt.insert("Some".into(), "Option".into());
        variant_to_adt.insert("Ok".into(), "Result".into());
        variant_to_adt.insert("Err".into(), "Result".into());

        Self {
            output: String::new(),
            global,
            call_depth: 0,
            variant_to_adt,
            trait_impls: HashMap::new(),
            generic_impls: Vec::new(),
            default_methods: HashMap::new(),
            logic: LogicProgram::default(),
            program: None,
            executor,
            cancel: None,
        }
    }

    pub fn run_program(&mut self, program: &Program, args: &[String]) -> Result<(), RuntimeError> {
        self.load_program(program)?;

        let main = self
            .global
            .get("main")
            .ok_or_else(|| RuntimeError::new("function `main` not found"))?;

        let main_fn = match &main {
            Value::Function(function) => function.clone(),
            _ => return Err(RuntimeError::new("`main` must be a function")),
        };

        let call_args = match main_fn.params.len() {
            0 => Vec::new(),
            1 => vec![Value::List(
                args.iter().map(|arg| Value::Str(arg.clone())).collect(),
            )],
            count => {
                return Err(RuntimeError::new(format!(
                    "`main` expects 0 or 1 argument but declares {count}"
                )));
            }
        };

        let result = self.call_value(main, call_args)?;
        if let Value::Variant(name, args) = &result {
            if name == "Err" && args.len() == 1 {
                return Err(RuntimeError::new(format!("main returned Err: {}", args[0])));
            }
            if name == "None" {
                return Err(RuntimeError::new("main returned None"));
            }
        }
        Ok(())
    }

    fn load_program(&mut self, program: &Program) -> Result<(), RuntimeError> {
        self.program = Some(program.clone());
        self.logic = LogicProgram::collect(&program.items).map_err(RuntimeError::new)?;
        define_constructors(&program.items, &self.global, &mut self.variant_to_adt);
        define_traits(&program.items, &self.global, &mut self.default_methods);
        define_impls(
            &program.items,
            &self.global,
            &mut self.trait_impls,
            &mut self.generic_impls,
        );
        define_functions(&program.items, &self.global);
        define_use_aliases(&program.items, &self.global);
        Ok(())
    }

    fn install_captures(&self, captures: Vec<(String, SendValue)>) -> Result<(), RuntimeError> {
        for (name, value) in captures {
            self.global.define(name, value.into_value()?);
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn eval_expr(&mut self, expr: &Expr, env: &Env) -> Eval {
        match expr {
            Expr::Int { value, .. } => Ok(Flow::Value(Value::Int(*value))),
            Expr::Float { value, .. } => Ok(Flow::Value(Value::Float(*value))),
            Expr::Bool { value, .. } => Ok(Flow::Value(Value::Bool(*value))),
            Expr::Char { value, .. } => Ok(Flow::Value(Value::Char(*value))),
            Expr::Bytes { value, .. } => Ok(Flow::Value(Value::Bytes(value.clone()))),
            Expr::Str { value, .. } => {
                let text = self.interpolate(value, env)?;
                Ok(Flow::Value(Value::Str(text)))
            }
            Expr::Unit { .. } => Ok(Flow::Value(Value::Unit)),
            Expr::Ident(ident) => env
                .get(&ident.name)
                .map(Flow::Value)
                .ok_or_else(|| RuntimeError::new(format!("unknown name `{}`", ident.name))),
            Expr::Path { segments, .. } => {
                let full = segments
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect::<Vec<_>>()
                    .join("::");
                if let Some(value) = env.get(&full) {
                    return Ok(Flow::Value(value));
                }
                let last = segments.last().unwrap();
                env.get(&last.name)
                    .map(Flow::Value)
                    .ok_or_else(|| RuntimeError::new(format!("unknown path `{full}`")))
            }
            Expr::List { items, .. } => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.eval_value(item, env)?);
                }
                Ok(Flow::Value(Value::List(values)))
            }
            Expr::Tuple { items, .. } => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.eval_value(item, env)?);
                }
                Ok(Flow::Value(Value::Tuple(values)))
            }
            Expr::Record { fields, .. } => {
                let mut values = Vec::with_capacity(fields.len());
                for (name, value) in fields {
                    values.push((name.name.clone(), self.eval_value(value, env)?));
                }
                Ok(Flow::Value(Value::Record(values)))
            }
            Expr::Unary { op, expr, .. } => {
                let value = self.eval_value(expr, env)?;
                self.eval_unary(*op, value).map(Flow::Value)
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                self.eval_binary_expr(*op, lhs, rhs, env).map(Flow::Value)
            }
            Expr::Pipeline { stages, .. } => self.eval_pipeline(stages, env).map(Flow::Value),
            Expr::Call { callee, args, .. } => {
                let callee = self.eval_value(callee, env)?;
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval_value(arg, env)?);
                }
                self.call_value(callee, values).map(Flow::Value)
            }
            Expr::Field { base, field, .. } => {
                let base = self.eval_value(base, env)?;
                match base {
                    Value::Record(fields) => fields
                        .into_iter()
                        .find(|(name, _)| name == &field.name)
                        .map(|(_, value)| Flow::Value(value))
                        .ok_or_else(|| {
                            RuntimeError::new(format!("record has no field `{}`", field.name))
                        }),
                    other => Err(RuntimeError::new(format!(
                        "cannot take field `{}` from value {other}",
                        field.name
                    ))),
                }
            }
            Expr::Index { base, index, .. } => {
                let base = self.eval_value(base, env)?;
                let index = self.eval_value(index, env)?;
                self.eval_index(base, index).map(Flow::Value)
            }
            Expr::Lambda {
                params, body, span, ..
            } => {
                let function = UserFunction {
                    name: "<lambda>".into(),
                    params: params.iter().map(|param| param.name.clone()).collect(),
                    body: FnBody::Expr((**body).clone()),
                    env: env.clone(),
                    is_async: false,
                    span: *span,
                };
                Ok(Flow::Value(Value::Function(Rc::new(function))))
            }
            Expr::Ref { mutable, expr, .. } => {
                if let Some((cell, path)) = self.ref_target(expr, env)? {
                    return Ok(Flow::Value(Value::Ref {
                        cell,
                        path,
                        mutable: *mutable,
                    }));
                }
                let value = self.eval_value(expr, env)?;
                Ok(Flow::Value(Value::Ref {
                    cell: Rc::new(RefCell::new(value)),
                    path: Vec::new(),
                    mutable: *mutable,
                }))
            }
            Expr::Question { expr, .. } => self.eval_question(expr, env),
            Expr::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                let condition = self.eval_value(cond, env)?;
                match condition {
                    Value::Bool(true) => self.eval_block(then_block, env),
                    Value::Bool(false) => match else_branch {
                        Some(branch) => self.eval_expr(branch, env),
                        None => Ok(Flow::Value(Value::Unit)),
                    },
                    other => Err(RuntimeError::new(format!(
                        "`if` condition must be Bool, got {other}"
                    ))),
                }
            }
            Expr::Match {
                scrutinee, arms, ..
            } => self.eval_match(scrutinee, arms, env),
            Expr::Block(block) => self.eval_block(block, env),
            Expr::SectionLeft { op, lhs, .. } => {
                let lhs = self.eval_value(lhs, env)?;
                Ok(Flow::Value(Value::Section(Rc::new(SectionValue {
                    op: *op,
                    left: Some(lhs),
                    right: None,
                }))))
            }
            Expr::SectionRight { op, rhs, .. } => {
                let rhs = self.eval_value(rhs, env)?;
                Ok(Flow::Value(Value::Section(Rc::new(SectionValue {
                    op: *op,
                    left: None,
                    right: Some(rhs),
                }))))
            }
            Expr::Quote { name, .. } => env
                .get(&name.name)
                .map(Flow::Value)
                .ok_or_else(|| RuntimeError::new(format!("unknown word `{}`", name.name))),
            Expr::Solve { goal, .. } => {
                let vars = logic::query_variable_names(goal);
                let solutions = self.logic.solve(goal).map_err(RuntimeError::new)?;
                let mut values = Vec::with_capacity(solutions.len());
                for solution in solutions {
                    let mut fields = Vec::with_capacity(vars.len());
                    for name in &vars {
                        let term = solution.get(name).ok_or_else(|| {
                            RuntimeError::new(format!("solution has no variable `?{name}`"))
                        })?;
                        fields.push((name.clone(), logic_term_to_value(term)?));
                    }
                    values.push(Value::Record(fields));
                }
                Ok(Flow::Value(Value::List(values)))
            }
            Expr::Await { expr, .. } => {
                let value = self.eval_value(expr, env)?;
                self.await_task(value).map(Flow::Value)
            }
            Expr::Spawn { block, .. } => self.eval_spawn(block, env).map(Flow::Value),
        }
    }

    fn eval_value(&mut self, expr: &Expr, env: &Env) -> Result<Value, RuntimeError> {
        match self.eval_expr(expr, env)? {
            Flow::Value(value) => Ok(value),
            Flow::Return(_) => Err(RuntimeError::new(
                "`return` is only allowed inside a function body",
            )),
            Flow::Break => Err(RuntimeError::new("`break` outside a loop")),
            Flow::Continue => Err(RuntimeError::new("`continue` outside a loop")),
        }
    }

    fn eval_binary_expr(
        &mut self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        env: &Env,
    ) -> Result<Value, RuntimeError> {
        // Short-circuiting for `and`/`or`.
        if matches!(op, BinOp::And) {
            let left = self.eval_value(lhs, env)?;
            return match left {
                Value::Bool(false) => Ok(Value::Bool(false)),
                Value::Bool(true) => match self.eval_value(rhs, env)? {
                    Value::Bool(value) => Ok(Value::Bool(value)),
                    other => Err(RuntimeError::new(format!(
                        "`and` expects Bool, got {other}"
                    ))),
                },
                other => Err(RuntimeError::new(format!(
                    "`and` expects Bool, got {other}"
                ))),
            };
        }
        if matches!(op, BinOp::Or) {
            let left = self.eval_value(lhs, env)?;
            return match left {
                Value::Bool(true) => Ok(Value::Bool(true)),
                Value::Bool(false) => match self.eval_value(rhs, env)? {
                    Value::Bool(value) => Ok(Value::Bool(value)),
                    other => Err(RuntimeError::new(format!("`or` expects Bool, got {other}"))),
                },
                other => Err(RuntimeError::new(format!("`or` expects Bool, got {other}"))),
            };
        }

        let left = self.eval_value(lhs, env)?;
        let right = self.eval_value(rhs, env)?;
        self.eval_binary_value(op, left, right)
    }

    fn eval_unary(&mut self, op: UnOp, value: Value) -> Result<Value, RuntimeError> {
        match (op, value) {
            (UnOp::Neg, Value::Int(value)) => value
                .checked_neg()
                .map(Value::Int)
                .ok_or_else(|| RuntimeError::new("overflow during negation")),
            (UnOp::Neg, Value::Float(value)) => Ok(Value::Float(-value)),
            (UnOp::Not, Value::Bool(value)) => Ok(Value::Bool(!value)),
            (UnOp::Deref, Value::Ref { cell, path, .. }) => {
                let borrowed = cell.borrow();
                read_path(&borrowed, &path).map_err(RuntimeError::new)
            }
            (op, value) => Err(RuntimeError::new(format!(
                "operator `{}` is not applicable to {value}",
                op.as_str()
            ))),
        }
    }

    fn eval_pipeline(&mut self, stages: &[Expr], env: &Env) -> Result<Value, RuntimeError> {
        let first = stages
            .first()
            .ok_or_else(|| RuntimeError::new("empty pipeline"))?;
        let mut stack = vec![self.eval_value(first, env)?];

        for stage in &stages[1..] {
            match stage {
                Expr::Call { callee, args, .. } => {
                    let callee = self.eval_value(callee, env)?;
                    let Some(arity) = self.value_arity(&callee) else {
                        return Err(RuntimeError::new("pipeline stage must be a function"));
                    };
                    if args.len() > arity {
                        return Err(RuntimeError::new(format!(
                            "stage receives {} explicit arguments, but the function accepts {arity}",
                            args.len()
                        )));
                    }
                    let from_stack = arity - args.len();
                    if stack.len() < from_stack {
                        return Err(RuntimeError::new(format!(
                            "not enough values on the stack for the stage: need {arity}, have {}",
                            stack.len()
                        )));
                    }
                    let split = stack.len() - from_stack;
                    let mut values: Vec<Value> = stack.drain(split..).collect();
                    for arg in args {
                        values.push(self.eval_value(arg, env)?);
                    }
                    let result = self.call_value(callee, values)?;
                    stack.push(result);
                }
                _ => {
                    let stage_value = self.eval_value(stage, env)?;
                    let Some(arity) = self.value_arity(&stage_value) else {
                        stack.push(stage_value);
                        continue;
                    };
                    if stack.len() < arity {
                        return Err(RuntimeError::new(format!(
                            "not enough values on the stack for the stage: need {arity}, have {}",
                            stack.len()
                        )));
                    }
                    let split = stack.len() - arity;
                    let values: Vec<Value> = stack.drain(split..).collect();
                    let result = self.call_value(stage_value, values)?;
                    stack.push(result);
                }
            }
        }

        if stack.len() != 1 {
            return Err(RuntimeError::new(format!(
                "pipeline leaves {} values on the stack; exactly one result is required",
                stack.len()
            )));
        }
        stack
            .pop()
            .ok_or_else(|| RuntimeError::new("empty pipeline"))
    }

    fn value_arity(&self, value: &Value) -> Option<usize> {
        match value {
            Value::Function(function) => Some(function.params.len()),
            Value::Builtin(builtin) => Some(builtin.arity()),
            Value::Section(_) => Some(1),
            Value::Constructor(constructor) => Some(constructor.arity),
            Value::TraitDispatch(dispatch) => Some(dispatch.arity),
            _ => None,
        }
    }

    fn eval_index(&mut self, base: Value, index: Value) -> Result<Value, RuntimeError> {
        let index = match index {
            Value::Int(index) => index,
            other => {
                return Err(RuntimeError::new(format!("index must be Int, got {other}")));
            }
        };
        if index < 0 {
            return Err(RuntimeError::new("negative index"));
        }
        let index = index as usize;

        match base {
            Value::List(items) => items
                .into_iter()
                .nth(index)
                .ok_or_else(|| RuntimeError::new("index out of bounds for list")),
            Value::Tuple(items) => items
                .into_iter()
                .nth(index)
                .ok_or_else(|| RuntimeError::new("index out of bounds for tuple")),
            Value::Bytes(bytes) => bytes
                .get(index)
                .map(|byte| Value::Int(*byte as i64))
                .ok_or_else(|| RuntimeError::new("index out of bounds for Bytes")),
            Value::Str(text) => {
                if index >= text.len() {
                    return Err(RuntimeError::new("index out of bounds for string"));
                }
                if !text.is_char_boundary(index) {
                    return Err(RuntimeError::new("string index is not on a UTF-8 boundary"));
                }
                text[index..]
                    .chars()
                    .next()
                    .map(Value::Char)
                    .ok_or_else(|| RuntimeError::new("empty string slice"))
            }
            other => Err(RuntimeError::new(format!(
                "indexing is not applicable to {other}"
            ))),
        }
    }

    fn eval_match(&mut self, scrutinee: &Expr, arms: &[MatchArm], env: &Env) -> Eval {
        let value = self.eval_value(scrutinee, env)?;

        for arm in arms {
            let mut bindings = Vec::new();
            if self.match_pattern(&arm.pattern, &value, &mut bindings, env)? {
                let arm_env = env.child();
                for (name, value) in bindings {
                    arm_env.define(name, value);
                }

                if let Some(guard) = &arm.guard {
                    match self.eval_value(guard, &arm_env)? {
                        Value::Bool(true) => {}
                        Value::Bool(false) => continue,
                        other => {
                            return Err(RuntimeError::new(format!(
                                "`match` guard must be Bool, got {other}"
                            )));
                        }
                    }
                }

                return self.eval_expr(&arm.body, &arm_env);
            }
        }

        Err(RuntimeError::new(format!(
            "`match`: no arm for value {value}"
        )))
    }

    fn eval_question(&mut self, expr: &Expr, env: &Env) -> Eval {
        let value = self.eval_value(expr, env)?;
        match value {
            Value::Variant(name, mut args) if name == "Ok" || name == "Some" => {
                if args.len() != 1 {
                    return Err(RuntimeError::new(format!(
                        "`?`: {name} must contain exactly one value"
                    )));
                }
                Ok(Flow::Value(args.remove(0)))
            }
            Value::Variant(name, args) if name == "Err" => {
                if args.len() != 1 {
                    return Err(RuntimeError::new("`?`: Err must contain exactly one error"));
                }
                Err(RuntimeError::early_return(Value::Variant(name, args)))
            }
            Value::Variant(name, args) if name == "None" && args.is_empty() => {
                Err(RuntimeError::early_return(Value::Variant(name, args)))
            }
            other => Err(RuntimeError::new(format!(
                "`?` is only applicable to Result or Option, got {other}"
            ))),
        }
    }

    fn match_pattern(
        &self,
        pattern: &Pattern,
        value: &Value,
        bindings: &mut Vec<(String, Value)>,
        env: &Env,
    ) -> Result<bool, RuntimeError> {
        match pattern {
            Pattern::Wildcard { .. } => Ok(true),
            Pattern::Ident(ident) => {
                // Nullary constructors are written as `None`/`Red`, not `None()`.
                // Convention: constructor names start with an uppercase letter.
                let uppercase = ident
                    .name
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_uppercase());
                if uppercase {
                    if let Some(Value::Variant(name, _)) = env.get(&ident.name) {
                        if name == ident.name {
                            return Ok(matches!(
                                value,
                                Value::Variant(value_name, values)
                                    if value_name == &name && values.is_empty()
                            ));
                        }
                    }
                    if let Some(Value::Constructor(constructor)) = env.get(&ident.name) {
                        return Err(RuntimeError::new(format!(
                            "constructor `{}` requires {} arguments",
                            ident.name, constructor.arity
                        )));
                    }
                }
                bindings.push((ident.name.clone(), value.clone()));
                Ok(true)
            }
            Pattern::Literal { value: literal, .. } => {
                Ok(values_equal(&literal_value(literal), value))
            }
            Pattern::List { items, rest, .. } => {
                let Value::List(list) = value else {
                    return Ok(false);
                };
                if items.len() > list.len() {
                    return Ok(false);
                }
                for (pattern, value) in items.iter().zip(list.iter()) {
                    if !self.match_pattern(pattern, value, bindings, env)? {
                        return Ok(false);
                    }
                }

                let remaining = &list[items.len()..];
                match rest {
                    None => Ok(remaining.is_empty()),
                    Some(rest) => match rest.as_ref() {
                        Pattern::Wildcard { .. } => Ok(true),
                        Pattern::Ident(ident) => {
                            bindings.push((ident.name.clone(), Value::List(remaining.to_vec())));
                            Ok(true)
                        }
                        other => self.match_pattern(
                            other,
                            &Value::List(remaining.to_vec()),
                            bindings,
                            env,
                        ),
                    },
                }
            }
            Pattern::Tuple { items, .. } => {
                let Value::Tuple(tuple) = value else {
                    return Ok(false);
                };
                if items.len() != tuple.len() {
                    return Ok(false);
                }
                for (pattern, value) in items.iter().zip(tuple.iter()) {
                    if !self.match_pattern(pattern, value, bindings, env)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Pattern::Record { fields, .. } => {
                let Value::Record(record) = value else {
                    return Ok(false);
                };
                for (name, pattern) in fields {
                    let Some((_, field_value)) =
                        record.iter().find(|(field, _)| field == &name.name)
                    else {
                        return Ok(false);
                    };
                    match pattern {
                        Some(pattern) => {
                            if !self.match_pattern(pattern, field_value, bindings, env)? {
                                return Ok(false);
                            }
                        }
                        None => bindings.push((name.name.clone(), field_value.clone())),
                    }
                }
                Ok(true)
            }
            Pattern::Constructor { path, args, .. } => {
                let Value::Variant(name, values) = value else {
                    return Ok(false);
                };
                let variant_name = path
                    .last()
                    .map(|segment| segment.name.as_str())
                    .unwrap_or_default();
                if variant_name != name || args.len() != values.len() {
                    return Ok(false);
                }
                for (pattern, value) in args.iter().zip(values.iter()) {
                    if !self.match_pattern(pattern, value, bindings, env)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Pattern::Or { left, right, .. } => {
                let checkpoint = bindings.len();
                if self.match_pattern(left, value, bindings, env)? {
                    return Ok(true);
                }
                bindings.truncate(checkpoint);
                self.match_pattern(right, value, bindings, env)
            }
        }
    }

    // ------------------------------------------------------------------
    // Blocks and statements
    // ------------------------------------------------------------------

    fn eval_block(&mut self, block: &Block, env: &Env) -> Eval {
        let mut last = Value::Unit;
        for stmt in &block.stmts {
            self.check_cancelled()?;
            match self.eval_stmt(stmt, env)? {
                Flow::Value(value) => last = value,
                other => return Ok(other),
            }
        }
        Ok(Flow::Value(last))
    }

    fn eval_stmt(&mut self, stmt: &Stmt, env: &Env) -> Eval {
        match stmt {
            Stmt::Let { name, value, .. } => {
                let flow = self.eval_expr(value, env)?;
                match flow {
                    Flow::Value(value) => {
                        env.define(name.name.clone(), value);
                        Ok(Flow::Value(Value::Unit))
                    }
                    other => Ok(other),
                }
            }
            Stmt::Assign { target, value, .. } => {
                let flow = self.eval_expr(value, env)?;
                let value = match flow {
                    Flow::Value(value) => value,
                    other => return Ok(other),
                };
                self.assign_target(target, value, env)?;
                Ok(Flow::Value(Value::Unit))
            }
            Stmt::Expr(expr) => self.eval_expr(expr, env),
            Stmt::Return { value, .. } => {
                let value = match value {
                    Some(expr) => self.eval_value(expr, env)?,
                    None => Value::Unit,
                };
                Ok(Flow::Return(value))
            }
            Stmt::Break { .. } => Ok(Flow::Break),
            Stmt::Continue { .. } => Ok(Flow::Continue),
            Stmt::While { cond, body, .. } => {
                loop {
                    self.check_cancelled()?;
                    match self.eval_value(cond, env)? {
                        Value::Bool(true) => {}
                        Value::Bool(false) => break,
                        other => {
                            return Err(RuntimeError::new(format!(
                                "`while` condition must be Bool, got {other}"
                            )));
                        }
                    }

                    let iteration = env.child();
                    match self.eval_block(body, &iteration)? {
                        Flow::Value(_) => {}
                        Flow::Break => break,
                        Flow::Continue => continue,
                        Flow::Return(value) => return Ok(Flow::Return(value)),
                    }
                }
                Ok(Flow::Value(Value::Unit))
            }
            Stmt::For {
                name,
                iterable,
                body,
                ..
            } => {
                let value = self.eval_value(iterable, env)?;
                let items = match value {
                    Value::List(items) | Value::Tuple(items) => items,
                    Value::Str(text) => text.chars().map(Value::Char).collect(),
                    Value::Bytes(bytes) => bytes
                        .into_iter()
                        .map(|byte| Value::Int(byte as i64))
                        .collect(),
                    other => {
                        return Err(RuntimeError::new(format!(
                            "`for` expects a list, string, or Bytes, got {other}"
                        )));
                    }
                };

                for item in items {
                    self.check_cancelled()?;
                    let iteration = env.child();
                    iteration.define(name.name.clone(), item);
                    match self.eval_block(body, &iteration)? {
                        Flow::Value(_) => {}
                        Flow::Break => break,
                        Flow::Continue => continue,
                        Flow::Return(value) => return Ok(Flow::Return(value)),
                    }
                }
                Ok(Flow::Value(Value::Unit))
            }
        }
    }

    fn ref_target(&mut self, expr: &Expr, env: &Env) -> Result<Option<RefTarget>, RuntimeError> {
        match expr {
            Expr::Ident(ident) => Ok(env.get_ref(&ident.name).map(|cell| (cell, Vec::new()))),
            Expr::Field { base, field, .. } => {
                let Some((cell, mut path)) = self.ref_target(base, env)? else {
                    return Ok(None);
                };
                path.push(RefPath::Field(field.name.clone()));
                Ok(Some((cell, path)))
            }
            Expr::Index { base, index, .. } => {
                let Some((cell, mut path)) = self.ref_target(base, env)? else {
                    return Ok(None);
                };
                let index = self.eval_value(index, env)?;
                let Value::Int(index) = index else {
                    return Ok(None);
                };
                if index < 0 {
                    return Ok(None);
                }
                path.push(RefPath::Index(index as usize));
                Ok(Some((cell, path)))
            }
            _ => Ok(None),
        }
    }

    fn assign_target(
        &mut self,
        target: &Expr,
        value: Value,
        env: &Env,
    ) -> Result<(), RuntimeError> {
        match target {
            Expr::Ident(ident) => {
                if env.assign(&ident.name, value) {
                    Ok(())
                } else {
                    Err(RuntimeError::new(format!(
                        "unknown variable `{}`",
                        ident.name
                    )))
                }
            }
            Expr::Unary {
                op: UnOp::Deref,
                expr,
                ..
            } => {
                let reference = self.eval_value(expr, env)?;
                match reference {
                    Value::Ref {
                        cell,
                        path,
                        mutable: true,
                    } => {
                        let mut borrowed = cell.borrow_mut();
                        write_path(&mut borrowed, &path, value).map_err(RuntimeError::new)
                    }
                    Value::Ref { mutable: false, .. } => {
                        Err(RuntimeError::new("cannot write through a shared reference"))
                    }
                    other => Err(RuntimeError::new(format!(
                        "cannot dereference {other} for assignment"
                    ))),
                }
            }
            other => Err(RuntimeError::new(format!(
                "assignment to {} is not supported yet",
                expr_kind(other)
            ))),
        }
    }

    // ------------------------------------------------------------------
    // Calls
    // ------------------------------------------------------------------

    fn eval_spawn(&mut self, block: &Block, env: &Env) -> Result<Value, RuntimeError> {
        let program = self
            .program
            .clone()
            .ok_or_else(|| RuntimeError::new("program is not loaded for spawn"))?;
        let captures = env.sendable_captures();
        let block = block.clone();
        let executor = self.executor.clone();
        let cancel = Arc::new(CancelHandle::new().expect("eventfd"));
        let child_cancel = cancel.clone();
        let handle = self
            .executor
            .spawn(move || {
                let mut interpreter = Interpreter::with_executor(executor);
                interpreter.cancel = Some(child_cancel);
                interpreter
                    .load_program(&program)
                    .map_err(|error| error.message)?;
                interpreter
                    .install_captures(captures)
                    .map_err(|error| error.message)?;
                let env = interpreter.global.clone();
                let flow = interpreter
                    .eval_block(&block, &env)
                    .map_err(|error| error.message)?;
                let value = flow_value(flow).map_err(|error| error.message)?;
                let value = SendValue::from_value(&value).map_err(|error| error.message)?;
                Ok(TaskOutcome {
                    value,
                    output: interpreter.output,
                })
            })
            .map_err(RuntimeError::new)?;
        Ok(Value::Task(Rc::new(TaskState {
            handle: RefCell::new(Some(handle)),
            cancel,
        })))
    }

    fn await_task(&mut self, value: Value) -> Result<Value, RuntimeError> {
        let Value::Task(task) = value else {
            return Err(RuntimeError::new(format!(
                "await expects Task, got {value}"
            )));
        };
        let handle = task
            .handle
            .borrow_mut()
            .take()
            .ok_or_else(|| RuntimeError::new("Task was already awaited"))?;
        // `handle.join()` used to block forever: the awaited task could be
        // cancelled, deadlocked or simply runaway, and the waiter had no way out.
        let outcome = loop {
            self.check_cancelled()?;
            match handle.join_within(WAIT_SLICE).map_err(RuntimeError::new)? {
                Some(outcome) => break outcome,
                None => continue,
            }
        };
        self.output.push_str(&outcome.output);
        outcome.value.into_value()
    }

    fn call_async_function(
        &mut self,
        function: &Rc<UserFunction>,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let program = self
            .program
            .clone()
            .ok_or_else(|| RuntimeError::new("program is not loaded for async fn"))?;
        let captures = function.env.sendable_captures();
        let params = function.params.clone();
        let body = function.body.clone();
        let mut send_args = Vec::with_capacity(args.len());
        for (name, value) in params.into_iter().zip(args) {
            send_args.push((name, SendValue::from_value(&value)?));
        }
        let executor = self.executor.clone();
        let cancel = Arc::new(CancelHandle::new().expect("eventfd"));
        let child_cancel = cancel.clone();
        let handle = self
            .executor
            .spawn(move || {
                let mut interpreter = Interpreter::with_executor(executor);
                interpreter.cancel = Some(child_cancel);
                interpreter
                    .load_program(&program)
                    .map_err(|error| error.message)?;
                interpreter
                    .install_captures(captures)
                    .map_err(|error| error.message)?;
                for (name, value) in send_args {
                    interpreter
                        .global
                        .define(name, value.into_value().map_err(|error| error.message)?);
                }
                let env = interpreter.global.clone();
                let flow = match body {
                    FnBody::Expr(expr) => interpreter
                        .eval_expr(&expr, &env)
                        .map_err(|error| error.message)?,
                    FnBody::Block(block) => interpreter
                        .eval_block(&block, &env)
                        .map_err(|error| error.message)?,
                };
                let value = flow_value(flow).map_err(|error| error.message)?;
                let value = SendValue::from_value(&value).map_err(|error| error.message)?;
                Ok(TaskOutcome {
                    value,
                    output: interpreter.output,
                })
            })
            .map_err(RuntimeError::new)?;
        Ok(Value::Task(Rc::new(TaskState {
            handle: RefCell::new(Some(handle)),
            cancel,
        })))
    }

    fn check_cancelled(&self) -> Result<(), RuntimeError> {
        if self
            .cancel
            .as_ref()
            .is_some_and(|cancel| cancel.is_cancelled())
        {
            Err(RuntimeError::new("task cancelled"))
        } else {
            Ok(())
        }
    }

    fn wait_fd(&self, fd: RawFd, events: u32) -> Result<(), RuntimeError> {
        thread_reactor()?.wait(fd, events, self.cancel.as_deref())
    }

    fn run_blocking<T, F>(&self, job: F) -> Result<T, RuntimeError>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let receiver = self.executor.blocking.submit(job);
        loop {
            self.check_cancelled()?;
            match receiver.recv_timeout(WAIT_SLICE) {
                Ok(Ok(value)) => return Ok(value),
                Ok(Err(message)) => return Err(RuntimeError::new(message)),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(RuntimeError::new("blocking pool is closed"));
                }
            }
        }
    }

    /// Receive one value, honouring cancellation.
    ///
    /// `recv` used to block on `Receiver::recv` while holding the channel mutex:
    /// a cancelled task never left the call, and every other receiver of the same
    /// channel queued behind the same lock. Waiting in slices releases the lock
    /// between attempts and lets `check_cancelled` run.
    fn recv_from(&self, chan: &ChanShared) -> Result<SendValue, RuntimeError> {
        loop {
            self.check_cancelled()?;
            let attempt = {
                let receiver = lock_or_recover(&chan.receiver);
                receiver.recv_timeout(WAIT_SLICE)
            };
            match attempt {
                Ok(value) => return Ok(value),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(RuntimeError::new("channel is closed"));
                }
            }
        }
    }

    /// Accept one connection, without blocking the thread while waiting.
    ///
    /// Readiness and `accept` are two steps: when several tasks accept from the
    /// same listener all of them wake up and only one wins the connection. A
    /// blocking `accept` would then park the losers in the kernel — beyond reach of
    /// cancellation — so the accept itself is non-blocking and the wait is redone.
    fn tcp_accept_stream(&self, listener: &TcpListener) -> Result<TcpStream, RuntimeError> {
        let fd = listener.as_raw_fd();
        let blocking = !fd_is_nonblocking(fd);
        loop {
            self.check_cancelled()?;
            if blocking {
                self.wait_fd(fd, libc::EPOLLIN as u32)?;
            }
            let accepted = unsafe {
                libc::accept4(
                    fd,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                )
            };
            if accepted >= 0 {
                // The caller asked for a blocking listener, so hand back a
                // blocking stream: `tcp_read`/`tcp_write` key their behaviour off
                // the socket's own flags.
                if blocking {
                    let flags = unsafe { libc::fcntl(accepted, libc::F_GETFL) };
                    if flags >= 0 {
                        unsafe { libc::fcntl(accepted, libc::F_SETFL, flags & !libc::O_NONBLOCK) };
                    }
                }
                return Ok(unsafe { TcpStream::from_raw_fd(accepted) });
            }
            let error = std::io::Error::last_os_error();
            if blocking && error.kind() == ErrorKind::WouldBlock {
                continue;
            }
            return Err(RuntimeError::new(format!("tcp_accept: {error}")));
        }
    }

    /// Read up to `buffer.len()` bytes, without holding the stream lock while
    /// waiting for readiness.
    ///
    /// The read itself uses `MSG_DONTWAIT`: calculating readiness and reading are
    /// two steps, so a second waiter on the same socket could take the data first.
    /// A blocking `read` under the lock would then wait for the next packet while
    /// nobody else can read the socket — and cancellation would not reach it.
    fn tcp_read_chunk(
        &self,
        stream: &Mutex<TcpStream>,
        buffer: &mut [u8],
        context: &str,
    ) -> Result<usize, RuntimeError> {
        let fd = lock_or_recover(stream).as_raw_fd();
        let blocking = !fd_is_nonblocking(fd);
        loop {
            self.check_cancelled()?;
            if blocking {
                self.wait_fd(fd, libc::EPOLLIN as u32)?;
            }
            let read = {
                let _guard = lock_or_recover(stream);
                unsafe {
                    libc::recv(
                        fd,
                        buffer.as_mut_ptr().cast(),
                        buffer.len(),
                        libc::MSG_DONTWAIT,
                    )
                }
            };
            if read >= 0 {
                return Ok(read as usize);
            }
            let error = std::io::Error::last_os_error();
            if blocking && error.kind() == ErrorKind::WouldBlock {
                continue;
            }
            return Err(RuntimeError::new(format!("{context}: {error}")));
        }
    }

    /// Write all of `data`, without holding the stream lock while waiting.
    fn tcp_write_all(
        &self,
        stream: &Mutex<TcpStream>,
        data: &[u8],
        context: &str,
    ) -> Result<(), RuntimeError> {
        let fd = lock_or_recover(stream).as_raw_fd();
        let blocking = !fd_is_nonblocking(fd);
        let mut written = 0;
        while written < data.len() {
            self.check_cancelled()?;
            if blocking {
                self.wait_fd(fd, libc::EPOLLOUT as u32)?;
            }
            let count = {
                let _guard = lock_or_recover(stream);
                unsafe {
                    libc::send(
                        fd,
                        data[written..].as_ptr().cast(),
                        data.len() - written,
                        libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
                    )
                }
            };
            if count > 0 {
                written += count as usize;
                continue;
            }
            if count == 0 {
                return Err(RuntimeError::new(format!(
                    "{context}: connection closed while writing"
                )));
            }
            let error = std::io::Error::last_os_error();
            if blocking && error.kind() == ErrorKind::WouldBlock {
                continue;
            }
            return Err(RuntimeError::new(format!("{context}: {error}")));
        }
        Ok(())
    }

    /// Read a whole file with a hard size ceiling.
    ///
    /// `fs::read` grows a `Vec` until EOF, so a large file (or a character device
    /// like `/dev/zero`) was an allocation failure away from aborting the process.
    fn read_file_limited(&self, path: &str, context: &str) -> Result<Vec<u8>, RuntimeError> {
        let path = path.to_string();
        let limit = MAX_FILE_BYTES;
        let result = self.run_blocking(move || -> Result<Vec<u8>, String> {
            let file = fs::File::open(&path).map_err(|error| error.to_string())?;
            if let Ok(metadata) = file.metadata() {
                if metadata.is_file() && metadata.len() > limit {
                    return Err(format!(
                        "file of {} bytes exceeds the {limit} byte limit",
                        metadata.len()
                    ));
                }
            }
            let mut data = Vec::new();
            // `take` also covers a file that grows between `metadata` and the read.
            file.take(limit + 1)
                .read_to_end(&mut data)
                .map_err(|error| error.to_string())?;
            if data.len() as u64 > limit {
                return Err(format!("more than {limit} bytes"));
            }
            Ok(data)
        })?;
        result.map_err(|message| RuntimeError::new(format!("{context}: {message}")))
    }

    fn call_value(&mut self, callee: Value, args: Vec<Value>) -> Result<Value, RuntimeError> {
        match callee {
            Value::Function(function) => self.call_user(function, args),
            Value::Builtin(builtin) => self.call_builtin(builtin, args),
            Value::Section(section) => self.call_section(section, args),
            Value::Constructor(constructor) => {
                if args.len() != constructor.arity {
                    return Err(RuntimeError::new(format!(
                        "constructor `{}` expects {} arguments, got {}",
                        constructor.name,
                        constructor.arity,
                        args.len()
                    )));
                }
                Ok(Value::Variant(constructor.name.clone(), args))
            }
            Value::TraitDispatch(dispatch) => {
                let Some(receiver) = args.first() else {
                    return Err(RuntimeError::new(
                        "trait method must receive at least one argument",
                    ));
                };
                let type_key = runtime_type_key(receiver, &self.variant_to_adt);
                let key = (
                    dispatch.trait_name.clone(),
                    type_key.clone(),
                    dispatch.method.clone(),
                );
                let function = self
                    .trait_impls
                    .get(&key)
                    .cloned()
                    .or_else(|| {
                        self.generic_impls.iter().find_map(|generic| {
                            (generic.trait_name == dispatch.trait_name
                                && generic.pattern_matches(receiver, &self.variant_to_adt))
                            .then(|| generic.methods.get(&dispatch.method).cloned())
                            .flatten()
                        })
                    })
                    .or_else(|| {
                        self.default_methods
                            .get(&(dispatch.trait_name.clone(), dispatch.method.clone()))
                            .cloned()
                    })
                    .ok_or_else(|| {
                        RuntimeError::new(format!(
                            "no implementation of `{}` for `{type_key}`",
                            dispatch.trait_name
                        ))
                    })?;
                self.call_user(function, args)
            }
            other => Err(RuntimeError::new(format!(
                "value {other} is not a function"
            ))),
        }
    }

    fn call_user(
        &mut self,
        function: Rc<UserFunction>,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        if args.len() != function.params.len() {
            return Err(RuntimeError::new(format!(
                "function `{}` expects {} arguments, got {}",
                function.name,
                function.params.len(),
                args.len()
            )));
        }
        if function.is_async {
            return self.call_async_function(&function, args);
        }
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(RuntimeError::new("call stack overflow"));
        }

        self.call_depth += 1;
        let result = self.call_user_inner(&function, args);
        self.call_depth -= 1;

        match result {
            Ok(value) => Ok(value),
            Err(mut error) => match error.early_return.take() {
                Some(value) => Ok(*value),
                None => {
                    error.trace.push(TraceFrame {
                        function: function.name.clone(),
                        span: function.span,
                    });
                    Err(error)
                }
            },
        }
    }

    fn call_user_inner(
        &mut self,
        function: &Rc<UserFunction>,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let env = function.env.child();
        for (name, value) in function.params.iter().zip(args) {
            env.define(name.clone(), value);
        }

        let flow = match &function.body {
            FnBody::Expr(expr) => self.eval_expr(expr, &env)?,
            FnBody::Block(block) => self.eval_block(block, &env)?,
        };

        match flow {
            Flow::Value(value) | Flow::Return(value) => Ok(value),
            Flow::Break => Err(RuntimeError::new("`break` outside a loop")),
            Flow::Continue => Err(RuntimeError::new("`continue` outside a loop")),
        }
    }

    fn call_section(
        &mut self,
        section: Rc<SectionValue>,
        mut args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        if args.len() != 1 {
            return Err(RuntimeError::new(format!(
                "section expects 1 argument, got {}",
                args.len()
            )));
        }
        let arg = args.remove(0);

        match (section.left.clone(), section.right.clone()) {
            (Some(left), None) => self.eval_binary_value(section.op, left, arg),
            (None, Some(right)) => self.eval_binary_value(section.op, arg, right),
            _ => Err(RuntimeError::new("invalid section")),
        }
    }

    fn call_builtin(
        &mut self,
        builtin: Builtin,
        mut args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let name = builtin.name();
        match builtin {
            Builtin::Println => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                self.output.push_str(&value.to_string());
                self.output.push('\n');
                Ok(Value::Unit)
            }
            Builtin::Print => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                self.output.push_str(&value.to_string());
                Ok(Value::Unit)
            }
            Builtin::Chan => {
                expect_arity(name, &args, 0)?;
                let (sender, receiver) = mpsc::channel();
                Ok(Value::Chan(Arc::new(ChanShared {
                    sender,
                    receiver: Mutex::new(receiver),
                })))
            }
            Builtin::Send => {
                expect_arity(name, &args, 2)?;
                let chan = args.remove(0);
                let value = args.remove(0);
                let Value::Chan(chan) = chan else {
                    return Err(RuntimeError::new("`send` expects Chan"));
                };
                let value = SendValue::from_value(&value)?;
                chan.sender
                    .send(value)
                    .map_err(|_| RuntimeError::new("channel is closed"))?;
                Ok(Value::Unit)
            }
            Builtin::Recv => {
                expect_arity(name, &args, 1)?;
                let chan = args.remove(0);
                let Value::Chan(chan) = chan else {
                    return Err(RuntimeError::new("`recv` expects Chan"));
                };
                self.recv_from(&chan)?.into_value()
            }
            Builtin::Cancel => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Task(task) = value else {
                    return Err(RuntimeError::new("`cancel` expects Task"));
                };
                task.cancel.cancel();
                let handle = task.handle.borrow_mut().take();
                // Two bugs lived here: a task that cancelled its own handle joined
                // itself (a deadlock), and cancelling any other task blocked the
                // caller until the target happened to notice — possibly never.
                let self_cancel = self
                    .cancel
                    .as_ref()
                    .is_some_and(|cancel| Arc::ptr_eq(cancel, &task.cancel));
                if self_cancel {
                    return Ok(Value::Unit);
                }
                if let Some(handle) = handle {
                    // Bounded wait: long enough for a well-behaved target (every
                    // cancellation point polls at 50 ms), short enough that a
                    // runaway target cannot hang the caller.
                    let _ = handle.join_within(CANCEL_JOIN_TIMEOUT);
                }
                Ok(Value::Unit)
            }
            Builtin::Mutex => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let value = SendValue::from_value(&value)?;
                Ok(Value::Mutex(Arc::new(Mutex::new(value))))
            }
            Builtin::MutexGet => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Mutex(mutex) = value else {
                    return Err(RuntimeError::new("`mutex_get` expects Mutex"));
                };
                let guard = lock_user_mutex(self, &mutex)?;
                guard.clone().into_value()
            }
            Builtin::MutexSet => {
                expect_arity(name, &args, 2)?;
                let mutex = args.remove(0);
                let value = args.remove(0);
                let Value::Mutex(mutex) = mutex else {
                    return Err(RuntimeError::new("`mutex_set` expects Mutex"));
                };
                let value = SendValue::from_value(&value)?;
                let mut guard = lock_user_mutex(self, &mutex)?;
                *guard = value;
                Ok(Value::Unit)
            }
            Builtin::MutexUpdate => {
                expect_arity(name, &args, 2)?;
                let mutex = args.remove(0);
                let function = args.remove(0);
                let Value::Mutex(mutex) = mutex else {
                    return Err(RuntimeError::new("`mutex_update` expects Mutex"));
                };
                // The guard stays held across the user closure on purpose: that
                // is what makes a counter `mutex_update(m, x -> x + 1)` atomic.
                // `lock_user_mutex` makes the two costs of that affordable — a
                // panic while holding it no longer poisons the mutex for good,
                // and re-entering it reports an error instead of deadlocking.
                let mut guard = lock_user_mutex(self, &mutex)?;
                let current = guard.clone().into_value()?;
                let updated = self.call_value(function, vec![current])?;
                *guard = SendValue::from_value(&updated)?;
                Ok(Value::Unit)
            }
            Builtin::RwLock => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let value = SendValue::from_value(&value)?;
                Ok(Value::RwLock(Arc::new(RwLock::new(value))))
            }
            Builtin::RwRead => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::RwLock(lock) = value else {
                    return Err(RuntimeError::new("`rw_read` expects RwLock"));
                };
                let guard = lock_rw_read(self, &lock)?;
                guard.clone().into_value()
            }
            Builtin::RwWrite => {
                expect_arity(name, &args, 2)?;
                let lock = args.remove(0);
                let value = args.remove(0);
                let Value::RwLock(lock) = lock else {
                    return Err(RuntimeError::new("`rw_write` expects RwLock"));
                };
                let value = SendValue::from_value(&value)?;
                let mut guard = lock_rw_write(self, &lock)?;
                *guard = value;
                Ok(Value::Unit)
            }
            Builtin::Shared => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let value = SendValue::from_value(&value)?;
                Ok(Value::Shared(Arc::new(value)))
            }
            Builtin::SharedGet => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Shared(shared) = value else {
                    return Err(RuntimeError::new("`shared_get` expects Shared"));
                };
                shared.as_ref().clone().into_value()
            }
            Builtin::TcpListen => {
                expect_arity(name, &args, 1)?;
                let addr = args.remove(0);
                let Value::Str(addr) = addr else {
                    return Err(RuntimeError::new("`tcp_listen` expects Str"));
                };
                let listener = TcpListener::bind(&addr)
                    .map_err(|error| RuntimeError::new(format!("tcp_listen: {error}")))?;
                Ok(Value::TcpListener(Arc::new(listener)))
            }
            Builtin::TcpAccept => {
                expect_arity(name, &args, 1)?;
                let listener = args.remove(0);
                let Value::TcpListener(listener) = listener else {
                    return Err(RuntimeError::new("`tcp_accept` expects TcpListener"));
                };
                let stream = self.tcp_accept_stream(&listener)?;
                Ok(Value::TcpStream(Arc::new(Mutex::new(stream))))
            }
            Builtin::TcpRead => {
                expect_arity(name, &args, 1)?;
                let stream = args.remove(0);
                let Value::TcpStream(stream) = stream else {
                    return Err(RuntimeError::new("`tcp_read` expects TcpStream"));
                };
                let mut buffer = [0u8; 4096];
                let read = self.tcp_read_chunk(&stream, &mut buffer, "tcp_read")?;
                Ok(Value::Str(
                    String::from_utf8_lossy(&buffer[..read]).into_owned(),
                ))
            }
            Builtin::TcpReadLine => {
                expect_arity(name, &args, 1)?;
                let stream = args.remove(0);
                let Value::TcpStream(stream) = stream else {
                    return Err(RuntimeError::new("`tcp_read_line` expects TcpStream"));
                };
                let mut line = Vec::new();
                let mut byte = [0u8; 1];
                loop {
                    let read = self.tcp_read_chunk(&stream, &mut byte, "tcp_read_line")?;
                    if read == 0 {
                        break;
                    }
                    line.push(byte[0]);
                    if byte[0] == b'\n' {
                        break;
                    }
                    if line.len() >= MAX_TCP_LINE_BYTES {
                        return Err(RuntimeError::new(format!(
                            "tcp_read_line: line exceeds {MAX_TCP_LINE_BYTES} bytes"
                        )));
                    }
                }
                Ok(Value::Str(String::from_utf8_lossy(&line).into_owned()))
            }
            Builtin::TcpWrite => {
                expect_arity(name, &args, 2)?;
                let stream = args.remove(0);
                let data = args.remove(0);
                let Value::Str(data) = data else {
                    return Err(RuntimeError::new("`tcp_write` expects Str"));
                };
                let Value::TcpStream(stream) = stream else {
                    return Err(RuntimeError::new("`tcp_write` expects TcpStream"));
                };
                self.tcp_write_all(&stream, data.as_bytes(), "tcp_write")?;
                Ok(Value::Unit)
            }
            Builtin::TcpLocalAddr => {
                expect_arity(name, &args, 1)?;
                let listener = args.remove(0);
                let Value::TcpListener(listener) = listener else {
                    return Err(RuntimeError::new("`tcp_local_addr` expects TcpListener"));
                };
                let addr = listener
                    .local_addr()
                    .map_err(|error| RuntimeError::new(format!("tcp_local_addr: {error}")))?;
                Ok(Value::Str(addr.to_string()))
            }
            Builtin::TcpClose => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                match value {
                    Value::TcpListener(_) => Ok(Value::Unit),
                    Value::TcpStream(stream) => {
                        let guard = stream
                            .lock()
                            .map_err(|_| RuntimeError::new("tcp stream is locked"))?;
                        let _ = guard.shutdown(std::net::Shutdown::Both);
                        Ok(Value::Unit)
                    }
                    other => Err(RuntimeError::new(format!(
                        "`tcp_close` expects TcpListener or TcpStream, got {other}"
                    ))),
                }
            }
            Builtin::TcpListenerNonblocking => {
                expect_arity(name, &args, 2)?;
                let listener = args.remove(0);
                let flag = args.remove(0);
                let Value::TcpListener(listener) = listener else {
                    return Err(RuntimeError::new(
                        "`tcp_listener_nonblocking` expects TcpListener",
                    ));
                };
                let Value::Bool(flag) = flag else {
                    return Err(RuntimeError::new("`tcp_listener_nonblocking` expects Bool"));
                };
                listener.set_nonblocking(flag).map_err(|error| {
                    RuntimeError::new(format!("tcp_listener_nonblocking: {error}"))
                })?;
                Ok(Value::Unit)
            }
            Builtin::TcpStreamNonblocking => {
                expect_arity(name, &args, 2)?;
                let stream = args.remove(0);
                let flag = args.remove(0);
                let Value::TcpStream(stream) = stream else {
                    return Err(RuntimeError::new(
                        "`tcp_stream_nonblocking` expects TcpStream",
                    ));
                };
                let Value::Bool(flag) = flag else {
                    return Err(RuntimeError::new("`tcp_stream_nonblocking` expects Bool"));
                };
                let guard = stream
                    .lock()
                    .map_err(|_| RuntimeError::new("tcp stream is locked"))?;
                guard.set_nonblocking(flag).map_err(|error| {
                    RuntimeError::new(format!("tcp_stream_nonblocking: {error}"))
                })?;
                Ok(Value::Unit)
            }
            Builtin::TcpAcceptOpt => {
                expect_arity(name, &args, 1)?;
                let listener = args.remove(0);
                let Value::TcpListener(listener) = listener else {
                    return Err(RuntimeError::new("`tcp_accept_opt` expects TcpListener"));
                };
                match listener.accept() {
                    Ok((stream, _)) => Ok(Value::Variant(
                        "Some".into(),
                        vec![Value::TcpStream(Arc::new(Mutex::new(stream)))],
                    )),
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {
                        Ok(Value::Variant("None".into(), Vec::new()))
                    }
                    Err(error) => Err(RuntimeError::new(format!("tcp_accept_opt: {error}"))),
                }
            }
            Builtin::TcpReadOpt => {
                expect_arity(name, &args, 1)?;
                let stream = args.remove(0);
                let Value::TcpStream(stream) = stream else {
                    return Err(RuntimeError::new("`tcp_read_opt` expects TcpStream"));
                };
                let mut buffer = [0u8; 4096];
                let mut guard = stream
                    .lock()
                    .map_err(|_| RuntimeError::new("tcp stream is locked"))?;
                match guard.read(&mut buffer) {
                    Ok(read) => Ok(Value::Variant(
                        "Some".into(),
                        vec![Value::Str(
                            String::from_utf8_lossy(&buffer[..read]).into_owned(),
                        )],
                    )),
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {
                        Ok(Value::Variant("None".into(), Vec::new()))
                    }
                    Err(error) => Err(RuntimeError::new(format!("tcp_read_opt: {error}"))),
                }
            }
            Builtin::OsEnv => {
                expect_arity(name, &args, 1)?;
                let name_value = expect_str(&args.remove(0), name)?;
                Ok(Value::Str(std::env::var(name_value).unwrap_or_default()))
            }
            Builtin::OsRaise => {
                expect_arity(name, &args, 1)?;
                let Value::Int(signal) = args.remove(0) else {
                    return Err(RuntimeError::new("`os_raise` expects Int"));
                };
                let signal = i32::try_from(signal).map_err(|_| {
                    RuntimeError::new(format!("`os_raise`: {signal} is not a signal number"))
                })?;
                // SIGKILL and SIGSTOP cannot be caught, blocked or ignored, so
                // raising them takes down (or freezes) the whole process — the
                // test runner, the CLI and everything else in it.
                if matches!(signal, libc::SIGKILL | libc::SIGSTOP) {
                    return Err(RuntimeError::new(format!(
                        "`os_raise` refuses signal {signal}: it cannot be caught"
                    )));
                }
                if !(1..=libc::SIGRTMAX()).contains(&signal) {
                    return Err(RuntimeError::new(format!(
                        "`os_raise`: {signal} is out of the signal range 1..={}",
                        libc::SIGRTMAX()
                    )));
                }
                unsafe {
                    libc::raise(signal);
                }
                Ok(Value::Unit)
            }
            Builtin::ReadStdinBytes => {
                expect_arity(name, &args, 0)?;
                // Same ceiling as `read_file`: `cat /dev/zero | skn run` used to grow
                // the heap until the process was killed.
                let data = read_limited(std::io::stdin(), MAX_FILE_BYTES, "`read_stdin_bytes`")?;
                Ok(Value::Bytes(data))
            }
            Builtin::ReadFileBytes => {
                expect_arity(name, &args, 1)?;
                let path = expect_str(&args.remove(0), name)?;
                let data = self.read_file_limited(&path, "read_file_bytes")?;
                Ok(Value::Bytes(data))
            }
            Builtin::WriteFileBytes => {
                expect_arity(name, &args, 2)?;
                let path = expect_str(&args.remove(0), name)?;
                let data = args.remove(0);
                with_bytes(&data, name, |bytes| {
                    let bytes = bytes.to_vec();
                    let path = path.clone();
                    self.run_blocking(move || fs::write(path, bytes))?
                        .map_err(|error| RuntimeError::new(format!("write_file_bytes: {error}")))?;
                    Ok(Value::Unit)
                })
            }
            Builtin::AppendFileBytes => {
                expect_arity(name, &args, 2)?;
                let path = expect_str(&args.remove(0), name)?;
                let data = args.remove(0);
                with_bytes(&data, name, |bytes| {
                    let bytes = bytes.to_vec();
                    let path = path.clone();
                    self.run_blocking(move || -> std::io::Result<()> {
                        use std::io::Write;
                        let mut file = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(path)?;
                        file.write_all(&bytes)
                    })?
                    .map_err(|error| RuntimeError::new(format!("append_file_bytes: {error}")))?;
                    Ok(Value::Unit)
                })
            }
            Builtin::ReadFile => {
                expect_arity(name, &args, 1)?;
                let path = expect_str(&args.remove(0), name)?;
                let data = self.read_file_limited(&path, "read_file")?;
                let text = String::from_utf8(data)
                    .map_err(|_| RuntimeError::new("read_file: file is not valid UTF-8"))?;
                Ok(Value::Str(text))
            }
            Builtin::WriteFile => {
                expect_arity(name, &args, 2)?;
                let path = expect_str(&args.remove(0), name)?;
                let data = expect_str(&args.remove(0), name)?;
                self.run_blocking(move || fs::write(path, data))?
                    .map_err(|error| RuntimeError::new(format!("write_file: {error}")))?;
                Ok(Value::Unit)
            }
            Builtin::FileExists => {
                expect_arity(name, &args, 1)?;
                let path = expect_str(&args.remove(0), name)?;
                let exists = self.run_blocking(move || std::path::Path::new(&path).exists())?;
                Ok(Value::Bool(exists))
            }
            Builtin::BytesLen => {
                expect_arity(name, &args, 1)?;
                let data = args.remove(0);
                with_bytes(&data, name, |bytes| Ok(Value::Int(bytes.len() as i64)))
            }
            Builtin::BytesGet => {
                expect_arity(name, &args, 2)?;
                let data = args.remove(0);
                let index = expect_int(&args.remove(0), name)?;
                with_bytes(&data, name, |bytes| {
                    let index = usize::try_from(index)
                        .map_err(|_| RuntimeError::new("`bytes_get`: index out of bounds"))?;
                    let value = bytes
                        .get(index)
                        .copied()
                        .ok_or_else(|| RuntimeError::new("`bytes_get`: index out of bounds"))?;
                    Ok(Value::Int(i64::from(value)))
                })
            }
            Builtin::BytesSlice => {
                expect_arity(name, &args, 3)?;
                let data = args.remove(0);
                let start = expect_int(&args.remove(0), name)?;
                let end = expect_int(&args.remove(0), name)?;
                with_bytes(&data, name, |bytes| {
                    let start = usize::try_from(start)
                        .map_err(|_| RuntimeError::new("`bytes_slice`: start < 0"))?;
                    let end = usize::try_from(end)
                        .map_err(|_| RuntimeError::new("`bytes_slice`: end < 0"))?;
                    if start > end || end > bytes.len() {
                        return Err(RuntimeError::new(
                            "`bytes_slice`: bounds out of range for Bytes",
                        ));
                    }
                    Ok(Value::Bytes(bytes[start..end].to_vec()))
                })
            }
            Builtin::BytesConcat => {
                expect_arity(name, &args, 2)?;
                let left = args.remove(0);
                let right = args.remove(0);
                with_bytes(&left, name, |left| {
                    with_bytes(&right, name, |right| {
                        let mut bytes = Vec::with_capacity(left.len() + right.len());
                        bytes.extend_from_slice(left);
                        bytes.extend_from_slice(right);
                        Ok(Value::Bytes(bytes))
                    })
                })
            }
            Builtin::BytesPatch => {
                expect_arity(name, &args, 3)?;
                let data = args.remove(0);
                let offset = expect_int(&args.remove(0), name)?;
                let replacement = args.remove(0);
                with_bytes(&data, name, |data| {
                    with_bytes(&replacement, name, |replacement| {
                        let offset = usize::try_from(offset)
                            .map_err(|_| RuntimeError::new("`bytes_patch`: offset < 0"))?;
                        let end = offset
                            .checked_add(replacement.len())
                            .filter(|end| *end <= data.len())
                            .ok_or_else(|| {
                                RuntimeError::new(
                                    "`bytes_patch`: replacement out of bounds for Bytes",
                                )
                            })?;
                        let mut out = data.to_vec();
                        out[offset..end].copy_from_slice(replacement);
                        Ok(Value::Bytes(out))
                    })
                })
            }
            Builtin::BytesToStr => {
                expect_arity(name, &args, 1)?;
                let data = args.remove(0);
                with_bytes(&data, name, |bytes| {
                    String::from_utf8(bytes.to_vec())
                        .map(Value::Str)
                        .map_err(|_| RuntimeError::new("`bytes_to_str`: invalid UTF-8"))
                })
            }
            Builtin::StrBytes => {
                expect_arity(name, &args, 1)?;
                let text = expect_str(&args.remove(0), name)?;
                Ok(Value::Bytes(text.into_bytes()))
            }
            Builtin::ReadU32Le | Builtin::ReadU64Le => {
                expect_arity(name, &args, 2)?;
                let data = args.remove(0);
                let offset = expect_int(&args.remove(0), name)?;
                let width = if builtin == Builtin::ReadU32Le { 4 } else { 8 };
                with_bytes(&data, name, |bytes| {
                    let offset = usize::try_from(offset)
                        .map_err(|_| RuntimeError::new(format!("`{name}`: offset < 0")))?;
                    let end = offset
                        .checked_add(width)
                        .filter(|end| *end <= bytes.len())
                        .ok_or_else(|| {
                            RuntimeError::new(format!("`{name}`: offset out of bounds"))
                        })?;
                    let mut raw = [0u8; 8];
                    raw[..width].copy_from_slice(&bytes[offset..end]);
                    Ok(Value::Int(i64::from_le_bytes(raw)))
                })
            }
            Builtin::WriteU32Le | Builtin::WriteU64Le => {
                expect_arity(name, &args, 3)?;
                let data = args.remove(0);
                let offset = expect_int(&args.remove(0), name)?;
                let value = expect_int(&args.remove(0), name)?;
                let width = if builtin == Builtin::WriteU32Le { 4 } else { 8 };
                with_bytes(&data, name, |bytes| {
                    let offset = usize::try_from(offset)
                        .map_err(|_| RuntimeError::new(format!("`{name}`: offset < 0")))?;
                    let end = offset
                        .checked_add(width)
                        .filter(|end| *end <= bytes.len())
                        .ok_or_else(|| {
                            RuntimeError::new(format!("`{name}`: offset out of bounds"))
                        })?;
                    let mut out = bytes.to_vec();
                    let raw = (value as u64).to_le_bytes();
                    out[offset..end].copy_from_slice(&raw[..width]);
                    Ok(Value::Bytes(out))
                })
            }
            Builtin::ElfSectionOffset | Builtin::ElfSectionSize | Builtin::ElfSectionAddr => {
                expect_arity(name, &args, 2)?;
                let data = args.remove(0);
                let section = expect_str(&args.remove(0), name)?;
                with_bytes(&data, name, |bytes| {
                    let (offset, size, addr) = elf_section_info(bytes, &section, name)?;
                    Ok(Value::Int(match builtin {
                        Builtin::ElfSectionOffset => offset as i64,
                        Builtin::ElfSectionSize => size as i64,
                        _ => addr as i64,
                    }))
                })
            }
            Builtin::ElfIsValid => {
                expect_arity(name, &args, 1)?;
                let data = args.remove(0);
                with_bytes(&data, name, |bytes| {
                    Ok(Value::Bool(elf_section_info(bytes, ".text", name).is_ok()))
                })
            }
            Builtin::ElfSectionExists => {
                expect_arity(name, &args, 2)?;
                let data = args.remove(0);
                let section = expect_str(&args.remove(0), name)?;
                with_bytes(&data, name, |bytes| {
                    Ok(Value::Bool(elf_section_info(bytes, &section, name).is_ok()))
                })
            }
            Builtin::TextSplit => {
                expect_arity(name, &args, 2)?;
                let text = expect_str(&args.remove(0), name)?;
                let separator = expect_str(&args.remove(0), name)?;
                let parts: Vec<Value> = if separator.is_empty() {
                    text.chars().map(|ch| Value::Str(ch.to_string())).collect()
                } else {
                    text.split(&separator)
                        .map(|part| Value::Str(part.to_string()))
                        .collect()
                };
                Ok(Value::List(parts))
            }
            Builtin::SplitWhitespace => {
                expect_arity(name, &args, 1)?;
                let text = expect_str(&args.remove(0), name)?;
                Ok(Value::List(
                    text.split_whitespace()
                        .map(|part| Value::Str(part.to_string()))
                        .collect(),
                ))
            }
            Builtin::TextTrim => {
                expect_arity(name, &args, 1)?;
                let text = expect_str(&args.remove(0), name)?;
                Ok(Value::Str(text.trim().to_string()))
            }
            Builtin::StartsWith | Builtin::EndsWith => {
                expect_arity(name, &args, 2)?;
                let text = expect_str(&args.remove(0), name)?;
                let pattern = expect_str(&args.remove(0), name)?;
                let matches = if builtin == Builtin::StartsWith {
                    text.starts_with(&pattern)
                } else {
                    text.ends_with(&pattern)
                };
                Ok(Value::Bool(matches))
            }
            Builtin::TextReplace => {
                expect_arity(name, &args, 3)?;
                let text = expect_str(&args.remove(0), name)?;
                let from = expect_str(&args.remove(0), name)?;
                let to = expect_str(&args.remove(0), name)?;
                Ok(Value::Str(text.replace(&from, &to)))
            }
            Builtin::TextSlice => {
                expect_arity(name, &args, 3)?;
                let text = expect_str(&args.remove(0), name)?;
                let start = expect_int(&args.remove(0), name)?;
                let end = expect_int(&args.remove(0), name)?;
                let start =
                    usize::try_from(start).map_err(|_| RuntimeError::new("`slice`: start < 0"))?;
                let end =
                    usize::try_from(end).map_err(|_| RuntimeError::new("`slice`: end < 0"))?;
                if start > end
                    || end > text.len()
                    || !text.is_char_boundary(start)
                    || !text.is_char_boundary(end)
                {
                    return Err(RuntimeError::new("`slice`: bounds outside UTF-8"));
                }
                Ok(Value::Str(text[start..end].to_string()))
            }
            Builtin::ParseInt | Builtin::ParseFloat => {
                expect_arity(name, &args, 1)?;
                let text = expect_str(&args.remove(0), name)?;
                if builtin == Builtin::ParseInt {
                    text.trim()
                        .parse::<i64>()
                        .map(Value::Int)
                        .map_err(|_| RuntimeError::new(format!("`{name}`: not a number `{text}`")))
                } else {
                    text.trim()
                        .parse::<f64>()
                        .map(Value::Float)
                        .map_err(|_| RuntimeError::new(format!("`{name}`: not a number `{text}`")))
                }
            }
            Builtin::FmtHex => {
                expect_arity(name, &args, 1)?;
                let value = expect_int(&args.remove(0), name)?;
                Ok(Value::Str(format!("0x{:x}", value as u64)))
            }
            Builtin::FmtBin => {
                expect_arity(name, &args, 1)?;
                let value = expect_int(&args.remove(0), name)?;
                Ok(Value::Str(format!("0b{:b}", value as u64)))
            }
            Builtin::FmtFixed => {
                expect_arity(name, &args, 2)?;
                let value = args.remove(0);
                let digits = expect_int(&args.remove(0), name)?;
                let precision = digits.clamp(0, 20) as usize;
                let number = match value {
                    Value::Float(value) => value,
                    Value::Int(value) => value as f64,
                    other => {
                        return Err(RuntimeError::new(format!(
                            "`fmt_fixed` expects Float, got {other}"
                        )));
                    }
                };
                Ok(Value::Str(format!(
                    "{number:.precision$}",
                    precision = precision
                )))
            }
            Builtin::Sleep => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Int(ms) = value else {
                    return Err(RuntimeError::new("`sleep` expects Int (ms)"));
                };
                let mut remaining = ms.max(0) as u64;
                while remaining > 0 {
                    self.check_cancelled()?;
                    let step = remaining.min(50);
                    std::thread::sleep(Duration::from_millis(step));
                    remaining -= step;
                }
                Ok(Value::Unit)
            }
            Builtin::Each => {
                expect_arity(name, &args, 2)?;
                let list = args.remove(0);
                let function = args.remove(0);
                let items = as_list(list, name)?;
                for item in items {
                    self.call_value(function.clone(), vec![item])?;
                }
                Ok(Value::Unit)
            }
            Builtin::Clone => {
                expect_arity(name, &args, 1)?;
                Ok(args.remove(0))
            }
            Builtin::Len => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let len = match value {
                    Value::List(items) => items.len(),
                    Value::Tuple(items) => items.len(),
                    Value::Record(fields) => fields.len(),
                    Value::Str(text) => text.len(),
                    Value::Bytes(bytes) => bytes.len(),
                    other => {
                        return Err(RuntimeError::new(format!(
                            "`len` is not applicable to {other}"
                        )));
                    }
                };
                Ok(Value::Int(len as i64))
            }
            Builtin::Map => {
                expect_arity(name, &args, 2)?;
                let list = args.remove(0);
                let function = args.remove(0);
                let items = as_list(list, name)?;
                let mut result = Vec::with_capacity(items.len());
                for item in items {
                    result.push(self.call_value(function.clone(), vec![item])?);
                }
                Ok(Value::List(result))
            }
            Builtin::Where => {
                expect_arity(name, &args, 2)?;
                let list = args.remove(0);
                let function = args.remove(0);
                let items = as_list(list, name)?;
                let mut result = Vec::new();
                for item in items {
                    match self.call_value(function.clone(), vec![item.clone()])? {
                        Value::Bool(true) => result.push(item),
                        Value::Bool(false) => {}
                        other => {
                            return Err(RuntimeError::new(format!(
                                "`where` predicate must return Bool, got {other}"
                            )));
                        }
                    }
                }
                Ok(Value::List(result))
            }
            Builtin::Fold => {
                expect_arity(name, &args, 3)?;
                let list = args.remove(0);
                let mut acc = args.remove(0);
                let function = args.remove(0);
                let items = as_list(list, name)?;
                for item in items {
                    acc = self.call_value(function.clone(), vec![acc, item])?;
                }
                Ok(acc)
            }
            Builtin::Sum => {
                expect_arity(name, &args, 1)?;
                let list = args.remove(0);
                let items = as_list(list, name)?;
                let mut int_sum = 0i64;
                let mut float_sum = 0.0f64;
                let mut is_float = false;

                for item in items {
                    match item {
                        Value::Int(value) => {
                            if is_float {
                                float_sum += value as f64;
                            } else {
                                int_sum = int_sum
                                    .checked_add(value)
                                    .ok_or_else(|| RuntimeError::new("overflow in `sum`"))?;
                            }
                        }
                        Value::Float(value) => {
                            if !is_float {
                                float_sum = int_sum as f64;
                                is_float = true;
                            }
                            float_sum += value;
                        }
                        other => {
                            return Err(RuntimeError::new(format!(
                                "`sum` expects numbers, got {other}"
                            )));
                        }
                    }
                }

                if is_float {
                    Ok(Value::Float(float_sum))
                } else {
                    Ok(Value::Int(int_sum))
                }
            }
            Builtin::Odd | Builtin::Even => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Int(value) = value else {
                    return Err(RuntimeError::new(format!(
                        "`{name}` expects Int, got {value}"
                    )));
                };
                let odd = value % 2 != 0;
                Ok(Value::Bool(if builtin == Builtin::Odd {
                    odd
                } else {
                    !odd
                }))
            }
            Builtin::Push => {
                expect_arity(name, &args, 2)?;
                let list = args.remove(0);
                let value = args.remove(0);
                let mut items = as_list(list, name)?;
                items.push(value);
                Ok(Value::List(items))
            }
            Builtin::Range => {
                expect_arity(name, &args, 2)?;
                let start = args.remove(0);
                let end = args.remove(0);
                let (Value::Int(start), Value::Int(end)) = (start, end) else {
                    return Err(RuntimeError::new("`range` expects two Ints"));
                };
                if end <= start {
                    return Ok(Value::List(Vec::new()));
                }
                // `range(0, i64::MAX)` used to be an out-of-memory abort.
                let count = end
                    .checked_sub(start)
                    .ok_or_else(|| RuntimeError::new("`range` bounds overflow"))?;
                if count > MAX_RANGE_ITEMS {
                    return Err(RuntimeError::new(format!(
                        "`range` refuses to build {count} items (limit {MAX_RANGE_ITEMS})"
                    )));
                }
                let mut items = Vec::with_capacity(count as usize);
                for value in start..end {
                    items.push(Value::Int(value));
                }
                Ok(Value::List(items))
            }
            Builtin::Str | Builtin::Show => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                Ok(Value::Str(value.to_string()))
            }
            Builtin::Int => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                match value {
                    Value::Int(value) => Ok(Value::Int(value)),
                    Value::Float(value) => Ok(Value::Int(value as i64)),
                    Value::Bool(value) => Ok(Value::Int(i64::from(value))),
                    Value::Str(text) => {
                        text.trim().parse::<i64>().map(Value::Int).map_err(|_| {
                            RuntimeError::new(format!("failed to parse Int: `{text}`"))
                        })
                    }
                    other => Err(RuntimeError::new(format!(
                        "`int` expects a number, Bool, or Str, got {other}"
                    ))),
                }
            }
            Builtin::Float => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                match value {
                    Value::Float(value) => Ok(Value::Float(value)),
                    Value::Int(value) => Ok(Value::Float(value as f64)),
                    Value::Bool(value) => Ok(Value::Float(if value { 1.0 } else { 0.0 })),
                    Value::Str(text) => {
                        text.trim().parse::<f64>().map(Value::Float).map_err(|_| {
                            RuntimeError::new(format!("failed to parse Float: `{text}`"))
                        })
                    }
                    other => Err(RuntimeError::new(format!(
                        "`float` expects a number, Bool, or Str, got {other}"
                    ))),
                }
            }
            Builtin::Head | Builtin::Last => {
                expect_arity(name, &args, 1)?;
                let list = args.remove(0);
                let items = as_list(list, name)?;
                let value = if builtin == Builtin::Head {
                    items.into_iter().next()
                } else {
                    items.into_iter().last()
                };
                value.ok_or_else(|| RuntimeError::new(format!("`{name}` called on an empty list")))
            }
            Builtin::Reverse => {
                expect_arity(name, &args, 1)?;
                let list = args.remove(0);
                let mut items = as_list(list, name)?;
                items.reverse();
                Ok(Value::List(items))
            }
            Builtin::Take | Builtin::Drop => {
                expect_arity(name, &args, 2)?;
                let list = args.remove(0);
                let count = args.remove(0);
                let Value::Int(count) = count else {
                    return Err(RuntimeError::new(format!(
                        "`{name}` expects Int, got {count}"
                    )));
                };
                let items = as_list(list, name)?;
                let count = count.max(0) as usize;
                let result = if builtin == Builtin::Take {
                    items.into_iter().take(count).collect()
                } else {
                    items.into_iter().skip(count).collect()
                };
                Ok(Value::List(result))
            }
            Builtin::Join => {
                expect_arity(name, &args, 2)?;
                let list = args.remove(0);
                let separator = args.remove(0);
                let Value::Str(separator) = separator else {
                    return Err(RuntimeError::new("`join` expects a Str separator"));
                };
                let items = as_list(list, name)?;
                let mut parts = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Value::Str(text) => parts.push(text),
                        other => {
                            return Err(RuntimeError::new(format!(
                                "`join` expects a list of Str, got {other}"
                            )));
                        }
                    }
                }
                Ok(Value::Str(parts.join(&separator)))
            }
            Builtin::Chars => {
                expect_arity(name, &args, 1)?;
                let text = expect_str(&args.remove(0), name)?;
                Ok(Value::List(text.chars().map(Value::Char).collect()))
            }
            Builtin::Open => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Str(path) = value else {
                    return Err(RuntimeError::new("`open` expects a Str path"));
                };
                let content = fs::read_to_string(&path).map_err(|error| {
                    RuntimeError::new(format!("failed to open `{path}`: {error}"))
                })?;
                Ok(Value::File {
                    path,
                    content,
                    cursor: 0,
                    dirty: false,
                })
            }
            Builtin::Create => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Str(path) = value else {
                    return Err(RuntimeError::new("`create` expects a Str path"));
                };
                Ok(Value::File {
                    path,
                    content: String::new(),
                    cursor: 0,
                    dirty: false,
                })
            }
            Builtin::Read => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let content = match value {
                    Value::File { content, .. } => content,
                    Value::Ref { cell, .. } => {
                        let borrowed = cell.borrow();
                        match &*borrowed {
                            Value::File { content, .. } => content.clone(),
                            other => {
                                return Err(RuntimeError::new(format!(
                                    "`read` expects File, got {other}"
                                )));
                            }
                        }
                    }
                    other => {
                        return Err(RuntimeError::new(format!(
                            "`read` expects File, got {other}"
                        )));
                    }
                };
                Ok(Value::Str(content))
            }
            Builtin::Write => {
                expect_arity(name, &args, 2)?;
                let file = args.remove(0);
                let data = args.remove(0);
                let Value::Str(data) = data else {
                    return Err(RuntimeError::new("`write` expects Str"));
                };
                let Value::Ref {
                    cell,
                    mutable: true,
                    ..
                } = file
                else {
                    return Err(RuntimeError::new("`write` expects `&mut File`"));
                };
                let mut borrowed = cell.borrow_mut();
                match &mut *borrowed {
                    Value::File {
                        content,
                        cursor,
                        dirty,
                        ..
                    } => {
                        let start = *cursor;
                        if start > content.len() || !content.is_char_boundary(start) {
                            return Err(RuntimeError::new("invalid write position"));
                        }
                        let end = (start + data.len()).min(content.len());
                        if !content.is_char_boundary(end) {
                            return Err(RuntimeError::new(
                                "write lands in the middle of a UTF-8 character",
                            ));
                        }
                        content.replace_range(start..end, &data);
                        *cursor = start + data.len();
                        *dirty = true;
                        Ok(Value::Unit)
                    }
                    other => Err(RuntimeError::new(format!(
                        "`write` expects File, got {other}"
                    ))),
                }
            }
            Builtin::ReadLine => {
                expect_arity(name, &args, 1)?;
                let file = args.remove(0);
                let Value::Ref {
                    cell,
                    mutable: true,
                    ..
                } = file
                else {
                    return Err(RuntimeError::new("`read_line` expects `&mut File`"));
                };
                let mut borrowed = cell.borrow_mut();
                match &mut *borrowed {
                    Value::File {
                        content, cursor, ..
                    } => {
                        let start = *cursor;
                        if start >= content.len() {
                            return Ok(Value::Str(String::new()));
                        }
                        let rest = &content[start..];
                        if let Some(position) = rest.find('\n') {
                            let line = rest[..position].to_string();
                            *cursor = start + position + 1;
                            Ok(Value::Str(line))
                        } else {
                            let line = rest.to_string();
                            *cursor = content.len();
                            Ok(Value::Str(line))
                        }
                    }
                    other => Err(RuntimeError::new(format!(
                        "`read_line` expects File, got {other}"
                    ))),
                }
            }
            Builtin::ReadBytes => {
                expect_arity(name, &args, 2)?;
                let file = args.remove(0);
                let count = args.remove(0);
                let Value::Int(count) = count else {
                    return Err(RuntimeError::new("`read_bytes` expects Int"));
                };
                if count < 0 {
                    return Err(RuntimeError::new("`read_bytes`: negative count"));
                }
                let Value::Ref {
                    cell,
                    mutable: true,
                    ..
                } = file
                else {
                    return Err(RuntimeError::new("`read_bytes` expects `&mut File`"));
                };
                let mut borrowed = cell.borrow_mut();
                match &mut *borrowed {
                    Value::File {
                        content, cursor, ..
                    } => {
                        let start = *cursor;
                        let end = (start + count as usize).min(content.len());
                        if !content.is_char_boundary(start) || !content.is_char_boundary(end) {
                            return Err(RuntimeError::new(
                                "`read_bytes` landed in the middle of a UTF-8 character",
                            ));
                        }
                        *cursor = end;
                        Ok(Value::Str(content[start..end].to_string()))
                    }
                    other => Err(RuntimeError::new(format!(
                        "`read_bytes` expects File, got {other}"
                    ))),
                }
            }
            Builtin::Seek => {
                expect_arity(name, &args, 2)?;
                let file = args.remove(0);
                let position = args.remove(0);
                let Value::Int(position) = position else {
                    return Err(RuntimeError::new("`seek` expects Int"));
                };
                if position < 0 {
                    return Err(RuntimeError::new("`seek`: negative position"));
                }
                let Value::Ref {
                    cell,
                    mutable: true,
                    ..
                } = file
                else {
                    return Err(RuntimeError::new("`seek` expects `&mut File`"));
                };
                let mut borrowed = cell.borrow_mut();
                match &mut *borrowed {
                    Value::File {
                        content, cursor, ..
                    } => {
                        let position = position as usize;
                        if position > content.len() {
                            return Err(RuntimeError::new("`seek` past the end of the file"));
                        }
                        if !content.is_char_boundary(position) {
                            return Err(RuntimeError::new(
                                "`seek` landed in the middle of a UTF-8 character",
                            ));
                        }
                        *cursor = position;
                        Ok(Value::Unit)
                    }
                    other => Err(RuntimeError::new(format!(
                        "`seek` expects File, got {other}"
                    ))),
                }
            }
            Builtin::Truncate => {
                expect_arity(name, &args, 1)?;
                let file = args.remove(0);
                let Value::Ref {
                    cell,
                    mutable: true,
                    ..
                } = file
                else {
                    return Err(RuntimeError::new("`truncate` expects `&mut File`"));
                };
                let mut borrowed = cell.borrow_mut();
                match &mut *borrowed {
                    Value::File {
                        content,
                        cursor,
                        dirty,
                        ..
                    } => {
                        content.clear();
                        *cursor = 0;
                        *dirty = true;
                        Ok(Value::Unit)
                    }
                    other => Err(RuntimeError::new(format!(
                        "`truncate` expects File, got {other}"
                    ))),
                }
            }
            Builtin::Append => {
                expect_arity(name, &args, 2)?;
                let file = args.remove(0);
                let data = args.remove(0);
                let Value::Str(data) = data else {
                    return Err(RuntimeError::new("`append` expects Str"));
                };
                let Value::Ref {
                    cell,
                    mutable: true,
                    ..
                } = file
                else {
                    return Err(RuntimeError::new("`append` expects `&mut File`"));
                };
                let mut borrowed = cell.borrow_mut();
                match &mut *borrowed {
                    Value::File {
                        content,
                        cursor,
                        dirty,
                        ..
                    } => {
                        content.push_str(&data);
                        *cursor = content.len();
                        *dirty = true;
                        Ok(Value::Unit)
                    }
                    other => Err(RuntimeError::new(format!(
                        "`append` expects File, got {other}"
                    ))),
                }
            }
            Builtin::Close => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let file = match value {
                    file @ Value::File { .. } => file,
                    Value::Ref { cell, .. } => cell.borrow().clone(),
                    other => {
                        return Err(RuntimeError::new(format!(
                            "`close` expects File, got {other}"
                        )));
                    }
                };
                match file {
                    Value::File {
                        path,
                        content,
                        dirty,
                        ..
                    } => {
                        if dirty {
                            fs::write(&path, content).map_err(|error| {
                                RuntimeError::new(format!("failed to write `{path}`: {error}"))
                            })?;
                        }
                        Ok(Value::Unit)
                    }
                    _ => Err(RuntimeError::new("`close` expects File")),
                }
            }
            Builtin::Exit => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Int(code) = value else {
                    return Err(RuntimeError::new("`exit` expects Int"));
                };
                Err(RuntimeError::exit(code.clamp(0, 255) as i32))
            }
            Builtin::Panic => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                let Value::Str(message) = value else {
                    return Err(RuntimeError::new("`panic` expects Str"));
                };
                Err(RuntimeError::new(format!("panic: {message}")))
            }
            Builtin::Assert => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                match value {
                    Value::Bool(true) => Ok(Value::Unit),
                    Value::Bool(false) => Err(RuntimeError::new("assertion failed")),
                    other => Err(RuntimeError::new(format!(
                        "`assert` expects Bool, got {other}"
                    ))),
                }
            }
            Builtin::AssertEq => {
                expect_arity(name, &args, 2)?;
                let right = args.remove(0);
                let left = args.remove(0);
                if values_equal(&left, &right) {
                    Ok(Value::Unit)
                } else {
                    Err(RuntimeError::new(format!(
                        "assert_eq failed: {left} != {right}"
                    )))
                }
            }
            Builtin::Eq => {
                expect_arity(name, &args, 2)?;
                let right = args.remove(0);
                let left = args.remove(0);
                Ok(Value::Bool(values_equal(&left, &right)))
            }
            Builtin::Compare => {
                expect_arity(name, &args, 2)?;
                let left = args.remove(0);
                let right = args.remove(0);
                let ordering = compare_values(&left, &right)
                    .ok_or_else(|| RuntimeError::new("`compare`: values are not comparable"))?;
                let value = match ordering {
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                    Ordering::Greater => 1,
                };
                Ok(Value::Int(value))
            }
            Builtin::Add | Builtin::Sub | Builtin::Mul | Builtin::Div => {
                expect_arity(name, &args, 2)?;
                let left = args.remove(0);
                let right = args.remove(0);
                let op = match builtin {
                    Builtin::Add => BinOp::Add,
                    Builtin::Sub => BinOp::Sub,
                    Builtin::Mul => BinOp::Mul,
                    Builtin::Div => BinOp::Div,
                    _ => unreachable!(),
                };
                self.eval_binary_value(op, left, right)
            }
            Builtin::Min | Builtin::Max => {
                expect_arity(name, &args, 2)?;
                let right = args.remove(0);
                let left = args.remove(0);
                let ordering = compare_values(&left, &right).ok_or_else(|| {
                    RuntimeError::new(format!("`{name}`: values are not comparable"))
                })?;
                let take_left = if builtin == Builtin::Min {
                    ordering != Ordering::Greater
                } else {
                    ordering != Ordering::Less
                };
                Ok(if take_left { left } else { right })
            }
            Builtin::Abs => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                match value {
                    Value::Int(value) => value
                        .checked_abs()
                        .map(Value::Int)
                        .ok_or_else(|| RuntimeError::new("overflow in `abs`")),
                    Value::Float(value) => Ok(Value::Float(value.abs())),
                    other => Err(RuntimeError::new(format!(
                        "`abs` expects a number, got {other}"
                    ))),
                }
            }
            Builtin::TypeOf => {
                expect_arity(name, &args, 1)?;
                let value = args.remove(0);
                Ok(Value::Str(value.type_name().into()))
            }
        }
    }

    // ------------------------------------------------------------------
    // Operators
    // ------------------------------------------------------------------

    fn eval_binary_value(
        &mut self,
        op: BinOp,
        left: Value,
        right: Value,
    ) -> Result<Value, RuntimeError> {
        match op {
            BinOp::Add => match (left, right) {
                (Value::Int(a), Value::Int(b)) => a
                    .checked_add(b)
                    .map(Value::Int)
                    .ok_or_else(|| RuntimeError::new("overflow in `+`")),
                (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
                (Value::Int(a), Value::Float(b)) => Ok(Value::Float(a as f64 + b)),
                (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a + b as f64)),
                (Value::Str(mut a), Value::Str(b)) => {
                    a.push_str(&b);
                    Ok(Value::Str(a))
                }
                (Value::List(mut a), Value::List(b)) => {
                    a.extend(b);
                    Ok(Value::List(a))
                }
                (a, b) => Err(binary_type_error(op, &a, &b)),
            },
            BinOp::Sub => numeric_binop(left, right, op, i64::checked_sub, |a, b| a - b),
            BinOp::Mul => numeric_binop(left, right, op, i64::checked_mul, |a, b| a * b),
            BinOp::Div => match (left, right) {
                (Value::Int(a), Value::Int(b)) => {
                    if b == 0 {
                        Err(RuntimeError::new("division by zero"))
                    } else {
                        a.checked_div(b)
                            .map(Value::Int)
                            .ok_or_else(|| RuntimeError::new("overflow in `/`"))
                    }
                }
                (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a / b)),
                (Value::Int(a), Value::Float(b)) => Ok(Value::Float(a as f64 / b)),
                (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a / b as f64)),
                (a, b) => Err(binary_type_error(op, &a, &b)),
            },
            BinOp::Mod => match (left, right) {
                (Value::Int(a), Value::Int(b)) => {
                    if b == 0 {
                        Err(RuntimeError::new("modulo by zero"))
                    } else {
                        a.checked_rem(b)
                            .map(Value::Int)
                            .ok_or_else(|| RuntimeError::new("overflow in `%`"))
                    }
                }
                (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a % b)),
                (Value::Int(a), Value::Float(b)) => Ok(Value::Float(a as f64 % b)),
                (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a % b as f64)),
                (a, b) => Err(binary_type_error(op, &a, &b)),
            },
            BinOp::Eq => Ok(Value::Bool(values_equal(&left, &right))),
            BinOp::NotEq => Ok(Value::Bool(!values_equal(&left, &right))),
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                let ordering = compare_values(&left, &right)
                    .ok_or_else(|| binary_type_error(op, &left, &right))?;
                let value = match op {
                    BinOp::Lt => ordering == Ordering::Less,
                    BinOp::Gt => ordering == Ordering::Greater,
                    BinOp::Le => ordering != Ordering::Greater,
                    BinOp::Ge => ordering != Ordering::Less,
                    _ => unreachable!(),
                };
                Ok(Value::Bool(value))
            }
            BinOp::And | BinOp::Or => {
                Err(RuntimeError::new(format!("`{}` expects Bool", op.as_str())))
            }
            BinOp::BitAnd => match (left, right) {
                (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a & b)),
                (a, b) => Err(binary_type_error(op, &a, &b)),
            },
            BinOp::BitOr => match (left, right) {
                (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a | b)),
                (a, b) => Err(binary_type_error(op, &a, &b)),
            },
            BinOp::Shl => match (left, right) {
                (Value::Int(a), Value::Int(b)) => {
                    if !(0..64).contains(&b) {
                        return Err(RuntimeError::new("shift outside the range 0..64"));
                    }
                    a.checked_shl(b as u32)
                        .map(Value::Int)
                        .ok_or_else(|| RuntimeError::new("overflow in `<<`"))
                }
                (a, b) => Err(binary_type_error(op, &a, &b)),
            },
            BinOp::Shr => match (left, right) {
                (Value::Int(a), Value::Int(b)) => {
                    if !(0..64).contains(&b) {
                        return Err(RuntimeError::new("shift outside the range 0..64"));
                    }
                    a.checked_shr(b as u32)
                        .map(Value::Int)
                        .ok_or_else(|| RuntimeError::new("overflow in `>>`"))
                }
                (a, b) => Err(binary_type_error(op, &a, &b)),
            },
        }
    }

    // ------------------------------------------------------------------
    // String interpolation
    // ------------------------------------------------------------------

    fn interpolate(&self, text: &str, env: &Env) -> Result<String, RuntimeError> {
        let mut out = String::new();
        let mut chars = text.chars().peekable();

        while let Some(ch) = chars.next() {
            match ch {
                '{' if chars.peek() == Some(&'{') => {
                    chars.next();
                    out.push('{');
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
                        return Err(RuntimeError::new("unterminated interpolation in string"));
                    }
                    out.push_str(&self.interpolate_one(&inner, env)?);
                }
                '}' if chars.peek() == Some(&'}') => {
                    chars.next();
                    out.push('}');
                }
                other => out.push(other),
            }
        }

        Ok(out)
    }

    fn interpolate_one(&self, inner: &str, env: &Env) -> Result<String, RuntimeError> {
        let (name, spec) = match inner.split_once(':') {
            Some((name, spec)) => (name.trim(), spec.trim()),
            None => (inner.trim(), ""),
        };

        if !is_identifier(name) {
            return Err(RuntimeError::new(format!(
                "expected a variable name in interpolation, got `{name}`"
            )));
        }

        let value = env
            .get(name)
            .ok_or_else(|| RuntimeError::new(format!("unknown variable `{name}` in string")))?;

        Ok(format_with_spec(&value, spec))
    }
}

// ----------------------------------------------------------------------
// Environment
// ----------------------------------------------------------------------

#[derive(Clone)]
struct Env(Rc<RefCell<Scope>>);

struct Scope {
    vars: HashMap<String, Rc<RefCell<Value>>>,
    parent: Option<Env>,
}

impl Env {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(Scope {
            vars: HashMap::new(),
            parent: None,
        })))
    }

    fn child(&self) -> Self {
        Self(Rc::new(RefCell::new(Scope {
            vars: HashMap::new(),
            parent: Some(self.clone()),
        })))
    }

    fn define(&self, name: impl Into<String>, value: Value) {
        self.0
            .borrow_mut()
            .vars
            .insert(name.into(), Rc::new(RefCell::new(value)));
    }

    fn get(&self, name: &str) -> Option<Value> {
        self.get_ref(name).map(|cell| cell.borrow().clone())
    }

    fn get_ref(&self, name: &str) -> Option<Rc<RefCell<Value>>> {
        let scope = self.0.borrow();
        if let Some(value) = scope.vars.get(name) {
            return Some(value.clone());
        }
        scope
            .parent
            .as_ref()
            .and_then(|parent| parent.get_ref(name))
    }

    fn assign(&self, name: &str, value: Value) -> bool {
        let parent = {
            let scope = self.0.borrow_mut();
            if let Some(cell) = scope.vars.get(name) {
                *cell.borrow_mut() = value;
                return true;
            }
            scope.parent.clone()
        };
        parent.is_some_and(|parent| parent.assign(name, value))
    }

    fn sendable_captures(&self) -> Vec<(String, SendValue)> {
        fn walk(env: &Env, out: &mut Vec<(String, SendValue)>) {
            let parent = {
                let scope = env.0.borrow();
                scope.parent.clone()
            };
            if let Some(parent) = parent {
                walk(&parent, out);
            }
            let scope = env.0.borrow();
            for (name, cell) in &scope.vars {
                if let Ok(value) = SendValue::from_value(&cell.borrow()) {
                    out.push((name.clone(), value));
                }
            }
        }
        let mut out = Vec::new();
        walk(self, &mut out);
        out
    }
}

// ----------------------------------------------------------------------
// Values
// ----------------------------------------------------------------------

#[derive(Clone, PartialEq)]
enum RefPath {
    Field(String),
    Index(usize),
}

type RefTarget = (Rc<RefCell<Value>>, Vec<RefPath>);

#[derive(Clone)]
enum Value {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Char(char),
    Bytes(Vec<u8>),
    File {
        path: String,
        content: String,
        cursor: usize,
        dirty: bool,
    },
    List(Vec<Value>),
    Tuple(Vec<Value>),
    Record(Vec<(String, Value)>),
    Function(Rc<UserFunction>),
    Builtin(Builtin),
    Section(Rc<SectionValue>),
    Constructor(Rc<Constructor>),
    TraitDispatch(Rc<TraitDispatch>),
    Ref {
        cell: Rc<RefCell<Value>>,
        path: Vec<RefPath>,
        mutable: bool,
    },
    Variant(String, Vec<Value>),
    Task(Rc<TaskState>),
    Chan(Arc<ChanShared>),
    Mutex(Arc<Mutex<SendValue>>),
    RwLock(Arc<RwLock<SendValue>>),
    Shared(Arc<SendValue>),
    TcpListener(Arc<TcpListener>),
    TcpStream(Arc<Mutex<TcpStream>>),
}

struct ChanShared {
    sender: mpsc::Sender<SendValue>,
    receiver: Mutex<mpsc::Receiver<SendValue>>,
}

struct TaskState {
    handle: RefCell<Option<TaskHandle<TaskOutcome>>>,
    cancel: Arc<CancelHandle>,
}

struct TaskOutcome {
    value: SendValue,
    output: String,
}

thread_local! {
    /// Mutexes currently locked by this thread.
    ///
    /// `std::sync::Mutex` is not reentrant, so a closure passed to `mutex_update`
    /// that read the same mutex again used to deadlock the task forever. Keeping
    /// track of what this thread already holds turns that into an ordinary error.
    static HELD_MUTEXES: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// Guard that remembers which mutex this thread holds.
struct UserMutexGuard<'a> {
    guard: std::sync::MutexGuard<'a, SendValue>,
    key: usize,
}

impl std::ops::Deref for UserMutexGuard<'_> {
    type Target = SendValue;

    fn deref(&self) -> &SendValue {
        &self.guard
    }
}

impl std::ops::DerefMut for UserMutexGuard<'_> {
    fn deref_mut(&mut self) -> &mut SendValue {
        &mut self.guard
    }
}

impl Drop for UserMutexGuard<'_> {
    fn drop(&mut self) {
        HELD_MUTEXES.with(|held| {
            let mut held = held.borrow_mut();
            if let Some(position) = held.iter().rposition(|key| *key == self.key) {
                held.remove(position);
            }
        });
    }
}

/// Lock a user-level mutex: poison tolerant, reentry aware and cancellable.
fn lock_user_mutex<'a>(
    interpreter: &Interpreter,
    mutex: &'a Mutex<SendValue>,
) -> Result<UserMutexGuard<'a>, RuntimeError> {
    let key = mutex as *const Mutex<SendValue> as usize;
    // Checked before locking: this thread would otherwise wait for itself forever.
    if HELD_MUTEXES.with(|held| held.borrow().contains(&key)) {
        return Err(RuntimeError::new(
            "mutex is already locked by this task: `mutex_get`/`mutex_set`/`mutex_update` \
             must not re-enter the mutex held by their own callback",
        ));
    }
    loop {
        interpreter.check_cancelled()?;
        match mutex.try_lock() {
            Ok(guard) => {
                HELD_MUTEXES.with(|held| held.borrow_mut().push(key));
                return Ok(UserMutexGuard { guard, key });
            }
            // A panic elsewhere poisoned the lock; the value is still what the last
            // completed write left there, which beats failing forever.
            Err(TryLockError::Poisoned(error)) => {
                let guard = error.into_inner();
                HELD_MUTEXES.with(|held| held.borrow_mut().push(key));
                return Ok(UserMutexGuard { guard, key });
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(LOCK_RETRY),
        }
    }
}

/// Take a read guard, honouring cancellation and poison.
fn lock_rw_read<'a>(
    interpreter: &Interpreter,
    lock: &'a RwLock<SendValue>,
) -> Result<std::sync::RwLockReadGuard<'a, SendValue>, RuntimeError> {
    loop {
        interpreter.check_cancelled()?;
        match lock.try_read() {
            Ok(guard) => return Ok(guard),
            Err(TryLockError::Poisoned(error)) => return Ok(error.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(LOCK_RETRY),
        }
    }
}

/// Take a write guard, honouring cancellation and poison.
fn lock_rw_write<'a>(
    interpreter: &Interpreter,
    lock: &'a RwLock<SendValue>,
) -> Result<std::sync::RwLockWriteGuard<'a, SendValue>, RuntimeError> {
    loop {
        interpreter.check_cancelled()?;
        match lock.try_write() {
            Ok(guard) => return Ok(guard),
            Err(TryLockError::Poisoned(error)) => return Ok(error.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(LOCK_RETRY),
        }
    }
}

#[derive(Clone)]
enum SendValue {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Char(char),
    Bytes(Vec<u8>),
    File {
        path: String,
        content: String,
        cursor: usize,
        dirty: bool,
    },
    List(Vec<SendValue>),
    Tuple(Vec<SendValue>),
    Record(Vec<(String, SendValue)>),
    Variant(String, Vec<SendValue>),
    Chan(Arc<ChanShared>),
    Mutex(Arc<Mutex<SendValue>>),
    RwLock(Arc<RwLock<SendValue>>),
    Shared(Arc<SendValue>),
    TcpListener(Arc<TcpListener>),
    TcpStream(Arc<Mutex<TcpStream>>),
}

impl SendValue {
    fn from_value(value: &Value) -> Result<Self, RuntimeError> {
        Ok(match value {
            Value::Unit => SendValue::Unit,
            Value::Int(value) => SendValue::Int(*value),
            Value::Float(value) => SendValue::Float(*value),
            Value::Bool(value) => SendValue::Bool(*value),
            Value::Str(value) => SendValue::Str(value.clone()),
            Value::Char(value) => SendValue::Char(*value),
            Value::Bytes(bytes) => SendValue::Bytes(bytes.clone()),
            Value::File {
                path,
                content,
                cursor,
                dirty,
            } => SendValue::File {
                path: path.clone(),
                content: content.clone(),
                cursor: *cursor,
                dirty: *dirty,
            },
            Value::List(items) => SendValue::List(
                items
                    .iter()
                    .map(SendValue::from_value)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Value::Tuple(items) => SendValue::Tuple(
                items
                    .iter()
                    .map(SendValue::from_value)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Value::Record(fields) => SendValue::Record(
                fields
                    .iter()
                    .map(|(name, value)| Ok((name.clone(), SendValue::from_value(value)?)))
                    .collect::<Result<Vec<_>, RuntimeError>>()?,
            ),
            Value::Variant(name, values) => SendValue::Variant(
                name.clone(),
                values
                    .iter()
                    .map(SendValue::from_value)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Value::Chan(chan) => SendValue::Chan(chan.clone()),
            Value::Mutex(mutex) => SendValue::Mutex(mutex.clone()),
            Value::RwLock(lock) => SendValue::RwLock(lock.clone()),
            Value::Shared(shared) => SendValue::Shared(shared.clone()),
            Value::TcpListener(listener) => SendValue::TcpListener(listener.clone()),
            Value::TcpStream(stream) => SendValue::TcpStream(stream.clone()),
            other => {
                return Err(RuntimeError::new(format!(
                    "value {} cannot be sent to a task (not Send)",
                    other.type_name()
                )));
            }
        })
    }

    fn into_value(self) -> Result<Value, RuntimeError> {
        Ok(match self {
            SendValue::Unit => Value::Unit,
            SendValue::Int(value) => Value::Int(value),
            SendValue::Float(value) => Value::Float(value),
            SendValue::Bool(value) => Value::Bool(value),
            SendValue::Str(value) => Value::Str(value),
            SendValue::Char(value) => Value::Char(value),
            SendValue::Bytes(bytes) => Value::Bytes(bytes),
            SendValue::File {
                path,
                content,
                cursor,
                dirty,
            } => Value::File {
                path,
                content,
                cursor,
                dirty,
            },
            SendValue::List(items) => Value::List(
                items
                    .into_iter()
                    .map(SendValue::into_value)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            SendValue::Tuple(items) => Value::Tuple(
                items
                    .into_iter()
                    .map(SendValue::into_value)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            SendValue::Record(fields) => Value::Record(
                fields
                    .into_iter()
                    .map(|(name, value)| Ok((name, value.into_value()?)))
                    .collect::<Result<Vec<_>, RuntimeError>>()?,
            ),
            SendValue::Variant(name, values) => Value::Variant(
                name,
                values
                    .into_iter()
                    .map(SendValue::into_value)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            SendValue::Chan(chan) => Value::Chan(chan),
            SendValue::Mutex(mutex) => Value::Mutex(mutex),
            SendValue::RwLock(lock) => Value::RwLock(lock),
            SendValue::Shared(shared) => Value::Shared(shared),
            SendValue::TcpListener(listener) => Value::TcpListener(listener),
            SendValue::TcpStream(stream) => Value::TcpStream(stream),
        })
    }
}

impl Value {
    fn type_name(&self) -> &'static str {
        match self {
            Value::Unit => "Unit",
            Value::Int(_) => "Int",
            Value::Float(_) => "Float",
            Value::Bool(_) => "Bool",
            Value::Str(_) => "Str",
            Value::Char(_) => "Char",
            Value::Bytes(_) => "Bytes",
            Value::File { .. } => "File",
            Value::List(_) => "List",
            Value::Tuple(_) => "Tuple",
            Value::Record(_) => "Record",
            Value::Function(_) => "Function",
            Value::Builtin(_) => "Builtin",
            Value::Section(_) => "Section",
            Value::Constructor(_) => "Constructor",
            Value::TraitDispatch(_) => "TraitMethod",
            Value::Ref { .. } => "Ref",
            Value::Variant(_, _) => "Variant",
            Value::Task(_) => "Task",
            Value::Chan(_) => "Chan",
            Value::Mutex(_) => "Mutex",
            Value::RwLock(_) => "RwLock",
            Value::Shared(_) => "Shared",
            Value::TcpListener(_) => "TcpListener",
            Value::TcpStream(_) => "TcpStream",
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Unit => write!(f, "()"),
            Value::Int(value) => write!(f, "{value}"),
            Value::Float(value) => write!(f, "{value}"),
            Value::Bool(value) => write!(f, "{value}"),
            Value::Str(value) => write!(f, "{value}"),
            Value::Char(value) => write!(f, "{value}"),
            Value::Bytes(bytes) => {
                write!(f, "b\"")?;
                for byte in bytes {
                    match byte {
                        b'\\' => write!(f, "\\\\")?,
                        b'"' => write!(f, "\\\"")?,
                        0x20..=0x7e => write!(f, "{}", *byte as char)?,
                        _ => write!(f, "\\x{byte:02x}")?,
                    }
                }
                write!(f, "\"")
            }
            Value::File { path, content, .. } => {
                write!(f, "<file:{path}:{} bytes>", content.len())
            }
            Value::List(items) => {
                write!(f, "[")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, "]")
            }
            Value::Tuple(items) => {
                write!(f, "(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, ")")
            }
            Value::Record(fields) => {
                write!(f, "%{{")?;
                for (index, (name, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{name}: {value}")?;
                }
                write!(f, "}}")
            }
            Value::Function(function) => write!(f, "<fn {}>", function.name),
            Value::Builtin(builtin) => write!(f, "<builtin {}>", builtin.name()),
            Value::Section(_) => write!(f, "<section>"),
            Value::Constructor(constructor) => {
                write!(
                    f,
                    "<constructor {}/{}>",
                    constructor.name, constructor.arity
                )
            }
            Value::TraitDispatch(dispatch) => {
                write!(
                    f,
                    "<trait method {}::{}>",
                    dispatch.trait_name, dispatch.method
                )
            }
            Value::Ref { mutable, .. } => {
                write!(f, "<{}ref>", if *mutable { "mut " } else { "" })
            }
            Value::Variant(name, values) => {
                write!(f, "{name}(")?;
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{value}")?;
                }
                write!(f, ")")
            }
            Value::Task(_) => write!(f, "<task>"),
            Value::Chan(_) => write!(f, "<chan>"),
            Value::Mutex(_) => write!(f, "<mutex>"),
            Value::RwLock(_) => write!(f, "<rwlock>"),
            Value::Shared(_) => write!(f, "<shared>"),
            Value::TcpListener(_) => write!(f, "<tcp-listener>"),
            Value::TcpStream(_) => write!(f, "<tcp-stream>"),
        }
    }
}

struct UserFunction {
    name: String,
    params: Vec<String>,
    body: FnBody,
    env: Env,
    is_async: bool,
    span: Span,
}

#[derive(Clone)]
enum FnBody {
    Expr(Expr),
    Block(Block),
}

struct Constructor {
    name: String,
    arity: usize,
}

struct TraitDispatch {
    trait_name: String,
    method: String,
    arity: usize,
}

struct GenericImpl {
    trait_name: String,
    params: HashSet<String>,
    pattern: TypeExpr,
    methods: HashMap<String, Rc<UserFunction>>,
}

impl GenericImpl {
    fn pattern_matches(&self, value: &Value, variant_to_adt: &HashMap<String, String>) -> bool {
        type_pattern_matches(&self.pattern, &self.params, value, variant_to_adt)
    }
}

#[derive(Clone)]
struct SectionValue {
    op: BinOp,
    left: Option<Value>,
    right: Option<Value>,
}

// ----------------------------------------------------------------------
// Built-in functions
// ----------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Builtin {
    Println,
    Print,
    Len,
    Clone,
    Each,
    Sleep,
    Chan,
    Send,
    Recv,
    Cancel,
    Mutex,
    MutexGet,
    MutexSet,
    MutexUpdate,
    RwLock,
    RwRead,
    RwWrite,
    Shared,
    SharedGet,
    TcpListen,
    TcpAccept,
    TcpRead,
    TcpReadLine,
    TcpWrite,
    TcpLocalAddr,
    TcpClose,
    TcpListenerNonblocking,
    TcpStreamNonblocking,
    TcpAcceptOpt,
    TcpReadOpt,
    ReadFileBytes,
    ReadStdinBytes,
    WriteFileBytes,
    AppendFileBytes,
    OsEnv,
    OsRaise,
    ReadFile,
    WriteFile,
    FileExists,
    BytesLen,
    BytesGet,
    BytesSlice,
    BytesConcat,
    BytesPatch,
    BytesToStr,
    StrBytes,
    ReadU32Le,
    WriteU32Le,
    ReadU64Le,
    WriteU64Le,
    ElfSectionOffset,
    ElfSectionSize,
    ElfSectionAddr,
    ElfIsValid,
    ElfSectionExists,
    TextSplit,
    TextTrim,
    StartsWith,
    EndsWith,
    TextReplace,
    TextSlice,
    ParseInt,
    ParseFloat,
    SplitWhitespace,
    FmtHex,
    FmtBin,
    FmtFixed,
    Map,
    Where,
    Fold,
    Sum,
    Odd,
    Even,
    Push,
    Range,
    Str,
    Show,
    Int,
    Float,
    Head,
    Last,
    Reverse,
    Take,
    Drop,
    Join,
    Chars,
    Open,
    Create,
    Read,
    Write,
    ReadLine,
    ReadBytes,
    Seek,
    Truncate,
    Append,
    Close,
    Assert,
    AssertEq,
    Panic,
    Exit,
    Eq,
    Compare,
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    Abs,
    TypeOf,
}

impl Builtin {
    fn name(self) -> &'static str {
        match self {
            Builtin::Println => "println",
            Builtin::Print => "print",
            Builtin::Len => "len",
            Builtin::Clone => "clone",
            Builtin::Each => "each",
            Builtin::Sleep => "sleep",
            Builtin::Chan => "chan",
            Builtin::Send => "send",
            Builtin::Recv => "recv",
            Builtin::Cancel => "cancel",
            Builtin::Mutex => "mutex",
            Builtin::MutexGet => "mutex_get",
            Builtin::MutexSet => "mutex_set",
            Builtin::MutexUpdate => "mutex_update",
            Builtin::RwLock => "rwlock",
            Builtin::RwRead => "rw_read",
            Builtin::RwWrite => "rw_write",
            Builtin::Shared => "shared",
            Builtin::SharedGet => "shared_get",
            Builtin::TcpListen => "tcp_listen",
            Builtin::TcpAccept => "tcp_accept",
            Builtin::TcpRead => "tcp_read",
            Builtin::TcpReadLine => "tcp_read_line",
            Builtin::TcpWrite => "tcp_write",
            Builtin::TcpLocalAddr => "tcp_local_addr",
            Builtin::TcpClose => "tcp_close",
            Builtin::TcpListenerNonblocking => "tcp_listener_nonblocking",
            Builtin::TcpStreamNonblocking => "tcp_stream_nonblocking",
            Builtin::TcpAcceptOpt => "tcp_accept_opt",
            Builtin::TcpReadOpt => "tcp_read_opt",
            Builtin::ReadFileBytes => "read_file_bytes",
            Builtin::ReadStdinBytes => "read_stdin_bytes",
            Builtin::OsEnv => "os_env",
            Builtin::OsRaise => "os_raise",
            Builtin::WriteFileBytes => "write_file_bytes",
            Builtin::AppendFileBytes => "append_file_bytes",
            Builtin::ReadFile => "read_file",
            Builtin::WriteFile => "write_file",
            Builtin::FileExists => "file_exists",
            Builtin::BytesLen => "bytes_len",
            Builtin::BytesGet => "bytes_get",
            Builtin::BytesSlice => "bytes_slice",
            Builtin::BytesConcat => "bytes_concat",
            Builtin::BytesPatch => "bytes_patch",
            Builtin::BytesToStr => "bytes_to_str",
            Builtin::StrBytes => "str_bytes",
            Builtin::ReadU32Le => "read_u32_le",
            Builtin::WriteU32Le => "write_u32_le",
            Builtin::ReadU64Le => "read_u64_le",
            Builtin::WriteU64Le => "write_u64_le",
            Builtin::ElfSectionOffset => "elf_section_offset",
            Builtin::ElfSectionSize => "elf_section_size",
            Builtin::ElfSectionAddr => "elf_section_addr",
            Builtin::ElfIsValid => "elf_is_valid",
            Builtin::ElfSectionExists => "elf_section_exists",
            Builtin::TextSplit => "split",
            Builtin::TextTrim => "trim",
            Builtin::StartsWith => "starts_with",
            Builtin::EndsWith => "ends_with",
            Builtin::TextReplace => "replace",
            Builtin::TextSlice => "slice",
            Builtin::ParseInt => "parse_int",
            Builtin::ParseFloat => "parse_float",
            Builtin::SplitWhitespace => "split_whitespace",
            Builtin::FmtHex => "fmt_hex",
            Builtin::FmtBin => "fmt_bin",
            Builtin::FmtFixed => "fmt_fixed",
            Builtin::Map => "map",
            Builtin::Where => "where",
            Builtin::Fold => "fold",
            Builtin::Sum => "sum",
            Builtin::Odd => "odd",
            Builtin::Even => "even",
            Builtin::Push => "push",
            Builtin::Range => "range",
            Builtin::Str => "str",
            Builtin::Show => "show",
            Builtin::Int => "int",
            Builtin::Float => "float",
            Builtin::Head => "head",
            Builtin::Last => "last",
            Builtin::Reverse => "reverse",
            Builtin::Take => "take",
            Builtin::Drop => "drop",
            Builtin::Join => "join",
            Builtin::Chars => "chars",
            Builtin::Open => "open",
            Builtin::Create => "create",
            Builtin::Read => "read",
            Builtin::Write => "write",
            Builtin::ReadLine => "read_line",
            Builtin::ReadBytes => "read_bytes",
            Builtin::Seek => "seek",
            Builtin::Truncate => "truncate",
            Builtin::Append => "append",
            Builtin::Close => "close",
            Builtin::Assert => "assert",
            Builtin::AssertEq => "assert_eq",
            Builtin::Panic => "panic",
            Builtin::Exit => "exit",
            Builtin::Eq => "eq",
            Builtin::Compare => "compare",
            Builtin::Add => "add",
            Builtin::Sub => "sub",
            Builtin::Mul => "mul",
            Builtin::Div => "div",
            Builtin::Min => "min",
            Builtin::Max => "max",
            Builtin::Abs => "abs",
            Builtin::TypeOf => "type_of",
        }
    }

    fn arity(self) -> usize {
        match self {
            Builtin::Println
            | Builtin::Print
            | Builtin::Len
            | Builtin::Clone
            | Builtin::Sleep
            | Builtin::Sum
            | Builtin::Odd
            | Builtin::Even
            | Builtin::Str
            | Builtin::Show
            | Builtin::Int
            | Builtin::Float
            | Builtin::Head
            | Builtin::Last
            | Builtin::Reverse
            | Builtin::Chars
            | Builtin::Open
            | Builtin::Create
            | Builtin::Read
            | Builtin::ReadLine
            | Builtin::Truncate
            | Builtin::Close
            | Builtin::Assert
            | Builtin::Panic
            | Builtin::Exit
            | Builtin::Abs
            | Builtin::TypeOf => 1,
            Builtin::Map
            | Builtin::Each
            | Builtin::Where
            | Builtin::Push
            | Builtin::Range
            | Builtin::Take
            | Builtin::Drop
            | Builtin::Join
            | Builtin::Write
            | Builtin::ReadBytes
            | Builtin::Seek
            | Builtin::Append
            | Builtin::AssertEq
            | Builtin::Eq
            | Builtin::Compare
            | Builtin::Add
            | Builtin::Sub
            | Builtin::Mul
            | Builtin::Div
            | Builtin::Min
            | Builtin::Max => 2,
            Builtin::Fold => 3,
            Builtin::Chan | Builtin::ReadStdinBytes => 0,
            Builtin::Send => 2,
            Builtin::Recv | Builtin::Cancel => 1,
            Builtin::Mutex | Builtin::RwLock | Builtin::Shared => 1,
            Builtin::MutexGet | Builtin::RwRead | Builtin::SharedGet => 1,
            Builtin::MutexSet | Builtin::MutexUpdate | Builtin::RwWrite => 2,
            Builtin::TcpListen
            | Builtin::TcpAccept
            | Builtin::TcpRead
            | Builtin::TcpReadLine
            | Builtin::TcpLocalAddr
            | Builtin::TcpClose
            | Builtin::TcpAcceptOpt
            | Builtin::TcpReadOpt => 1,
            Builtin::TcpWrite | Builtin::TcpListenerNonblocking | Builtin::TcpStreamNonblocking => {
                2
            }
            Builtin::ReadFileBytes
            | Builtin::OsEnv
            | Builtin::OsRaise
            | Builtin::ReadFile
            | Builtin::FileExists
            | Builtin::BytesLen
            | Builtin::BytesToStr
            | Builtin::StrBytes
            | Builtin::ElfIsValid
            | Builtin::TextTrim
            | Builtin::ParseInt
            | Builtin::ParseFloat
            | Builtin::SplitWhitespace
            | Builtin::FmtHex
            | Builtin::FmtBin => 1,
            Builtin::WriteFileBytes
            | Builtin::AppendFileBytes
            | Builtin::WriteFile
            | Builtin::BytesGet
            | Builtin::BytesConcat
            | Builtin::ReadU32Le
            | Builtin::ReadU64Le
            | Builtin::ElfSectionOffset
            | Builtin::ElfSectionSize
            | Builtin::ElfSectionAddr
            | Builtin::ElfSectionExists
            | Builtin::TextSplit
            | Builtin::StartsWith
            | Builtin::EndsWith
            | Builtin::FmtFixed => 2,
            Builtin::BytesSlice
            | Builtin::BytesPatch
            | Builtin::WriteU32Le
            | Builtin::WriteU64Le
            | Builtin::TextReplace
            | Builtin::TextSlice => 3,
        }
    }
}

const BUILTINS: &[(&str, Builtin)] = &[
    ("println", Builtin::Println),
    ("print", Builtin::Print),
    ("len", Builtin::Len),
    ("clone", Builtin::Clone),
    ("each", Builtin::Each),
    ("sleep", Builtin::Sleep),
    ("chan", Builtin::Chan),
    ("send", Builtin::Send),
    ("recv", Builtin::Recv),
    ("cancel", Builtin::Cancel),
    ("mutex", Builtin::Mutex),
    ("mutex_get", Builtin::MutexGet),
    ("mutex_set", Builtin::MutexSet),
    ("mutex_update", Builtin::MutexUpdate),
    ("rwlock", Builtin::RwLock),
    ("rw_read", Builtin::RwRead),
    ("rw_write", Builtin::RwWrite),
    ("shared", Builtin::Shared),
    ("shared_get", Builtin::SharedGet),
    ("tcp_listen", Builtin::TcpListen),
    ("tcp_accept", Builtin::TcpAccept),
    ("tcp_read", Builtin::TcpRead),
    ("tcp_read_line", Builtin::TcpReadLine),
    ("tcp_write", Builtin::TcpWrite),
    ("tcp_local_addr", Builtin::TcpLocalAddr),
    ("tcp_close", Builtin::TcpClose),
    ("tcp_listener_nonblocking", Builtin::TcpListenerNonblocking),
    ("tcp_stream_nonblocking", Builtin::TcpStreamNonblocking),
    ("tcp_accept_opt", Builtin::TcpAcceptOpt),
    ("tcp_read_opt", Builtin::TcpReadOpt),
    ("read_file_bytes", Builtin::ReadFileBytes),
    ("read_stdin_bytes", Builtin::ReadStdinBytes),
    ("os_env", Builtin::OsEnv),
    ("os_raise", Builtin::OsRaise),
    ("write_file_bytes", Builtin::WriteFileBytes),
    ("append_file_bytes", Builtin::AppendFileBytes),
    ("read_file", Builtin::ReadFile),
    ("write_file", Builtin::WriteFile),
    ("file_exists", Builtin::FileExists),
    ("bytes_len", Builtin::BytesLen),
    ("bytes_get", Builtin::BytesGet),
    ("bytes_slice", Builtin::BytesSlice),
    ("bytes_concat", Builtin::BytesConcat),
    ("bytes_patch", Builtin::BytesPatch),
    ("bytes_to_str", Builtin::BytesToStr),
    ("str_bytes", Builtin::StrBytes),
    ("read_u32_le", Builtin::ReadU32Le),
    ("write_u32_le", Builtin::WriteU32Le),
    ("read_u64_le", Builtin::ReadU64Le),
    ("write_u64_le", Builtin::WriteU64Le),
    ("elf_section_offset", Builtin::ElfSectionOffset),
    ("elf_section_size", Builtin::ElfSectionSize),
    ("elf_section_addr", Builtin::ElfSectionAddr),
    ("elf_is_valid", Builtin::ElfIsValid),
    ("elf_section_exists", Builtin::ElfSectionExists),
    ("split", Builtin::TextSplit),
    ("trim", Builtin::TextTrim),
    ("starts_with", Builtin::StartsWith),
    ("ends_with", Builtin::EndsWith),
    ("replace", Builtin::TextReplace),
    ("slice", Builtin::TextSlice),
    ("parse_int", Builtin::ParseInt),
    ("parse_float", Builtin::ParseFloat),
    ("split_whitespace", Builtin::SplitWhitespace),
    ("fmt_hex", Builtin::FmtHex),
    ("fmt_bin", Builtin::FmtBin),
    ("fmt_fixed", Builtin::FmtFixed),
    ("map", Builtin::Map),
    ("where", Builtin::Where),
    ("filter", Builtin::Where),
    ("fold", Builtin::Fold),
    ("sum", Builtin::Sum),
    ("odd", Builtin::Odd),
    ("even", Builtin::Even),
    ("push", Builtin::Push),
    ("range", Builtin::Range),
    ("str", Builtin::Str),
    ("show", Builtin::Show),
    ("int", Builtin::Int),
    ("float", Builtin::Float),
    ("head", Builtin::Head),
    ("last", Builtin::Last),
    ("reverse", Builtin::Reverse),
    ("take", Builtin::Take),
    ("drop", Builtin::Drop),
    ("join", Builtin::Join),
    ("chars", Builtin::Chars),
    ("open", Builtin::Open),
    ("create", Builtin::Create),
    ("read", Builtin::Read),
    ("write", Builtin::Write),
    ("read_line", Builtin::ReadLine),
    ("read_bytes", Builtin::ReadBytes),
    ("seek", Builtin::Seek),
    ("truncate", Builtin::Truncate),
    ("append", Builtin::Append),
    ("close", Builtin::Close),
    ("assert", Builtin::Assert),
    ("assert_eq", Builtin::AssertEq),
    ("panic", Builtin::Panic),
    ("exit", Builtin::Exit),
    ("eq", Builtin::Eq),
    ("compare", Builtin::Compare),
    ("add", Builtin::Add),
    ("sub", Builtin::Sub),
    ("mul", Builtin::Mul),
    ("div", Builtin::Div),
    ("min", Builtin::Min),
    ("max", Builtin::Max),
    ("abs", Builtin::Abs),
    ("type_of", Builtin::TypeOf),
];

// ----------------------------------------------------------------------
// Helpers
// ----------------------------------------------------------------------

enum Flow {
    Value(Value),
    Return(Value),
    Break,
    Continue,
}

type Eval = Result<Flow, RuntimeError>;

fn logic_term_to_value(term: &LogicTerm) -> Result<Value, RuntimeError> {
    match term {
        LogicTerm::Var { name, .. } => Err(RuntimeError::new(format!(
            "logic variable `{name}` remained unbound"
        ))),
        LogicTerm::Atom { name, .. } => Ok(Value::Str(name.clone())),
        LogicTerm::Int { value, .. } => Ok(Value::Int(*value)),
        LogicTerm::Float { value, .. } => Ok(Value::Float(*value)),
        LogicTerm::Str { value, .. } => Ok(Value::Str(value.clone())),
        LogicTerm::Bool { value, .. } => Ok(Value::Bool(*value)),
        LogicTerm::Unit { .. } => Ok(Value::Unit),
        LogicTerm::List { items, .. } => Ok(Value::List(
            items
                .iter()
                .map(logic_term_to_value)
                .collect::<Result<Vec<_>, _>>()?,
        )),
        LogicTerm::Record { fields, .. } => Ok(Value::Record(
            fields
                .iter()
                .map(|(name, value)| Ok((name.name.clone(), logic_term_to_value(value)?)))
                .collect::<Result<Vec<_>, RuntimeError>>()?,
        )),
    }
}

fn expect_str(value: &Value, name: &str) -> Result<String, RuntimeError> {
    match value {
        Value::Str(text) => Ok(text.clone()),
        Value::Ref { cell, .. } => match &*cell.borrow() {
            Value::Str(text) => Ok(text.clone()),
            other => Err(RuntimeError::new(format!(
                "`{name}` expects Str, got {other}"
            ))),
        },
        other => Err(RuntimeError::new(format!(
            "`{name}` expects Str, got {other}"
        ))),
    }
}

fn expect_int(value: &Value, name: &str) -> Result<i64, RuntimeError> {
    match value {
        Value::Int(value) => Ok(*value),
        Value::Ref { cell, .. } => match &*cell.borrow() {
            Value::Int(value) => Ok(*value),
            other => Err(RuntimeError::new(format!(
                "`{name}` expects Int, got {other}"
            ))),
        },
        other => Err(RuntimeError::new(format!(
            "`{name}` expects Int, got {other}"
        ))),
    }
}

fn with_bytes<T>(
    value: &Value,
    name: &str,
    f: impl FnOnce(&[u8]) -> Result<T, RuntimeError>,
) -> Result<T, RuntimeError> {
    match value {
        Value::Bytes(bytes) => f(bytes),
        Value::Ref { cell, .. } => {
            let borrowed = cell.borrow();
            match &*borrowed {
                Value::Bytes(bytes) => f(bytes),
                other => Err(RuntimeError::new(format!(
                    "`{name}` expects Bytes, got {other}"
                ))),
            }
        }
        other => Err(RuntimeError::new(format!(
            "`{name}` expects Bytes, got {other}"
        ))),
    }
}

/// Read a whole stream with a hard size ceiling.
///
/// `read_to_end` on an unbounded source (`/dev/zero`, a huge file, a pipe that
/// never ends) grows the `Vec` until the allocator gives up. `take` bounds the
/// read, so the ceiling is an error instead of an abort.
fn read_limited<R: Read>(reader: R, limit: u64, context: &str) -> Result<Vec<u8>, RuntimeError> {
    let mut data = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|error| RuntimeError::new(format!("{context}: {error}")))?;
    if data.len() as u64 > limit {
        return Err(RuntimeError::new(format!(
            "{context}: input exceeds the {limit} byte limit"
        )));
    }
    Ok(data)
}

fn elf_section_info(
    data: &[u8],
    name: &str,
    context: &str,
) -> Result<(usize, usize, u64), RuntimeError> {
    if data.len() < 64 || &data[..4] != b"\x7fELF" || data[4] != 2 || data[5] != 1 {
        return Err(RuntimeError::new(format!("{context}: invalid ELF64 file")));
    }
    // Every offset in this function comes from the file itself, so the whole
    // walk is `checked_*` + bounds checked: a corrupted or hostile header must
    // produce a runtime error, never a panic or a slice out of bounds.
    let shoff = elf_offset(read_u64_raw(data, 0x28)?, context)?;
    let shentsize = read_u16_raw(data, 0x3a)? as usize;
    let shnum = read_u16_raw(data, 0x3c)? as usize;
    let shstrndx = read_u16_raw(data, 0x3e)? as usize;
    if shentsize < 64 || shnum == 0 || shstrndx >= shnum {
        return Err(RuntimeError::new(format!(
            "{context}: invalid section table"
        )));
    }
    let table_size = shnum
        .checked_mul(shentsize)
        .ok_or_else(|| RuntimeError::new(format!("{context}: section table size overflow")))?;
    shoff
        .checked_add(table_size)
        .filter(|end| *end <= data.len())
        .ok_or_else(|| RuntimeError::new(format!("{context}: section table outside the file")))?;
    let shstr = shstrndx
        .checked_mul(shentsize)
        .and_then(|offset| shoff.checked_add(offset))
        .ok_or_else(|| RuntimeError::new(format!("{context}: shstrndx")))?;
    let shstr_offset = elf_offset(elf_u64(data, shstr, 0x18, context)?, context)?;
    let shstr_size = elf_offset(elf_u64(data, shstr, 0x20, context)?, context)?;
    let shstr_end = shstr_offset
        .checked_add(shstr_size)
        .filter(|end| *end <= data.len())
        .ok_or_else(|| RuntimeError::new(format!("{context}: shstrtab outside the file")))?;
    for index in 0..shnum {
        let header = index
            .checked_mul(shentsize)
            .and_then(|offset| shoff.checked_add(offset))
            .filter(|start| start.checked_add(0x40).is_some_and(|end| end <= data.len()))
            .ok_or_else(|| {
                RuntimeError::new(format!(
                    "{context}: section header {index} outside the file"
                ))
            })?;
        let name_offset = elf_offset(read_u32_raw(data, header)? as u64, context)?;
        if name_offset >= shstr_size {
            continue;
        }
        // `name_offset < shstr_size` and `shstr_offset + shstr_size <= len`.
        let start = shstr_offset + name_offset;
        let end = data[start..shstr_end]
            .iter()
            .position(|byte| *byte == 0)
            .map(|length| start + length)
            .unwrap_or(shstr_end);
        let section_name = std::str::from_utf8(&data[start..end]).unwrap_or("");
        if section_name == name {
            let offset = elf_offset(elf_u64(data, header, 0x18, context)?, context)?;
            let size = elf_offset(elf_u64(data, header, 0x20, context)?, context)?;
            let addr = elf_u64(data, header, 0x10, context)?;
            offset
                .checked_add(size)
                .filter(|end| *end <= data.len())
                .ok_or_else(|| {
                    RuntimeError::new(format!("{context}: section `{name}` outside the file"))
                })?;
            return Ok((offset, size, addr));
        }
    }
    Err(RuntimeError::new(format!(
        "{context}: section `{name}` not found"
    )))
}

/// Read a little-endian `u64` field at `field` bytes into the record at `base`.
fn elf_u64(data: &[u8], base: usize, field: usize, context: &str) -> Result<u64, RuntimeError> {
    let offset = base
        .checked_add(field)
        .ok_or_else(|| RuntimeError::new(format!("{context}: ELF header offset overflow")))?;
    read_u64_raw(data, offset)
}

/// Narrow a file offset to `usize`.
fn elf_offset(value: u64, context: &str) -> Result<usize, RuntimeError> {
    usize::try_from(value).map_err(|_| {
        RuntimeError::new(format!(
            "{context}: offset {value} does not fit in the address space"
        ))
    })
}

fn read_u16_raw(data: &[u8], offset: usize) -> Result<u16, RuntimeError> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| RuntimeError::new("ELF: read out of bounds"))?;
    let bytes: [u8; 2] = data
        .get(offset..end)
        .ok_or_else(|| RuntimeError::new("ELF: read out of bounds"))?
        .try_into()
        .expect("slice length");
    Ok(u16::from_le_bytes(bytes))
}

fn read_u32_raw(data: &[u8], offset: usize) -> Result<u32, RuntimeError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| RuntimeError::new("ELF: read out of bounds"))?;
    let bytes: [u8; 4] = data
        .get(offset..end)
        .ok_or_else(|| RuntimeError::new("ELF: read out of bounds"))?
        .try_into()
        .expect("slice length");
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64_raw(data: &[u8], offset: usize) -> Result<u64, RuntimeError> {
    let end = offset
        .checked_add(8)
        .ok_or_else(|| RuntimeError::new("ELF: read out of bounds"))?;
    let bytes: [u8; 8] = data
        .get(offset..end)
        .ok_or_else(|| RuntimeError::new("ELF: read out of bounds"))?
        .try_into()
        .expect("slice length");
    Ok(u64::from_le_bytes(bytes))
}

fn flow_value(flow: Flow) -> Result<Value, RuntimeError> {
    match flow {
        Flow::Value(value) | Flow::Return(value) => Ok(value),
        Flow::Break => Err(RuntimeError::new("`break` outside a loop")),
        Flow::Continue => Err(RuntimeError::new("`continue` outside a loop")),
    }
}

fn constructor(name: &str, arity: usize) -> Value {
    Value::Constructor(Rc::new(Constructor {
        name: name.to_string(),
        arity,
    }))
}

fn define_constructors(items: &[Item], global: &Env, variant_to_adt: &mut HashMap<String, String>) {
    for item in items {
        match item {
            Item::Type(decl) => {
                let variants: Vec<&TypeExpr> = match &decl.value {
                    TypeExpr::Sum { variants, .. } => variants.iter().collect(),
                    TypeExpr::Named { .. } => vec![&decl.value],
                    _ => continue,
                };
                for variant in variants {
                    let TypeExpr::Named { path, args, .. } = variant else {
                        continue;
                    };
                    let Some(name) = path.last().map(|segment| segment.name.clone()) else {
                        continue;
                    };
                    variant_to_adt.insert(name.clone(), decl.name.name.clone());
                    if args.is_empty() {
                        global.define(name.clone(), Value::Variant(name, Vec::new()));
                    } else {
                        global.define(name.clone(), constructor(&name, args.len()));
                    }
                }
            }
            Item::Mod(module) => define_constructors(&module.items, global, variant_to_adt),
            Item::Use(_)
            | Item::UseGroup(_)
            | Item::Fn(_)
            | Item::Trait(_)
            | Item::Impl(_)
            | Item::Rel(_)
            | Item::Fact(_)
            | Item::Table(_) => {}
        }
    }
}

fn define_traits(
    items: &[Item],
    global: &Env,
    defaults: &mut HashMap<(String, String), Rc<UserFunction>>,
) {
    for item in items {
        match item {
            Item::Trait(decl) => {
                for method in &decl.methods {
                    global.define(
                        method.name.name.clone(),
                        Value::TraitDispatch(Rc::new(TraitDispatch {
                            trait_name: decl.name.name.clone(),
                            method: method.name.name.clone(),
                            arity: method.params.len(),
                        })),
                    );
                    if let Some(body) = &method.body {
                        defaults.insert(
                            (decl.name.name.clone(), method.name.name.clone()),
                            Rc::new(UserFunction {
                                name: format!("{}::{}", decl.name.name, method.name.name),
                                params: method
                                    .params
                                    .iter()
                                    .map(|param| param.name.name.clone())
                                    .collect(),
                                body: FnBody::Block(body.clone()),
                                env: global.clone(),
                                is_async: false,
                                span: method.span,
                            }),
                        );
                    }
                }
            }
            Item::Mod(module) => define_traits(&module.items, global, defaults),
            _ => {}
        }
    }
}

fn define_impls(
    items: &[Item],
    global: &Env,
    impls: &mut HashMap<(String, String, String), Rc<UserFunction>>,
    generic_impls: &mut Vec<GenericImpl>,
) {
    for item in items {
        match item {
            Item::Impl(decl) => {
                let Some(type_expr) = decl.trait_args.first() else {
                    continue;
                };
                let methods: HashMap<String, Rc<UserFunction>> = decl
                    .methods
                    .iter()
                    .map(|method| {
                        let function = UserFunction {
                            name: format!("{}::{}", decl.trait_name.name, method.name.name),
                            params: method
                                .params
                                .iter()
                                .map(|param| param.name.name.clone())
                                .collect(),
                            body: FnBody::Block(method.body.clone()),
                            env: global.clone(),
                            is_async: false,
                            span: method.span,
                        };
                        (method.name.name.clone(), Rc::new(function))
                    })
                    .collect();
                if decl.type_params.is_empty() {
                    let type_key = type_expr_key(type_expr);
                    for (method, function) in methods {
                        impls.insert(
                            (decl.trait_name.name.clone(), type_key.clone(), method),
                            function,
                        );
                    }
                } else {
                    generic_impls.push(GenericImpl {
                        trait_name: decl.trait_name.name.clone(),
                        params: decl
                            .type_params
                            .iter()
                            .map(|param| param.name.name.clone())
                            .collect(),
                        pattern: type_expr.clone(),
                        methods,
                    });
                }
            }
            Item::Mod(module) => define_impls(&module.items, global, impls, generic_impls),
            _ => {}
        }
    }
}

fn type_expr_key(expr: &TypeExpr) -> String {
    match expr {
        TypeExpr::Named { path, .. } => path
            .last()
            .map(|segment| segment.name.clone())
            .unwrap_or_else(|| "?".into()),
        TypeExpr::List { .. } => "List".into(),
        TypeExpr::Tuple { .. } => "Tuple".into(),
        TypeExpr::Record { .. } => "Record".into(),
        TypeExpr::Ref { .. } => "Ref".into(),
        TypeExpr::Unit { .. } => "Unit".into(),
        TypeExpr::Sum { .. } => "Variant".into(),
        TypeExpr::Function { .. } => "Function".into(),
    }
}

fn type_pattern_matches(
    pattern: &TypeExpr,
    params: &HashSet<String>,
    value: &Value,
    variant_to_adt: &HashMap<String, String>,
) -> bool {
    match pattern {
        TypeExpr::Named { path, .. } => {
            let Some(name) = path.last() else {
                return false;
            };
            if params.contains(&name.name) {
                return true;
            }
            runtime_type_key(value, variant_to_adt) == name.name
        }
        TypeExpr::List { .. } => matches!(value, Value::List(_)),
        TypeExpr::Tuple { .. } => matches!(value, Value::Tuple(_)),
        TypeExpr::Record { .. } => matches!(value, Value::Record(_)),
        TypeExpr::Ref { .. } => matches!(value, Value::Ref { .. }),
        TypeExpr::Function { .. } => matches!(
            value,
            Value::Function(_) | Value::Builtin(_) | Value::Section(_)
        ),
        TypeExpr::Unit { .. } => matches!(value, Value::Unit),
        TypeExpr::Sum { .. } => true,
    }
}

fn read_path(value: &Value, path: &[RefPath]) -> Result<Value, String> {
    let mut current = value.clone();
    for segment in path {
        match segment {
            RefPath::Field(field) => match &current {
                Value::Record(fields) => {
                    let Some((_, next)) = fields.iter().find(|(name, _)| name == field) else {
                        return Err(format!("record has no field `{field}`"));
                    };
                    current = next.clone();
                }
                other => return Err(format!("cannot take field `{field}` from {other}")),
            },
            RefPath::Index(index) => match &current {
                Value::List(items) | Value::Tuple(items) => {
                    let Some(next) = items.get(*index) else {
                        return Err("index out of bounds".into());
                    };
                    current = next.clone();
                }
                Value::Str(text) => {
                    if *index >= text.len() || !text.is_char_boundary(*index) {
                        return Err("string index outside a UTF-8 boundary".into());
                    }
                    let ch = text[*index..].chars().next().ok_or("empty string")?;
                    current = Value::Char(ch);
                }
                other => {
                    return Err(format!("cannot take index `{index}` from {other}"));
                }
            },
        }
    }
    Ok(current)
}

fn write_path(value: &mut Value, path: &[RefPath], new_value: Value) -> Result<(), String> {
    if path.is_empty() {
        *value = new_value;
        return Ok(());
    }
    match &path[0] {
        RefPath::Field(field) => match value {
            Value::Record(fields) => {
                let Some((_, next)) = fields.iter_mut().find(|(name, _)| name == field) else {
                    return Err(format!("record has no field `{field}`"));
                };
                write_path(next, &path[1..], new_value)
            }
            other => Err(format!("cannot write field `{field}` to {other}")),
        },
        RefPath::Index(index) => match value {
            Value::List(items) | Value::Tuple(items) => {
                let Some(next) = items.get_mut(*index) else {
                    return Err("index out of bounds".into());
                };
                write_path(next, &path[1..], new_value)
            }
            other => Err(format!("cannot write index `{index}` to {other}")),
        },
    }
}

fn runtime_type_key(value: &Value, variant_to_adt: &HashMap<String, String>) -> String {
    match value {
        Value::Unit => "Unit".into(),
        Value::Int(_) => "Int".into(),
        Value::Float(_) => "Float".into(),
        Value::Bool(_) => "Bool".into(),
        Value::Str(_) => "Str".into(),
        Value::Char(_) => "Char".into(),
        Value::Bytes(_) => "Bytes".into(),
        Value::File { .. } => "File".into(),
        Value::List(_) => "List".into(),
        Value::Tuple(_) => "Tuple".into(),
        Value::Record(_) => "Record".into(),
        Value::Function(_) => "Function".into(),
        Value::Builtin(_) => "Builtin".into(),
        Value::Section(_) => "Section".into(),
        Value::Constructor(_) => "Constructor".into(),
        Value::TraitDispatch(_) => "TraitMethod".into(),
        Value::Ref { .. } => "Ref".into(),
        Value::Variant(name, _) => variant_to_adt
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.clone()),
        Value::Task(_) => "Task".into(),
        Value::Chan(_) => "Chan".into(),
        Value::Mutex(_) => "Mutex".into(),
        Value::RwLock(_) => "RwLock".into(),
        Value::Shared(_) => "Shared".into(),
        Value::TcpListener(_) => "TcpListener".into(),
        Value::TcpStream(_) => "TcpStream".into(),
    }
}

fn define_functions(items: &[Item], global: &Env) {
    for item in items {
        match item {
            Item::Fn(function) => {
                let user = UserFunction {
                    name: function.name.name.clone(),
                    params: function
                        .params
                        .iter()
                        .map(|param| param.name.name.clone())
                        .collect(),
                    body: FnBody::Block(function.body.clone()),
                    env: global.clone(),
                    is_async: function.is_async,
                    span: function.span,
                };
                global.define(function.name.name.clone(), Value::Function(Rc::new(user)));
            }
            Item::Mod(module) => define_functions(&module.items, global),
            Item::Type(_)
            | Item::Use(_)
            | Item::UseGroup(_)
            | Item::Trait(_)
            | Item::Impl(_)
            | Item::Rel(_)
            | Item::Fact(_)
            | Item::Table(_) => {}
        }
    }
}

fn define_use_aliases(items: &[Item], global: &Env) {
    for item in items {
        match item {
            Item::Use(decl) => define_use_alias(decl, global),
            Item::UseGroup(decls) => {
                for decl in decls {
                    define_use_alias(decl, global);
                }
            }
            Item::Mod(module) => define_use_aliases(&module.items, global),
            _ => {}
        }
    }
}

fn define_use_alias(decl: &UseDecl, global: &Env) {
    let Some(alias) = &decl.alias else {
        return;
    };
    let Some(original) = decl.path.last() else {
        return;
    };
    if let Some(value) = global.get(&original.name) {
        global.define(alias.name.clone(), value);
    }
}

fn literal_value(literal: &Literal) -> Value {
    match literal {
        Literal::Int(value) => Value::Int(*value),
        Literal::Bool(value) => Value::Bool(*value),
        Literal::Str(value) => Value::Str(value.clone()),
        Literal::Char(value) => Value::Char(*value),
    }
}

fn expect_arity(name: &str, args: &[Value], expected: usize) -> Result<(), RuntimeError> {
    if args.len() == expected {
        Ok(())
    } else {
        Err(RuntimeError::new(format!(
            "`{name}` expects {expected} arguments, got {}",
            args.len()
        )))
    }
}

fn as_list(value: Value, name: &str) -> Result<Vec<Value>, RuntimeError> {
    match value {
        Value::List(items) => Ok(items),
        other => Err(RuntimeError::new(format!(
            "`{name}` expects a list, got {other}"
        ))),
    }
}

fn numeric_binop(
    left: Value,
    right: Value,
    op: BinOp,
    int_op: fn(i64, i64) -> Option<i64>,
    float_op: fn(f64, f64) -> f64,
) -> Result<Value, RuntimeError> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => int_op(a, b)
            .map(Value::Int)
            .ok_or_else(|| RuntimeError::new(format!("overflow in `{}`", op.as_str()))),
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(float_op(a, b))),
        (Value::Int(a), Value::Float(b)) => Ok(Value::Float(float_op(a as f64, b))),
        (Value::Float(a), Value::Int(b)) => Ok(Value::Float(float_op(a, b as f64))),
        (a, b) => Err(binary_type_error(op, &a, &b)),
    }
}

fn binary_type_error(op: BinOp, left: &Value, right: &Value) -> RuntimeError {
    RuntimeError::new(format!(
        "operator `{}` is not applicable to {} and {}",
        op.as_str(),
        left,
        right
    ))
}

fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Unit, Value::Unit) => true,
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Float(a), Value::Float(b)) => a == b,
        (Value::Int(a), Value::Float(b)) => (*a as f64) == *b,
        (Value::Float(a), Value::Int(b)) => *a == (*b as f64),
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Char(a), Value::Char(b)) => a == b,
        (Value::Bytes(a), Value::Bytes(b)) => a == b,
        (
            Value::File {
                path: a_path,
                content: a_content,
                ..
            },
            Value::File {
                path: b_path,
                content: b_content,
                ..
            },
        ) => a_path == b_path && a_content == b_content,
        (Value::List(a), Value::List(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| values_equal(a, b))
        }
        (Value::Tuple(a), Value::Tuple(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| values_equal(a, b))
        }
        (Value::Record(a), Value::Record(b)) => {
            a.len() == b.len()
                && a.iter().all(|(name, value)| {
                    b.iter()
                        .find(|(other, _)| other == name)
                        .is_some_and(|(_, other)| values_equal(value, other))
                })
        }
        (Value::Function(a), Value::Function(b)) => Rc::ptr_eq(a, b),
        (Value::Builtin(a), Value::Builtin(b)) => a == b,
        (Value::Constructor(a), Value::Constructor(b)) => {
            Rc::ptr_eq(a, b) || (a.name == b.name && a.arity == b.arity)
        }
        (Value::TraitDispatch(a), Value::TraitDispatch(b)) => {
            a.trait_name == b.trait_name && a.method == b.method
        }
        (
            Value::Ref {
                cell: a,
                path: a_path,
                mutable: a_mut,
            },
            Value::Ref {
                cell: b,
                path: b_path,
                mutable: b_mut,
            },
        ) => a_mut == b_mut && a_path == b_path && values_equal(&a.borrow(), &b.borrow()),
        (Value::Variant(name_a, args_a), Value::Variant(name_b, args_b)) => {
            name_a == name_b
                && args_a.len() == args_b.len()
                && args_a
                    .iter()
                    .zip(args_b.iter())
                    .all(|(a, b)| values_equal(a, b))
        }
        _ => false,
    }
}

fn compare_values(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
        (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
        (Value::Int(a), Value::Float(b)) => (*a as f64).partial_cmp(b),
        (Value::Float(a), Value::Int(b)) => a.partial_cmp(&(*b as f64)),
        (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
        (Value::Char(a), Value::Char(b)) => Some(a.cmp(b)),
        _ => None,
    }
}

fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(ch) if ch.is_ascii_alphabetic() || ch == '_' => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn format_with_spec(value: &Value, spec: &str) -> String {
    if spec.is_empty() {
        return value.to_string();
    }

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

    let width = if digits.is_empty() {
        None
    } else {
        digits.parse::<usize>().ok()
    };

    match (value, format) {
        (Value::Int(number), Some('x')) => match width {
            Some(width) => format!("{number:0width$x}"),
            None => format!("{number:x}"),
        },
        (Value::Int(number), Some('X')) => match width {
            Some(width) => format!("{number:0width$X}"),
            None => format!("{number:X}"),
        },
        (Value::Int(number), Some('b')) => match width {
            Some(width) => format!("{number:0width$b}"),
            None => format!("{number:b}"),
        },
        (Value::Int(number), Some('o')) => match width {
            Some(width) => format!("{number:0width$o}"),
            None => format!("{number:o}"),
        },
        (Value::Int(number), None) if width.is_some() => {
            let width = width.unwrap();
            format!("{number:0width$}")
        }
        _ => value.to_string(),
    }
}

fn expr_kind(expr: &Expr) -> &'static str {
    match expr {
        Expr::Ident(_) => "name",
        Expr::Field { .. } => "field",
        Expr::Index { .. } => "index",
        _ => "expression",
    }
}

fn fd_is_nonblocking(fd: RawFd) -> bool {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    flags >= 0 && flags & libc::O_NONBLOCK != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use pl_parser::parse_source;

    fn run_src(source: &str) -> Result<String, RuntimeError> {
        let program = parse_source(source).expect("parse");
        run(&program, &[])
    }

    #[derive(Debug)]
    enum Outcome {
        Finished(String),
        Failed(String),
    }

    /// Run a program on a separate thread, giving up after `limit`.
    ///
    /// Every regression below was a hang, so a plain `run_src` would block the
    /// test harness until CI gives up instead of reporting a failure. `None`
    /// means "still running", i.e. the interpreter is stuck.
    fn run_src_within(source: &str, limit: Duration) -> Option<Outcome> {
        let source = source.to_string();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let outcome = match parse_source(&source) {
                Ok(program) => match run(&program, &[]) {
                    Ok(output) => Outcome::Finished(output),
                    Err(error) => Outcome::Failed(format!("{}@@{}", error.message, error.output())),
                },
                Err(error) => Outcome::Failed(error.to_string()),
            };
            let _ = sender.send(outcome);
        });
        receiver.recv_timeout(limit).ok()
    }

    fn expect_finished(outcome: Option<Outcome>, limit: Duration) -> String {
        match outcome {
            Some(Outcome::Finished(output)) => output,
            Some(Outcome::Failed(error)) => panic!("unexpected runtime error: {error}"),
            None => panic!("interpreter still blocked after {limit:?}"),
        }
    }

    fn expect_failed(outcome: Option<Outcome>, limit: Duration) -> String {
        match outcome {
            Some(Outcome::Failed(error)) => error,
            Some(Outcome::Finished(output)) => {
                panic!("expected a runtime error, got output {output:?}")
            }
            None => panic!("interpreter still blocked after {limit:?}"),
        }
    }

    /// A port that was free a moment ago.
    fn free_port() -> u16 {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe port");
        probe.local_addr().expect("local addr").port()
    }

    /// Connect to `port`, retrying while the program binds it.
    ///
    /// A fixed `sleep` before `connect` makes the tests that pick a port and
    /// rebind it flaky under parallel execution (`ConnectionRefused`).
    fn connect_with_retry(port: u16) -> std::net::TcpStream {
        let mut last = None;
        for _ in 0..200 {
            match std::net::TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => return stream,
                Err(error) => {
                    last = Some(error);
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        panic!("connect to 127.0.0.1:{port}: {:?}", last);
    }

    #[test]
    fn runs_hello() {
        let output = run_src("fn main() {\n  println(\"hello, skein\")\n}").unwrap();
        assert_eq!(output, "hello, skein\n");
    }

    #[test]
    fn keeps_output_before_exit_and_runtime_errors() {
        let error = run_src(
            "fn main() {\n\
             \x20 println(\"before\")\n\
             \x20 exit(7)\n\
             }",
        )
        .unwrap_err();
        assert_eq!(error.output(), "before\n");
        assert_eq!(error.exit_code(), Some(7));

        let error = run_src(
            "fn main() {\n\
             \x20 println(\"before\")\n\
             \x20 panic(\"boom\")\n\
             }",
        )
        .unwrap_err();
        assert_eq!(error.output(), "before\n");
        assert!(error.message.contains("boom"), "{error:?}");
    }

    #[test]
    fn runs_pipeline() {
        let output = run_src(
            "fn total(xs: [Int]) -> Int {\n\
             \x20 xs | where \\odd | map (2 *) | sum\n\
             }\n\
             fn main() {\n\
             \x20 let xs = [1, 2, 3, 4, 5]\n\
             \x20 let result = xs | total\n\
             \x20 println(\"result = {result}\")\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "result = 18\n");
    }

    #[test]
    fn runs_async_tasks() {
        let output = run_src(
            "fn square(x: Int) -> Int { x * x }\n\
             async fn twice(x: Int) -> Int { x * 2 }\n\
             fn main() {\n\
             \x20 let base = 10\n\
             \x20 let a = spawn { square(base) }\n\
             \x20 let b = spawn { sleep(2)\n   7 }\n\
             \x20 println(await a + await b)\n\
             \x20 println(await twice(21))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "107\n42\n");
    }

    #[test]
    fn runs_tcp_echo_server() {
        use std::io::{Read, Write};
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe port");
        let port = probe.local_addr().expect("local addr").port();
        drop(probe);
        let source = format!(
            "fn main() {{\n\
             \x20 let listener = tcp_listen(\"127.0.0.1:{port}\")\n\
             \x20 let client = tcp_accept(listener)\n\
             \x20 let line = tcp_read_line(client)\n\
             \x20 tcp_write(client, line)\n\
             \x20 tcp_close(client)\n\
             \x20 tcp_close(listener)\n\
             \x20 }}"
        );
        let server = std::thread::spawn(move || run_src(&source).map_err(|error| error.message));
        let mut stream = None;
        for _ in 0..100 {
            match std::net::TcpStream::connect(("127.0.0.1", port)) {
                Ok(connected) => {
                    stream = Some(connected);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        let mut stream = stream.expect("connect to echo server");
        stream.write_all(b"ping\n").expect("write");
        let mut line = String::new();
        stream
            .try_clone()
            .expect("clone stream")
            .take(64)
            .read_to_string(&mut line)
            .expect("read");
        assert_eq!(line, "ping\n");
        server.join().expect("server thread").expect("server run");
    }

    #[test]
    fn runs_nonblocking_tcp() {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe port");
        let port = probe.local_addr().expect("local addr").port();
        drop(probe);
        // The first `tcp_accept_opt` must run before any client exists, and the
        // second one after. A sleep is not enough to order that: under load the
        // program may start after the client tried to connect (refused), and with a
        // retry loop the client wins the race the other way (the first accept
        // finds a connection). The program publishes a marker instead.
        let marker = std::env::temp_dir().join(format!(
            "pl_nonblocking_marker_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_file(&marker);
        let source = format!(
            r#"fn main() {{
  let listener = tcp_listen("127.0.0.1:{port}")
  tcp_listener_nonblocking(listener, true)
  match tcp_accept_opt(listener) {{
    None => println("none")
    Some(_) => println("unexpected")
  }}
  write_file("{marker}", "ready")
  sleep(200)
  match tcp_accept_opt(listener) {{
    Some(stream) => {{
      tcp_stream_nonblocking(stream, true)
      sleep(50)
      match tcp_read_opt(stream) {{
        Some(text) => println(trim(&text))
        None => println("no data")
      }}
      tcp_close(stream)
    }}
    None => println("missing")
  }}
  tcp_close(listener)
}}"#,
            marker = marker.display()
        );
        let client_marker = marker.clone();
        let client = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !client_marker.exists() {
                assert!(std::time::Instant::now() < deadline, "no ready marker");
                std::thread::sleep(Duration::from_millis(5));
            }
            let mut stream = connect_with_retry(port);
            use std::io::Write;
            stream.write_all(b"ping\n").expect("write");
            std::thread::sleep(Duration::from_millis(300));
        });
        let output = run_src(&source).unwrap();
        client.join().expect("client thread");
        let _ = fs::remove_file(&marker);
        assert_eq!(output, "none\nping\n");
    }

    #[test]
    fn runs_mutex_rwlock_and_shared() {
        let output = run_src(
            "fn main() {\n\
             \x20 let m: Mutex[Int] = mutex(0)\n\
             \x20 let a = spawn { mutex_update(m, (x -> x + 1))\n   0 }\n\
             \x20 let b = spawn { mutex_update(m, (x -> x + 1))\n   0 }\n\
             \x20 await a\n\
             \x20 await b\n\
             \x20 println(mutex_get(m))\n\
             \x20 let rw: RwLock[Str] = rwlock(\"a\")\n\
             \x20 rw_write(rw, \"b\")\n\
             \x20 println(rw_read(rw))\n\
             \x20 let s: Shared[Str] = shared(\"c\")\n\
             \x20 println(shared_get(s))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "2\nb\nc\n");
    }

    #[test]
    fn runs_task_cancellation() {
        let output = run_src(
            "fn main() {\n\
             \x20 let worker = spawn {\n\
             \x20   let mut i = 0\n\
             \x20   while true { i := i + 1 }\n\
             \x20 }\n\
             \x20 sleep(20)\n\
             \x20 cancel(worker)\n\
             \x20 println(\"cancelled\")\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "cancelled\n");
    }

    #[test]
    fn epoll_reactor_wakes_on_readiness() {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixStream;
        let (mut left, mut right) = UnixStream::pair().expect("pair");
        right.write_all(b"x").expect("write");
        let reactor = Reactor::new().expect("reactor");
        reactor
            .wait(left.as_raw_fd(), libc::EPOLLIN as u32, None)
            .expect("ready");
        let mut byte = [0u8; 1];
        left.read_exact(&mut byte).expect("read");
        assert_eq!(byte, [b'x']);
    }

    #[test]
    fn epoll_reactor_honours_cancellation() {
        use std::os::unix::net::UnixStream;
        use std::time::{Duration, Instant};
        let (left, _right) = UnixStream::pair().expect("pair");
        let cancel = Arc::new(CancelHandle::new().expect("eventfd"));
        let flag = cancel.clone();
        let setter = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            flag.cancel();
        });
        let reactor = Reactor::new().expect("reactor");
        let started = Instant::now();
        let error = reactor
            .wait(
                left.as_raw_fd(),
                libc::EPOLLIN as u32,
                Some(cancel.as_ref()),
            )
            .unwrap_err();
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(error.message.contains("cancelled"), "{error:?}");
        setter.join().expect("setter");
    }

    #[test]
    fn cancels_blocking_file_read() {
        use std::ffi::CString;
        use std::time::{Duration, Instant};
        let path = std::env::temp_dir().join(format!(
            "pl_fifo_cancel_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_file(&path);
        let c_path = CString::new(path.display().to_string()).expect("fifo path");
        let created = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(created, 0, "mkfifo: {}", std::io::Error::last_os_error());
        let source = format!(
            r#"fn main() {{
  let worker = spawn {{ read_file("{path}") }}
  sleep(50)
  cancel(worker)
  println("cancelled")
}}"#,
            path = path.display()
        );
        let started = Instant::now();
        let output = run_src(&source).unwrap();
        assert_eq!(output, "cancelled\n");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancel took {:?}",
            started.elapsed()
        );
        // Unblock the blocking pool thread: open the FIFO for writing and close it.
        let _ = std::fs::OpenOptions::new().write(true).open(&path);
        std::thread::sleep(Duration::from_millis(20));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cancels_blocking_tcp_accept() {
        use std::time::{Duration, Instant};
        let started = Instant::now();
        let output = run_src(
            r#"fn main() {
  let worker = spawn {
    let listener = tcp_listen("127.0.0.1:0")
    tcp_accept(listener)
  }
  sleep(50)
  cancel(worker)
  println("cancelled")
}"#,
        )
        .unwrap();
        assert_eq!(output, "cancelled\n");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancel took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn runs_os_env() {
        let output = run_src(
            "fn main() {\n\
             \x20 println(len(os_env(\"PATH\")) > 0)\n\
             \x20 println(len(os_env(\"PL_NO_SUCH_ENV_VAR_12345\")))\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "true\n0\n");
    }

    #[test]
    fn runs_channel_tasks() {
        let output = run_src(
            "fn main() {
               let ch: Chan[Int] = chan()
               let t = spawn {
                 send(ch, 41)
                 send(ch, 1)
                 0
               }
               println(recv(ch) + recv(ch) + await t)
               }",
        )
        .unwrap();
        assert_eq!(
            output,
            "42
"
        );
    }

    #[test]
    fn runs_bytes_text_and_fmt() {
        let output = run_src(
            r#"fn main() {
  let data = b"ABCD"
  println(bytes_len(&data))
  println(bytes_get(&data, 1))
  let patched = bytes_patch(&data, 1, b"xy")
  println(bytes_to_str(&patched))
  let wide = write_u32_le(&data, 0, 0x44434241)
  println(bytes_to_str(&wide))
  println(bytes_to_str(&bytes_concat(&data, &b"!")))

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
  println(fmt_hex(255))
  println(fmt_bin(5))
  println(fmt_fixed(2.5, 2))
}"#,
        )
        .unwrap();
        assert_eq!(
            output,
            "4\n66\nAxyD\nABCD\nABCD!\na,b\n2\ntrue\ntrue\n  X,b  \na\n42\n2.5\n0xff\n0b101\n2.50\n"
        );
    }

    #[test]
    fn runs_file_stdlib_roundtrip() {
        let base = std::env::temp_dir().join(format!("pl_m7_fs_{}", std::process::id()));
        let text_path = base.with_extension("txt");
        let bytes_path = base.with_extension("bin");
        let text_path_src = text_path.display().to_string();
        let bytes_path_src = bytes_path.display().to_string();
        let source = format!(
            r#"fn main() {{
  write_file("{text_path_src}", "hello")
  println(read_file("{text_path_src}"))
  println(file_exists("{text_path_src}"))
  let data = str_bytes("payload")
  write_file_bytes("{bytes_path_src}", data)
  let readback = read_file_bytes("{bytes_path_src}")
  println(bytes_to_str(&readback))
  println(bytes_len(&readback))
  let again = str_bytes("payload")
  append_file_bytes("{bytes_path_src}", again)
  let suffix = str_bytes("!!")
  append_file_bytes("{bytes_path_src}", clone(suffix))
  append_file_bytes("{bytes_path_src}", suffix)
  let appended = read_file_bytes("{bytes_path_src}")
  println(bytes_to_str(&appended))
  println(bytes_len(&appended))
}}"#
        );
        let output = run_src(&source).unwrap();
        assert_eq!(output, "hello\ntrue\npayload\n7\npayloadpayload!!!!\n18\n");
        let _ = std::fs::remove_file(text_path);
        let _ = std::fs::remove_file(bytes_path);
    }

    #[test]
    fn runs_elf_section_patch() {
        let input = std::env::current_exe()
            .expect("current exe")
            .display()
            .to_string();
        let output_path = std::env::temp_dir()
            .join(format!("pl_m7_elf_{}.elf", std::process::id()))
            .display()
            .to_string();
        let source = format!(
            r#"fn main() {{
  let data = read_file_bytes("{input}")
  assert(elf_is_valid(&data))
  assert(elf_section_exists(&data, ".text"))
  let offset = elf_section_offset(&data, ".text")
  let size = elf_section_size(&data, ".text")
  assert(size > 2)
  let patched = bytes_patch(&data, offset, b"SK")
  write_file_bytes("{output_path}", patched)
  let check = read_file_bytes("{output_path}")
  assert(eq(bytes_slice(&check, offset, offset + 2), b"SK"))
  println(bytes_get(&check, offset))
}}"#
        );
        let output = run_src(&source).unwrap();
        assert_eq!(output, "83\n");
        let _ = std::fs::remove_file(output_path);
    }

    #[test]
    fn runtime_errors_keep_call_stack() {
        let error = run_src(
            "fn inner() {\n\
             \x20 panic(\"boom\")\n\
             }\n\
             fn main() {\n\
             \x20 inner()\n\
             }",
        )
        .unwrap_err();
        assert!(error.message.contains("boom"), "{error:?}");
        let names: Vec<&str> = error
            .trace()
            .iter()
            .map(|frame| frame.function.as_str())
            .collect();
        assert_eq!(names, ["inner", "main"]);
    }

    #[test]
    fn runs_calculator_example() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/calculator.kn");
        let source = std::fs::read_to_string(path).expect("calculator example");
        let output = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let program = parse_source(&source).expect("parse calculator");
                run(&program, &["2 + 3 * (4 - 1)".to_string()]).map_err(|error| error.message)
            })
            .expect("calculator thread")
            .join()
            .expect("calculator thread")
            .unwrap();
        assert_eq!(output, "2 + 3 * (4 - 1)\n11\n");
    }

    #[test]
    fn runs_logic_ancestor_tabling() {
        let output = run_src(
            "rel parent(Str, Str)\n\
             fact parent(\"Alice\", \"Bob\")\n\
             fact parent(\"Bob\", \"Carol\")\n\
             rel ancestor(A: Str, B: Str) {\n\
             \x20 parent(A, B)\n\
             \x20 or (parent(A, M) and ancestor(M, B))\n\
             }\n\
             table ancestor/2\n\
             fn main() {\n\
             \x20 solve ancestor(\"Alice\", ?who) | each (sol -> println(sol.who))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "Bob\nCarol\n");
    }

    #[test]
    fn runs_logic_stratified_negation() {
        let output = run_src(
            r#"rel node(Str)
fact node("a")
fact node("b")
fact node("c")

rel edge(Str, Str)
fact edge("a", "b")
fact edge("b", "c")

rel reach(A: Str, B: Str) {
  edge(A, B)
  or (edge(A, M) and reach(M, B))
}
table reach/2

rel unreach(A: Str, B: Str) {
  node(A) and node(B) and not reach(A, B)
}
table unreach/2

fn main() {
  solve unreach(?x, ?y) | each (sol -> println(sol.x))
}"#,
        )
        .unwrap();
        let pairs: Vec<&str> = output.lines().collect();
        assert_eq!(pairs, ["a", "b", "b", "c", "c", "c"]);
    }

    #[test]
    fn runs_logic_non_ground_negation() {
        let output = run_src(
            r#"rel p(Int)
fact p(1)
rel q(X: Int) { not p(X) }
table q/1
fn main() { println(len(solve q(?x))) }"#,
        )
        .unwrap();
        assert_eq!(output, "0\n");
    }

    #[test]
    fn runs_logic_empty_mutual_tabling() {
        let output = run_src(
            r#"rel a(X: Int) { b(X) }
rel b(X: Int) { a(X) }
table a/1
table b/1
fn main() { println(len(solve a(?x))) }"#,
        )
        .unwrap();
        assert_eq!(output, "0\n");
    }

    #[test]
    fn runs_logic_suspension_resume() {
        let output = run_src(
            r#"rel base(Int)
fact base(1)
rel a(X: Int) { b(X) or base(X) }
rel b(X: Int) { a(X) }
table a/1
table b/1
fn main() { println(len(solve a(?x))) }"#,
        )
        .unwrap();
        assert_eq!(output, "1\n");
    }

    #[test]
    fn runs_clone_and_borrowing_builtins() {
        let output = run_src(
            r#"fn main() {
  let s = "abc"
  let n = len(s)
  println(n)
  println(s)
  let t = clone(s)
  println(t)
  println(s == "abc")
}"#,
        )
        .unwrap();
        assert_eq!(output, "3\nabc\nabc\ntrue\n");
    }

    #[test]
    fn runs_function_values_and_namespace_aliases() {
        let output = run_src(
            r#"mod m {
  pub fn f() -> Int { 1 }
  pub fn g() -> Int { 2 }
}
use m::{f as one, g}
fn apply(f: fn(Int) -> Int, x: Int) -> Int { f(x) }
fn main() {
  println(one() + g())
  println(apply((y -> y + 1), 1))
}"#,
        )
        .unwrap();
        assert_eq!(output, "3\n2\n");
    }

    #[test]
    fn runs_logic_direct_left_recursion() {
        let output = run_src(
            r#"rel base(Int)
fact base(1)
fact base(2)
rel loop_a(X: Int) { loop_a(X) or base(X) }
table loop_a/1
fn main() {
  println(len(solve loop_a(?x)))
  solve loop_a(?x) | each (sol -> println(sol.x))
}"#,
        )
        .unwrap();
        assert_eq!(
            output,
            "2
1
2
"
        );
    }

    #[test]
    fn runs_logic_suspension_three_cycle() {
        let output = run_src(
            r#"rel base(Int)
fact base(1)
fact base(2)
rel a(X: Int) { b(X) or base(X) }
rel b(X: Int) { c(X) }
rel c(X: Int) { a(X) }
table a/1
table b/1
table c/1
fn main() {
  println(len(solve a(?x)))
  println(len(solve b(?x)))
  println(len(solve c(?x)))
}"#,
        )
        .unwrap();
        assert_eq!(output, "2\n2\n2\n");
    }

    #[test]
    fn runs_logic_non_ground_answers_query_and_modules() {
        let output = run_src(
            r#"mod lg {
  rel q(Int)
  fact q(1)
  rel p(X: Int) { q(Y) }
  table p/1
}
fn main() {
  println(len(query p(1)))
  println(len(solve p(2)))
}"#,
        )
        .unwrap();
        assert_eq!(output, "1\n1\n");
    }

    #[test]
    fn runs_logic_double_recursive_tabling() {
        let output = run_src(
            r#"rel edge(Str, Str)
fact edge("a", "b")
fact edge("b", "c")
fact edge("c", "d")
rel path(A: Str, B: Str) {
  edge(A, B)
  or (path(A, M) and path(M, B))
}
table path/2
fn main() {
  solve path("a", ?who) | each (sol -> println(sol.who))
}"#,
        )
        .unwrap();
        assert_eq!(output, "b\nc\nd\n");
    }

    #[test]
    fn rejects_non_stratified_tables() {
        let error = run_src(
            r#"rel dom(Str)
fact dom("a")
rel p(X: Str) { dom(X) and not q(X) }
rel q(X: Str) { dom(X) and not p(X) }
table p/1
table q/1
fn main() { solve p(?x) | each (sol -> println(sol.x)) }"#,
        )
        .unwrap_err();
        assert!(error.message.contains("not stratified"), "{error:?}");
    }

    #[test]
    fn runs_logic_cut_not_and_is() {
        let output = run_src(
            "rel parent(Str, Str)\n\
             fact parent(\"Alice\", \"Bob\")\n\
             fact parent(\"Bob\", \"Carol\")\n\
             rel parent_num(Int)\n\
             fact parent_num(3)\n\
             rel first_child(Who: Str) { parent(Who, B) and ! }\n\
             rel doubled(X: Int, Y: Int) { parent_num(X) and Y is X * 2 }\n\
             rel no_zeds() { not parent(\"Zed\", \"Bob\") }\n\
             fn main() {\n\
             \x20 solve first_child(?who) | each (sol -> println(sol.who))\n\
             \x20 solve doubled(?x, ?y) | each (sol -> println(sol.x + sol.y))\n\
             \x20 solve no_zeds() | each (sol -> println(\"no zeds\"))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "Alice\n9\nno zeds\n");
    }

    #[test]
    fn runs_generic_impls_and_default_methods() {
        let output = run_src(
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
        )
        .unwrap();
        assert_eq!(output, "hi int\nlist\n");
    }

    #[test]
    fn runs_numeric_overloading() {
        let output = run_src(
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
        )
        .unwrap();
        assert_eq!(output, "3.5\n4\n2\n2\n42\n7.5\n6\n");
    }

    #[test]
    fn runs_stack_effect_pipeline() {
        let output = run_src(
            "fn sub(a: Int, b: Int) -> Int { a - b }\n\
             fn main() {\n\
             \x20 println(1 | 2 | add | 4 | mul)\n\
             \x20 println(10 | 3 | sub)\n\
             \x20 println(10 | sub(3))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "12\n7\n7\n");
    }

    #[test]
    fn runs_recursion_and_if() {
        let output = run_src(
            "fn factorial(n: Int) -> Int {\n\
             \x20 if n == 0 { 1 } else { n * factorial(n - 1) }\n\
             }\n\
             fn main() {\n\
             \x20 println(factorial(5))\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "120\n");
    }

    #[test]
    fn runs_match_and_guards() {
        let output = run_src(
            "fn classify(n: Int) -> Str {\n\
             \x20 match n {\n\
             \x20   0 => \"zero\"\n\
             \x20   x if x < 0 => \"negative\"\n\
             \x20   _ => \"positive\"\n\
             \x20 }\n\
             }\n\
             fn main() {\n\
             \x20 println(classify(0))\n\
             \x20 println(classify(-2))\n\
             \x20 println(classify(3))\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "zero\nnegative\npositive\n");
    }

    #[test]
    fn interpolates_hex() {
        let output = run_src(
            "fn main() {\n\
             \x20 let value = 255\n\
             \x20 println(\"value = {value:02x}\")\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "value = ff\n");
    }

    #[test]
    fn reads_records_and_fields() {
        let output = run_src(
            "fn main() {\n\
             \x20 let person = %{name: \"Ada\", age: 36}\n\
             \x20 println(person.name)\n\
             \x20 println(person.age)\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "Ada\n36\n");
    }

    #[test]
    fn mutates_locals() {
        let output = run_src(
            "fn main() {\n\
             \x20 let mut total = 0\n\
             \x20 total := total + 2\n\
             \x20 total := total + 3\n\
             \x20 println(total)\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "5\n");
    }

    #[test]
    fn passes_args() {
        let program = parse_source(
            "fn main(args: [Str]) {\n\
             \x20 println(args | len)\n\
             }",
        )
        .unwrap();
        let output = run(&program, &["a".into(), "b".into()]).unwrap();
        assert_eq!(output, "2\n");
    }

    #[test]
    fn runs_for_and_while() {
        let output = run_src(
            "fn main() {\n\
             \x20 let mut total = 0\n\
             \x20 for x in [1, 2, 3, 4] {\n\
             \x20   total := total + x\n\
             \x20 }\n\
             \x20 println(total)\n\
             \x20 let mut n = 2\n\
             \x20 while n > 0 {\n\
             \x20   println(n)\n\
             \x20   n := n - 1\n\
             \x20 }\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "10\n2\n1\n");
    }

    #[test]
    fn runs_break_and_continue() {
        let output = run_src(
            "fn main() {\n\
             \x20 for x in [1, 2, 3, 4] {\n\
             \x20   if x == 2 { continue }\n\
             \x20   if x == 4 { break }\n\
             \x20   println(x)\n\
             \x20 }\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "1\n3\n");
    }

    #[test]
    fn runs_adts_and_constructors() {
        let output = run_src(
            "type Shape = Circle(Int) | Rect(Int, Int)\n\
             fn area(shape: Shape) -> Int {\n\
             \x20 match shape {\n\
             \x20   Circle(r) => 3 * r * r\n\
             \x20   Rect(w, h) => w * h\n\
             \x20 }\n\
             }\n\
             fn main() {\n\
             \x20 println(area(Circle(2)))\n\
             \x20 println(area(Rect(3, 4)))\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "12\n12\n");
    }

    #[test]
    fn runs_nullary_constructors() {
        let output = run_src(
            "type Color = Red | Green\n\
             fn main() {\n\
             \x20 let color = Red\n\
             \x20 match color {\n\
             \x20   Red => println(\"red\")\n\
             \x20   Green => println(\"green\")\n\
             \x20 }\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "red\n");
    }

    #[test]
    fn question_propagates_result() {
        let output = run_src(
            "type Result[T, E] = Ok(T) | Err(E)\n\
             fn parse(n: Int) -> Result[Int, Str] {\n\
             \x20 if n < 0 { Err(\"negative\") } else { Ok(n) }\n\
             }\n\
             fn doubled(n: Int) -> Result[Int, Str] {\n\
             \x20 let x = parse(n)?\n\
             \x20 Ok(x * 2)\n\
             }\n\
             fn main() {\n\
             \x20 match doubled(5) {\n\
             \x20   Ok(value) => println(value)\n\
             \x20   Err(error) => println(\"error: {error}\")\n\
             \x20 }\n\
             \x20 match doubled(-1) {\n\
             \x20   Ok(value) => println(value)\n\
             \x20   Err(error) => println(\"error: {error}\")\n\
             \x20 }\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "10\nerror: negative\n");
    }

    #[test]
    fn question_propagates_option() {
        let output = run_src(
            "type Option[T] = None | Some(T)\n\
             fn find(xs: [Int], target: Int) -> Option[Int] {\n\
             \x20 for x in xs {\n\
             \x20   if x == target { return Some(x) }\n\
             \x20 }\n\
             \x20 None\n\
             }\n\
             fn main() {\n\
             \x20 match find([1, 2, 3], 2) {\n\
             \x20   Some(value) => println(value)\n\
             \x20   None => println(\"not found\")\n\
             \x20 }\n\
             \x20 match find([1, 2, 3], 9) {\n\
             \x20   Some(value) => println(value)\n\
             \x20   None => println(\"not found\")\n\
             \x20 }\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "2\nnot found\n");
    }

    #[test]
    fn question_on_builtin_result() {
        let output = run_src(
            "fn main() {\n\
             \x20 let value = Ok(7)?\n\
             \x20 println(value)\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "7\n");
    }

    #[test]
    fn question_returns_err_from_main() {
        let error = run_src(
            "fn main() {\n\
             \x20 let value = Err(\"bad\")?\n\
             \x20 println(value)\n\
             }",
        )
        .unwrap_err();
        assert!(error.message.contains("bad"), "{error:?}");
    }

    #[test]
    fn runs_borrow_example() {
        let output = run_src(
            "fn add_one(x: &Int) -> Int { *x + 1 }\n\
             fn main() {\n\
             \x20 let x = 41\n\
             \x20 let r = &x\n\
             \x20 println(add_one(r))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "42\n");
    }

    #[test]
    fn runs_borrow_splitting() {
        let output = run_src(
            "fn main() {\n\
             \x20 let mut point = %{x: 1, y: 2}\n\
             \x20 let x_ref = &mut point.x\n\
             \x20 let y_ref = &mut point.y\n\
             \x20 *x_ref := 10\n\
             \x20 *y_ref := 20\n\
             \x20 println(point.x)\n\
             \x20 println(point.y)\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "10\n20\n");
    }

    #[test]
    fn runs_nested_and_index_borrow_splitting() {
        let output = run_src(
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
        )
        .unwrap();
        assert_eq!(output, "Bob\n20\n");
    }

    #[test]
    fn runs_dynamic_index_and_string_references() {
        let output = run_src(
            "fn main() {\n\
             \x20 let mut xs = [1, 2, 3]\n\
             \x20 let i = 1\n\
             \x20 let r = &mut xs[i]\n\
             \x20 *r := 9\n\
             \x20 println(xs[1])\n\
             \x20 let text = \"abc\"\n\
             \x20 let c = &text[1]\n\
             \x20 println(*c)\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "9\nb\n");
    }

    #[test]
    fn runs_linear_consumed_before_break() {
        let output = run_src(
            "linear type Ticket = %{ id: u64 }\n\
             fn consume(ticket: Ticket) -> u64 { match ticket { %{id} => id } }\n\
             fn main() {\n\
             \x20 let t: Ticket = %{id: 7u64}\n\
             \x20 while true {\n\
             \x20   println(consume(t))\n\
             \x20   break\n\
             \x20 }\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "7\n");
    }

    #[test]
    fn runs_lambda_nll() {
        let output = run_src(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 let r = &x\n\
             \x20 let f = (n -> *r + n)\n\
             \x20 println(f(1))\n\
             \x20 x := 2\n\
             \x20 println(x)\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "2\n2\n");
    }

    #[test]
    fn runs_file_write_at_cursor() {
        let path = std::env::temp_dir().join(format!("pl_overwrite_{}.txt", std::process::id()));
        let path_string = path.to_string_lossy().replace('\\', "/");
        let source = format!(
            "fn main() {{\n\
             \x20 let file = create(\"{path_string}\")\n\
             \x20 write(&mut file, \"abc\")\n\
             \x20 seek(&mut file, 1)\n\
             \x20 write(&mut file, \"X\")\n\
             \x20 close(file)\n\
             \x20 let readback = open(\"{path_string}\")\n\
             \x20 println(read(&readback))\n\
             \x20 close(readback)\n\
             }}"
        );
        let output = run_src(&source).unwrap();
        assert_eq!(output, "aXc\n");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn runs_file_append_and_truncate() {
        let path = std::env::temp_dir().join(format!("pl_append_{}.txt", std::process::id()));
        let path_string = path.to_string_lossy().replace('\\', "/");
        let source = format!(
            "fn main() {{\n\
             \x20 let file = create(\"{path_string}\")\n\
             \x20 write(&mut file, \"head\")\n\
             \x20 seek(&mut file, 0)\n\
             \x20 append(&mut file, \"-tail\")\n\
             \x20 close(file)\n\
             \x20 let readback = open(\"{path_string}\")\n\
             \x20 println(read(&readback))\n\
             \x20 close(readback)\n\
             \x20 let file = open(\"{path_string}\")\n\
             \x20 truncate(&mut file)\n\
             \x20 close(file)\n\
             \x20 let readback = open(\"{path_string}\")\n\
             \x20 println(len(read(&readback)))\n\
             \x20 close(readback)\n\
             }}"
        );
        let output = run_src(&source).unwrap();
        assert_eq!(output, "head-tail\n0\n");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn runs_file_write() {
        let path = std::env::temp_dir().join(format!("pl_write_test_{}.txt", std::process::id()));
        let path_string = path.to_string_lossy().replace('\\', "/");
        let source = format!(
            "fn main() {{\n\
             \x20 let file = create(\"{path_string}\")\n\
             \x20 write(&mut file, \"hello\")\n\
             \x20 write(&mut file, \" world\")\n\
             \x20 close(file)\n\
             \x20 let readback = open(\"{path_string}\")\n\
             \x20 println(read(&readback))\n\
             \x20 close(readback)\n\
             }}"
        );
        let output = run_src(&source).unwrap();
        assert_eq!(output, "hello world\n");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn runs_file_api() {
        let path =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello.kn");
        let source = format!(
            "fn main() {{\n\
             \x20 let file = open(\"{}\")\n\
             \x20 let data = read(&file)\n\
             \x20 println(len(data) > 0)\n\
             \x20 close(file)\n\
             }}",
            path.display()
        );
        let output = run_src(&source).unwrap();
        assert_eq!(output, "true\n");
    }

    #[test]
    fn runs_returned_reference() {
        let output = run_src(
            "fn identity_ref(x: &Int) -> &Int { x }\n\
             fn main() {\n\
             \x20 let x = 41\n\
             \x20 let r = identity_ref(&x)\n\
             \x20 println(*r)\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "41\n");
    }

    #[test]
    fn runs_mutation_through_mut_ref() {
        let output = run_src(
            "fn main() {\n\
             \x20 let mut x = 1\n\
             \x20 {\n\
             \x20   let r = &mut x\n\
             \x20   *r := 42\n\
             \x20 }\n\
             \x20 println(x)\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "42\n");
    }

    #[test]
    fn runs_linear_record_example() {
        let output = run_src(
            "linear type Ticket = %{ id: u64 }\n\
             fn consume(ticket: Ticket) -> u64 { match ticket { %{id} => id } }\n\
             fn main() {\n\
             \x20 let ticket: Ticket = %{id: 7u64}\n\
             \x20 println(consume(ticket))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "7\n");
    }

    #[test]
    fn runs_linear_example() {
        let output = run_src(
            "linear type Token = Token(u64)\n\
             fn consume(token: Token) -> u64 { match token { Token(id) => id } }\n\
             fn main() {\n\
             \x20 let token = Token(7u64)\n\
             \x20 println(consume(token))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "7\n");
    }

    #[test]
    fn runs_user_traits() {
        let output = run_src(
            "trait Pretty[T] { fn pretty(x: T) -> Str }\n\
             impl Pretty[Int] { fn pretty(x: Int) -> Str { \"int\" } }\n\
             impl Pretty[Str] { fn pretty(x: Str) -> Str { \"str\" } }\n\
             type Color = Red | Green\n\
             trait Describe[T] { fn describe(x: T) -> Str }\n\
             impl Describe[Color] {\n\
             \x20 fn describe(color: Color) -> Str {\n\
             \x20   match color { Red => \"red\", Green => \"green\" }\n\
             \x20 }\n\
             }\n\
             fn render[T: Pretty](value: T) -> Str { pretty(value) }\n\
             fn main() {\n\
             \x20 println(render(42))\n\
             \x20 println(render(\"hi\"))\n\
             \x20 println(describe(Red))\n\
             \x20 }",
        )
        .unwrap();
        assert_eq!(output, "int\nstr\nred\n");
    }

    #[test]
    fn runs_generic_functions() {
        let output = run_src(
            "fn identity[T](x: T) -> T { x }\n\
             fn max_of[T: Ord](a: T, b: T) -> T {\n\
             \x20 if compare(a, b) > 0 { a } else { b }\n\
             }\n\
             fn double[T: Add](x: T) -> T { add(x, x) }\n\
             fn main() {\n\
             \x20 println(identity(42))\n\
             \x20 println(max_of(3, 7))\n\
             \x20 println(double(\"ab\"))\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "42\n7\nabab\n");
    }

    #[test]
    fn list_pattern_rest() {
        let output = run_src(
            "fn main() {\n\
             \x20 let xs = [1, 2, 3]\n\
             \x20 match xs {\n\
             \x20   [h, ..t] => {\n\
             \x20     let rest_sum = t | sum\n\
             \x20     println(\"{h} + {rest_sum}\")\n\
             \x20   }\n\
             \x20   _ => println(\"empty\")\n\
             \x20 }\n\
             }",
        )
        .unwrap();
        assert_eq!(output, "1 + 5\n");
    }

    // ------------------------------------------------------------------
    // Runtime hardening (see "Runtime hardening follow-up" in
    // docs/limitations-audit.md). Every test below fails on the old runtime by
    // hanging, aborting or reporting a runtime error.
    // ------------------------------------------------------------------

    #[test]
    fn recv_returns_when_the_task_is_cancelled() {
        // `recv` blocked on `Receiver::recv` under the channel mutex, so the
        // cancelled task never left the call and `cancel` joined it forever.
        let limit = Duration::from_secs(5);
        let outcome = run_src_within(
            r#"fn main() {
  let ch = chan()
  let worker = spawn { recv(ch) }
  sleep(50)
  cancel(worker)
  println("cancelled")
}"#,
            limit,
        );
        assert_eq!(expect_finished(outcome, limit), "cancelled\n");
    }

    #[test]
    fn concurrent_receivers_are_not_behind_one_lock() {
        // The second receiver used to queue on the mutex held by the first —
        // forever, because the first never woke up.
        let limit = Duration::from_secs(5);
        let outcome = run_src_within(
            r#"fn main() {
  let ch = chan()
  let first = spawn { recv(ch) }
  let second = spawn { recv(ch) }
  sleep(50)
  cancel(first)
  cancel(second)
  println("both cancelled")
}"#,
            limit,
        );
        assert_eq!(expect_finished(outcome, limit), "both cancelled\n");
    }

    #[test]
    fn await_returns_when_the_waiting_task_is_cancelled() {
        // `await` blocked in `JoinHandle::join` with no cancellation check, so a
        // cancelled waiter kept waiting forever.
        let limit = Duration::from_secs(6);
        let outcome = run_src_within(
            r#"fn main() {
  let listener = tcp_listen("127.0.0.1:0")
  let stalled = spawn { tcp_accept(listener) }
  let waiter = spawn {
    let accepted = await stalled
    accepted
  }
  sleep(50)
  cancel(waiter)
  println("cancelled")
  cancel(stalled)
  tcp_close(listener)
}"#,
            limit,
        );
        assert_eq!(expect_finished(outcome, limit), "cancelled\n");
    }

    #[test]
    fn mutex_update_reentry_reports_an_error() {
        // `mutex_update` holds the guard across the callback, which is what keeps
        // the counter atomic. A callback that touches the same mutex used to
        // deadlock on the non-reentrant lock.
        let limit = Duration::from_secs(5);
        let outcome = run_src_within(
            r#"fn main() {
  let m: Mutex[Int] = mutex(0)
  mutex_update(m, (x -> mutex_get(m) + x))
  println("unreachable")
}"#,
            limit,
        );
        let message = expect_failed(outcome, limit);
        assert!(message.contains("already locked"), "{message}");
    }

    #[test]
    fn tcp_read_releases_the_stream_lock_while_waiting() {
        // `tcp_read` used to wait for readiness while holding the stream mutex, so
        // any other operation on that socket — even `tcp_stream_nonblocking` —
        // waited for an unrelated packet.
        let port = free_port();
        let source = format!(
            r#"fn main() {{
  let listener = tcp_listen("127.0.0.1:{port}")
  let stream = tcp_accept(listener)
  let reader = spawn {{ tcp_read(stream) }}
  sleep(100)
  tcp_stream_nonblocking(stream, true)
  println("lock is free")
  cancel(reader)
  tcp_close(stream)
  tcp_close(listener)
}}"#
        );
        let client = std::thread::spawn(move || {
            let stream = connect_with_retry(port);
            std::thread::sleep(Duration::from_millis(600));
            let _ = stream.shutdown(std::net::Shutdown::Both);
        });
        let limit = Duration::from_secs(6);
        let output = expect_finished(run_src_within(&source, limit), limit);
        client.join().expect("client thread");
        assert_eq!(output, "lock is free\n");
    }

    #[test]
    fn two_tasks_accept_from_the_same_listener() {
        // The reactor was shared by all tasks, so registering the same listening
        // socket twice failed with EEXIST and the second `tcp_accept` died.
        let port = free_port();
        let source = format!(
            r#"fn main() {{
  let listener = tcp_listen("127.0.0.1:{port}")
  let first = spawn {{ tcp_accept(listener) }}
  let second = spawn {{ tcp_accept(listener) }}
  let one = await first
  let two = await second
  println("accepted two")
  tcp_close(one)
  tcp_close(two)
  tcp_close(listener)
}}"#
        );
        let client = std::thread::spawn(move || {
            let one = connect_with_retry(port);
            let two = connect_with_retry(port);
            std::thread::sleep(Duration::from_millis(200));
            drop(one);
            drop(two);
        });
        let limit = Duration::from_secs(6);
        let output = expect_finished(run_src_within(&source, limit), limit);
        client.join().expect("client thread");
        assert_eq!(output, "accepted two\n");
    }

    #[test]
    fn range_refuses_oversized_lists() {
        // 2_000_000 elements are ~48 MB in the old runtime: it built the list
        // instead of reporting an error.
        let limit = Duration::from_secs(5);
        let outcome = run_src_within("fn main() {\n  println(len(range(0, 2000000)))\n}", limit);
        let message = expect_failed(outcome, limit);
        assert!(message.contains("limit"), "{message}");
    }

    #[test]
    fn read_file_refuses_oversized_files() {
        let path = std::env::temp_dir().join(format!(
            "pl_big_read_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        // Sparse: the ceiling is checked from the metadata, not by reading.
        let file = fs::File::create(&path).expect("create");
        file.set_len(MAX_FILE_BYTES + 1).expect("set len");
        drop(file);
        let source = format!(
            r#"fn main() {{
  println(len(read_file("{path}")))
}}"#,
            path = path.display()
        );
        let limit = Duration::from_secs(10);
        let message = expect_failed(run_src_within(&source, limit), limit);
        let _ = fs::remove_file(&path);
        assert!(message.contains("limit"), "{message}");
    }

    #[test]
    fn os_raise_refuses_signals_it_cannot_catch() {
        // `os_raise(9)` used to take down the whole process — in tests, the runner.
        let limit = Duration::from_secs(5);
        let outcome = run_src_within("fn main() {\n  os_raise(9)\n}", limit);
        let message = expect_failed(outcome, limit);
        assert!(message.contains("refuses signal 9"), "{message}");
    }

    #[test]
    fn mutex_wait_is_interrupted_by_cancellation() {
        // Taking a contended mutex blocked in `Mutex::lock`, which has no way to
        // notice cancellation: the waiting task could never be cancelled.
        let limit = Duration::from_secs(5);
        let outcome = run_src_within(
            r#"fn slow_identity(x: Int) -> Int {
  sleep(100000)
  x
}
fn main() {
  let m: Mutex[Int] = mutex(0)
  let holder = spawn { mutex_update(m, (x -> slow_identity(x))) }
  sleep(100)
  let waiter = spawn { mutex_get(m) }
  sleep(100)
  cancel(waiter)
  println("waiter cancelled")
  cancel(holder)
}"#,
            limit,
        );
        assert_eq!(expect_finished(outcome, limit), "waiter cancelled\n");
    }

    #[test]
    fn read_limited_refuses_oversized_input() {
        // The same helper backs `read_stdin_bytes`.
        let error = read_limited(&b"abcdef"[..], 4, "test").expect_err("must refuse");
        assert!(error.message.contains("4 byte limit"), "{error:?}");
        assert_eq!(
            read_limited(&b"abcd"[..], 4, "test").expect("exactly at the limit"),
            b"abcd"
        );
        assert_eq!(read_limited(&b""[..], 0, "test").expect("empty"), b"");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn elf_parser_rejects_corrupted_headers() {
        // Every offset comes from the file, so a corrupted header must be an
        // error — not a slice out of bounds or an arithmetic panic.
        //
        // The mutations run in place on one copy: the test binary is tens of
        // megabytes, and holding a variant per byte would cost gigabytes.
        let data = std::fs::read(std::env::current_exe().expect("current exe")).expect("read exe");
        elf_section_info(&data, ".text", "test").expect("real ELF has .text");

        let _ = elf_section_info(&[], ".text", "test");
        let _ = elf_section_info(b"not an elf", ".text", "test");

        let mut corrupt = data.clone();
        for offset in 0..64 {
            let original = corrupt[offset];
            for value in [0x00u8, 0xff] {
                corrupt[offset] = value;
                let _ = elf_section_info(&corrupt, ".text", "test");
            }
            corrupt[offset] = original;
        }
        for length in [64usize, 65, 128, 512, data.len() / 2] {
            let _ = elf_section_info(&data[..length], ".text", "test");
        }
    }
}
