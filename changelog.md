# Changelog

Times are local (UTC+05). Entries are added as work proceeds; each records
what changed and why.

## 2026-12-10 — Skein 0.3.0 hardening release

A minor release on top of 0.2.1: no language or standard-library surface was
removed, but the runtime and the diagnostics stopped hiding failures.

- **Runtime (10 fixes, item 3 of the audit):** `recv`/`await` wait in 50 ms slices
  with `check_cancelled` instead of blocking under a channel mutex or on a join;
  `cancel` is bounded (500 ms), detaches an unresponsive target and does not join
  the caller's own handle; the blocking pool contains job panics; pools and user
  mutexes are poison tolerant; lock acquisition is cancellable and `RwLock` is
  poison tolerant; `mutex_update` reports reentry instead of deadlocking;
  `tcp_read`/`tcp_read_line`/`tcp_write`/`tcp_accept` wait outside the lock and use
  `MSG_DONTWAIT`/`accept4`; the epoll reactor is thread-local, tolerates `EEXIST`
  and reads every ready event; ceilings for `range` (1M), `read_file*` (512 MiB),
  `tcp_read_line` (1 MiB) and the task queue (16384); `elf_section_info` is
  `checked_*`; `os_raise` refuses `SIGKILL`/`SIGSTOP`.
- **Native parity:** the same guards exist in `pl-codegen` (`os_raise`, `range`
  before the stub allocates, read ceilings), and an exhausted runtime heap prints
  `out of memory: the runtime heap is exhausted` instead of exiting silently.
- **Diagnostics:** new `pl-diagnostics` crate with `Span`, a typed `ErrorCode` and
  one `Diagnostic`; `LexError`/`ParseError`/`TypeError`/`ManifestError` are
  aliases for it and `RuntimeError` stores a code. Every type-checker site now
  carries a category (`SKN0101`–`SKN0114`: unknown name, mismatch, arity,
  linearity, attributes, effect, pattern, duplicate, visibility, declaration,
  logic clause, trait bound, inference); `SKN0100` is a reserved fallback that
  nothing emits. Unification failures are typed (`UnifyError`), not matched by
  message text. `CheckOutput` lost its parallel `functions`/`effects` vectors.
- **Testing:** `differential.rs`, `native_build.rs` and the codegen tests build for
  `Target::host()`, so native tests and the 47-case differential comparison run on
  ARM64 (the previous gate counted them as passing while running nothing). The
  lexer and parser gained property tests with a deterministic xorshift (arbitrary
  input, truncated prefixes, determinism, stage codes). Fixes for two flaky tests
  (`runs_nonblocking_tcp` marker file, `pl-project` canonicalised root) and for
  hard-coded `/tmp` paths in the `pl-types` tests.
- **Unicode identifiers:** the lexer accepts Unicode letters and digits (it was
  ASCII-only) and `pl-types` uses the same rule in interpolation, so
  `docs/grammar.md`, the lexer and the type checker agree.
- **Structure:** ~7900 lines moved out of four god files into focused modules:
  `pl-codegen` (`linker.rs` 955, `inst/` 18 files from a 1690-line instruction
  match), `pl-ir` (`builtins/` 6 files), `pl-types` (`borrow.rs`, `stdlib.rs`,
  `logic.rs`, `impls.rs`, `infer/` 4 files) and `pl-cli` (`project.rs`, `build.rs`,
  `diagnostics.rs`; `main.rs` is 149 lines). No behaviour change; the full gate ran
  after every step.
- **Tooling:** `runtime/gen_offsets.py` is host independent (assembles both targets
  with `clang -target` and reads the objects with a small Python ELF reader, since
  the host binutils only understands its own architecture); the regenerated aarch64
  stubs and `offsets.rs` reproduce the committed bytes exactly.
- **Docs:** README's eight per-milestone limitation sections became one current
  list; `docs/design.md` stopped calling existing crates "planned" and scopes its
  "no libc" claim to generated binaries; `docs/handoff.md` is removed and its
  backlog lives in `docs/limitations-audit.md`.
- **Result:** 363 tests, clean clippy and fmt, `./scripts/verify.sh` green (run
  stage by stage in this environment), MSRV 1.85 re-verified on ARM64/musl.

## 2026-12-09 01:20–02:10 — Native out-of-memory errors are no longer silent

The runtime stubs never allocated without bound — every allocation checks
`HEAP_END` first — but the failure path (`.fs_oom`, `.fs_oom_a`) exited with code 1
and printed nothing, so a native `read_file` of a file larger than the 16 MiB heap
looked like a crash.

- both stubs write `out of memory: the runtime heap is exhausted` to stderr before
  exiting; this covers `read_file`, `read_stdin`, `tcp_read_line` growth and every
  other allocation failure
- `reports_heap_exhaustion_when_reading_a_large_file` covers it on the host
  architecture (sparse 16 MiB + 1 file, so the test writes no data)
- `runtime/gen_offsets.py` is now host independent: it assembles both targets with
  `clang -target` and reads the objects with a small Python ELF reader instead of
  `objcopy`/`objdump`/`nm`/`readelf` (the host binutils only understands the host
  architecture — GNU `as --64` does not exist on aarch64, and Alpine's `objcopy`
  refuses to read the x86-64 object). The regenerated aarch64 blob and `offsets.rs`
  reproduce the committed ones byte for byte; the x86-64 blob differs only in
  alignment NOP encodings (`0F 1F` vs `90`), with every symbol offset unchanged.
- `runtime/build.sh` is the single entry point (both targets + `offsets.rs`);
  `build_aarch64.sh` is an alias
- Result: 363 workspace tests, clippy and fmt clean.

## 2026-12-08 23:00–23:50 — `pl-diagnostics`: one diagnostic type, typed codes

- New crate `pl-diagnostics`: `Span` (moved out of `pl-lexer` and re-exported, so
  no import changed), `ErrorCode` (typed, wire form `SKN0001`…`SKN0400`) and
  `Diagnostic { code, message, span }`.
- The lexer, parser, type checker, project loader and interpreter no longer keep
  their own copy of that struct: `LexError`, `ParseError`, `TypeError` and
  `ManifestError` are aliases for `Diagnostic`, and `RuntimeError` stores an
  `ErrorCode`. `Diagnostic::lex/parse/type_error/manifest` choose the code, so a
  hard-coded code string cannot drift from the constructor.
- Codes compare with their wire form (`code == "SKN0101"`), so existing
  assertions and the CLI keep working, and a test pins every code so renaming one
  has to be deliberate.
- `CheckOutput` dropped its parallel `functions`/`effects` vectors (zipped by
  index in the CLI) for one `Vec<CheckedFunction { name, signature, effect }>`.
- The long tail of type errors still reports the generic `SKN0100`: giving each of
  the 152 type-checker sites its own code is a separate pass over message design.
- Result: 356 workspace tests, clippy and fmt clean.

## 2026-12-08 22:10–22:45 — Backend parity for the runtime guards

The interpreter learned a set of guards; the native backend still emitted the
unguarded operations, so the same program could report an error in one backend
and kill the process in the other.

- `os_raise`: the signal is checked before it is raised — the same `1..=SIGRTMAX`
  range and the same SIGKILL/SIGSTOP refusal as the interpreter, so `os_raise(9)`
  is an error instead of a dead process.
- `range`: checked before the stub allocates — `end - start` overflow and the
  1M-item ceiling, so `range(0, 2000000)` fails in both backends.
- `read_file`/`read_file_bytes`, `read_stdin_bytes` and `tcp_read_line` report the
  interpreter's ceilings (512 MiB / 512 MiB / 1 MiB). These are post-hoc checks:
  the hand-written stubs already read the data, and bounding the read itself needs
  `runtime/stubs.s` plus regenerated offsets (`gen_offsets.py` needs python).
  Recorded as a known gap in `docs/limitations-audit.md`.
- New `emit_guard`/`emit_len_guard` helpers in `pl-codegen`; `guards_uncatchable_signals_and_unbounded_ranges`
  covers the native side.
- Result: 352 workspace tests, clippy and fmt clean.

## 2026-12-08 21:40–22:05 — Native tests run on the host architecture

