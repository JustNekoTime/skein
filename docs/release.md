# Skein - release, packaging, and installation

Current version: **0.3.0**. This is a minor release on top of 0.2.1: a
statically typed language with an interpreter, a native x86-64/ARM64 backend,
and a project system. It hardens the runtime and the diagnostics, and it is
still pre-1.0 and not a production runtime.

## Versioning

- SemVer: `MAJOR.MINOR.PATCH`.
- Before `1.0`, minor versions (`0.x`) may contain incompatible language or
  standard-library changes; these are listed in `changelog.md`.
- Patch versions contain fixes without intentional breaking changes.
- The version is set in `Cargo.toml` (`[workspace.package] version`) and
  printed by `skn --version` together with the short git commit and profile:
  `skn 0.3.0 (38f0d1a, release)`. This makes stale binaries easy to spot.
- Release tag: `vX.Y.Z`.

## Artifacts

`scripts/package.sh` builds a host release and names it by the host target
(for example `skein-0.3.0-aarch64-linux-android` on Termux):

```text
dist/
  skein-<version>-<host-target>/
    bin/skn
    LICENSE-APACHE
    LICENSE-MIT
    README.md
    changelog.md
    CONTRIBUTING.md
    SHA256SUMS
    share/doc/skein/*.md
    share/examples/skein/examples/*.kn
    share/man/man1/skn.1
  skein-<version>-<host-target>.tar.gz
  skein-<version>-<host-target>.tar.gz.sha256
```

The 0.3.0 GitHub release ships `aarch64-linux-android` (Termux) and
`x86_64-unknown-linux-musl` (static Linux, built by cross-compiling the
compiler itself with the matching prebuilt musl standard library) tarballs.

The tarball is deterministic as far as the toolchain allows: files are
sorted, `--mtime` comes from the latest git commit, and owner/group are 0.
The binary is stripped when `strip` is available. A SHA-256 checksum is
published; when `SKEIN_GPG_KEY` is set, `package.sh` also creates a detached
ASCII-armored signature `*.tar.gz.asc`.

## Building from source

```sh
cargo build --release --locked -p pl-cli
./target/release/skn --version
```

Requirements: Rust 1.85+, Linux x86-64 or ARM64. Both Cranelift backends are
compiled in, so `skn build --target x86_64` and `skn build --target aarch64`
work from either host, while the CLI itself remains a host binary. By default,
`skn build` selects the host architecture (x86-64 or ARM64).

## Installation

From source:

```sh
./scripts/install.sh
# or
PREFIX=/usr/local sudo ./scripts/install.sh
```

The default prefix is `~/.local`:

```text
$PREFIX/bin/skn
$PREFIX/share/doc/skein/*.md
```

Flags: `--prefix DIR`, `--skip-build`, `--uninstall`. The man page
`share/man/man1/skn.1` is installed as well.

### Termux / ARM64

Cross-compiling a program from an x86-64 host:

```sh
skn build examples/base64.kn --target aarch64 -o base64-arm64
# copy base64-arm64 to the phone and run it
```

Building the compiler itself on Termux:

```sh
pkg install rust clang
cargo build --release --locked -p pl-cli
./target/release/skn build examples/base64.kn -o base64-arm64
./base64-arm64 "Hello"
```

On an ARM64 host, `skn build` without `--target` emits an ARM64 ELF.

From a tarball:

```sh
TARGET=aarch64-linux-android  # or x86_64-unknown-linux-musl
tar -xzf "skein-0.3.0-$TARGET.tar.gz"
sudo install -m755 "skein-0.3.0-$TARGET/bin/skn" /usr/local/bin/skn
sudo cp -R "skein-0.3.0-$TARGET/share/doc/skein" /usr/local/share/doc/
```

Checksum verification:

```sh
sha256sum -c "skein-0.3.0-$TARGET.tar.gz.sha256"
```

## Packaging

```sh
./scripts/package.sh              # build a release and package it
./scripts/package.sh --skip-build # package an existing target/release/skn
make package
```

