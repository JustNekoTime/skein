# Skein

[![CI](https://github.com/JustNekoTime/skein/actions/workflows/ci.yml/badge.svg)](https://github.com/JustNekoTime/skein/actions/workflows/ci.yml)

**Skein** is an experimental native programming language with a concatenative
core, pipeline syntax, static stack effects, linear and affine types,
Rust-style borrowing, and an integrated logic-programming subsystem.

- **Language:** Skein
- **CLI:** `skn` (aliases: `skein`, `pl`)
- **Source files:** `*.kn`; configuration and manifests: `*.skn`
- **Release:** 0.2.1

A small taste:

```skein
fn total(xs: [Int]) -> Int {
  xs
    | where \odd
    | map (2 *)
    | sum
}

fn main() {
  println(total([1, 2, 3, 4, 5]))  # 18
}
```

**Status:** M10f is complete, including native parity. The lexer, AST, parser,
tree-walking interpreter, and type inference support pipelines, functions,
`let`/`:=`, `if`, `match`, `for`/`while`, ADT constructors, `Result`/`Option`
with `?`, records, lambdas, sections, numeric suffixes, generic functions,
user-defined `trait`/`impl`, open records, and exhaustiveness checking. Move
semantics, `&T`/`&mut T`/`*`, linear ADTs and records, branch merging,
returning references, NLL in loops/copies/lambdas, nested borrow splitting
across fields and indices, file streaming, and writes at the current file
position are implemented. The native backend covers the standard library,
pipelines and lambdas, `Option`/`Result`/`?`, tuples, nested lists, generic
ADTs and functions, traits, modules, open records, stack effects, file
handles, TCP, `Chan`/`Shared`/`Mutex`, printing, references and borrowing,
aggregate `show`/`str`, shared-arena chunk recycling, native `Drop` and
free-lists, full native ownership for handles/aggregates/containers/`spawn`,
boxed locals, owned and temporary references, native TCP epoll cancellation,
the allocator magazine and coalescing, the shared epoll reactor and eventfd,
multi-error diagnostics and stable error codes, `@send`/`@sync`, function
pointers, namespace aliases, top-down positive SLG tabling, non-capturing
native lambdas, `clone` and borrowing builtins, the base64/hexdump examples,
and stdin bytes. M2e, M3, M4, M5, M6, M7, M8, and M9 are closed.

## Highlights

- **Small static binaries.** `skn build` produces a static ELF for Linux
  x86-64 or ARM64 with no libc and no dynamic linker. The only runtime is a
  compact syscall layer linked into the executable.
- **Own language toolchain.** Cranelift code generation and a custom ELF
  linker are part of the repository; the native path does not invoke the
  system linker.
- **Rust-like memory safety.** Affine and `linear` types, move semantics,
  `&T`/`&mut T`, borrow splitting, and NLL-style lifetimes without a garbage
  collector or `unsafe`.
- **Pipelines with static stack effects.** A concatenative core is exposed
  through readable pipeline syntax and row-polymorphic stack-effect types.
- **Logic programming in the same language.** `rel`/`fact`/`table`, `solve`,
  unification with an occurs check, cut, negation-as-failure, typed
  solutions, and SLG-style tabling for positive strata.
- **Concurrency.** `spawn`/`await`, `async fn`, work-stealing scheduling,
  `Chan[T]`, `Mutex`/`RwLock`/`Shared`, and a TCP API with epoll-based
  cancellation on native builds.
- **Useful byte-level standard library.** `Bytes`, endian helpers, ELF section
  access, text formatting, filesystem calls, base64, and hexdump examples.
- **Projects with a native manifest.** `skn init` scaffolds a project,
  `skein.skn` configures it, and `skn build`, `skn build run`, `skn check`, and
  `skn clean` work from any subdirectory.
- **Verified on two architectures.** 331 tests, clean `clippy`, and all
  examples run natively on x86-64 and ARM64 (the ARM64 build is also tested
  on Termux).

## Installation

```sh
cargo build --release --locked -p pl-cli
./target/release/skn --version

# or install into ~/.local
./scripts/install.sh

# build a release tarball and checksum
./scripts/package.sh
```

See [docs/release.md](docs/release.md) for versioning, artifact layout, and
the release checklist. The full verification gate is `./scripts/verify.sh`
(331 tests, clippy, and every example — nested directories included — built
natively for x86-64 and ARM64).

Skein requires Rust 1.85+ and a Linux x86-64 or ARM64 host. On an ARM64 host,
`skn build` targets ARM64 by default. On x86-64, pass `--target aarch64` to
cross-compile an ARM64 ELF; the resulting binary can be copied to a phone or
another ARM64 Linux system and run directly.

## Projects

```sh
skn init hello
cd hello
skn build run
```

The generated project contains `skein.skn`, `src/main.kn`, and `.gitignore`.
The manifest is a plain Skein record:

```skein
%{
  name: "hello",
  version: "0.1.0",
  entry: "src/main.kn",
  output: "out",
}
```

`skn build` writes `out/bin/hello`. `skn build run` builds and executes it,
`skn build check --effects` type-checks the entry, and `skn clean` removes
generated files. `skn build --help` lists the steps and options. Project
discovery walks up to the nearest `skein.skn`, so commands work from any
subdirectory.

See [docs/projects.md](docs/projects.md) for the manifest schema, discovery
rules, cross-compilation, and the Zig-inspired design notes.

## CLI

```sh
cargo run -p pl-cli -- lex examples/hello.kn
cargo run -p pl-cli -- parse examples/hello.kn
cargo run -p pl-cli -- check examples/pipeline.kn
cargo run -p pl-cli -- run examples/hello.kn
cargo run -p pl-cli -- run examples/pipeline.kn
cargo run -p pl-cli -- build examples/native_hello.kn -o "${TMPDIR:-/tmp}/skein-hello"
"${TMPDIR:-/tmp}/skein-hello"
```

```sh
skn check examples/generics.kn
# identity: [T](T) -> T
# pair: [A, B](A, B) -> (A, B)
# max_of: [T: Ord](T, T) -> T
# double: [T: Add](T) -> T

skn check examples/open_records.kn
# name_of: [R](%{name: Str, ..R}) -> Str

skn check examples/traits.kn
# render: [T: Pretty](T) -> Str

skn check examples/borrow.kn
# add_one: (&Int) -> Int

skn check examples/linear.kn
# consume: (Token) -> u64

skn check examples/borrow_mut.kn
# main: () -> ()

skn check examples/linear_record.kn
# consume: (Linear<%{id: u64}>) -> u64

skn check examples/return_ref.kn
# identity_ref: (&Int) -> &Int

skn check examples/file_api.kn
# main: () -> ()

skn check examples/file_write.kn
# main: () -> ()

skn check examples/borrow_split.kn
# main: () -> ()

skn check examples/file_stream.kn
# main: () -> ()

skn check examples/borrow_nested.kn
# main: () -> ()

skn check examples/borrow_dynamic.kn
# main: () -> ()

skn check examples/linear_loop.kn
# consume: (Linear<%{id: u64}>) -> u64
# main: () -> ()

skn check examples/file_write_modes.kn
# main: () -> ()

skn check examples/stack_effects.kn --effects
# sub: (Int, Int) -> Int
#   effect: (..a Int Int -- ..a Int)
# main: () -> ()
#   effect: (..a -- ..a ())

skn check examples/generic_impl.kn
# main: () -> ()

skn check examples/numeric_overload.kn
# magnitude: [T: Num](T) -> T
# total: [T: Sum]([T]) -> T
# main: () -> ()

skn run examples/logic_ancestor.kn
# Bob
# Carol

skn run examples/logic_grammar.kn
# 2
# 4

skn run examples/async_tasks.kn --threads 4
# 107
# 42

skn run examples/async_parallel.kn --threads 3

skn run examples/async_channel.kn --threads 2
# 42

skn run examples/shared_state.kn --threads 2
# 2
# hello
# shared

skn run examples/modules.kn
# 12
# 9
# square

skn run examples/network/echo_server.kn
# client: nc 127.0.0.1 45678

skn run examples/calculator.kn "2 + 3 * (4 - 1)"
# 2 + 3 * (4 - 1)
# 11

skn run examples/elf_patch.kn
# patched .comment at 0x... -> $TMPDIR/skein_elf_patch_demo.elf

skn --version
# skn 0.2.1

skn build examples/native_hello.kn -o "${TMPDIR:-/tmp}/skein-native-hello"
# build ok: ${TMPDIR:-/tmp}/skein-native-hello
readelf --debug-dump=decodedline "${TMPDIR:-/tmp}/skein-native-hello"
addr2line -e "${TMPDIR:-/tmp}/skein-native-hello" 0x4014f6
skn build examples/native_arith.kn --release -o "${TMPDIR:-/tmp}/skein-native-arith"
# build ok: ${TMPDIR:-/tmp}/skein-native-arith

skn build examples/native_hello.kn --target aarch64 -o "${TMPDIR:-/tmp}/skein-native-arm"
qemu-aarch64-static "${TMPDIR:-/tmp}/skein-native-arm"
# hello, native skein

"${TMPDIR:-/tmp}/skein-native-hello"
# hello, native skein

skn build examples/native_arith.kn -o "${TMPDIR:-/tmp}/skein-native-arith"
"${TMPDIR:-/tmp}/skein-native-arith"
# 120
# 15
```

`skn check` type-checks the program and prints function signatures.
`skn run` executes it in the interpreter; arguments after the source path are
passed to `main(args: [Str])`. `skn build` runs the parser, type checker, core
IR lowering, Cranelift, and the custom ELF linker, and writes a static
executable.

## Implementation history

- **M4a** added the core IR (`pl-ir`), Cranelift code generation
  (`pl-codegen`), and the custom minimal ELF linker. `skn build` produces a
  static x86-64 ELF without libc or the system `ld`. Int, Bool, `()`,
  functions, recursion, `let`/`:=`, `if`, `while`, `break`/`continue`, and
  printing work natively; `_start`, `write`, and `exit` are syscall stubs.
  The ELF is split into RX code, RW data, and RW runtime/heap sections. A
  16 MiB bump allocator and real `Str` values were added, followed by native
  `[Int]`/`[Bool]`/`[Str]` lists, heap-allocated records, monomorphic ADTs
  with tag+payload, `match`, `main(args)`, `panic`, and `exit(code)`. The ELF
  gained section headers `.text/.data/.bss/.runtime/.heap/.shstrtab`.
  `skn build --release` uses Cranelift `opt_level=speed`; `--target aarch64`
  emits a static ARM64 ELF with AArch64 syscall stubs. M4 acceptance passed
  on x86-64 and ARM64 with empty `ldd` output and correct LOAD segments.
- **M2e** added row-polymorphic pipeline stack effects, generic `impl`,
  default methods, and `sum`/`abs`/`int`/`float` overloading.
- **M5** added `rel`/`fact`/`table`, `solve`, unification with an occurs
  check, DFS, cut, `not`, `is`, typed solutions, and tabling for ancestor and
  grammar examples.
- **M6a/M6b** added `spawn`/`await`, `async fn`, a worker pool,
  `skn run --threads N`, `sleep(ms)`, and `Chan[T]` with `send`/`recv`.
  Work stealing (per-worker deques), `Mutex`/`RwLock`/`Shared`, and a minimal
  TCP API (`tcp_listen`/`tcp_accept`/`tcp_read`/`tcp_read_line`/`tcp_write`/
  `tcp_close`) followed.
- **M7** added the interpreter standard library: `read_file`/`write_file`/
  `read_file_bytes`/`write_file_bytes`/`read_stdin_bytes`, `Bytes` with
  `bytes_len`/`bytes_get`/`bytes_slice`/`bytes_concat`/`bytes_patch`,
  `read_u32_le`/`write_u32_le`/`read_u64_le`/`write_u64_le`,
  `elf_is_valid`/`elf_section_exists`/`elf_section_offset`/
  `elf_section_size`/`elf_section_addr`, text functions
  (`trim`/`split`/`replace`/`slice`/`parse_int`/`parse_float`/...),
  `fmt_hex`/`fmt_bin`/`fmt_fixed`, and the `calculator.kn`/`elf_patch.kn`
  demos.
- **M8** added release polish: ELF `.symtab`/`.strtab` with function names,
  an interpreter call stack on runtime errors, full-span diagnostics,
  nearest-name/type suggestions, `skn --version`, and
  [docs/release.md](docs/release.md).
- **M9** added native backtraces: a shadow stack of function names in the
  runtime, `pl_trace_enter`/`pl_trace_leave`, symbols, and
  `file:line:column` in frames on x86-64 and ARM64.
- **M10** added module visibility for functions, types, traits, and enum
  variants (`mod`/`use`/`pub`), cooperative task cancellation (`cancel`),
  nonblocking TCP (`tcp_accept_opt`/`tcp_read_opt`), DWARF v4 line info,
  native `Char` with UTF-8, and string interpolation
  (`.debug_info/.debug_abbrev/.debug_line`). `skn run` type-checks by default;
  `--no-check` disables that. Native stdlib/logic, parallel async, and the
  blocking pool are implemented; the remaining limitations are listed below.

Key decisions: native compilation through Cranelift, a custom ELF linker,
no libc and no `unsafe`; static stack effects, affine + `linear` types, and
borrowing; async + multicore work stealing with explicit `Send`/`Sync`;
logic with cut and tabling. `Task`/`spawn`/`await`, the worker pool,
`Chan[T]`, `Mutex`/`RwLock`/`Shared`, the TCP echo server, and the
fs/bytes/ELF/text/fmt standard library, release polish, ELF symbols, native
backtraces, function modules, cancellation, nonblocking TCP, and DWARF are
already working. The remaining work is mostly around general limitations
(UTF-8 and ELF coverage) and new features.

- Design: [docs/design.md](docs/design.md)
- Grammar: [docs/grammar.md](docs/grammar.md)
- Projects: [docs/projects.md](docs/projects.md)
- Native ELF linker: [docs/linker.md](docs/linker.md)
- Release and packaging: [docs/release.md](docs/release.md)
- Limitations audit: [docs/limitations-audit.md](docs/limitations-audit.md)
- Changelog: [changelog.md](changelog.md)
- M10 work log: [docs/m10-log.md](docs/m10-log.md)

## Build

```sh
cargo build
cargo test
```

## Known limitations (M3)

- Pipelines are typed with row-polymorphic stack effects: values accumulate
  on the stack, each stage consumes the top values, and `..a` is preserved.
  Native lowering supports `map`/`where`/`fold`/`each`, sections, and
  `\name`, but row-polymorphic stack effects (`add`/`dup`) are interpreter-
  only for now.
- Modules (`mod`/`use`) do not have full visibility yet: names coexist
  globally; `pub` is parsed but does not restrict access. (See M10 for the
  current module visibility implementation.)
- NLL covers direct references, copies, loops, `if`/`match`, and saved
  lambdas; complex control flow is conservative, and closures that capture
  references cannot be returned from a function.
- Borrow splitting covers nested fields and indices; a dynamic index
  conflicts with any other borrow of the same root.
- Strings are indexed by bytes with UTF-8 boundary checks; `&mut` on a string
  index is rejected.
- Move state is merged across `if`/`match`; a linear value can be consumed
  when leaving `while true { ...; break }`, while ordinary loops are
  conservative.
- `return` verifies that linear values in scope have been consumed.
- Generic parameters `T` are treated as `Copy`.
- A linear record must be annotated: `let t: Ticket = %{...}`.
- `write` writes at the current position; `append` and `truncate` set the
  mode; `seek` past the end of a file is rejected.
- `sum`, `abs`, `int`, and `float` are not overloaded for every numeric type.

## Known limitations (M4b)

- Native support includes `Int`, `Bool`, `Char`, `Str`, `Bytes`, lists
  (including `[[T]]`), records, monomorphic and generic ADTs, tuples,
  pipelines/lambdas, `Option`/`Result`/`?`, and file handles.
- Native `match` supports ADT, tuple, list, or-, and literal patterns; a
  failing guard falls through to the fallback branch.
- `panic` exits with code 101; `exit(code)` uses the requested code in
  0..255.
- `main` receives `[Str]` arguments; argv[0] is dropped and the environment
  is not passed to `main`.
- Output before `exit`/`panic` is not lost in either the interpreter or
  native builds.
- Lists and records support nested elements; empty literals work when the
  type is known (annotation or parameter).
- Native interpolation supports Str/Int/Bool/Char/Float/Bytes, `{{`/`}}`,
  and Int format specs (`{n:08x}`).
- All native integers are 64-bit; width suffixes are currently ignored.
- Add/sub/mul/div/mod and shifts are checked natively and report a `panic`
  diagnostic; `i8`/`i16`/`i32`/`u*` are still 64-bit.
- `println`/`print` natively print scalars, `Bytes`, tuples, records, lists,
  and ADTs; `show`/`str` build strings for the same types. Interpolation
  supports scalars, Int format specs (`x`/`X`/`b`/`o`, zero-padding), and
  `b"..."` for Bytes.
- The ELF is split into RX code, RW data, and RW runtime/heap; section
  headers `.text/.data/.bss/.runtime/.heap/.symtab/.strtab/.shstrtab` exist.
- ARM64 is supported for the whole current native subset (tested through
  qemu-aarch64).
- DWARF/line info, envp/auxv, static TLS, and fatal signal handlers exist.
- The allocator is a per-process free-list plus bump allocation; task chunks
  are reused through an arena, and native `Drop` frees owned heap values.
  Shared-arena deep-copy values live until process exit.
- The runtime provides `_start`, `write`, `exit`, printing, heap,
  argv/envp/auxv, TLS, signals, and `panic`; there is no unwinding, and the
  panic backtrace uses the shadow stack added in M9.
- Target platforms are Linux x86-64 and ARM64; envp/auxv, TLS, and fatal
  signals were added in M10f.9.
- `skn run` still uses the interpreter; `skn build` uses the native path.

## Known limitations (M5)

- Positive tabling strata use top-down SLG with suspension/resumption and
  answer restraint; strata with `cut`/`not` fall back to SCC-level bottom-up
  evaluation. This is sufficient for `ancestor` and grammar examples.
- `query goal` is an alias for `solve goal`.
- Trailing `?` variables are typed as solution fields; unbound query
  variables are filtered out.
- Relations are pure: I/O, mutation, and linear values are absent from logic
  clauses by construction.
- The native backend lowers static `solve` to `[record]`; the engine lives in
  `pl-logic`.

## Known limitations (M6)

- The work-stealing pool operates at the task level (per-worker deque +
  steal), not with stackless coroutines: migration does not happen inside
  `await`.
- `Task` is linear: the handle must be awaited; dropping a task without
  `await` is an error.
- The `Mutex`/`RwLock` API is simplified to `get`/`set`/`update`, with no
  guard objects; `Shared` is immutable.
- `tcp_accept`/`tcp_read`/`tcp_read_line`/`tcp_write` can be interrupted by
  `cancel` through the persistent epoll reactor with eventfd.
- Native async is fork-based: `spawn`/`async fn` run in separate processes
  and results are passed through a pipe.
- `--threads N` sets the worker count; the default is
  `available_parallelism`.

## Known limitations (M7)

- The standard library is implemented as interpreter builtins, not as
  `pl-std` modules; namespaces support `mod`/`use`/`pub`, group imports, and
  aliases, but there are no runtime module objects.
- `Bytes` is affine: reading functions take `&Bytes`, and transforming
  functions (`bytes_patch`, `write_u32_le`, ...) return a new `Bytes`; this
  is a copy, not an in-place mutation.
- The ELF parser supports only ELF64 little-endian and the section table;
  program headers, relocations, and in-place writes are not implemented.
  `elf_patch.kn` writes a copy to the temporary directory (`TMPDIR`, or
  `/tmp`) and does not run the patched file.
- `read_file`/`write_file` use UTF-8 `Str`; arbitrary bytes go through
  `read_file_bytes`/`write_file_bytes`.
- The calculator supports integer `+`, `-`, `*`, `/`, unary minus, and
  parentheses in a single line; Float is not supported. Division by zero
  panics.
- `skn run` executes the interpreter on a thread with a larger stack
  (128 MiB); deep recursion is limited by `MAX_CALL_DEPTH = 512` and reports
  "call stack overflow".
- The native backend lowers ELF sections, endian, fs/Bytes, and text/fmt;
  async is fork-based. `skn build` without `--target` selects the host
  architecture; an ARM64 binary can be built on x86-64 and run on Termux.

## Known limitations (M8)

- ELF symbols (`.symtab`/`.strtab`) provide function names for `nm` and
  `readelf`; DWARF/line tables were added in M10c.
- The interpreter backtrace points at the function declaration, not at the
  exact instruction.
- Diagnostics collect several independent errors per `skn check` (by
  declaration/function), print a span/suggestion, and use the stable codes
  `SKN0001`/`SKN0002`/`SKN0100`/`SKN0101`/`SKN0103`/`SKN0105`/`SKN0106`/
  `SKN0107`/`SKN0200`/`SKN0300`/`SKN0301`/`SKN0400`; within a function, errors are
  collected at statement level.
- Module visibility is enforced since M10d.
- Native ELF/text/logic are lowered; async is fork-based and the blocking
  pool is implemented.
- TCP: nonblocking primitives, a shared epoll reactor with eventfd, and a
  blocking pool for fs.

## Known limitations (M9)

- The native backtrace stores names in a shadow stack (4096 frames) and
  prints them on `panic`; this is not DWARF and does not recover frames from
  frame pointers.
- Native stack depth is limited to 4096 frames; when full, new frames are
  silently not added.
- Frame names are supplied by `skn build`; when codegen is called directly
  without `trace_names`, only function names are printed.
- DWARF line tables were added in M10c; native ELF/logic and parallel async
  were closed in M10f.

## Known limitations (M10)

- Module visibility is enforced for functions, types, traits, and variants;
  trait methods remain global names.
- `cancel` interrupts blocking TCP through the shared epoll reactor and
  eventfd; blocking fs calls are cancelled through the blocking pool/SIGTERM
  (the fs thread itself runs to completion).
  Native TCP keeps one epoll fd per process, uses cached registration
  (MOD -> DEL+ADD), and wakes through eventfd; without eventfd it falls back
  to 5 ms polling, with eventfd to 1 s.
- `tcp_accept_opt`/`tcp_read_opt` are nonblocking primitives; the shared
  epoll reactor is used by the blocking variants.
- DWARF marks function starts, not every instruction; variable locations and
  DWARF expressions are absent.
- Native async is fork-based: the heap lives in a shared mmap arena, so
  values are visible across tasks; task metadata lives in per-process slots.
  Task chunks are returned to the free-list and reused.
- Native `solve` is evaluated statically; non-ground `not` is allowed as
  negation-as-failure.
- Native `Drop` frees owned values in the per-process heap (strings, lists,
  records, ADTs, parameters, unused locals), handle blocks for
  `Shared`/`Mutex`/`RwLock`/`Chan`, and boxed function locals containing
  references. Handles in aggregates/containers/`spawn` are cloned with a
  refcount; getters copy into the heap, while set/write/recv/update free the
  old arena value; list builtins free/clone elements;
  `ListConcat`/`StrConcat` free temporary containers/strings. Native TCP
  uses a shared epoll fd with cached registration and eventfd wakeups on
  `cancel`; without eventfd it uses 5 ms polling, with eventfd a 1 s
  fallback. `cancel` gives a task up to 20 ms to exit cooperatively, then
  sends SIGTERM; fs calls are still not interrupted. The allocator uses a
  per-task magazine of up to 256 B and an address-ordered free-list with
  two-sided coalescing/top-rewind; the shared arena uses a sorted free-list
  with coalescing.
- Native text: `slice` checks UTF-8 boundaries, `trim` and
  `split_whitespace` understand Unicode whitespace; `split("")` and
  `replace("", ...)` match Rust.

## Repository layout

Crate names keep the historical `pl-` prefix; the installed CLI is `skn`.

```text
crates/
  pl-lexer/    # tokens, spans, lexer
  pl-diagnostics/ # shared `Span`, typed `ErrorCode`, `Diagnostic`
  pl-ast/      # AST
  pl-parser/   # recursive descent, diagnostics
  pl-types/    # M2-M8: HM, ADTs, traits, records, move/linear/borrow/NLL, stdlib
  pl-interp/   # M1-M8 tree-walking interpreter, async, logic, stdlib, tracing
  pl-logic/    # M5: relations, unification, SLG tabling
  pl-ir/       # M4a: core IR and lowering from the AST
  pl-project/  # `skein.skn` manifest, project discovery, build paths
  pl-codegen/  # Cranelift, x86-64/ARM64 syscalls/backtraces, DWARF, ELF linker
  pl-cli/      # CLI: lex / parse / check / run / build, differential test
docs/
  design.md    # language design and architecture
  projects.md  # project manifest, build steps, Zig-inspired design notes
  grammar.md   # current grammar
  linker.md    # native ELF linker
  release.md   # 0.1 release checklist
  limitations-audit.md  # discovered limitations and fixes
  m10-log.md   # M10 work log: what/why/result/time
examples/
  hello.kn
  base64.kn
  hexdump.kn     # file/stdin, offset, hex, ASCII
  pipeline.kn
  factorial.kn
  match.kn
  loops.kn
  adt.kn
  result.kn
  option.kn
  numeric.kn
  generics.kn
  open_records.kn
  traits.kn
  borrow.kn
  borrow_mut.kn
  linear.kn
  linear_record.kn
  return_ref.kn
  file_api.kn
  file_write.kn
  file_stream.kn
  file_write_modes.kn
  borrow_split.kn
  borrow_nested.kn
  borrow_dynamic.kn
  linear_loop.kn
  nll.kn
  native_hello.kn
  native_arith.kn
  native_adt.kn
  native_strings.kn
  stack_effects.kn
  generic_impl.kn
  numeric_overload.kn
  logic_ancestor.kn
  logic_features.kn
  logic_grammar.kn
  async_tasks.kn
  async_parallel.kn
  async_channel.kn
  shared_state.kn
  modules.kn
  calculator.kn
  elf_patch.kn
  network/echo_server.kn
crates/pl-parser/tests/
  examples.rs  # every example must parse (recursive)
crates/pl-cli/tests/
  differential.rs  # interpreter and native backend must agree on every example
```

## Roadmap

- [x] M1: tree-walking interpreter, `hello.kn`, pipelines, `match`.
- [x] M1.5: `for`/`while`, ADT constructors, `Result`/`Option` + `?`.
- [x] M2a: numeric suffixes, HM inference, ADT/records/aliases, `skn check`.
- [x] M2b: generic functions and built-in trait bounds.
- [x] M2c: row-polymorphic open records and exhaustiveness checking.
- [x] M2d: user-defined `trait`/`impl` with dynamic dispatch.
- [x] M2e: row-polymorphic stack effects, generic impl/default methods,
  `sum`/`abs`/`int`/`float` overloading.
- [x] M2e-polish: `mod`/`use` visibility (M10d); namespaces with qualified
  names, group imports, and aliases.
- [x] M3a: move semantics, `&`/`&mut`/`*`, linear ADTs, borrow checker.
- [x] M3b: branch merging, mutation through `&mut`, linear records.
- [x] M3c: returning references from ref parameters (elided lifetimes).
- [x] M3d: explicit `'a`, NLL-lite, linear File API.
- [x] M3e: NLL for saved references, File write.
- [x] M3f: borrow splitting by fields, file streaming.
- [x] M3g: NLL in loops/copies/lambdas, nested splitting, write at position.
- [x] M3h: dynamic indices/strings, linear loops and `return`,
  append/truncate.
- [x] M4a: core IR, Cranelift, syscall runtime, ELF linker, hello/arith.
- [x] M4b.1: `println(Bool)`, separate RX/RW segments.
- [x] M4b.2a: bump allocator, `Str` values, concat/len/eq, dynamic println.
- [x] M4b.2b: `[Int]`/`[Bool]`/`[Str]` lists, indexing, `len`, `for`.
- [x] M4b.2c: closed records, field layout, access/passing/return.
- [x] M4b.2d: monomorphic ADTs, constructors, `match`, guards.
- [x] M4b.2e: `main` arguments, `panic`, native ADT/string examples.
- [x] M4c.1: section headers, `exit(code)`, native exit code.
- [x] M4c.2a: `skn build --release`, Cranelift `opt_level=speed`.
- [x] M4c.2b: ARM64 ELF, AArch64 runtime stubs, qemu test.
- [x] M4: acceptance passed on x86-64 and ARM64.
- [x] M4-polish/DWARF: native line info (M10c).
- [x] M5: logic with cut, typed solutions, and tabling.
- [x] M6a: `spawn`/`await`, `async fn`, worker pool, `--threads N`, sleep.
- [x] M6b: `Chan[T]`/`send`/`recv` between tasks.
- [x] M6-polish: work stealing, `Mutex`/`RwLock`/`Shared`, TCP echo server.
- [x] M6-runtime-polish: nonblocking TCP and task cancellation (M10b).
- [x] M10b/M10f.8: nonblocking TCP, epoll-wait, blocking TCP cancellation.
- [x] M6-runtime-polish: parallel native async, blocking pool, native TCP
  epoll-wait.
- [x] M7: fs/bytes/ELF/text/fmt stdlib, calculator, and safe ELF patcher.
- [x] M8: release polish - symtab, backtrace, diagnostics, `skn --version`.
- [x] M9: native backtrace via shadow stack, source frame names.
- [x] M10a: module visibility for functions, types, traits, and variants
  (`mod`/`use`/`pub`).
- [x] M10b: task cancellation, nonblocking TCP.
- [x] M10c: DWARF v4 line info for native.
- [x] M10d: function/type/trait/variant visibility completed.
- [x] M10e: native Char/UTF-8 and Str interpolation.
- [x] M10f.1: native Int interpolation.
- [x] M10f.2: native Bool/Char interpolation.
- [x] M10f.3: native nested ADTs/records.
- [x] M10f.4: native Float, Float containers, and Float interpolation.
- [x] M10f.5: native format specs (`x`/`X`/`b`/`o`, zero-padding).
- [x] M10f.6: native Bytes, printing/interpolation, and containers.
- [x] M10f.7: native fs (`read_file*`/`write_file*`/`file_exists`).
- [x] M10f.8: epoll-wait and blocking TCP cancellation.
- [x] M10f.9: envp/auxv, static TLS, and fatal signals.
- [x] M10f.10: table stratification and delayed negation.
- [x] M10f.11: native sequential async, sleep/cancel, assert/fmt.
- [x] M10f.12: native text builtins (`trim`/`starts_with`/`ends_with`/
  `parse_int`).
- [x] M10f.13: persistent epoll reactor with eventfd.
- [x] M10f.14: SLG-style delta tabling with stratification.
- [x] M10f.15: native endian operations and ELF magic.
- [x] M10f.16: native ELF sections (`elf_section_*`).
- [x] M10f.17: native text remainder (`slice`/`replace`/`parse_float`/
  `fmt_fixed`/`split*`).
- [x] M10f.18: native logic (`solve` -> `[record]`).
- [x] M10f.19: parallel native async (`spawn`/`async fn`/`await`/`cancel`).
- [x] M10f.20: blocking pool and blocking fs cancellation.
- [x] M10f.21: SLG-style suspension/resume tests.
- [x] M10f complete.
- [x] Project system: `skn init`, `skein.skn`, project build steps, and
  `docs/projects.md`.

## License

Skein is available under either the MIT license or the Apache License 2.0,
at your option. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup and the
verification gate.
