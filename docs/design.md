# Skein — language design

**Version:** 0.76 (draft)
**Status:** fundamental decisions are fixed; open questions are in §12
**Name:** Skein

---

## 0. Overview

Skein is a native general-purpose language for CLI utilities, compilers/parsers,
safe binary patching, and automation. It combines a concatenative
computation model with pipeline syntax, static stack effects,
linear types, Rust-style borrowing, and a full logic
subsystem.

The compiler is in Rust, the backend is Cranelift. Target platforms are Linux
x86-64 and ARM64. The runtime does not use libc: only system calls,
static ELF, no dynamic dependencies.

```text
fn main(args: [Str]) -> Result[(), Error] {
  let path = args.require(1)?
  let data = fs::read(path)?

  let crc = data
    | chunks(4)
    | map \le_u32
    | fold(0, \xor)

  println("crc = {crc:08x}")
  Ok(())
}
```

### Decisions fixed by the interview

| Question | Decision |
|---|---|
| Type | General-purpose programming language |
| Relationship to Flint | Entirely own runtime |
| Paradigms | Concatenative, vector, imperative, logic |
| Syntax | Pipelines; own; ASCII + Unicode aliases |
| Implementation | Rust |
| Types | Static inference; linear types; stack effects |
| Memory | Borrowing (Rust model), no GC |
| Execution | Native compilation via Cranelift |
| Linking | Own minimal ELF linker |
| Platforms | Linux x86-64 + ARM64 |
| Logic | A+ hybrid: Prolog terms, DFS, cut, optional tabling |
| Logic boundary | Pure terms only; I/O and linear resources outside |
| Errors | `Result[T, E]` + `?`; panic only for bugs |
| Traits | Built-in + user-defined `trait`/`impl` (one parameter, concrete impl) |
| Records | Structural |
| FFI | System calls only, no C ABI |
| Concurrency | Async + multicore, work-stealing |
| Threads | Explicit `Send`/`Sync`, `Mutex` + channels + `Shared` |
| `unsafe` | Absent from the user language |
| First step | Design doc, then compiler skeleton |

---

## 1. Goals and non-goals

### Goals

1. Write CLI utilities, parsers, compilers, and binary patchers without pain.
2. Native performance without GC and without libc. (This is about the *generated*
   binaries: they talk to the kernel through syscall stubs. The toolchain itself —
   `pl-interp` — links libc for epoll/eventfd/`accept4` and uses `unsafe` there.)
3. Static safety: types, linearity, borrowing, no
   `unsafe` in user code.
4. Logic is a full language subsystem, not a bolt-on library.
5. Readable pipeline syntax that does not break concatenative semantics.
6. Predictable builds: one static ELF, zero runtime dependencies.
7. Good diagnostics and tooling from day one.

### Non-goals for v1

- C FFI and dynamic libraries.
- User-defined lock-free structures and raw atomics (stdlib only).
- Compiler self-hosting.
- Package registry and package manager.
- LSP and IDE integration.
- Dependent types.
- A full macro system.
- JIT (the REPL runs on the interpreter).

---

## 2. Principles

1. **One core, two registers.**
   The terse register — tacit stack expressions, sections, operators.
   The verbose register — named locals, declarations, types, modules.
   Both elaborate into one core IR.

2. **Pipeline = concatenation.**
   `a | f | g` is `a f g` with visual boundaries of stack effects.
   A pipeline is not separate semantics.

3. **Types before code.**
   First infer stack effects and types, then linearity and borrowing,
   and only then code generation.

4. **Safety by default.**
   The user does not write `unsafe`. Low-level operations (mmap, syscalls,
   pointers) are encapsulated in the trusted runtime and stdlib.

5. **Logic is pure.**
   Relations work only with immutable terms. I/O, mutable
   state, and linear resources are only outside, through `solve`/`query`.

6. **No hidden machinery.**
   No GC, no hidden allocations in hot paths, no exceptions,
   no dynamic linking. Everything that costs money is visible in the type or the code.

7. **Errors are part of the type.**
   Expected errors are returned via `Result`; panic means a bug
   and terminates the process.

8. **Tooling from day one.**
   The formatter, test runner, and REPL are designed together with the language, not after.

---

## 3. Computational model

### 3.1 Pipeline and stack

```text
a | f | g          ≡   a f g
x | add(1)         ≡   x 1 add
xs | map (2 *)     ≡   xs [x -> x * 2] map
```

- A value in a pipeline already lies on the stack.
- Explicit call arguments are pushed left to right on top of it.
- A word is a function with a stack effect.
- `|` is a syntactic boundary; the compiler checks that the effect
  of the previous stage is compatible with the input of the next.

Stack effects are written with a row variable:

```text
sum   : (..a [Int] -- ..a Int)
map   : (..a [T] (T -> U) -- ..a [U])
where : (..a [T] (T -> Bool) -- ..a [T])
add   : (..a Int Int -- ..a Int)
```

`..a` is the “stack remainder”, polymorphic over the row. This enables
composing words without knowing the full context.

### 3.2 Two registers

Terse register:

```text
xs | where \odd | map (2 *) | sum
```

Verbose register:

```text
fn total(xs: [Int]) -> Int {
  xs
    | where \odd
    | map (x -> x * 2)
    | sum
}
```

Inside the function, `xs` is a named local. The compiler elaborates it
into a stack slot; in core IR both examples look the same.

Rules:

- `\word` — a function as a value (not a call).
- `(2 *)` — a section, sugar for `(x -> x * 2)`.
- `(+)` — an operator as a function.
- A bare word in command position is a call; in argument position
  a `\word` or lambda is required. This removes ambiguity.

### 3.3 Calling convention

```text
f(a, b)       → push a; push b; call f
f()           → call f
x | f(a)      → push x; push a; call f
x | f         → push x; call f
```

The result of a word replaces the consumed values on the stack. For multiple
results, a tuple or several words in a row are used.

---

## 4. Syntax

### 4.1 Lexical structure

- Comments: `# ...` to end of line; block `#- ... -#` (nested).
- Identifiers: `[a-z][a-z0-9_]*`; types: `[A-Z][A-Za-z0-9_]*`.
- Modules: `foo::bar`, files — `src/foo.kn`.
- Spaces and newlines are significant only as separators.
- Semicolons are not needed; expressions are separated by newlines
  or `;` within a single line.

### 4.2 Literals

```text
42               # Int (i64)
42u8             # u8
42i32            # i32
0xFF             # hex
0b1010           # binary
1_000_000        # underscores
1.5              # Float (f64)
1.5f64           # explicit f64
1e9              # Float
true / false
'λ'              # Char (Unicode scalar)
"hello"          # Str (UTF-8)
b"\x7fELF"       # Bytes
[1, 2, 3]        # List
%{name: "x"}     # record (structural)
(a, b)           # tuple
()               # unit
```

String interpolation: `"crc = {crc:08x}"`; literal `{` and `}` — `{{`, `}}`.

`Str` is always valid UTF-8. Indexing is byte-based (`s.byte(i)`), iteration
is over `Char` (`s.chars()`); grapheme clusters will come later. For raw data
there is a separate `Bytes`.

### 4.3 Functions, local names, control flow

```text
fn add(x: Int, y: Int) -> Int {
  x + y
}

fn identity[T](x: T) -> T { x }

fn max_of[T: Ord](a: T, b: T) -> T {
  if compare(a, b) > 0 { a } else { b }
}

fn main() {
  let xs = [1, 2, 3]
  let mut total = 0
  for x in xs {
    total := total + x
  }
  println("{total}")
}
```

- `let` — immutable binding, `let mut` — mutable.
- `let x: Type = ...` — explicit annotation (required for linear records).
- `:=` — assignment; `==` — equality; `=` — only in `let` and patterns.
- `if cond { ... } else { ... }` — an expression.
- `while cond { ... }`, `for x in xs { ... }`.
- `return expr`, `break`, `continue`.
- `match expr { pattern => expr, ... }`.
- Patterns: literals, `_`, `[]`, `[h, ..t]`, `%{name, age}`, `Type(x)`,
  `A | B`, guard `pattern if cond`.