- `Target::host()` in `pl-codegen`; the CLI now delegates to it instead of
  repeating the `cfg!` check.
- Dropped `target_arch = "x86_64"` from the gates of `differential.rs`,
  `native_build.rs` and the `pl-codegen` test module. On ARM64 those files used
  to compile to nothing and "pass" without checking anything — including the
  47-case differential test, which is the only thing comparing the two backends.
- Tests that hard-coded `Target::X86_64` now build for the host, and a new
  `runner()` helper picks an emulator only for a cross target (and skips the test
  when there is none, instead of failing or silently doing nothing).
- Two timing assertions no longer include Cranelift's compile time; they measure
  the program they claim to measure. The ARM64 host made that visible.
- Result: 351 workspace tests on ARM64 (was 272: the native ones now really run),
  clippy and fmt clean.

## 2026-12-08 21:10–21:30 — Cancellable locks and a stdin ceiling

Two leftovers from the runtime audit.

- `mutex_get`/`mutex_set`/`mutex_update` and `rw_read`/`rw_write` no longer block
  in `Mutex::lock`/`RwLock::read`/`write`, where cancellation cannot reach them.
  Acquisition retries with `try_lock`/`try_read`/`try_write` every 500 µs and
  calls `check_cancelled()` in between, so a task queued behind a long
  `mutex_update` callback can be cancelled. `mutex_wait_is_interrupted_by_cancellation`.
- `RwLock` is poison tolerant like `Mutex` (a panic while a guard is held used to
  make every later `rw_read`/`rw_write` fail with "rwlock is locked").
  Reentrancy is not reachable for `RwLock`: unlike `mutex_update` there is no
  callback that runs user code while a guard is held.
- `read_stdin_bytes` gained the same ceiling as `read_file*` (512 MiB):
  `cat /dev/zero | skn run` used to grow the heap until the process was killed.
  The bound lives in `read_limited`, which is unit tested directly
  (`read_limited_refuses_oversized_input`) instead of through a 512 MiB pipe.
- Result: 84 tests in `pl-interp`, clippy and fmt clean.

## 2026-12-08 18:45–19:50 — Runtime hardening: hangs, panics and limits

Item 3 of the interpreter audit (`crates/pl-interp`): ten places where a
recoverable runtime error turned into a hang, a killed process or an unbounded
allocation. Each fix carries a regression test that fails on the old code.

- `recv` no longer blocks under the channel mutex. It waits in 50 ms slices with
  `check_cancelled()` between them, so a cancelled task leaves the call and other
  receivers of the same channel are not stuck behind its lock.
- `cancel` no longer joins the target without a bound: it marks the task, waits at
  most 500 ms and detaches a target that does not unwind. A task cancelling its own
  handle returns instead of joining itself.
- `await` waits in slices as well, so a cancelled waiter stops waiting.
- The blocking pool contains job panics (`catch_unwind`). A panicking fs job used
  to kill pool threads until the pool starved and every later job waited forever;
  job panics now surface as "blocking job panicked".
- The pools and user-level mutexes are poison tolerant (`lock_or_recover`).
- `mutex_update` keeps its guard — that is what makes a counter atomic — but
  records the mutex in a thread-local set, so a callback that re-enters the same
  mutex reports an error instead of deadlocking.
- `tcp_read`, `tcp_read_line`, `tcp_write` and `tcp_accept` no longer hold the
  stream or listener lock while waiting for readiness, and perform the syscall with
  `MSG_DONTWAIT`/`accept4`: a second waiter can no longer park in the kernel where
  cancellation cannot reach it.
- The epoll reactor is thread-local (it was one instance for the whole pool): two
  tasks waiting on different sockets could observe each other's readiness, and two
  waits on the same fd failed with `EEXIST`. Registrations now tolerate `EEXIST`
  through `EPOLL_CTL_MOD`, use unique tokens and read up to four events per wait.
- New ceilings: `range` (1M items), `read_file`/`read_file_bytes` (512 MiB — above a
  debug `skn`, which `examples/elf_patch.kn` reads from `/proc/self/exe`),
  `tcp_read_line` (1 MiB) and the task queue (16 384 per worker).
- `elf_section_info` walks the file with `checked_*` and bounds checks; a corrupted
  header is a runtime error, not a panic.
- `os_raise` refuses `SIGKILL`, `SIGSTOP` and out-of-range signals.
- Tests: 10 new interpreter regressions (a new `run_src_within` helper fails a hang
  in seconds instead of blocking the harness) and 6 executor unit tests.
  `runs_nonblocking_tcp` is deterministic now (a marker file instead of sleep
  ordering) and the `pl-project` discovery test canonicalises the expected root
  (on Android `/data/data/...` is a symlink to `/data/user/0/...`).
- Result: 82 tests in `pl-interp` (16 new), workspace tests, clippy and fmt clean,
  `./scripts/verify.sh` green on Termux/ARM64.
- MSRV re-verified on ARM64/musl, which CI only does on `ubuntu-latest`:
  `RUSTUP_TOOLCHAIN=1.85.0 cargo check --workspace --all-targets --locked` and
  `cargo test --workspace --locked` both pass (272 tests), cranelift 0.121.2 and
  `pl-codegen` included. The floor stays at 1.85; stable (1.100.1 at the time)
  remains what local builds use.

## 2026-12-07 02:40–03:20 — Skein 0.2.1 portability release

- Fixed Termux/Android: the file-write tests now use
  `std::env::temp_dir()`; `file_write.kn`, `file_stream.kn`,
  `file_write_modes.kn`, and `elf_patch.kn` use `TMPDIR` with a `/tmp`
  fallback; `scripts/verify.sh` writes to `$TMPDIR` instead of `/tmp`.
- Enabled the `x86` Cranelift backend so `skn build --target x86_64` works on
  ARM64 hosts, making cross-compilation symmetric with the existing
  x86-64 -> ARM64 path. Added `crates/pl-cli/tests/target_build.rs`, which
  builds both ELF targets on either host and checks the ELF machine field.
- Bumped the workspace version to `0.2.1`; updated README, `docs/release.md`,
  and the man page.
- Release artifacts: `skein-0.2.1-aarch64-linux-android.tar.gz` (Termux) and
  `skein-0.2.1-x86_64-unknown-linux-musl.tar.gz` (static Linux), each with a
  SHA-256 checksum; tag `v0.2.1`.
- Result: all tests pass on Termux/ARM64 (256 in the host-gated test set),
  clippy/fmt clean, `verify.sh` green on Termux; the x86-64 musl compiler was
  smoke-tested under `qemu-x86_64`.

## 2026-12-06 21:25–21:50 — Skein 0.2.0 release

- Bumped the workspace version to `0.2.0`; the project system is the headline
  feature. The release ships `skn init`/`new`, `skein.skn`, project discovery,
  `build install|run|check|clean`, `skn clean`, project-aware `build --help`,
  `out/bin/<name>` output, and `--release`/`--target`/`-o`.
- Added `docs/projects.md` and updated README, design, grammar, man page,
  release docs, and `verify.sh`.
- Release artifacts: `skein-0.2.0-x86_64-unknown-linux-gnu.tar.gz` and
  `.sha256`; tag `v0.2.0`.
- Result: 330 tests, clippy/fmt clean, `verify.sh` green on x86-64 and ARM64;
  public GitHub release published.

## 2026-12-06 20:45–21:25 — Project system: `skein.skn`, `skn init`, build steps

- Studied Zig's project workflow (`lib/init/build.zig`, `build.zig.zon`,
  `std.Build`, and the build manifest docs) and borrowed the useful shape:
  an init scaffold, project-aware build steps, `build --help`, a predictable
  `out/bin/<name>` layout, and target/release options.
- Added the `pl-project` crate: `skein.skn` is a single Skein record literal
  parsed by the normal parser; fields are `name`, `version`, `entry`,
  `output`, and `description`; unknown/duplicate fields and escaping paths are
  rejected with `SKN0400` diagnostics.
- Added project discovery from any subdirectory and a `Project` API for
  entry/output/binary/cache paths.
- CLI: `skn init [name]` (alias `new`), project `skn build`,
  `skn build install|run|check|clean`, `skn clean`, project `skn run` and
  `skn check`, and project-aware `skn build --help`.