Artifacts are written to `dist/` (ignored by git).

## Pre-release verification

```sh
./scripts/verify.sh
# or
make verify
```

`verify.sh` runs:

- `cargo fmt --all -- --check`;
- `cargo clippy --all-targets -- -D warnings`;
- `cargo test`;
- `skn check`/`skn run` for every `examples/*.kn`;
- native build/run of every example on x86-64 and, when a
  `qemu-aarch64-static` or `qemu-aarch64` emulator is available, on ARM64;
- a release build (`cargo build --release --locked -p pl-cli`) and smoke
  tests for `target/release/skn run`/`build` on `base64.kn` (x86-64 and
  ARM64).

Current development gate: **363 tests**, clean clippy, and every example
passes natively on the host architecture. The 0.1.0 release shipped with 313
tests; 0.2.0 added 17 project-system tests; 0.2.1 added one cross-target build
test; 0.3.0 adds 31 (runtime hardening, diagnostics, host-architecture native
tests, fuzz and code-category tests).

## What is in 0.3.0

A hardening release: the language surface is unchanged, the runtime, the
diagnostics and the backend stopped lying.

- **Runtime:** ten interpreter defects that turned a recoverable error into a
  hang, a killed process or an out-of-memory abort. `recv`/`await`/`cancel` wait
  in slices with cancellation checks (`cancel` is bounded and detaches an
  unresponsive task), the blocking pool contains panics, locks are poison
  tolerant and acquisition is cancellable, `mutex_update` reports reentry instead
  of deadlocking, TCP reads wait outside the stream lock (`MSG_DONTWAIT`,
  `accept4`), the epoll reactor is thread-local and tolerates `EEXIST`, and there
  are ceilings for `range`, file reads, TCP lines and the task queue.
- **Diagnostics:** new `pl-diagnostics` crate owning `Span`, a typed `ErrorCode`
  and one `Diagnostic`; the lexer, parser, type checker, project loader and
  interpreter no longer keep private copies. Codes `SKN0100`–`SKN0114` cover
  unknown names, type mismatch, arity, linearity, attributes, effects, patterns,
  duplicates, visibility, malformed declarations, logic clauses, trait bounds and
  inference. Unification failures are typed, not classified by message text.
- **Native backend:** `os_raise` refuses `SIGKILL`/`SIGSTOP`, `range` is checked
  before the stub allocates, reads report the interpreter's ceilings, an exhausted
  runtime heap prints `out of memory: the runtime heap is exhausted` instead of
  exiting silently, and `elf_section_info` uses checked arithmetic.
- **Testing:** `differential.rs`, `native_build.rs` and the codegen tests are no
  longer gated to x86-64 — they build for `Target::host()`, so the 47-case
  differential comparison runs on ARM64 too (363 tests versus 331). The lexer and
  parser gained property tests (deterministic xorshift, arbitrary input, truncated
  prefixes).
- **Unicode identifiers** work as `docs/grammar.md` always claimed: the lexer
  accepts Unicode letters/digits and the type checker uses the same rule for
  interpolation.
- **Structure:** ~7900 lines moved out of the four god files into focused modules —
  `pl-codegen` (`linker.rs`, `inst/` with 18 files), `pl-ir` (`builtins/` with 6),
  `pl-types` (`borrow.rs`, `stdlib.rs`, `logic.rs`, `impls.rs`, `infer/`) and
  `pl-cli` (`project.rs`, `build.rs`, `diagnostics.rs`, leaving a 149-line `main.rs`).
  Behaviour is unchanged; every step passed the full gate.
- Docs: README's eight per-milestone "Known limitations" sections collapsed into
  one current list, `docs/design.md` no longer calls existing crates "planned" and
  scopes its "no libc" claim to generated binaries, and `docs/handoff.md` is gone
  (its backlog lives in `docs/limitations-audit.md`).

## What is in 0.2.1