- `expr?` — propagation of `Result`/`Option`.
- `&expr` / `&mut expr` — borrowing; `*expr` — dereference.
- Reference types: `&T`, `&mut T`, `&'a T`, `&'a mut T`.
- Lifetimes are declared in the signature: `fn id['a](x: &'a Int) -> &'a Int`.
- `linear type` — a value must be consumed exactly once.

```text
fn classify(n: Int) -> Str {
  match n {
    0 => "zero"
    x if x < 0 => "negative"
    _ => "positive"
  }
}
```

### 4.4 Types

```text
type Option[T] = None | Some(T)
type Result[T, E] = Ok(T) | Err(E)

type Header = %{
  magic: u32,
  version: u16,
  entry: u64,
}

type Expr =
  Num(Int)
  | Add(Expr, Expr)
  | Sub(Expr, Expr)
```

- ADTs are nominal, with parameters.
- Constructors are capitalized (`Some`, `Ok`, `Red`);
  a nullary constructor in a pattern is just `None` or `Red`, without parentheses.
- Records are structural; literals `%{...}`.
- Open records: `%{name: Str, ..R}`; the row variable `R` is declared
  in the type parameter list and allows passing records with extra fields.
- Aliases: `type Name = ...`.
- Generics: `[T]`.
- Built-in traits: `Eq`, `Ord`, `Show`, `Add`, `Sub`, `Mul`, `Div`,
  `Index`, `Iter`, `Send`, `Sync`.
- User-defined `trait`/`impl`: one type parameter, concrete impls,
  unique method names; method calls are by name, dispatch
  is dynamic by runtime type.
- `Send`/`Sync` are **explicit** marker traits: a type does not become
  thread-safe automatically. The `@send` / `@sync` annotation above a type
  declaration enables field checking and generates a marker implementation; attributes
  can be combined. The compiler checks the structure, `unsafe` is not needed.

```text
@send
type Job = %{ id: u64, payload: Bytes }

@send @sync
type Config = %{ name: Str }
```

- Bounds in signatures are still written as `T: Send` / `T: Sync`.
- Bounds: `fn contains[T: Eq](xs: [T], x: T) -> Bool`.
- Generic functions: `fn identity[T](x: T) -> T`, `fn max_of[T: Ord](a: T, b: T) -> T`.
- Bounds can be built-in or user-defined traits;
  calls such as `compare`, `add`, `eq`, `show`, `pretty` are checked
  by the bound solver and the presence of an `impl`.

```text
trait Pretty[T] {
  fn pretty(x: T) -> Str
}

impl Pretty[Int] {
  fn pretty(x: Int) -> Str { "int:{x}" }
}

fn render[T: Pretty](x: T) -> Str { pretty(x) }
```
- Numbers: `i8/i16/i32/i64`, `u8/u16/u32/u64`, `Int = i64`, `Float = f64`.
  Width is set by a suffix (`42u8`, `1.5f64`) or by context; by default
  `i64`/`f64`.
- `Bool`, `Char`, `Str`, `Bytes`, `List[T]`, `Map[K, V]`, `Option[T]`,
  `Result[T, E]`, `Task[T]`, `Mutex[T]`, `RwLock[T]`, `Chan[T]`, `Shared[T]`.

### 4.5 Linearity

By default, types are **affine**: a value may go unused, and the compiler
inserts `Drop`. A type can be marked **linear**:

```text
linear type Transaction = ...

fn commit(t: Transaction) -> Result[(), Error] { ... }
fn abort(t: Transaction) -> Result[(), Error] { ... }
```

For a linear value, the compiler requires exactly one consumption:
it cannot be forgotten, copied, or used twice.
`File` is affine by default (auto-close in `Drop`); `MappedFile`
with deferred flush is linear.

### 4.6 Logic

```text
rel parent(Str, Str)

fact parent("Alice", "Bob")
fact parent("Bob", "Carol")

rel ancestor(A: Str, B: Str) {
  parent(A, B)
  or (parent(A, M) and ancestor(M, B))
}

table ancestor/2

fn main() {
  solve ancestor("Alice", ?who)
    | each (sol -> println(sol.who))
}
```

- `rel` — relation declaration; parameters are typed.
- `fact` — a fact; `rel { ... }` — clauses.
- `and`, `or`, `not`, `!` (cut).
- `?name` — logic variable; in a solution it is a record field.
- `solve goal` returns `Stream[Solution]`; `Solution` is typed:
  for `?who: Str` the field is `who: Str`.
- `table rel/arity` enables SLG tabling.
- `query goal` — sugar for a tabled query.
- Relations are pure: no I/O, mutations, or linear values.

### 4.7 Async

```text
async fn fetch(url: Str) -> Result[Bytes, Error] {
  let conn = net::connect(url)?
  let data = await conn.read_all()?
  Ok(data)
}

fn main() -> Result[(), Error] {
  let t = spawn {
    sleep(1s)
    println("tick")
  }
  await t
  Ok(())
}
```

- `async fn` returns `Task[T]`.
- `spawn { ... }` creates a task; the closure and result must be
  `Send + 'static` (bounds are checked explicitly).
- `await task` — suspension until the result; the task can migrate
  between workers.
- Work-stealing executor: N workers (auto by CPU or `--threads N`),
  a separate epoll reactor and timers.
- Holding a borrow across `await` is forbidden (v1).
- For shared state — `Mutex[T]`, `RwLock[T]`, `Chan[T]`, `Shared[T]`;
  raw atomics remain inside stdlib.
- Blocking syscalls in async tasks are forbidden; only the async API.
- `select` — later.

### 4.8 Modules

```text
mod elf {
  pub fn header(bytes: &Bytes) -> Result[Header, Error] { ... }
}

use elf::header
```

- `mod` — nested module; files are modules by path.
- `pub` — export.
- Manifest `skein.skn`.
- Package manager — later; local path dependencies — in v1.

### 4.9 Grammar (sketch)

```ebnf
program     = item*
item        = attribute* (fn_decl | type_decl | trait_decl | impl_decl
            | rel_decl | fact_decl | mod_decl | use_decl)
attribute   = "@" ident

trait_decl  = "trait" ident type_params? "{" trait_method* "}"
trait_method= "fn" ident "(" params? ")" ("->" type)?
impl_decl   = "impl" ident "[" type_args "]" "{" fn_decl* "}"

fn_decl     = "pub"? "async"? "fn" ident type_params? "(" params? ")"
              ("->" type)? block
type_params = "[" type_or_lifetime ("," type_or_lifetime)* "]"
type_or_lifetime = type_param | lifetime
lifetime    = "'" ident
type_param  = ident (":" ident ("+" ident)*)?
params      = param ("," param)*
param       = ident ":" type
block       = "{" stmt* "}"

stmt        = let_stmt | assign_stmt | expr | if_expr
            | while_stmt | for_stmt | return_stmt
let_stmt    = "let" "mut"? ident (":" type)? "=" expr
assign_stmt = ident ":=" expr
while_stmt  = "while" expr block
for_stmt    = "for" ident "in" expr block
return_stmt = "return" expr?

expr        = pipeline
pipeline    = infix ("|" infix)*
infix       = unary (binop unary)*
unary       = ("-" | "not" | "await" | "*") unary
            | "&" "mut"? unary | "spawn" block | postfix
postfix     = primary ("?" | "." ident | "(" args? ")" | "[" expr "]")*
primary     = literal | ident | "\\" ident | "(" expr ")"
            | "[" list "]" | "%{" record "}" | "{" block "}"
            | "match" expr "{" arms "}" | "if" expr block ("else" block)?

type_decl   = "linear"? "type" ident ("[" type_params "]")? "=" type
type        = ident ("[" type_args "]")?
            | "&" lifetime? "mut"? type
            | "[" type "]" | "%{" fields ("," ".." ident?)? "}"
            | type "|" type
```

The grammar is a guide, not a final specification.

---

## 5. Semantics

### 5.1 Evaluation