- New projects contain `skein.skn`, `src/main.kn`, and `.gitignore`; builds
  write `out/bin/<name>` and leave `.skein-cache/` for future incremental
  builds. `build run` refuses to execute a cross-compiled binary.
- Added `docs/projects.md`; updated README, design, grammar, man page, and
  `verify.sh` with a project smoke test.
- Result: 330 tests, clippy/fmt clean, `verify.sh` green on x86-64 and ARM64.

## 2026-12-06 20:20–20:45 — English public release and repository polish

- README, all public docs, the changelog, development logs, example comments,
  CLI help, and compiler/runtime diagnostics were translated to English; the
  repository now contains no Cyrillic text.
- Diagnostic codes were renamed `PLxxxx` → `SKNxxxx`; sample output strings
  were rebranded to Skein (`hello, skein`, `hello, native skein`, base64
  samples).
- Added `.github/workflows/ci.yml` (fmt, clippy, tests, all examples natively
  on x86-64 and ARM64 through qemu), `CONTRIBUTING.md`, a CI badge, and
  inclusion of the contribution guide in install/package artifacts.
- Fixed the MIT copyright holder; updated the man page paths and release
  docs.
- Result: 313 tests, clippy/fmt clean, `./scripts/verify.sh` green on x86-64
  and ARM64; ready for the first public GitHub push.

## 2026-12-04 23:22–23:49 — M10a–d: modules, cancellation, nonblocking TCP, DWARF

- **23:22–23:47 — module visibility of functions, types, traits and variants.**
  `function_modules`, `qualified_functions`, `type_modules`,
  `qualified_types`, `variant_types`, `trait_modules`,
  `qualified_traits`, `module_imports`, `current_module`; `mod`/`use`/
  `pub` work for functions, types, variants and traits; `skn run`
  type-checks by default (`--no-check` disables it). Why:
  private/pub were previously ignored. Result: qualified functions/types,
  `use`/glob, visibility of variants and trait bounds; private is
  rejected from outside. Limitation: trait methods remain global.
- **23:26 — cooperative cancellation.** `TaskState` + `Arc<AtomicBool>`,
  builtin `cancel(task)`, checks in `eval_block`/`while`/`for`/`sleep`.
  Why: tasks could not be stopped. Result: busy loops and long sleeps
  are cancelled; `cancel(t); await t` — use-after-move. Limitation:
  blocking I/O is not interrupted.
- **23:29 — nonblocking TCP.** `tcp_listener_nonblocking`,
  `tcp_stream_nonblocking`, `tcp_accept_opt`, `tcp_read_opt`;
  `WouldBlock` -> `None`. Why: the blocking API does not allow an event loop.
  Result: listener/stream can be polled without blocking. Limitation:
  this is not epoll and not cancellation of read/write.
- **23:32 — DWARF v4.** `gimli`, `DebugFunction`, `.debug_info/
  .debug_abbrev/.debug_line/.debug_line_str/.debug_str`; `skn build`
  passes file/line/column. Why: a shadow-stack backtrace is no substitute for
  debug info. Result: `readelf --debug-dump` and `addr2line` work without
  warnings; line info at function starts.
- **23:50–23:54 — native Char.** `Type::Char`/`ElemType::Char`,
  Char literals in `match`, `[Char]`, UTF-8 `pl_println_char` on
  x86-64/ARM64. Why: the native backend did not support Char. Result: Unicode output
  and match/for over Char; `runs_native_char`. Limitation: no Char↔Str.
- **2026-12-06 20:00–20:20 — CLI `skn`, language Skein, `.kn` extension.**
  The language is officially called **Skein**; the CLI binary is `skn`, aliases
  `skein` and `pl`, sources are `*.kn`, configs/manifests are `*.skn`.
  `pl-cli` now builds `skn`; man page `skn.1`; install/package
  install `skn` + symlinks `skein`/`pl`; the release tarball is called
  `skein-<version>-<target>.tar.gz`; the GPG variable is `SKEIN_GPG_KEY`.
  All examples renamed `*.pl` → `*.kn`; commands in README/release
  updated to `skn`. Result: 313 tests, clippy/fmt clean, all examples
  native x86-64/ARM64.
- **2026-12-06 19:20–19:28 — Termux/ARM64: host-default target and docs.**
  `skn build` without `--target` now selects the host architecture
  (`aarch64` on Termux/ARM64, `x86_64` on x86-64). Added
  Termux instructions in `docs/release.md`: cross-compiling a program from
  x86-64 and building the compiler itself on the phone. Verified: an ARM64
  ELF built on x86-64 runs on Termux; `skn build` on
  x86-64 defaults to x86-64.
- **2026-12-06 19:04–19:20 — hexdump without hardcoding: file/stdin + `read_stdin_bytes`.**
  `examples/hexdump.kn` no longer creates a demo file: with an argument
  it dumps the file, without arguments it reads stdin via the new builtin
  `read_stdin_bytes() -> Bytes` (interpreter + native x86-64/ARM64
  stub `pl_read_stdin`, buffer growth as it reads). `verify.sh`
  runs the examples with `/dev/null` and smoke-tests stdin/file on the
  release binary. Result: 313 tests, clippy/fmt clean, all examples
  native x86-64/ARM64.
- **2026-12-06 18:36–18:52 — hexdump example.**
  Added `examples/hexdump.kn`: offset `%08x`, 16 bytes in hex with
  groups of 8, ASCII column, padding; without arguments it creates a
  demo file and prints its dump, with an argument it dumps the specified file.
  Works in the interpreter and native x86-64/ARM64; added test
  `runs_native_hexdump_example`. `scripts/verify.sh` now builds the
  release binary and smoke-tests it on `base64.pl`/`hexdump.pl`
  (x86-64 and ARM64). `skn --version` prints the short git commit and
  profile (`debug`/`release`) so that a stale binary is noticeable. Result: 312 tests, clippy/fmt clean, all examples
  native x86-64/ARM64.
- **2026-12-06 18:13–18:36 — base64 example, `clone` and borrow semantics of builtins.**
  Added `examples/base64.kn` (encoder/decoder with round-trip on interp and
  native x86-64/ARM64). Along the way, native bugs were found and fixed:
  returning an owned value through `if`/recursion was freed on function
  exit; a borrowed view of boxed locals incorrectly ended up in temp-free;
  `pl_bytes_to_str` returned a view instead of a copy, so `println`
  freed the original `Bytes`. Added builtin `clone(x)`, and `len`,
  `str`, `print`/`println`, `type_of`, `assert_eq` and comparisons now
  borrow their arguments instead of moving them; `clone`/comparisons and
  `bytes_to_str` keep the original value alive. Result: 311 tests,
  clippy/fmt clean, all examples native x86-64/ARM64.
- **2026-12-06 15:27–15:47 — remaining limits: SLG, diagnostics, lambdas, release.**
  Tabling of positive strata switched to top-down SLG with per-relation
  tables, suspension of continuations and resumption on every new
  answer; strata with cut/not remain on the SCC fallback. The type checker now
  collects several errors within one function at the statement level.
  `@send`/`@sync` on generic types produce a conditional marker impl (all
  parameters must be Send/Sync). Native got non-capturing lambdas:
  a lambda is lifted into a synthetic function and called through a function
  pointer; capturing lambdas produce an explicit diagnostic. Release: man page
  `docs/pl.1`, installation into `share/man/man1`, optional GPG signature
  `PL_GPG_KEY`. Result: 307 tests, clippy/fmt clean, examples native
  x86-64/ARM64.
- **2026-12-06 15:00–15:27 — `@send`/`@sync`, function types and namespaces.**
  `@send`/`@sync` are parsed for functions, methods and types; the type checker
  checks function parameters/return and type fields, for non-generic
  types a marker impl is generated. Function types `fn(T, ...) -> R`
  are parsed, checked and work in the interpreter; native got
  `FuncAddr`/`CallIndirect`, so named functions can be
  passed, returned and called indirectly on x86-64/ARM64.
  Namespaces: `use m::{a, b}`, `use m::f as g`, nested modules and
  qualified names; aliases are resolved in the interpreter and IR. Native
  lambdas/closures as first-class values are not yet supported.
  Result: 302 tests, clippy/fmt clean, examples native x86-64/ARM64.
