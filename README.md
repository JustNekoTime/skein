# Skein

[![CI](https://github.com/JustNekoTime/skein/actions/workflows/ci.yml/badge.svg)](https://github.com/JustNekoTime/skein/actions/workflows/ci.yml)

**Skein** is an experimental native programming language with a concatenative
core, pipeline syntax, static stack effects, linear and affine types,
Rust-style borrowing, and an integrated logic-programming subsystem.

- **Language:** Skein
- **CLI:** `skn` (aliases: `skein`, `pl`)
- **Source files:** `*.kn`; configuration and manifests: `*.skn`
- **Release:** 0.3.0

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

**Status:** 0.3.0; M10f is complete, including native parity. The lexer,
parser, type checker, interpreter, and native backend cover pipelines,
functions, `let`/`:=`, `if`/`match`/`for`/`while`, ADTs, `Option`/`Result`
and `?`, records, generics, traits, modules, borrows and linear types,
async/tasks, TCP, logic programming, and the byte/file/text/ELF standard
library. Current boundaries are in [docs/limitations.md](docs/limitations.md);
the compact code-generation reference is [docs/llm.md](docs/llm.md).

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

# or install into ~/.local (CLI + aliases only)
./install.sh

# or install the CLI, docs, and man page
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
# skn 0.3.0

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

`skn check` type-checks the program and prints function signatures; `--short`
prints one line per diagnostic, `--json` prints compact JSON on stdout, and
`--quiet` suppresses the success summary. `skn doc [builtin]` (alias
`skn stdlib`) prints exact builtin signatures from the type checker.
`skn run` executes the program in the interpreter; arguments after the source
path are passed to `main(args: [Str])`. `skn build` runs the parser, type
checker, core IR lowering, Cranelift, and the custom ELF linker, and writes a
static executable; `--quiet` suppresses the `build ok` line.

```sh
skn check --short examples/hello.kn
skn check --json examples/hello.kn
skn doc bytes_get
```

## Documentation

- LLM quick reference: [docs/llm.md](docs/llm.md) — start here for code generation
- Known limitations: [docs/limitations.md](docs/limitations.md)
- Implementation history and roadmap: [docs/history.md](docs/history.md)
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

## Known limitations

Current boundaries (native subset, borrow checker edges, concurrency, logic,
stdlib, diagnostics) are listed in [docs/limitations.md](docs/limitations.md).
The compact LLM-facing reference is [docs/llm.md](docs/llm.md).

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

## License

Skein is available under either the MIT license or the Apache License 2.0,
at your option. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup and the
verification gate.