- Evaluation order is left to right, top to bottom.
- The stack is the main carrier of intermediate values.
- Local names are sugar over stack slots; the compiler decides what
  remains on the stack and what goes into registers/memory.
- Functions are words; recursion is allowed; tail calls are optimized
  (TCO) in v1.
- Closures are explicit lambdas; capture by value or by reference
  (by reference — with lifetime checking).

### 5.2 Type inference

Pass pipeline:

1. Desugar: pipelines, sections, `for`, `?`, string interpolation.
2. Name resolution.
3. Inference of stack effects and HM types; row polymorphism for the stack.
4. Trait and generic resolution.
5. Explicit `Send`/`Sync` checking: field structure, `spawn` bounds.
6. Linearity checking.
7. Borrow checking.
8. Drop elaboration.
9. Monomorphization.
10. Lowering to core IR.
11. Code generation.

Details:

- Named functions get their stack effect from the signature.
- Tacit words are inferred; errors show the expected and actual
  effect.
- Polymorphism is let-polymorphism + monomorphization.
- Operator overloading is only for built-in types through built-in
  traits; user `impl`s do not overload `+`/`==`.
- Cyclic type dependencies are allowed through ADT/Box.
- **M2a implemented:** HM inference, ADTs/records/aliases, polymorphic builtins,
  numeric suffixes, `skn check`. Pipelines are typed value-threaded:
  the value is supplied as the first argument of the next stage.
- **M2b implemented:** generic functions with explicit type parameters,
  built-in trait bounds (`Eq`, `Ord`, `Show`, `Add`, ...), rigid
  type vars and a bound solver; methods `eq`, `compare`, `add`, `show`.
- **M2c implemented:** row-polymorphic open records
  (`%{name: Str, ..R}`), exhaustiveness checking of `match` for Bool,
  ADTs, and lists.
- **M2d implemented:** user-defined `trait`/`impl` (one parameter,
  concrete impl), trait bounds, dynamic method dispatch.
- **M2e implemented:** row-polymorphic stack effects of pipelines
  (values accumulate on the stack, `..a` is preserved), generic `impl`
  with bounds, default trait methods, overloading of
  `sum`/`abs`/`int`/`float` via built-in `Num`/`Sum`/`ToInt`/`ToFloat`.
  Module visibility `mod`/`use` was moved to polish.

### 5.3 Linearity and borrowing

v1 rules:

1. `&T` is a shared reference, `&mut T` is an exclusive reference.
2. Lifetimes are inferred; explicit `'a` is optional, for complex cases.
3. A reference to a local value cannot be returned.
4. A reference cannot be stored in an object that lives longer than the borrow.
5. A borrow cannot be held across `await`.
6. No self-referential structures.
7. A linear value can be borrowed; borrowing it does not consume it.
8. `&mut` cannot coexist with other references to the same object.
9. No `unsafe`; all low-level operations go through a safe API.
10. Affine values are dropped automatically; linear ones must be
    consumed explicitly.

v1 simplifications (compared to Rust):

- No full NLL: lexical scopes + basic inference.
- No borrow splitting over struct fields (can be added later).
- No `Pin`; async tasks own their state.

**M3a implemented:** move semantics for non-Copy, use-after-move,
shared/mut borrows with lexical release, prohibition of
conflicting borrows, `&T`/`&mut T`/`*`, linear ADT with exactly-one-consumption
checking, prohibition of returning references.

**M3b implemented:** move-state merge across `if`/`match`, write through
`&mut` and `*r := ...`, linear records/aliases via the annotation
`let x: Ticket = ...`, conservative loop checking.

**M3c implemented:** returning references from ref parameters with implicit
lifetime elision; returning a reference to a local value is forbidden.

**M3d implemented:** explicit `'a` for checking reference returns, NLL-lite
for temporary borrows, linear `File` API (`open`/`read`/`close`).

**M3e implemented:** NLL for stored direct references (release after last
use), `create`/`write`/`close` for linear File,
writing contents to disk.

**M3f implemented:** borrow splitting over top-level fields,
NLL release for stored field references, `read_line`/`read_bytes`/`seek`.

**M3g implemented:** NLL release at last use in loops, reference
copies and stored lambdas; nested borrow splitting over
fields and literal indices; write at the current file position.

**M3h implemented:** dynamic indices in borrow splitting, references to
string characters (read-only), checking linear leaks on `return`,
consuming linear in `while true { ...; break }`, file modes
`append`/`truncate` and overwriting at the current position.

The v1 borrow checker is complete. Remaining are optional polish
(complex control flow, closures with linear values, dynamic indices without a
conservative conflict) and the transition to native code.

### 5.4 Logic

- Terms: atoms, numbers, strings, lists, records, variables.
- Unification with occurs check (unlike classic Prolog).
- Search: DFS, chronological backtracking, trail.
- Cut `!` prunes choicepoints in the current clause.
- Negation as failure `not goal`; requires ground arguments in v1.
- Arithmetic: `is` and pure functions; a non-ground expression is an error.
- Clause indexing by first argument.
- Tabling: SLG resolution, answer tables; enabled by `table`.
- Types: relations are typed; `solve` returns a typed solution
  record.
- Purity: I/O, mutations, and linear values are forbidden inside relations.
- v1 implementation: relations are compiled into clauses for the runtime engine
  (not into machine code); calls from native code go through the runtime API.
  Later — native compilation of hot relations.
- **M5 implemented:** `rel`/`fact`/`table`, `solve`, unification with
  occurs check, DFS, cut, `not` with ground-check, `is`, clause indexing
  by first argument, typed solutions (`Solution` records),
  naive tabling of answer tables + fixpoint (`ancestor`, grammar).
- Limitation: tabling uses SCC-level suspension/restraint
  rather than full top-down per-call SLG; `query` sugar and module
  visibility are polish.

### 5.5 Errors

- `Result[T, E]` for expected errors; `Option[T]` for absence of a value.
- `?` unwraps `Ok`/`Some`, otherwise returns `Err`/`None`.
- `panic(msg)` writes to stderr and terminates the process with code 101.
- No stack unwinding and no `catch`.
- `assert(cond, msg)` — a panic when the condition is false.
- `From[E, F]` — a built-in trait for error conversion in `?`.
- `main` can return `Result[(), Error]`; the runtime prints the error
  and sets the exit code.

### 5.6 Async and threads

- `Task[T]` is a stackless state machine; `await` consumes the handle.
- `spawn` creates a task; the closure and result must be
  `Send + 'static`.
- Work-stealing executor: each worker has its own deque and there is a global
  injector queue; tasks migrate between cores at `await` points.
- `Send`/`Sync` are explicit marker traits. A type does not become `Send`
  automatically: `impl Send for T` is allowed only if all fields are `Send`;
  `impl Sync` — if all fields are `Sync`. The compiler checks the structure.
- `Task[T]: Send` if `T: Send`; `spawn` requires `F: Send + 'static`.
- `Mutex[T]: Sync` if `T: Send`; the guard is not `Send` and cannot
  cross `await`. `RwLock[T]` — likewise. `Chan[T]: Send + Sync`
  if `T: Send`. `Shared[T]` is an atomic refcount for immutable data,
  `Send + Sync` when `T: Send + Sync`.
- Reactor: a separate I/O thread with epoll; ready tasks are sent to the
  injector queue. Timers — the reactor's timer wheel.
- Blocking syscalls in async tasks are forbidden; blocking pool — later.
- Borrows across `await` are forbidden: the task state owns the data.
- Task cancellation and `select` — later.
- A panic in any task terminates the process (`exit_group`).
- **M6 implemented in the interpreter:** `spawn`/`await`, `async fn`
  (`Task[T]`), work-stealing pool (per-worker deque + steal) +
  `--threads N`, `sleep(ms)`, linear `Task`, `Chan[T]`,
  `Mutex`/`RwLock`/`Shared` (get/set/update without guard objects) and
  a blocking TCP API (`tcp_listen`/`tcp_accept`/`tcp_read_line`/...).
  Limitations: tasks are OS-thread jobs, migration is not inside await;
  no epoll/nonblocking, task cancellation, or native async.