- Termux/Android portability: `cargo test` no longer hardcodes `/tmp`; the
  file, stream, write-mode, and ELF examples use `TMPDIR` with a `/tmp`
  fallback; `scripts/verify.sh` writes to `$TMPDIR`.
- Cross-compilation works in both directions: the `x86` Cranelift backend is
  now enabled, so `skn build --target x86_64` succeeds on ARM64 hosts.
- Added a CLI regression test that builds an ELF for both supported targets
  on either host and checks the ELF machine field.
- Release artifacts: `skein-0.2.1-aarch64-linux-android.tar.gz` (Termux) and
  `skein-0.2.1-x86_64-unknown-linux-musl.tar.gz` (static Linux).

## What is in 0.2.0

- Lexer, parser, AST, and diagnostics with file:line:column and spans.
- HM type inference, ADTs, records, trait/impl, generics, and stack effects.
- Move/borrow/NLL, linear types, `&`/`&mut`, and owned references.
- Interpreter: pipelines, `spawn`/`await`, `async fn`, `Chan`,
  `Mutex`/`RwLock`/`Shared`, and logic with cut/tabling.
- Interpreter standard library: fs/bytes/ELF/text/fmt.
- Native backend: Cranelift, custom ELF linker, x86-64 and ARM64,
  `.text/.data/.bss/.runtime/.heap/.symtab/.strtab`.
- Native backtraces, DWARF v4 line info, and ELF symbols.
- Native ownership: Drop/free-list, shared arena, handle refcount,
  aggregates/containers/`spawn`, boxed locals, and owned references.
- TCP with epoll-wait and cancellation; nonblocking TCP.
- Logic: non-ground answer tables, answer subsumption/compaction.
- Grammar: `docs/grammar.md`; linker: `docs/linker.md`.
- Project system: `skn init` / `skn new`, `skein.skn` (a Skein record
  manifest), project discovery from subdirectories, and project build steps
  `install`, `run`, `check`, and `clean`.
- `skn build --help`, `--release`, `--target`, `-o/--output`, and
  `out/bin/<name>` output layout; `skn clean`.
- `docs/projects.md` with the manifest schema and Zig-inspired design notes.

## Known limitations in 0.3.0

- The native backend does not cover the whole language; logic is evaluated
  statically, and ELF patching goes through a standard-library copy.
- UTF-8: strings are indexed by bytes and `Char` by code point; there are no
  grapheme clusters, and `&mut` on a string index is rejected.
- Allocator: a 256 MiB runtime heap segment and a 64 MiB shared arena; no
  per-thread caches or compaction.
- ELF standard library: ELF64 little-endian and the section table only; no
  program headers or relocations in the API.
- The TCP API is blocking (nonblocking primitives are available); fs
  cancellation uses SIGTERM after a grace period rather than cooperative
  cancellation.
- Diagnostics: multiple errors per independent declaration/function and per
  statement inside a function; stable codes
  `SKN0001/SKN0002/SKN0100/SKN0101/SKN0103/SKN0105/SKN0106/SKN0107/SKN0200/SKN0300/SKN0301/SKN0400`.
- Modules: `mod`/`use`/`pub`, group imports/aliases, and qualified names;
  there are no runtime module objects.
- `@send`/`@sync` check functions and types; generic types get a conditional
  marker impl.
- Function types `fn(T) -> R`: named function pointers and non-capturing
  lambdas work natively; capturing closures are not supported.
- The project manifest is data-only. There are no dependencies, lockfile,
  `build.kn` custom steps, build graph caching, `skn test`, or `skn add` yet.
- There is no dependency manager, REPL, or LSP yet.

## Release checklist

1. Update the version in `Cargo.toml`.
2. Update `changelog.md`, `docs/m10-log.md`, and `docs/release.md`.
3. Run `./scripts/verify.sh`.
4. Commit the release changes.
5. Run `./scripts/package.sh` from the release commit.
6. Check `tar -tzf`, `sha256sum -c`, `skn --version`, and installation into a
   temporary `PREFIX`.
7. Tag `vX.Y.Z` and publish each tar.gz + `.sha256` (and the source).
