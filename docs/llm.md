# Skein quick reference for LLM coding

Read this before `README.md` or `docs/design.md`. It is the compact, current
surface of Skein intended for code generation. Verify guesses with
`skn check --short` and `skn doc`.

## Fast workflow

```sh
skn check --short src/main.kn   # one line per diagnostic; no verbose spans
skn check --json src/main.kn    # compact JSON on stdout for tools
skn doc bytes_get               # exact builtin signature from the type checker
skn doc                         # all builtin signatures
skn run src/main.kn [args...]   # tree-walking interpreter
skn build src/main.kn -o app    # static native ELF (no libc)
skn build src/main.kn -o app --quiet   # suppress "build ok"
```

Project mode (nearest `skein.skn`): `skn build`, `skn build run`,
`skn build check --short`, `skn clean`. Inside a project a source file can be
checked with `skn check file.kn --short`.

## Minimal program

```skein
fn main() {
  println("hello, skein")
}
```

`main` may take `args: [Str]` (`fn main(args: [Str]) { ... }`); returning
`Int` from `main` is allowed in native examples (`fn main() -> Int { ...; 0 }`).
Statements are separated by newlines or `;`. Comments start with `#`.
Indentation is not significant.

## Syntax card

```skein
# Values
let n: Int = 42            # Int, u8/u16/u32/u64/i8..i64, Float
let b = true               # Bool
let c = 'x'                # Char
let s = "hi {n:04x}"       # Str; interpolation, {{ and }} are literal braces
let raw = b"\x7fELF"       # Bytes
let xs = [1, 2, 3]         # [Int]; indexing xs[0], len(xs)
let rec = %{name: "Ada", age: 36}   # record; rec.name
let pair = (1, "x")        # tuple
let unit = ()              # unit

# Bindings and control flow
let mut count = 0
count := count + 1         # := assigns; == compares
if count > 1 { "big" } else { "small" }
while count < 10 { count := count + 1 }
for x in xs { println(x) }
match pair {
  (1, "x") => println("yes")
  (_, _) => println("no")
}
fn add(a: Int, b: Int) -> Int { a + b }   # one-line function is fine

# ADTs and patterns
type Shape = Circle(Int) | Rect(Int, Int)
fn area(shape: Shape) -> Int {
  match shape {
    Circle(r) => 3 * r * r
    Rect(w, h) => w * h
  }
}

# Generic + trait bound
fn double[T: Add](x: T) -> T { add(x, x) }
fn max_of[T: Ord](a: T, b: T) -> T { if compare(a, b) > 0 { a } else { b } }

# User trait / impl
trait Pretty[T] { fn pretty(x: T) -> Str }
impl Pretty[Int] { fn pretty(x: Int) -> Str { "int:{x}" } }
fn render[T: Pretty](x: T) -> Str { pretty(x) }

# Pipelines, sections, lambdas
xs | where \odd | map (2 *) | sum      # \name, (2 *) section
xs | map (x -> x + 1) | fold(0, \add)  # explicit lambda
xs | each (x -> println(x))
```

Precedence: `|`, `or`, `and`, `not`, comparisons, `+ -`, `* / %`, shifts, `&`,
`^`, `|`, unary (`- not await * & &mut spawn`), postfix (`? .field (args) [i]`).

Other constructs: `mod name { ... }`, `use name::*`, `use a::{b, c}`,
`pub fn/type/trait/variant`, `async fn`, `spawn { ... }`, `await task`,
`return`, `break`, `continue`, `panic("msg")`, `assert(cond)`.

`Option[T]` (`None`/`Some(T)`) and `Result[T, E]` (`Ok(T)`/`Err(E)`) are
built-in; `expr?` propagates them. Typed `for` works on lists and strings.

## Memory, borrowing, linearity