---

## 6. Runtime and ABI

### 6.1 Binary

- Static ELF, no libc, no dynamic linker.
- M4b.2e: `_start` passes argc/argv to `__pl_entry`, which builds
  `[Str]` via `pl_args_list` and calls `main`; `panic` writes to stderr
  and does `exit(101)`. envp/auxv are passed as of M10f.9.
- Cranelift code generation → object file → **own minimal ELF
  linker** → static ELF. System `ld` is not used.
- M4a: one RWX `PT_LOAD`; M4b.1 separates RX code and RW data.
- M4b.2a: runtime globals and bump heap (16 MiB) — a separate RW `PT_LOAD`
  at the fixed address `0x01000000`.
  Section headers — M4c.
- v1 linker scope: our own object files, internal symbols,
  basic x86-64 relocations (`PC32`, `PLT32`, `64`, `32S`) and ARM64
  (`CALL26`, `JUMP26`, `ADR_PREL_PG_HI21`, `ADD_ABS_LO12_NC`,
  `LDST64_ABS_LO12_NC`). No archives, dynamic symbols, TLS,
  debug sections, or C++ exceptions.
- No runtime dependencies: one self-contained binary.

### 6.2 System calls

- Syscall interface only; syscall number tables for x86-64 and ARM64.
- Safe wrappers: `sys::read`, `sys::write`, `sys::openat`,
  `sys::mmap`, `sys::munmap`, `sys::clock_gettime`, `sys::getrandom`.
- Syscall errors → `Result[T, SysError]`; errno-like codes.
- The user does not see pointers or `unsafe`.

### 6.3 Memory

- The allocator is thread-safe: per-thread caches + global `mmap` arenas
  with free lists by size class; large blocks — separate `mmap`s.
- No GC. Deallocation is deterministic: `Drop`/linear consumption.
- `Box[T]`, `List[T]`, `Str`, `Bytes` own memory.
- `Shared[T]` — an atomic refcount for immutable data; `Weak[T]` —
  later. Cycles in owning types are not collected.

### 6.4 Panic

- `panic` → a message to stderr via `write`, then `exit_group(101)`.
- No unwinding.
- Backtrace — a shadow stack of names with file:line:column (M9);
  frame pointers/DWARF — M10.

### 6.5 Async and multicore runtime

- Work-stealing executor: N workers (auto by available CPUs or
  `--threads N`), each with its own deque; a global injector queue for
  migration and wakeups.
- Workers are created via `clone(2)` with shared VM/FILES/THREAD flags,
  TLS and a futex for parking; separate trampolines for x86-64 and ARM64.
- A separate I/O reactor thread: epoll + eventfd/pipe for wakeups,
  timer wheel. The reactor sends ready tasks to the injector.
- `Task[T]` is a compiler-generated state machine; the handle
  can be awaited from any worker.
- `sleep`, `net`, `fs` — asynchronous wrappers over syscalls/the reactor.
- Blocking syscalls in an async task are forbidden at the API level;
  blocking pool for files/processes — later.
- Allocator: per-thread caches, global arenas, atomic counters;
  the user does not see raw atomics.
- A panic in any worker — `exit_group`, no unwinding.

### 6.6 Safe binary patching

```text
linear type MappedFile

fn patch_u32(map: &mut MappedFile, off: u64, value: u32) -> Result[(), Error]
fn flush(map: MappedFile) -> Result[(), Error]   # consumes the linear value
```

- `MappedFile` provides checked access to bytes; out of bounds — `Err`.
- `Bytes`/`BytesMut` — slices with checks.
- The ELF parser is in stdlib (PE/Mach-O later).
- No raw pointers in user code.

---

## 7. Compiler

### 7.1 Workspace structure (Rust)

```text
pl/
  Cargo.toml
  crates/
    pl-lexer/    # done: tokens, spans, lexer
    pl-diagnostics/ # done: shared Span, typed ErrorCode, Diagnostic
    pl-ast/      # done: common AST nodes
    pl-parser/   # done: recursive descent, diagnostics
    pl-types/    # M2–M3h: HM, ADT, traits, records, move/linear/borrow/NLL
    pl-interp/   # M1: tree-walking interpreter
    pl-ir/       # M4a: core IR and lowering from AST
    pl-logic/    # M5: relations, unification, SLG tabling
    pl-project/  # done: skein.skn manifest, project discovery, build paths
    pl-codegen/  # M4a: Cranelift, syscall stubs, ELF linker
    pl-cli/      # done: init / lex / parse / check / run / build / clean
    # planned, not started (the functionality exists inside the crates above):
    pl-hir/      # desugar, resolution
    pl-linear/   # linearity, borrow check, drop
    pl-linker/   # extract the ELF linker from pl-codegen
    pl-runtime/  # _start, syscalls, allocator, executor (today: pl-codegen stubs)
    pl-driver/   # build pipeline
    pl-std/      # stdlib sources in Skein (today: interpreter builtins)
  docs/
    design.md
  examples/
    hello.kn
    pipeline.kn
  tests/
```

### 7.2 Passes

```text
source
  → lexer
  → parser (AST)
  → desugar (HIR)
  → resolve names
  → infer types + stack effects
  → resolve traits/generics
  → check explicit Send/Sync + spawn bounds
  → linearity check
  → borrow check
  → drop elaboration
  → monomorphize
  → lower to core IR
  → Cranelift IR
  → object
  → own ELF linker (relocations)
  → static ELF
```

- Diagnostics: spans, error codes, hints.
- REPL: interpreter over HIR, no JIT.
- Tests: parser/type golden tests, property tests, runtime tests.
- Debug info: DWARF via Cranelift/Gimli — later.
- Optimizations: Cranelift opt levels, inlining, TCO, dev/release profiles.

### 7.3 Core IR

- M4a: a register IR with typed virtual registers,
  a flat instruction list, and explicit labels/jumps.
- Parameters and local values are registers; the code generator stores them
  in Cranelift stack slots, so SSA phis are not needed.
- `ConstInt`/`ConstBool`/`Copy`/`Binary`/`Unary`/`Call`/`PrintStr`/
  `PrintInt`/`Jump`/`BrIf`/`Return`.
- M2e row effects are implemented in the type checker/interpreter; the IR remains
  register-based. A separate stack lowering of pipelines for native — later.
- Polymorphism is already monomorphized.
- Linearity and borrows are checked; the IR contains drop points.
- Logic calls are runtime intrinsics.

---

## 8. Standard library (v1)

- `core`: `Option`, `Result`, `List`, `Map`, `Str`, `Bytes`, numbers,
  `Ordering`, `Range`.
- `io`: stdin/stdout/stderr, files, arguments, env.
- `fs`: paths, directories, read/write, mmap.
- `file`: linear `File`, `open`/`create`/`read`/`write`/`close`,
  `read_line`/`read_bytes`/`seek`/`append`/`truncate` (M3e–M3h).
- `sys`: safe syscall wrappers.
- `text`: UTF-8, split/join, number parsing, formatting.
- `binary`: endian read/write, `u8..u64`, `Bytes`/`BytesMut`.
- `elf`: header, sections, symbols (for patching).
- `task`: `Task`, `spawn`, `sleep`; await is language syntax.
- `sync`: `Mutex`, `RwLock`, `Chan`, `Shared`; raw atomics are inside.
- `async`: asynchronous I/O wrappers; `net` — later.
- `logic`: `solve`, `query`, `table`.
- `test`: `assert`, `assert_eq`, `test` blocks.
- `fmt`: `Show`, string interpolation.
- `os`: processes (`fork/exec/wait`), signals — later.

---

## 9. Tools

CLI:

```text
skn init [name]
skn build [install|run|check|clean] [--release] [--target x86_64|aarch64] [-- args...]
skn run [file.kn] [--threads N] [-- args...]
skn check [file.kn] [--effects] [--short|--json] [--quiet]
skn doc [builtin]
skn clean
```

- `skein.skn` — project manifest: a single Skein record literal with
  `name`, `version`, `entry`, `output`, and `description`.