- **2026-12-06 14:51–15:00 — multi-error diagnostics and error codes.**
  `pl-types::check_all` collects errors from independent functions into
  `CheckReport`, `pl-parser::parse_source_all` recovers at the
  next declaration and returns several parse errors. The CLI
  prints all errors with codes: `SKN0001` lex, `SKN0002` parse,
  `SKN0100` type, `SKN0101` unknown type/name, `SKN0103` move/borrow,
  `SKN0200` runtime, `SKN0300` IR lowering, `SKN0301` native codegen.
  `skn check`/`skn build`/`skn run --check` use the multi-error path;
  `skn parse` prints the partial AST and all errors. Result: 294 tests,
  clippy/fmt clean, examples native x86-64/ARM64.
- **2026-12-06 14:42–14:51 — SLG answer restraint and suspension/resumption.**
  `add_rows` now immediately removes more specific answer rows
  when a more general one arrives (incremental restraint), not only during
  final compaction. Added unit tests for restraint and nested
  subsumption, as well as an interp test for a three-link cycle
  `a -> b -> c -> a` with base facts: all three tables receive the full
  set of answers. Documented: tabling uses SCC-level
  suspension/resumption (recursive subgoals see partial tables
  and are resumed by delta iterations); full top-down per-call SLG is
  not claimed. Result: 291 tests, clippy/fmt clean, examples native
  x86-64/ARM64.
- **2026-12-06 14:07–14:42 — allocator magazine/coalescing and a shared epoll reactor.**
  Per-task magazine (16 size-class bins × 4 blocks) for small
  allocations; the process heap switched to an address-ordered free-list with
  two-sided coalescing, top-rewind and magazine reset when
  freeing the top block. The shared arena got a sorted free-list,
  coalescing and top-rewind. Native TCP uses one epoll-fd per
  process, cached registration (MOD with fallback DEL+ADD) and eventfd
  wakeup on `cancel`; without eventfd there remains 5 ms polling, with it —
  1 s fallback. Added tests `runs_native_allocator_reuse`,
  two connections in `runs_native_tcp` and TCP cancellation with a cloned
  listener. Result: 289 tests, clippy/fmt clean, all examples native
  x86-64/ARM64. Why: remove O(n) search, fragmentation, epoll-create
  on every wait and 5 ms busy-poll on cancellation.
- **2026-12-06 13:40–13:43 — mutable refs, borrowed pipelines, answer subsumption.**
  Valid borrowed `&mut` in aggregates/returns work, an owned
  temporary `&mut temp` in the same places is rejected by a diagnostic. Pipeline
  stages `take`/`drop`/`push`/`join` and borrowed lists from fields
  are supported for list-builtins. `pl-logic` does not add a new
  answer row if it is covered by a more general existing one
  (answer subsumption); after the fixpoint, tables are compacted, removing
  rows covered by a more general one. Result: 287 tests, all examples native
  x86-64/ARM64. The listed remaining items are closed.
- **2026-12-06 13:25–13:40 — owned Ref in aggregates and returns.**
  Immutable `&T` in lists/records/ADT is deep-copied into an owned Ref-box,
  `deep_free` frees the inner and the box; Return of an immutable Ref returns an
  owned copy, the caller marks Call dst owned. Mutable Ref remains
  transfer/leak. Result: 300k cycles of `&temp` in an aggregate and `identity_ref`
  without OOM; the test was extended.
- **2026-12-06 13:06–13:25 — logic non-ground answers, grammar and linker docs.**
  `pl-logic` stores non-ground answer rows with variable canonicalization
  and freshening on lookup; added tests for `query`/modules/non-ground
  answers. Created `docs/grammar.md` with a golden AST and analysis of all
  examples, `docs/linker.md` with segments/symbols/relocations.
  M5-polish, grammar and linker are closed; what remains is answer
  subsumption/restraint. Result: 283 tests.
- **2026-12-06 12:45–13:06 — owned temporary refs and fs cancellation.**
  `&temp` Ref-boxes got ownership (`owned_refs`/`owned_boxed_refs`/
  `claimed_refs`); Drop frees the inner and the box, aliasing does not cause
  double-free, `&local` remains borrowed; temporary owned refs
  in calls are freed after the statement, Return transfers ownership.
  Added a native test for cancelling `read_file`/`write_file` on a FIFO.
  Result: 280 tests, all examples native x86-64/ARM64. Remaining:
  owned Ref in aggregates/returns, borrowed-source pipelines, M5-polish,
  grammar, linker.
- **19:18–21:51 — full native ownership.** handle wrappers moved into an
  arena (`HandleWrap`), `deep_copy`/`deep_free` clone/free
  refcounts; user aggregates clone handle fields,
  containers store arena wrappers, getters clone into the heap, `recv`
  transfers ownership. Spawn deep-copies all owned-memory captures into the
  child heap and clears them; the parent's state is restored;
  task slots are reused. Match frees the container per arm,
  field/index do not move the base. `map`/`where`/`take`/`drop`/`head`/
  `last`/`push`/`each`/`fold`/`sum`/`join` got ownership of
  elements; `ListConcat`/`StrConcat` free temporary
  containers/strings. Boxed locals got Drop with `moved_boxed`,
  `&` arguments are not needlessly boxed, temporary `&temp` are freed.
  Why: remove residual leaks and double-frees. Result: 278 tests,
  all examples native x86-64/ARM64. Remaining: Ref-boxes `&temp`,
  fs cancellation, borrowed-source edge cases.
- **19:14–19:18 — refcount of returned handles.** `Return` for a
  handle clones the wrapper/refcount if the value was taken from an aggregate
  or a container, otherwise transfers ownership; `Call dst` for non-async
  handles are no longer escaped. Why: close the leak of handles
  returned from functions. Result: 1M cycles of `make()`/`identity()` without
  OOM; 277 tests. Limitation: handles in aggregates/`spawn` and
  temporary values of read-only builtins.
- **18:55–19:14 — refcount of function handle arguments.** the
  `Shared`/`Mutex`/`RwLock`/`Chan` blocks got an atomic refcount
  (`HandleClone`/`HandleUnref`, `pl_handle_clone`/`pl_handle_unref`);
  arguments of user functions are passed as clones of wrappers with
  `+1`, parameters are freed on exit. Why: remove the leak of
  handles passed into helper functions. Result: 1M cycles of
  `shared`/`mutex`/`chan` through a function without OOM; 277 tests.
  Limitation: handles in aggregates/returns/`spawn` and temporary
  values of read-only builtins still live until the end of the process.
- **18:17–18:55 — native TCP epoll and cooperative cancellation.** added
  `pl_tcp_wait` (`epoll_wait` 5 ms + per-task cancel flag) for
  `tcp_accept`/`tcp_read`/`tcp_read_line`/`tcp_write`; `TaskSelf`,
  cancel flag in the shared arena, `pl_task_cancel` sets the flag, waits up to
  20 ms, then SIGTERM; `pl_task_release` frees the flag. Why:
  cancel blocking TCP cooperatively without killing the task immediately.
  Result: native cancel TCP accept/read, 277 tests, x86-64/ARM64.
  Fixed ARM `x30` with nested `bl`, the `tcp_read_line` index and the `tcp_write` length reload.
- **18:01–18:17 — conservative Drop of handle types.** a handle
  (`Shared`/`Mutex`/`RwLock`/`Chan`/TCP) is freed if it did not leave the
  function; escape marks in `emit` for calls, aggregates, `HandleNew/
  Set`, `ChanSend`, `FieldStore/StoreRef`, `Copy`, `FromRaw/ToRaw`,
  `FieldLoad/ListIndex`, `Await`; `deep_free` does not touch handle fields.
  Why: remove the leak of shared cells/handle blocks in loops and
  use-after-free on Copy-passing a handle. Result: 10M cycles of
  `shared`+`shared_get`, 1M cycles of creating Mutex/Chan without OOM;
  alias/copy semantics preserved. Limitation: handles that escaped live until
  the end of the process.