- Strings, lists, bytes, and aggregates are affine: a value can be moved or
  dropped once. Use `clone(x)` when an affine value is needed twice; `len`,
  `str`, `print`/`println`, `type_of`, comparisons, and `&`-taking builtins
  borrow instead of moving. `s := s + "x"` (move and rebind the same name) is
  valid and does not need `clone`.
- `&x` is a shared borrow, `&mut x` requires `let mut`/`&mut`, `*r`
  dereferences, `*r := v` writes through `&mut`. Borrows end at last use
  (NLL-style); returning `&T` from a reference parameter is allowed.
- `linear type Token = Token(u64)` must be consumed exactly once (not dropped
  or copied). Annotate linear record bindings: `let t: Ticket = %{...}`.
- Generic parameters `T` are treated as `Copy`.

## Builtin signatures (`skn doc` is authoritative)

Common functions (flat global names; there are no method calls yet):

```text
println: [T](T) -> ()            print: [T](T) -> ()
str: [T: Show](T) -> Str         show: [T: Show](T) -> Str
type_of: [T](T) -> Str           clone: [T](T) -> T
len: [T](T) -> Int
map: [T, U]([T], (T) -> U) -> [U]
where/filter: [T]([T], (T) -> Bool) -> [T]
each: [T]([T], (T) -> ()) -> ()
fold: [T, U]([T], U, (U, T) -> U) -> U
sum: [T: Sum]([T]) -> T          push: [T]([T], T) -> [T]
range: (Int, Int) -> [Int]       head/last: [T]([T]) -> T
chars: (&Str) -> [Char]          odd/even: (Int) -> Bool
min/max: [T: Ord](T, T) -> T     abs: [T: Num](T) -> T
int: [T: ToInt](T) -> Int        float: [T: ToFloat](T) -> Float
read_file: (Str) -> Str          write_file: (Str, Str) -> ()
read_file_bytes: (Str) -> Bytes  write_file_bytes: (Str, Bytes) -> ()
read_stdin_bytes: () -> Bytes    file_exists: (Str) -> Bool
open: (Str) -> File              create: (Str) -> File
close: (File) -> ()              read: (&File) -> Str
write: (&mut File, Str) -> ()
bytes_len: (&Bytes) -> Int       bytes_get: (&Bytes, Int) -> Int
bytes_slice: (&Bytes, Int, Int) -> Bytes
bytes_concat: (&Bytes, &Bytes) -> Bytes
bytes_to_str: (&Bytes) -> Str
trim: (&Str) -> Str              split: (&Str, Str) -> [Str]
split_whitespace: (&Str) -> [Str]
starts_with/ends_with: (&Str, Str) -> Bool
replace: (&Str, Str, Str) -> Str
slice: (&Str, Int, Int) -> Str   parse_int: (&Str) -> Int
parse_float: (&Str) -> Float
fmt_hex/fmt_bin: (Int) -> Str    fmt_fixed: (Float, Int) -> Str
chan: [T]() -> Chan[T]           send: [T](Chan[T], T) -> ()
recv: [T](Chan[T]) -> T          cancel: [T](Task[T]) -> ()
mutex: [T](T) -> Mutex[T]        mutex_get/set/update
rwlock: [T](T) -> RwLock[T]      rw_read/rw_write
shared: [T](T) -> Shared[T]      shared_get: [T](Shared[T]) -> T
sleep: (Int) -> ()               exit: (Int) -> Never
panic: (Str) -> Never            assert: (Bool) -> ()
```

`skn doc <name>` prints the exact signature including borrows and bounds.
Type names: `Int`, `Float`, `Bool`, `Str`, `Char`, `Bytes`, `()`, `[T]`,
`(A, B)`, `%{field: T, ..R}`, `&T`, `&mut T`, `Linear<T>`, ADTs, `Chan[T]`,
`Mutex[T]`, `RwLock[T]`, `Shared[T]`, `Task[T]`, `File`.
Built-in traits: `Eq`, `Ord`, `Show`, `Add`, `Sub`, `Mul`, `Div`, `Sum`, `Num`,
`ToInt`, `ToFloat`, `Send`, `Sync`, `Iter`, `Index`.