- Project discovery walks up to the nearest `skein.skn`; `build` writes
  `out/bin/<name>`.
- Build steps are `install` (default), `run`, `check`, and `clean`;
  `skn build --help` lists them in the project.
- `--threads N` overrides CPU auto-detection; by default — all available.
- Formatter — canonical style, no settings in v1.
- Packages — local path dependencies; registry later.
- LSP — later.
- Benchmarks — later.
- See `docs/projects.md` for the manifest schema and Zig-inspired design notes.

---

## 10. Milestones

### M0 — Design (current)

- [x] Interview and recording of decisions.
- [x] Design doc v0.60 (`@send`/`@sync`, M1, M1.5, M2a–M2e, M3a–M3h, M4, M5, M6, M7, M8, M9, audit, M10a–f.40).
- [x] Answers to the fundamental questions in §12.
- [x] Grammar and code examples (`docs/grammar.md`, golden tests).

### M1 — Frontend + interpreter (done)

- Lexer, parser, AST, diagnostics.
- Tree-walking interpreter: literals, pipelines, functions, `let`,
  `if`, `match`, lists, strings.
- Golden tests.
- Acceptance: `hello world`, pipelines, factorial, match on lists.
- Implemented: `crates/pl-interp`, 27 tests, `hello.kn` and `pipeline.kn`
  run.

### M1.5 — Language conveniences (done)

- `for`, `while`, `break`, `continue`.
- ADT constructors from `type` declarations; nullary constructors
  (`None`, `Red`) and pattern matching.
- `Result`/`Option` and the `?` operator with early return from a function.
- 36 tests; examples `loops.kn`, `adt.kn`, `result.kn`, `option.kn`.

### M2a — Types (done)

- HM inference with unification, ADTs/records/aliases, polymorphic builtins.
- Numeric suffixes (`1u8`, `1.5f64`), value-threaded pipeline typing.
- `skn check`; 53 tests; all examples type-check.
- Limitations: no `match` exhaustiveness, closed records, no
  row polymorphism or generic functions.

### M2b — Generics + traits (done)

- Generic functions with explicit parameters: `fn max_of[T: Ord](a: T, b: T) -> T`.
- Built-in trait bounds: `Eq`, `Ord`, `Show`, `Add`, `Sub`, `Mul`, `Div`.
- Rigid type vars and a bound solver: `T` cannot be specialized, and
  `compare` cannot be called for a type without `Ord`.
- Runtime methods `eq`, `compare`, `add`, `sub`, `mul`, `div`, `show`.
- 61 tests; example `generics.kn`.
- Limitations: user-defined `trait`/`impl` and row-polymorphic
  stack effects are not yet implemented.

### M2c — Open records + exhaustiveness (done)

- Row-polymorphic open records: `fn name_of[R](r: %{name: Str, ..R}) -> Str`.
- Unification of “open record ↔ closed record” with extra fields.
- `match` exhaustiveness checking: Bool, ADT, lists; guards are not counted.
- 69 tests; example `open_records.kn`.
- Limitations: unification of two open records with different fields is still
  limited; row stack effects are not yet implemented.

### M2d — User traits + impls (done)

- User-defined `trait Name[T]` and concrete `impl Trait[Type]`.
- Trait bounds in generic functions; the solver checks for the presence of an impl.
- Dynamic method dispatch by runtime type; ADT variants
  map to the ADT name.
- 76 tests; example `traits.kn`.
- Limitations: generic `impl`, default methods, associated types,
  operator overloading by user impls — later.

### M2e — Stack effects + generic impls (done)

- Pipelines are typed as stack effects over the row variable `..a`:
  the first stage pushes a value, subsequent functions consume the top
  values, explicit arguments are pushed left to right. At the end exactly
  one result must remain on the stack; errors show the effect.
- `CheckOutput.effects` and `skn check --effects` print
  `(..a Inputs -- ..a Output)`.
- Generic `impl[T: Bound] Trait[Pattern]`, recursive matching of impls
  and bounds; default trait methods with body checking.
- `sum: [T] -> T` (`Sum`), `abs: T -> T` (`Num`),
  `int`/`float` via `ToInt`/`ToFloat`.
- 174 tests; examples `stack_effects.kn`, `generic_impl.kn`,
  `numeric_overload.kn`.
- Acceptance met: clear stack-effect errors and typing of
  generic code. Module visibility `mod`/`use` is separate polish.

### M3a — Move + linear + borrow (done)

- Move semantics for non-Copy, use-after-move.
- `&T`/`&mut T`, `*`, lexical borrows, `&`/`&mut` conflicts.
- `linear type` for ADTs: exactly one consumption, error on leak.
- Prohibition of returning references and moving out from under a reference.
- 89 tests; examples `borrow.kn`, `linear.kn`.

### M3b — Branch merge + &mut + linear records (done)

- Move-state merge across `if`/`match`; conservative loop checking.
- Write through `&mut`: `*r := value`; runtime references to shared cells.
- Linear records/aliases via the annotation `let x: Ticket = ...`.
- 97 tests; examples `borrow_mut.kn`, `linear_record.kn`.

### M3c — Return refs + elided lifetimes (done)

- Returning a reference is allowed only directly from a ref parameter.
- Returning a reference to a local value is forbidden.
- Lexical borrows keep the source alive until the end of the block.
- 99 tests; example `return_ref.kn`.

### M3d — Explicit lifetimes + NLL-lite + File API (done)

- Explicit `'a` in signatures; checking that the return lifetime matches
  the ref parameter.
- NLL-lite: temporary borrows end after the statement,
  stored ones live until the end of the block.
- Linear `File`: `open(path)`, `read(&file)`, `close(file)`.
- 109 tests; examples `return_ref.kn`, `file_api.kn`.

### M3e — NLL for stored references + File write (done)

- NLL release after the last use of a stored direct reference;
  temporary borrows are released after the statement.
- `create(path)`, `write(&mut File, Str)`, `close(File)` with writing to disk.
- 114 tests; examples `nll.kn`, `file_write.kn`.
- Limitations: loops/lambdas/reference copies are conservative; no borrow splitting.

### M3f — Field splitting + streaming (done)

- Borrow splitting over top-level fields: independent `&mut` on `r.x`/`r.y`.
- NLL release for stored field references.
- File streaming: `read_line`, `read_bytes`, `seek`; append writing.
- 119 tests; examples `borrow_split.kn`, `file_stream.kn`.
- Limitations: nested fields/lists/tuples are not split; NLL in loops/lambdas is conservative.

### M3g — NLL loops/copies/lambdas + nested splitting (done)

- NLL by last use: loops, reference copies, stored lambdas.
- Nested borrow splitting: `r.a.b`, `r.inner.x`, `xs[0]`, `xs[1]`.
- Write at the current file position.
- 127 tests; example `borrow_nested.kn`.
- Remaining: complex control flow and leaking closures are conservative;
  dynamic indices are not split.

### M3h — Final M3 polish (done)

- Dynamic indices in borrow splitting: the literal path `[?]`
  conservatively conflicts with any index of the same root.
- References to string characters: `&s[i]` and reading `*r`; `&mut s[i]` is forbidden
  because of UTF-8.
- Linear: leak checking on `return`; consumption in
  `while true { ...; break }`; lists of linear values.
- File: `write` overwrites from the current position, `append` and `truncate`;
  UTF-8 boundary checks on overwrite.
- 143 tests; examples `borrow_dynamic.kn`, `linear_loop.kn`, `file_write_modes.kn`.
- Remaining: closures with linear values and arbitrary control flow.

### M4 — Native code

**M4a implemented:** core IR (`pl-ir`) and lowering for Int/Bool/(),
functions/recursion/`let`/`:=`/`if`/`while`/`break`/`continue`, `println(Str)`
and `println(Int)`; Cranelift code generation, own ELF linker
(`PC32`/`PLT32`/`ABS32`/`ABS64`), `_start`/`write`/`exit` syscall stubs.
`skn build` produces a static x86-64 ELF without libc and without system `ld`.