- **17:47–18:01 — shared arena free-list and copy-out.** the arena got a
  small free-list/lock, `pl_arena_alloc` first-fit/split and
  `pl_arena_free` top-rewind/merge; `ArenaFree`/`AllocHeap`/
  `HeapStrClone`/`deep_copy_to_heap`; get/read/recv copy the value into the
  heap, set/write/recv/update free the old arena value;
  temporary heap values after shared-copy are freed. Why:
  remove the leak of shared values and temporary lists. Result: 1M cycles
  of mutex/chan with `[[Int]]` without OOM.
- **17:38–17:47 — copy-retaining builtins shallow-free.** list-builtins
  (`map`/`where`/`fold`/`each`/`push`/`reverse`/`take`/`drop`/`head`/
  `last`/`sum`/`join`) free the source container; removed the leak of the
  list accumulator in `map`/`where` and `value_to_str`; `int`/`float`/
  `read_file`/`write_file`/`str_bytes` and Str/Bytes operations return
  ownership. Why: remove the leak of containers. Result: 200k cycles of
  map/push/reverse without OOM.
- **17:17–17:38 — native Drop and allocator free-list.** per-process
  heap free-list (`pl_alloc` first-fit/split, `pl_free` top-rewind),
  automatic Drop of owned locals/parameters/pattern bindings,
  recursive freeing of Str/Bytes/lists/records/ADT; read-only
  builtins return ownership to the argument. Why: remove bump-only
  heap exhaustion. Result: 5M cycles with allocations, `len(s)`,
  `consume(s)`, `s + "c"`, `int(s)` without OOM; test drop reclaims memory.
- **16:37–17:17 — shared arena free-list and deep-copy.** arena header
  `[offset, free_list]`; task heap chunks are returned to the free-list
  after await/cancel and reused; task results and aggregates for
  Shared/Mutex/RwLock/Chan are deep-copied into the arena; `TaskRelease`,
  `AllocShared`, `ArenaStrClone`, runtime `pl_task_release`/
  `pl_arena_clone_str`. Why: remove the ~14 task limit and chunk leak.
  Result: 100 sequential spawn/await, `Chan[[Int]]`, `Mutex[[Str]]`;
  chunk reuse test.
- **16:21–16:37 — native show/str of aggregates and small details.**
  `show`/`str` for lists/tuples/records/ADT, `println` ADT, display
  order of records, `show` for File/Task/handle types, references in lists and
  records (`ElemType::Ref`), inferring a type parameter from the expected type for
  return-only generic. Why: close small discrepancies. Result:
  `show([1,2])`, `show(Some(3))`, `[&Int]`, `fn empty[T]() -> [T]`.
- **15:58–16:21 — native generics/traits/modules/rows/stack effects.**
  monomorphization of generic functions, builtin `add`/`sub`/`mul`/`div`/
  `compare`, trait resolution with impls/default/generic impl, collecting
  functions/types/traits from modules, row-polymorphic open records,
  stack-effect pipelines, `println`/`print` for tuples/records/lists.
  Why: close the last major language blocks. Result: all
  `examples/*.kn` compile and run natively on x86-64/ARM64.
- **15:32–15:58 — native references/borrowing.** `Type::Ref`,
  `BoxNew`/`LoadRef`/`StoreRef`, boxing locals in ref functions;
  `&`/`&mut`/`*`, assignment through references, borrow splitting over fields,
  list/tuple indices and strings; ref parameters/returns; deref
  of ref arguments of builtins; `eq` for Bytes/Str; `text[i]` → `Char`.
  Why: close a major references block. Result: native `borrow*.pl`,
  `nll.pl`, `return_ref.pl`, `elf_patch.pl` on x86-64/ARM64.
- **15:10–15:32 — native polish.** `print`; inferring `T` for `chan()` from
  `send`/`recv`; recursive generic ADT through placeholder layout;
  record aliases (`linear type Ticket = %{...}`); compatibility of
  `[T]`/`NestedList`; safe list patterns; shared main-heap in the
  mmap arena (parent values visible to children) and copying Str/Bytes into the
  shared arena; Float output without trailing zeros; `type_of` for TCP.
  Why: close small discrepancies. Result: native `calculator.pl`,
  `linear_record.pl`, `linear_loop.pl`; tests print/recursive generics/
  chan inference/list patterns/shared strings.
- **15:05–15:10 — native TCP, shared primitives, type_of.** TCP on raw
  syscalls (listen/accept/read/read_line/write/local_addr/close/nonblocking/
  accept_opt/read_opt) on x86-64/ARM64; `Chan`/`Shared`/`Mutex`/`RwLock`
  through handle-ADT and a shared mmap arena; `type_of` for List/Tuple/Record/
  Variant; Task structures in per-process slots (fix for flaky nested spawn).
  Why: networking and shared state. Result: `async_channel.pl` and
  `shared_state.pl` natively; tests `runs_native_tcp`,
  `runs_native_shared_primitives`, `runs_native_type_of_shapes`.
- **14:27–15:05 — native nested lists and generic ADTs.** `[[T]]` through
  `ElemType::List`/`Type::NestedList` (literals, indices, `len`, `for`,
  signatures); monomorphization of `Box[T]`/`Pair[A,B]`/`Maybe[T]` with inference
  of type arguments from constructors and the expected type. Why: matrices and
  user-defined generic types. Result: nested lists and generic ADT on
  x86-64/ARM64; tests `runs_native_nested_lists`,
  `runs_native_generic_adts`.
- **13:46–14:27 — native file handles.** `File` layout, `open`/`create`/
  `read`/`write`/`append`/`read_line`/`read_bytes`/`seek`/`truncate`/
  `close`; `FieldStore`/`StrFind` and `pl_str_find`. Why: streaming
  fs stdlib. Result: cursor reading/writing matches the interpreter;
  test `runs_native_file_handles`.
- **13:00–13:46 — native parity: stdlib, pipelines, Option/Result, tuples.**
  list helpers, conversions, `chars`/`join`; pipelines with inline
  lambdas (`each`/`map`/`where`/`fold`), sections and `\name`;
  `Option`/`Result` with `?`; tuple expressions/indices/patterns. Why:
  close the main native/interpreter gap. Result: pipelines,
  `Some`/`Ok`/`Err`, tuple-match on x86-64/ARM64; test
  `runs_native_stdlib_pipelines_option_and_tuples`.
- **12:05–12:53 — residual limitations.** non-ground `not` as NAF;
  structured `spawn` (list/record/ADT) is now parallel through a
  global shared mmap arena of 64 MiB (4 MiB chunks, nested spawn
  works); `slice` checks UTF-8 boundaries;
  `trim`/`split_whitespace` understand Unicode whitespace; `split("")`/
  `replace("", ...)` match Rust. Why: remove the real M10f tail items.
  Result: tests `runs_logic_non_ground_negation`,
  `runs_native_structured_spawn`, `runs_native_unicode_text`.
- **11:53–12:05 — native logic, parallel async, blocking pool.**
  `pl-logic` moved to a separate crate; native `solve` builds real
  `[record]`; `spawn`/`async fn` through pipe2+fork/clone, `await` reads
  the serialized result, `cancel` kills the process; interpreter fs calls
  moved to a blocking pool with cancellation. Why: close the
  remaining major M10f items. Result: native ancestor queries,
  parallel sleep tasks (<350 ms), FIFO-read cancellation; tests
  `runs_native_logic_solve`, `runs_native_parallel_spawn`,
  `cancels_blocking_file_read`, `runs_logic_suspension_resume`.
- **11:37–11:53 — native ELF sections and the text remainder.** real
  ELF64 parsing of `.shstrtab`/sections (`elf_section_*`); `slice`, `replace`,
  `parse_float`, `fmt_fixed`, `split`, `split_whitespace` with real
  `[Str]`. Why: close native ELF and text stdlib. Result: `.text`
  offset/size/addr on a real ELF, `fmt_fixed(2.567,2) == "2.57"`,
  split/split_whitespace on x86-64/ARM64; tests
  `runs_native_elf_sections`, `runs_native_text_remainder`. Fixed
  the empty string `""` and exponent registers in `parse_float`.