## Logic programming

```skein
rel parent(Str, Str)
fact parent("Alice", "Bob")
fact parent("Bob", "Carol")
rel ancestor(A: Str, B: Str) {
  parent(A, B)
  or (parent(A, M) and ancestor(M, B))
}
table ancestor/2

fn main() {
  solve ancestor("Alice", ?who) | each (sol -> println(sol.who))
}
```

`solve`/`query` return typed solutions; `?var` becomes a solution field
(`sol.who`). Goals support `and`, `or`, `not`, `!`/`cut`, `is`; relations
are pure (no I/O, mutation, or linear values).

## Native-safe rules and pitfalls

- Prefer explicit type annotations on empty lists, generic calls, and linear
  records; native reads types from signatures/annotations.
- Native integers are all 64-bit at runtime; suffixes are parsed but widths are
  not enforced. Arithmetic and shifts are overflow/range checked.
- Native lambdas must be non-capturing; capturing closures are an explicit
  diagnostic in native code (interpreter supports captures). Use a named
  function and explicit arguments.
- `spawn`/`async fn` are fork-based natively; `Task` is linear, so always
  `await` (or `cancel`) a task handle. `Task`/`Chan`/`Mutex`/`RwLock`/`Shared`
  live in a shared mmap arena in native builds.
- `Mutex`/`RwLock` have no guard objects: use `mutex_get`/`mutex_set`/
  `mutex_update`, `rw_read`/`rw_write`; `mutex_update` holds the lock across
  its callback and rejects re-entry.
- `Str` is UTF-8 and indexed by bytes with boundary checks; use `chars(&s)`
  for characters. `&mut` on a string index is rejected. `Bytes` is for raw data;
  `bytes_*` transform functions return a new value.
- Native ELF support in the stdlib covers ELF64 little-endian section headers
  only; no relocations/program headers.
- Interpreter recursion is capped at 512 frames (`call stack overflow`).
- `skn run` type-checks by default; `skn run --no-check` skips it.
- Native builtins may require `&`/`&mut` exactly as `skn doc` shows
  (`bytes_get(&b, i)`, `chars(&s)`, `write(&mut file, s)`).

## Common diagnostics

| Code | Meaning | Fix |
|---|---|---|
| `SKN0001` | lex error | Check escaping/quotes and string `{{`/`}}` |
| `SKN0002` | parse error | Check expression separators, braces, `|` |
| `SKN0101` | unknown name/type | `skn doc name`, check spelling/suggestion |
| `SKN0102` | type mismatch | Add annotation or inspect `skn check` signatures |
| `SKN0103` | wrong arity | Check parameter count |
| `SKN0104` | linearity/borrow | `clone`, end borrows, consume linear values |
| `SKN0106` | attribute/type mismatch | Check `@send`/`@sync` fields |
| `SKN0107` | stack effect | Match pipeline stage inputs/outputs |
| `SKN0108` | pattern | Make `match` exhaustive or fix bindings |
| `SKN0109` | duplicate declaration | Rename or reuse the existing definition |
| `SKN0110` | visibility | `pub` or import with `use` |
| `SKN0113` | trait bound | Add bound/impl for the type |
| `SKN0200` | runtime error | Check panic/exit, bounds, division by zero |
| `SKN0300/0301` | logic/codegen | Check goal shape / unsupported native form |

## Canonical examples to copy from

`examples/hello.kn`, `pipeline.kn`, `adt.kn`, `option.kn`, `result.kn`,
`generics.kn`, `traits.kn`, `borrow.kn`, `borrow_mut.kn`, `linear.kn`,
`modules.kn`, `file_api.kn`, `file_write.kn`, `logic_ancestor.kn`,
`async_tasks.kn`, `async_channel.kn`, `shared_state.kn`, `calculator.kn`,
`hexdump.kn`, `base64.kn`.