- 153 tests; examples `native_hello.kn`, `native_arith.kn`.
- Limitations at M4: allocator, lists/strings/records, and
  `match`/`for`; all integers are i64, width suffixes are ignored.
  Later (M9) list/or patterns, typed empty lists, checks for
  overflow/division by zero/shifts, and interpolation diagnostics were
  added.

**M4b.1 implemented:** `println(Bool)`, separate RX/RW `PT_LOAD`.

**M4b.2a implemented:** bump allocator in a separate RW segment (16 MiB),
`Str` as a pointer to `{len, bytes}`, static strings with a header,
`+`/`len`/`==`/`!=` and printing of `Str` variables, runtime `write`/`alloc`.

**M4b.2b implemented:** lists `[Int]`/`[Bool]`/`[Str]` as
`{len, data}`, literals, `+`, indexing with runtime bounds check,
`len`, `for`.

**M4b.2c implemented:** closed records of scalar fields as
heap blocks with a canonical layout (sorted by name), field
access, passing/return.

**M4b.2d implemented:** monomorphic ADTs as `{tag, payload}`, constructors,
`match` on variants/literals/Bool/records, guards.

**M4b.2e implemented:** `main(args: [Str])` via `__pl_entry`/`pl_args_list`,
`panic` (stderr + exit 101), native ADT/string examples. M4b complete.

**M4c.1 implemented:** section table (`.text/.data/.bss/.runtime/.heap/
.shstrtab`), `exit(code)`, native exit code.

**M4c.2a implemented:** `skn build --release` → Cranelift `opt_level=speed`.

**M4c.2b implemented:** ARM64 ELF (Cranelift AArch64), separate
AArch64 syscall stubs (write/exit/alloc/print/str/list/args/panic),
`skn build --target aarch64`; test under qemu-aarch64. 164 tests.

**M4 complete.** Acceptance met on x86-64 and ARM64: hello,
arithmetic, lists, strings; the ELF is static, has LOAD segments,
section headers, and an entry point. DWARF, envp/auxv, TLS, and signals
were added in M10c/M10f.9; M2e, M5, M6, M7, M8, and M9 are closed;
next is M10 (DWARF, native async/stdlib, modules, epoll).

- Acceptance: native hello world, arithmetic, lists, strings; `ldd` is empty;
  `readelf` shows correct LOAD segments and entry point.

### M5 — Logic (done)

- AST/parser: `rel`/`fact`/`table`, `solve`, `and`/`or`/`not`/`!`,
  `?var`, `is`; term atoms/numbers/strings/lists/records.
- Runtime: unification + occurs check, DFS, cut, negation-as-failure,
  `is` arithmetic, clause index by first argument.
- Tabling: answer tables + naive fixpoint; `ancestor` and
  the grammar parser work.
- Types: relation parameters, `solve` returns `List[Solution]`
  with `?var` fields; `each` iterates over solutions.
- 180 tests; examples `logic_ancestor.kn`, `logic_features.kn`,
  `logic_grammar.kn`.
- Acceptance: `ancestor`, the parser grammar, and Datalog analysis are done.
- Polish: SCC-level SLG suspension/restraint, `query` sugar, modules.

### M6 — Async + multicore (done in the interpreter)

- **M6a implemented:** `Task`, `spawn`, `await`, `async fn`, worker
  pool, `sleep(ms)`, `skn run --threads N`, linear `Task`,
  Send checks.
- **M6b implemented:** `Chan[T]` (`chan`/`send`/`recv`),
  `Mutex`/`RwLock`/`Shared` (`mutex_get`/`mutex_set`/`mutex_update`,
  `rw_read`/`rw_write`, `shared_get`).
- **M6-polish implemented:** work-stealing (per-worker deque + steal),
  TCP echo API (`tcp_listen`/`tcp_accept`/`tcp_read`/`tcp_read_line`/
  `tcp_write`/`tcp_close`/`tcp_local_addr`).
- Parallel CPU tasks are actually executed by workers; the echo server
  is verified by a Rust test with a real TCP client.
- Remaining: stackless coroutines with migration inside await, epoll/
  nonblocking, task cancellation, blocking pool, native async/Task.
- 189 tests; examples `async_tasks.kn`, `async_parallel.kn`,
  `async_channel.kn`, `shared_state.kn`, `network/echo_server.kn`.

### M7 — Stdlib and demos (done in the interpreter)

- **fs:** `read_file`/`write_file`/`read_file_bytes`/`write_file_bytes`/
  `append_file_bytes`/`file_exists`.
- **bytes:** `Bytes`, `bytes_len`/`bytes_get`/`bytes_slice`/`bytes_concat`/
  `bytes_patch`/`bytes_to_str`/`str_bytes`, `read_u32_le`/`write_u32_le`/
  `read_u64_le`/`write_u64_le`.
- **elf:** `elf_is_valid`/`elf_section_exists`/`elf_section_offset`/
  `elf_section_size`/`elf_section_addr` for ELF64 little-endian.
- **text:** `chars`/`trim`/`split`/`split_whitespace`/`starts_with`/
  `ends_with`/`replace`/`slice`/`parse_int`/`parse_float`.
- **fmt:** `fmt_hex`/`fmt_bin`/`fmt_fixed`.
- Demos: `examples/calculator.kn` (recursive descent over `[Char]`) and
  `examples/elf_patch.kn` (bounds-checked patch of a section copy).
- Type checker: affine `Bytes`, read-only `&Str`/`&Bytes` parameters,
  temporary references to literals and call results.
- 197 tests; documented limitations — interpreter only,
  no in-place/mmap, ELF64 little-endian and section table.
- Acceptance: safe file patching, calculator, tests, documentation.

### M8 — Release polish (done)

- **ELF symbols:** `.symtab`/`.strtab` with function names; `nm` and
  `readelf -s` see `main`, `__pl_entry`, and data objects.
- **Interpreter backtrace:** `RuntimeError` carries a call stack
  `TraceFrame { function, span }`; the CLI prints `call stack:` with
  file/line/column.
- **Diagnostics:** highlighting of the whole span (not a single character),
  correct gutter and tabs; hints for nearest names and types
  (`pritnln` -> `println`, `Innt` -> `Int`); stable codes
  `SKN0001/SKN0002/SKN0100/SKN0101/SKN0103/SKN0200/SKN0300/SKN0301`.
  `skn check`/`skn build`/`skn run --check` collect several
  independent errors: the parser recovers at the next
  declaration, the type checker at the next function.
- **CLI:** `skn --version` / `skn version`, `docs/release.md`.
- ARM64 and `--release` (Cranelift opt_level=speed) are closed in M4.
- 202 tests at M8; acceptance: release checklist, symbols,
  interpreter backtrace, and diagnostics verified by tests.
- Remaining at M8: DWARF/line tables, native backtrace,
  native async/stdlib, module visibility, epoll.

### M9 — Native debug (done)

- **Shadow stack:** runtime globals `TRACE_DEPTH`/`TRACE_STACK` for 4096
  frames; `pl_trace_enter(Str*)`/`pl_trace_leave()` on x86-64 and ARM64.
- **Instrumentation:** codegen inserts enter into the prologue of every Skein function
  and leave before `return`; the panic stub prints names from the shadow stack.
- **Source names:** `skn build` passes `trace_names` of the form
  `inner (file.kn:1:1)` to codegen, so a native panic shows file/line.
- `nm`/`readelf -s` still see function symbols.
- 206 tests at M9; after the audit — 217, after M10a–f.54 — 313.
- Remaining at M9: DWARF line tables, native async/stdlib/logic,
  module visibility, epoll/nonblocking, and task cancellation.

### M10 — Modules, async I/O, and DWARF

**M10a (done): module visibility of functions, types, traits, and variants.**
- `mod`/`use`/`pub` for functions, types, traits, and variants: private items are accessible inside the module,
  `pub` — via a qualified path, `use name`/`use *` give an alias/import.
- `skn run` does a type check by default, `--no-check` disables it.