- **01:04–01:06 — native endian and ELF magic.** `read_u32_le`/
  `read_u64_le`/`write_u32_le`/`write_u64_le` with bounds checks and
  `elf_is_valid` (magic); x86-64/ARM64 stubs. Why: binary stdlib.
  Result: endian roundtrip and ELF check; test
  `runs_native_endian_and_elf_magic`. Limitation: ELF sections and
  a 16 MiB heap.
- **01:00–01:04 — SLG-like delta tabling.** after base
  answers, each stratum stores a seen boundary, new rows are delta;
  each positive tabled goal is in turn chosen as a
  delta occurrence. Why: remove repeated full scan. Result: the same
  least fixpoint for ancestor/path/unreach and double recursion; test
  `runs_logic_double_recursive_tabling`. Limitation: no suspension
  of non-ground subgoals.
- **00:58–01:00 — persistent epoll reactor and eventfd cancellation.**
  `Reactor` with one epoll-fd per Executor, `CancelHandle` with eventfd;
  `cancel` wakes `tcp_accept`/`tcp_read` immediately, not after 50 ms.
  Why: a real reactor and fast cancellation. Result: test
  `cancels_blocking_tcp_accept` (<2 s). Limitation: no blocking pool.
- **00:51–00:58 — table stratification, native async and text.**
  negative dependencies of table relations are distributed across strata,
  a negative cycle is rejected; native `spawn`/`await`/`async fn`
  run sequentially, `sleep` via nanosleep, `cancel`
  no-op; `assert`/`assert_eq`, `fmt_hex`/`fmt_bin`, `starts_with`/
  `ends_with`/`trim`/`parse_int`. `gen_offsets.py` rebuilds both
  `.bin`. Why: correct `not` over tables and coverage of stdlib examples.
  Result: stratified reach/unreach and native versions on
  x86-64/ARM64; tests `runs_logic_stratified_negation`,
  `runs_native_async_sequential_and_assert`, `runs_native_text_builtins`.
- **00:39–00:51 — envp/auxv, TLS and signals.** `_start` saves
  ENVP/AUXV, sets up static TLS and sigaltstack, installs handlers for
  SIGILL/SIGBUS/SIGFPE/SIGSEGV; builtins `os_env`/`os_raise`;
  `gen_offsets.py` generates `offsets.rs` (symbols + rel32/bl
  `__pl_entry`) instead of manual constants. Why: environment, TLS and
  diagnosable fatal signals. Result: `os_env("PATH")`,
  `os_raise(11)` → `fatal signal`, exit 139 on x86-64/ARM64.
- **00:34–00:39 — native fs and epoll TCP cancellation.** native
  `read_file`/`read_file_bytes`/`write_file`/`write_file_bytes`/
  `file_exists` on open/openat, lseek, read/write; epoll-wait for
  blocking `tcp_accept`/`tcp_read`/`tcp_read_line`/`tcp_write` with
  `cancel` checked every 50 ms. Why: native stdlib fs and
  interruptible blocking networking. Result: file roundtrip and cancellation
  of TCP waits on x86-64/ARM64; tests `runs_native_file_io`,
  `epoll_reactor_*`. Limitation: epoll on every wait, no
  persistent reactor loop/eventfd; fs is not interrupted.
- **00:21–00:34 — native format specs and Bytes.** `{n:08x}`/`{n:X}`/
  `{n:08b}`/`{n:o}`/`{neg:08}`, `IntToStrFmt` and `pl_int_fmt`; Bytes as
  a full-fledged native type: literals, `bytes_len/get/slice/concat/patch`,
  `bytes_to_str`, `str_bytes`, comparison, printing and interpolation
  `b"..."`, Bytes in lists/records/ADT. Why: the last basic types
  and hex output. Result: CRC-like strings and binary data on
  x86-64/ARM64; `runs_native_format_specs`, `runs_native_bytes`.
  Limitation: native fs (`read_file*`/`write_file*`) does not exist yet.
- **00:11–00:20 — native Float.** f64 arithmetic/comparisons,
  `pl_println_float` (6 digits), Float in lists/records/ADT,
  `pl_float_to_str` for interpolation. Why: native did not support
  Float. Result: computations and output on x86-64/ARM64;
  `runs_native_float_and_containers`. Limitation: 6 digits, no
  format specs/NaN/Inf.
- **00:07–00:10 — native nested ADT/records.** `ElemType::Adt`/`Record`,
  nested constructors/fields, lists of ADT; x86-64/ARM64. Why: native
  was limited to scalar fields. Result: nested ADTs and records;
  `runs_native_nested_adt_and_records`.
- **00:05–00:06 — native Bool/Char interpolation.** `pl_bool_to_str`,
  `pl_char_to_str`, `BoolToStr`/`CharToStr`; `{flag}`/`{ch}` (UTF-8).
  Why: basic types in logs. Result: `true/false` and `é` on x86-64/ARM64.
- **00:02–00:04 — native Int interpolation.** `pl_int_to_str`,
  `IntToStr`; `{n}` for Int on x86-64/ARM64. Why: Int is a frequent
  case. Result: `n = 42, neg = -7`; `runs_native_int_interpolation`.
  At this step Float/format specs were still rejected.
- **23:55–23:56 — native Str interpolation.** `{{`/`}}`, `{name}` for
  Str variables, `StrConcat`, diagnostics for format spec/non-Str.
  Why: native previously printed `{x}` literally. Result: `hello, {name}!`
  without Int/Float; `runs_native_str_interpolation`.
- **23:35–19:18 — verification.** 277 tests, clippy clean, all examples,
  native x86-64/ARM64, DWARF verified with `readelf`/`addr2line`.
- M10d: visibility of functions/types/traits/variants complete.
- M10e: native Char/UTF-8 and Str interpolation (done).
- M10f: native async/stdlib/logic, persistent epoll loop, envp/TLS, SLG.

**Why:** M10 closes three major layers: namespaces/visibility,
task management and nonblocking I/O, standard debug info.
Splitting into M10a–d keeps verifiable increments.

## 2026-12-04 22:43–23:00 — limitations audit and targeted fixes

- **22:44:** interpreter lost stdout on `exit`/`panic`. `RuntimeError`
  stores `output`, the CLI prints it before the diagnostic.
- **22:46:** `query` was only in the lexer; the parser now accepts it
  as an alias for `solve`; `logic_features.pl` uses `query`.
- **22:47:** native shadow stack expanded from 512 to 4096 frames.
- **22:48:** the calculator got unary minus (`Neg` in AST/eval).
- **22:50:** native `div`/`mod` by zero now raise a Skein panic,
  not SIGFPE.
- **22:52:** native list patterns and `..rest` via `ListSlice` +
  `pl_list_slice`; recursive `sum` works on x86-64/ARM64.
- **22:53:** native or-patterns are expanded into branches; the type checker
  requires identical bindings in both branches.
- **22:55:** empty lists with a known type (`let xs: [Int] = []`,
  a function argument) are lowered to native.
- **23:05:** `fn empty() -> [Int] { [] }` — the return type now sets
  the expected type of the tail expression (`lower_block_expected`).
- **23:06:** the type checker checks names/Show in string interpolation
  and suggests the nearest name; errors no longer wait for runtime.
- **23:08:** after the tail check, a regression was found in `fn f() -> Int { panic() }`;
  `expr_diverges` allows `panic`/`exit` in a non-Unit function.
- **23:09:** `skn run` parses `--check`/`--threads` in any order
  before program arguments.
- **22:56:** native add/sub/mul are checked for overflow, div/mod — for
  zero, shifts — for range; the parser accepts `<<`/`>>`.
- **22:58:** native string interpolation no longer prints `{x}` silently —
  an explicit diagnostic is emitted.
- **22:58:** added `skn run --check` for type-checking before running.
- **22:59:** `RuntimeError::early_return` is boxed in `Box<Value>`
  to bring clippy's `result_large_err` back in line.
- **23:03:** found and fixed an OOB in native list patterns: the safe index
  `ListIndexSafe`/`pl_list_get_safe` does not go out of bounds on a short list,
  but returns fallback branches.
- **23:00:** the audit is recorded in `docs/limitations-audit.md`.
- 217 tests; major M10 items (modules/native async/DWARF/epoll)
  are listed separately.