**M10b (done): cancellation and nonblocking TCP.**
- `cancel(task)` sets a cooperative flag and joins the task; checks
  in blocks, loops, and `sleep`.
- `tcp_listener_nonblocking`/`tcp_stream_nonblocking`,
  `tcp_accept_opt`/`tcp_read_opt`; `WouldBlock` -> `None`.

**M10c (done): DWARF v4 line info.**
- `gimli` + `DebugFunction`; `.debug_info/.debug_abbrev/.debug_line/
  .debug_line_str/.debug_str`; `addr2line`/`readelf` work.
- Only function starts are marked, not every instruction.

**M10e (done): native Char and Str interpolation.**
- `Type::Char`/`ElemType::Char`, Char in match/list, UTF-8 `println`.
- Str/Int/Bool/Char/Float/Bytes interpolation `{name}`/`{{`/`}}`; Int format specs (`x`/`X`/`b`/`o`).

**M10f (done):**
- native lowering of logic/ELF; async lowered sequentially (f.11);
- epoll reactor with eventfd done (f.13); blocking pool done (f.20);
  native TCP got a shared epoll reactor/eventfd (f.36, f.45);
- envp/auxv/TLS/signals done (f.9);
- suspension of non-ground subgoals (delta-fixpoint already exists, f.14);
- blocking pool.
- 313 tests after M10a–f.54 (modules, Char/Float/Bytes/fs/env, logic/parallel async/Unicode text/ELF, pipelines/Option/Result/tuples/file handles, nested/recursive generic ADTs/functions, traits, modules, open records, stack effects, TCP/Chan/Shared/Mutex, print, shared heap, references/borrowing, aggregate show/str, arena chunk recycling, native Drop/free-list, shallow-free list containers, shared-arena copy-out/free, conservative handle Drop, native TCP epoll cancellation, handle refcount for function arguments/returns, full aggregate/container/spawn ownership, boxed-local Drop, list/text temporary ownership, owned temporary refs, non-ground logic answers, grammar/linker docs, owned aggregate/return refs, borrowed pipelines, answer subsumption/compaction, allocator magazine/coalescing, shared epoll reactor/eventfd, SLG answer restraint/suspension, multi-error diagnostics/error codes, @send/@sync, function pointers, namespace aliases, top-down positive SLG, multi-error statements, non-capturing native lambdas, release man/GPG, clone/borrow builtins, base64/hexdump examples, stdin bytes, Termux host-default target, Skein/skn naming and .kn sources).

### M11 — Projects (in progress)

- `skein.skn` manifest as a Skein record literal: `name`, `version`,
  `entry`, `output`, `description`.
- `skn init [name]` scaffolding; `skn build`, `build run`, `build check`,
  `build clean`; `skn clean`; project discovery from subdirectories.
- Native output at `out/bin/<name>`; `--release`, `--target`, and
  `-o/--output` overrides.
- `docs/projects.md` documents the schema and the Zig-inspired design.
- 17 project tests (10 manifest/project, 7 CLI); 330 tests total.
- Future: `build.kn` custom steps, a build graph with caching, dependencies
  with hashes, `skn add`, and `skn test`.

---

## 11. Examples

### 11.1 Hello

```text
fn main() {
  println("hello, skein")
}
```

### 11.2 CLI: file CRC

```text
fn main(args: [Str]) -> Result[(), Error] {
  let path = args.require(1)?
  let data = fs::read(path)?

  let crc = data
    | chunks(4)
    | map \le_u32
    | fold(0, \xor)

  println("crc = {crc:08x}")
  Ok(())
}
```

### 11.3 Expression parser

```text
type Token = Num(Int) | Plus | Minus | Eof
type Expr = Num(Int) | Add(Expr, Expr) | Sub(Expr, Expr)

fn parse_expr(tokens: &[Token]) -> Result[Expr, ParseError] {
  match tokens {
    [Num(n), ..rest] => parse_term(n, rest)
    _ => Err(ParseError::Unexpected)
  }
}

fn parse_term(lhs: Int, tokens: &[Token]) -> Result[Expr, ParseError] {
  match tokens {
    [Plus, Num(n), ..rest] => parse_term(lhs + n, rest)
    [Minus, Num(n), ..rest] => parse_term(lhs - n, rest)
    [Eof] => Ok(Expr::Num(lhs))
    _ => Err(ParseError::Unexpected)
  }
}
```

### 11.4 Logic: ancestors

```text
rel parent(Str, Str)

fact parent("Alice", "Bob")
fact parent("Bob", "Carol")

rel ancestor(A: Str, B: Str) {
  parent(A, B)
  or (parent(A, M) and ancestor(M, B))
}

table ancestor/2

fn main() {
  solve ancestor("Alice", ?who)
    | each (sol -> println(sol.who))
}
```

### 11.5 ELF patching

```text
fn patch_section(
  data: &Bytes,
  out: Str,
  section: &Str,
  offset: Int,
  replacement: Bytes,
) -> Bool {
  if not elf_is_valid(data) { return false }
  if offset < 0 { return false }

  let size = elf_section_size(data, section)
  if offset + bytes_len(&replacement) > size { return false }

  let start = elf_section_offset(data, section)
  write_file_bytes(out, bytes_patch(data, start + offset, replacement))
  true
}
```

A copy of the file is patched: the original ELF is not changed, section bounds
are checked before writing. Program headers and relocations are not touched yet.

### 11.6 Async

```text
fn main() {
  let t = spawn {
    sleep(1000)
    println("tick")
  }
  await t
}
```

---

## 12. Decisions and open questions

### Decided

- **Name** — the language is Skein and the CLI is `skn`.
- **ADT + match** — the basic foundation of the language.
- **Traits** — built-in (`Eq`, `Ord`, `Show`, `Add`, ...) and
  user-defined `trait`/`impl` with one parameter and concrete impls.
- **Numbers** — fixed widths `i8..i64`/`u8..u64`/`f64`, suffixes
  (`42u8`, `1.5f64`), default `i64`/`f64`.
- **Strings** — UTF-8, byte index, iteration over `Char`; graphemes later.
- **Logic** — A+ hybrid, cut and tabling are in v1.
- **Packages** — local path dependencies; registry later.
- **Panic** — abort without unwinding.
- **Async** — stackless (state machine), borrows across `await` forbidden.
- **Multicore** — work-stealing executor in v1 from the start; N workers auto by CPU
  or `--threads N`.
- **Send/Sync** — explicit marker attributes `@send`/`@sync`, the compiler
  checks fields; no auto-inference, signatures use `T: Send`/`T: Sync`.
- **Shared state** — `Mutex`, `RwLock`, `Chan`, `Shared`; raw atomics
  only inside stdlib.
- **Blocking syscalls** in async tasks are forbidden.
- **Linearity** — affine by default + `linear` opt-in.
- **Records** — structural.
- **Linking** — own minimal ELF linker, without system `ld`.

### Remaining

1. **`@send`/`@sync` for generic types.** How to express conditional
   implementations: does `@send type Box[T]` require `T: Send`? Are
   negative markers (`@not_send`) needed for types with pointers/streams.
2. **Format of `skein.skn`** and path dependencies.
3. **`Chan`:** bounded/unbounded, backpressure, `select`.
4. **Task cancellation** — v1 or v2.
5. **Big numbers and graphemes** — deliberately later.
6. **Panic in threads** — `exit_group` immediately or dump all stacks first.

---

## 13. What's next

- [x] **M1:** tree-walking interpreter, `hello.kn` and `pipeline.kn`.
- [x] **M1.5:** `for`/`while`, ADT constructors, `Result`/`Option` + `?`.
- [x] **M2a:** numeric suffixes, HM inference, ADTs/records/aliases, `skn check`.
- [x] **M2b:** generic functions, built-in trait bounds, bound solver.
- [x] **M2c:** open records with row variables, `match` exhaustiveness.
- [x] **M2d:** user-defined `trait`/`impl`, trait bounds, dispatch.
- [x] **M2e:** row-polymorphic stack effects, generic `impl`, default methods,
  overloading of sum/abs/int/float.
- [x] **M2e-polish:** `mod`/`use` visibility (M10d); namespaces — qualified names without runtime objects.
- [x] **M3a:** move, `&`/`&mut`/`*`, linear ADT, basic borrow checker.
- [x] **M3b:** branch merge, write through `&mut`, linear records.
- [x] **M3c:** returning references from ref parameters, elided lifetimes.
- [x] **M3d:** explicit `'a`, NLL-lite, linear File API.
- [x] **M3e:** NLL for stored references, File write/close.
- [x] **M3f:** borrow splitting over fields, NLL of field references, file streaming.
- [x] **M3g:** NLL in loops/copies/lambdas, nested splitting, write at position.
- [x] **M3h:** dynamic indices/strings, linear loops and `return`, append/truncate.
- [x] **M4a:** core IR, Cranelift, syscall runtime, ELF linker, hello/arith.
- [x] **M4b.1:** `println(Bool)`, separate RX/RW segments.
- [x] **M4b.2a:** bump allocator, `Str`, concat/len/eq, dynamic println.
- [x] **M4b.2b:** lists `[Int]`/`[Bool]`/`[Str]`, indexing, `len`, `for`.
- [x] **M4b.2c:** closed records, field layout, access/passing/return.
- [x] **M4b.2d:** monomorphic ADTs, constructors, `match`, guards.
- [x] **M4b.2e:** `main` arguments, `panic`, native ADT/string examples.
- [x] **M4c.1:** section headers, `exit(code)`, native exit code.
- [x] **M4c.2a:** `skn build --release`, Cranelift opt_level=speed.
- [x] **M4c.2b:** ARM64 ELF, AArch64 runtime stubs, qemu test.
- [x] **M4:** acceptance met on x86-64 and ARM64.
- [x] **M4-polish/DWARF:** line info for native (M10c).
- [x] **M10f.9:** envp/auxv, TLS, signals.
- [x] **M5:** logic with cut, typed solutions, indexing, and tabling.
- [x] **M5-polish:** non-ground answer tables, `query` sugar, modules; answer subsumption/restraint and SCC-level suspension.
- [x] **M6a:** spawn/await, async fn, worker pool, --threads N, sleep.
- [x] **M6b:** Chan/Mutex/RwLock/Shared between tasks.
- [x] **M6-polish:** work-stealing, TCP echo server.
- [x] **M6-runtime-polish:** nonblocking TCP and task cancellation (M10b).
- [x] **M6-runtime-polish:** epoll reactor, native async, blocking pool, native TCP epoll wait.
- [x] **M7:** fs/bytes/ELF/text/fmt stdlib, calculator, and safe ELF patcher.
- [x] **M8:** release polish — symtab, backtrace, diagnostics, `skn --version`.
- [x] **M9:** native backtrace via shadow stack, source names of frames.
- [x] **M10a:** module visibility of functions, types, traits, and variants (`mod`/`use`/`pub`).
- [x] **M10b:** task cancellation and nonblocking TCP.
- [x] **M10c:** DWARF v4 line info for native.
- [x] **M10d:** full module visibility: functions, types, variants, traits.
- [x] **M10e:** native Char/UTF-8 and Str interpolation.
- [x] **M10f.1:** native Int interpolation.
- [x] **M10f.2:** native Bool/Char interpolation.
- [x] **M10f.3:** native nested ADT/records and lists of ADTs.
- [x] **M10f.4:** native Float, Float containers, and Float interpolation.
- [x] **M10f.5:** native Int format specs (`x`/`X`/`b`/`o`, zero padding).
- [x] **M10f.6:** native Bytes, printing/interpolation, and containers.
- [x] **M10f.7:** native fs (`read_file*`/`write_file*`/`file_exists`).
- [x] **M10f.8:** epoll wait and blocking TCP cancellation.
- [x] **M10f.9:** envp/auxv, static TLS, and fatal signals.
- [x] **M10f.10:** table stratification and delayed negation.
- [x] **M10f.11:** native sequential async, sleep/cancel, assert/fmt.
- [x] **M10f.12:** native text builtins.
- [x] **M10f.13:** persistent epoll reactor with eventfd.
- [x] **M10f.14:** SLG-like delta tabling with stratification.
- [x] **M10f.15:** native endian operations and ELF magic.
- [x] **M10f.16:** native ELF sections (`elf_section_*`).
- [x] **M10f.17:** native text remainder.
- [x] **M10f.18:** native logic (`solve` → `[record]`).
- [x] **M10f.19:** parallel native async (fork+pipe).
- [x] **M10f.20:** blocking pool and fs cancellation.
- [x] **M10f.21:** SLG-like suspension/resume tests.
- [x] **M10f.22:** non-ground not, structured spawn fallback, Unicode text.
- [x] **M10f.23:** native stdlib, pipelines/lambdas, Option/Result/?, tuples.
- [x] **M10f.24:** native file handles.
- [x] **M10f.25:** native nested lists and generic ADTs.
- [x] **M10f.26:** native TCP, Chan/Shared/Mutex, type_of shapes.
- [x] **M10f.27:** native print, recursive generics, shared heap, float trim.
- [x] **M10f.28:** native references and borrowing.
- [x] **M10f.29:** native generics, traits, modules, open records, stack effects.
- [x] **M10f.30:** aggregate show/str, refs in aggregates, return-only generics.
- [x] **M10f.31:** shared-arena chunk free-list and deep-copy.
- [x] **M10f.32:** native Drop and allocator free-list.
- [x] **M10f.33:** shallow-free list containers in copy-retaining builtins.
- [x] **M10f.34:** shared-arena free-list and copy-out.
- [x] **M10f.35:** conservative handle Drop with escape analysis.
- [x] **M10f.36:** native TCP epoll-wait and cooperative cancellation.
- [x] **M10f.37:** refcounted handle arguments for user functions.
- [x] **M10f.38:** refcounted handle returns with escape clone.
- [x] **M10f.39:** full native ownership: aggregates, containers, spawn, list builtins, boxed locals and text temporaries.
- [x] **M10f.40:** owned temporary refs and native fs-cancellation coverage.
- [x] **M10f.41:** non-ground logic answer tables, grammar and linker documentation.
- [x] **M10f.42:** owned immutable refs in aggregates and returns.
- [x] **M10f.43:** borrowed mutable refs, borrowed list pipelines and logic answer subsumption.
- [x] **M10f.44:** logic table compaction after fixpoint.
- [x] **M10f.45:** per-task allocator magazine, sorted coalescing free-lists and shared epoll reactor with eventfd cancellation.
- [x] **M10f.46:** incremental SLG answer restraint and SCC-level suspension/resumption coverage.
- [x] **M10f.47:** multi-error parser/type-checker diagnostics and stable error codes.
- [x] **M10f.48:** `@send`/`@sync` attributes, function types/pointers and namespace aliases.
- [x] **M10f.49:** top-down positive SLG, statement-level multi-error, generic `@send`/`@sync`, non-capturing native lambdas and release man/GPG polish.
- [x] **M10f.50:** `clone` builtin, borrowing builtins/comparisons, owned-return/bytes-view native fixes and base64 example.
- [x] **M10f.51:** hexdump example with offsets, hex groups, ASCII column and padding.
- [x] **M10f.52:** `read_stdin_bytes` builtin and file/stdin hexdump without hardcoded demo data.
- [x] **M10f.53:** host-architecture default for `skn build` and Termux/ARM64 docs.
- [x] **M10f.54:** Skein naming, `skn` CLI, `.kn` source extension and renamed examples.
- [x] **M10f complete**; structured fork-spawn uses a global shared mmap arena; remaining limitations — chunk deallocation and Unicode case in text.
- [x] **Grammar:** `docs/grammar.md`, golden AST, and parsing of all `examples/*.kn`.
- [x] **Multicore design:** `@send`/`@sync`, `Mutex`/`Chan`, `clone`/futex,
  work-stealing and the reactor — specification and M6 implementation.
- [x] **Linker:** `docs/linker.md` — Cranelift object files, symbol tables, relocations, and segment layout.