**Why:** go through all stated limitations, close local
defects and separate real bugs from major roadmap features, so as not to
pass the former off as the latter.

## 2026-12-04 22:26 — M9: native backtrace via shadow stack

- Runtime got `TRACE_DEPTH`/`TRACE_STACK` (512 frames) and stubs
  `pl_trace_enter(Str*)`/`pl_trace_leave()` for x86-64 and ARM64.
- Codegen inserts `pl_trace_enter` in the prologue of every Skein function and
  `pl_trace_leave` before every `return`; the panic stub prints
  names from the shadow stack.
- `skn build` passes `trace_names` of the form `inner (file.pl:1:1)`, so
  a native panic shows not only the function but also the source.
- `pl_codegen::Options::trace_names` — optional human-readable
  names; without them, function names are printed.
- Verified on x86-64 and ARM64/qemu; the panic backtrace prints
  `inner`/`middle`/`main` in the correct order.
- 206 tests at the time of M9.

**Why:** close the native-debug part of M9 without DWARF: the shadow stack gives
an accurate call stack at the moment of `panic`, and source names — a link to the file
and line. DWARF/line tables, native async/stdlib, modules and epoll
require separate layers and are moved to M10.

## 2026-12-04 22:08 — M8: release polish, backtrace and ELF symbols

- **ELF symbols:** the linker adds `.symtab`/`.strtab`; functions
  are marked `GLOBAL|FUNC`, data — `GLOBAL|OBJECT`. `nm` and
  `readelf -s` see `main` and `__pl_entry`; section headers got
  `sh_link`/`sh_info`/`sh_entsize`.
- **Interpreter backtrace:** `RuntimeError` stores
  `TraceFrame { function, span }`, `call_user` adds a frame when
  unwinding an error; `skn run` prints `call stack:` with
  `file:line:column`.
- **Diagnostics:** full span highlighting (`^^^^`), correct gutter,
  tab expansion and visual column; suggestions of the nearest names/types via
  edit distance (`pritnln` -> `println`, `Innt` -> `Int`).
- **CLI:** `skn --version` / `skn version`, `docs/release.md` with
  release checklist 0.1.
- 202 tests; README/design/release updated.

**Why:** close M8 release polish: native binaries can now be
inspected with standard `nm`/`readelf`, interpreter errors
show a stack, and diagnostics have become suitable for everyday work.
DWARF/line tables, native backtrace, native async and module
visibility require a separate debug/runtime layer and are moved to M9.

## 2026-12-04 21:51 — M7: stdlib, calculator and ELF patcher

- **fs:** `read_file`/`write_file`/`read_file_bytes`/`write_file_bytes`/
  `file_exists`.
- **bytes:** affine `Bytes`, `bytes_len`/`bytes_get`/`bytes_slice`/
  `bytes_concat`/`bytes_patch`/`bytes_to_str`/`str_bytes`,
  `read_u32_le`/`write_u32_le`/`read_u64_le`/`write_u64_le`.
- **elf:** `elf_is_valid`/`elf_section_exists`/`elf_section_offset`/
  `elf_section_size`/`elf_section_addr`; only ELF64 little-endian,
  all bounds are checked with checked arithmetic.
- **text:** `chars`/`trim`/`split`/`split_whitespace`/`starts_with`/
  `ends_with`/`replace`/`slice`/`parse_int`/`parse_float`.
- **fmt:** `fmt_hex`/`fmt_bin`/`fmt_fixed`.
- Read-only stdlib parameters became `&Str`/`&Bytes`; the type checker allows
  temporary references to literals and call results.
- Demo `examples/calculator.kn` (tokenizer + recursive descent)
  and `examples/elf_patch.kn` (patch a copy of a section; the source is not modified).
- `skn run` executes the interpreter in a thread with a 128 MiB stack, workers —
  32 MiB; deep recursion now hits `MAX_CALL_DEPTH = 512`
  instead of a segfault. This matters for the recursive calculator.
- 197 tests, including CLI tests for `--threads` and running the calculator;
  README/design updated.

**Why:** close M7 with a practical stdlib and two acceptance demos.
The stdlib is still built-in (interpreter), without `pl-std` modules; native
lowering of fs/bytes/ELF/text/async remains for M8.

## 2026-12-04 21:26 — M6-polish: work-stealing, shared state, TCP

- The worker pool switched to a per-worker deque + injector + stealing.
- Added `Mutex[T]`, `RwLock[T]`, `Shared[T]`:
  `mutex`/`mutex_get`/`mutex_set`/`mutex_update`, `rwlock`/`rw_read`/
  `rw_write`, `shared`/`shared_get`; handles are Copy/Send.
- Minimal TCP API on std::net: `tcp_listen`/`tcp_accept`/`tcp_read`/
  `tcp_read_line`/`tcp_write`/`tcp_close`/`tcp_local_addr`.
- The echo server is verified by a test with a real TCP client.
- Type checker: types of Mutex/RwLock/Shared/TcpListener/TcpStream,
  Copy handles, Send checks.
- 189 tests; examples `shared_state.pl`, `network/echo_server.pl`.

**Why:** close the practical M6-polish: parallel shared
state and a network echo. What remains are only optional
stackless coroutines with migration inside await, epoll/nonblocking,
task cancellation and native async.

## 2026-12-04 20:59 — M6a/M6b: tasks, workers and channels

- `spawn` runs a block in the worker pool; `await` consumes a linear
  `Task[T]` and returns the result, splicing the task's output.
- `async fn` returns `Task[T]`; a call places the task in the pool.
- `skn run --threads N` controls the number of workers (by default —
  available_parallelism); `sleep(ms)` is a timer.
- `Chan[T]`/`chan`/`send`/`recv`: channels can be captured by tasks,
  messages are passed through SendValue.
- Type checker: Send checks of the result and captured refs, linearity
  of Task, types `Task[T]`/`Chan[T]`.
- 186 tests; examples `async_tasks.pl`, `async_parallel.pl`,
  `async_channel.pl`.

**Why:** close the practical part of M6: timer, parallel CPU tasks
and message passing. Work-stealing, Mutex/RwLock/Shared, the epoll reactor
and the echo server require a separate runtime/network and are moved to M6-polish
and M7.

## 2026-12-04 20:38 — M5: logic, cut, tabling

- AST/parser: `rel`/`fact`/`table`, `solve`, `and`/`or`/`not`/`!`,
  `?var`, `is`; terms — atoms/numbers/strings/lists/records.
- Runtime engine: unification with occurs check, DFS, cut, negation-as-failure
  with ground-check, arithmetic `is`, clause indexing by the first
  argument.
- Naive tabling: answer tables + fixpoint; `ancestor` and the
  grammar parser work (not full SLG suspension).
- Type checker: types of relation parameters, checking facts/clauses,
  `solve` returns `List[Solution]` with `?var` fields, `each` iterates over them.
- 180 tests; examples `logic_ancestor.pl`, `logic_features.pl`,
  `logic_grammar.kn`.

**Why:** close M5 acceptance: `ancestor`, grammar parser and
Datalog analysis. Native code generation for logic is not yet done —
the engine lives in the interpreter, as fixed in the design.

## 2026-12-04 20:08 — M2e: stack effects, generic impl, defaults, numeric

- Pipelines switched to row-polymorphic stack effects: values accumulate
  on the stack, functions consume the top arguments, explicit arguments
  are pushed left to right, `..a` is preserved; errors show the effect.
- The interpreter uses the same stack semantics and arity for builtins,
  sections, constructors and trait methods.
- `CheckOutput.effects` and `skn check --effects` print
  `(..a Inputs -- ..a Output)`.
- Generic `impl[T: Bound] Trait[Pattern]` with recursive matching and
  bound checking; the interpreter selects a generic impl by runtime type.
- Default trait methods: the body is checked, an impl may omit them,
  dispatch falls back to the default.
- `sum`/`abs`/`int`/`float` are overloaded through `Sum`/`Num`/`ToInt`/`ToFloat`.
- 174 tests; examples `stack_effects.pl`, `generic_impl.pl`,
  `numeric_overload.pl`.

**Why:** close M2e acceptance: clear stack-effect errors and
typing of generic code. Modular visibility `mod`/`use` is moved
to a separate polish because it requires full namespaces.

## 2026-12-04 19:38 — stable native tests

- `run_command` in the tests retries the launch on `ETXTBSY` with a short pause.
- This removes rare failures when a parallel test is still closing
  a just-written ELF.
- 10 consecutive `pl-codegen` runs without failures.

**Why:** tests should not depend on a file-system race when
different ELFs are written and run concurrently.

## 2026-12-04 19:36 — M4 completed

- M4 acceptance passed on x86-64 and ARM64: native hello/arith,
  strings, lists, records, ADT/match, argv, panic/exit.
- ELF is static, with RX/RW segments, section headers and entry point;
  `ldd` → `not a dynamic executable`.
- 164 tests; `clippy -D warnings` clean; all examples pass
  `skn check`/`skn run`, native examples build for both architectures.
- DWARF/backtrace, envp/auxv, TLS and signals are moved to a later polish.

**Why:** record the completion of M4 and not mix the mandatory
acceptance with optional debugging infrastructure. The next
major block is M2e (stack effects) or M5 (logic).

## 2026-12-04 19:35 — M4c.2b: ARM64

- `Target::Aarch64` in `pl_codegen::Options`, `skn build --target aarch64`.
- Cranelift AArch64 + ELF `EM_AARCH64`; the linker understands
  `CALL26/JUMP26/ADRP/ADD_ABS_LO12_NC/LDST*_ABS_LO12_NC/ABS64`.
- Separate AArch64 syscall stubs: `_start`, write/exit, itoa,
  bump-alloc, Str/List runtime, argv, panic.
- The test compiles an ARM64 ELF and runs it via `qemu-aarch64-static`:
  strings, lists, ADT/match, arguments.
- 164 tests.

**Why:** the second target platform from the design; it also verifies that
the IR and linker are not tied to a single architecture.

## 2026-12-04 19:26 — M4c.2a: release optimization

- `pl_codegen::Options { optimize }`; `compile_with`.
- `skn build --release` enables Cranelift `opt_level=speed`, the dev build
  remains `none`.
- A CLI test builds hello with `--release` and runs it.
- 164 tests.

**Why:** provide a controllable choice between fast builds and optimized
code before adding ARM64/DWARF.

## 2026-12-04 19:24 — M4c.1: section headers and exit

- The ELF linker builds `.text/.data/.bss/.runtime/.heap/.shstrtab`,
  `e_shoff/e_shnum/e_shstrndx`; `readelf -S` and section-to-segment
  mapping work.
- Added `exit(code: Int) -> Never`: type checker, interpreter
  (CLI return code) and native syscall exit.
- Native exit does not print "after"; the test checks stdout and code 7.
- 164 tests.

**Why:** proper sections are needed for debugging, future DWARF and
external ELF tools; `exit` completes the set of basic runtime functions.

## 2026-12-04 19:20 — M4b.2e: main arguments and panic

- `_start` now passes argc/argv to the generated `__pl_entry`.
- `pl_args_list` builds `[Str]` from argv (without argv[0]); `main(args: [Str])`
  receives it as an ordinary list.
- Added `panic(Str)`: type checker/Never, the interpreter returns a
  runtime error, native writes the message to stderr and terminates the process
  with code 101.
- Added examples `native_adt.pl`, `native_strings.pl`; 163 tests.

**Why:** close M4b: CLI arguments and abnormal termination are needed
by any real binary, and the `__pl_entry` wrapper separates the system
entry point from the user `main` signature.

## 2026-12-04 19:13 — M4b.2d: ADT and match

- Monomorphic ADT: heap block `{tag, payload}`, `AdtMake`/`AdtTag`,
  constructors with fields, nullary constructors.
- `match` lowered into a chain of checks with bindings, guards and a result:
  ADT variants, Int/Bool/Str literals, record patterns, wildcard.
- Runtime/IR: `FieldLoad` reused for payload, the tag is stored
  in the first word.
- 162 tests; the test runs `Maybe`, `Shape`, guards and a record pattern.

**Why:** ADT and `match` are the main data model of Skein; without them M4b
cannot be considered closed. The implementation also verifies branching, tag dispatch
and variable binding in lowering.

## 2026-12-04 19:08 — M4b.2c: native records

- Closed records of `Int`/`Bool`/`Str` fields are represented by heap blocks.
- The layout is canonicalized by sorting fields by name, so structurally
  identical records get one `RecordId`.
- `RecordMake`/`FieldLoad` in IR; fields are read by offset, Bool
  is truncated from i64, records are passed and returned as pointers.
- 160 tests; the test runs a record parameter, a record result and a Bool field.

**Why:** records are the basis for ADT, `match`, stdlib and `main` arguments;
the canonical layout also simplifies future structural equality.

## 2026-12-04 19:05 — M4b.2b: native lists and for

- Lists `[Int]`, `[Bool]`, `[Str]` are represented as `{len, data}` in the heap.
- List literals, `+` (concat), indexing with a bounds check, `len`.
- `for x in xs` with a separate counter, correct `break`/`continue`
  and element loading through the runtime.
- Runtime: `pl_list_get`, `pl_list_concat`, using `pl_alloc`.
- 158 tests; the test runs literals, indices, concat, `for` over Int/Str/Bool.

**Why:** lists are the minimal dynamic structure needed for
`main` arguments, `match` over lists and the future stdlib. It also verifies
heap allocation, the runtime bounds check and the lowering loop.

## 2026-12-04 19:00 — M4b.2a: heap and Str values

- Added a bump allocator: a fixed 16 MiB RW segment, header
  `{heap_cur, heap_end}` and syscall stub `pl_alloc`.
- `Str` is now a pointer value to `{len: u64, bytes}`; static
  strings get the same header.
- Implemented `+` (concat), `len`, `==`/`!=` and `println(Str)` for
  variables; strings can be stored in `let`, passed and returned.
- The ELF got a third RW segment for runtime globals and the heap.
- 156 tests; a new test builds and runs a string program.

**Why:** without strings and a heap one cannot move on to lists, records, ADT and
`match`/`for`; it also verifies that the linker can handle multiple segments
and runtime data at fixed addresses.

## 2026-12-04 18:51 — M4b.1: Bool printing and RX/RW segments

- `println(Bool)` lowered into a branch with `PrintStr("true/false\n")`.
- The ELF linker now builds two `PT_LOAD`s: RX for code and RW for data,
  W^X is no longer violated.
- The test checks the segments' `p_flags` and the absence of RWX.
- 154 tests.

**Why:** remove the first ELF architectural debt (executable data)
and close basic printing of all scalar types before adding the allocator.

## 2026-12-04 18:44 — M4a: the first native ELF

- Added `pl-ir` (core IR + lowering) and `pl-codegen` (Cranelift +
  a custom ELF linker + syscall stubs).
- `skn build` builds a static x86-64 ELF without libc and the system `ld`.
- Int/Bool/(), functions, recursion, `let`/`:=`, `if`,
  `while`, `break`/`continue`, `println(Str)` and `println(Int)` work natively.
- Added `examples/native_hello.kn`, `examples/native_arith.kn`,
  a CLI build/run test and codegen tests.

**Why:** close the first step of M4 and get a real native binary
on which the IR, ABI and linker can be verified before adding the allocator
and complex types.

## 2026-12-04 18:15 — M3h: completion of borrow checker v1

- NLL in loops/copies/lambdas, nested and dynamic borrow splitting,
  string references read-only.
- Checking for linear leaks on `return`, consumption of linear in
  `while true { ...; break }`, lists of linear values.
- File: writing at the current position, `append`, `truncate`, UTF-8 checks.
- 143 tests; examples `borrow_dynamic.pl`, `linear_loop.pl`,
  `file_write_modes.pl`.

**Why:** remove the remaining conservative parts of M3 and fix the
ownership/borrowing semantics before starting the native backend.

## 2026-12-04 17:29 — M3g: NLL and nested splitting

- NLL release at the last use for loops, reference copies
  and stored lambdas.
- Nested borrow splitting over fields and literal indices.
- Writing at the current file position.

**Why:** make the borrow checker suitable for real code and
prepare the types that the native lowering will then need.
