# Skein limitations audit

**Date:** 2026-12-04, 22:43-23:00 (local time).
**Method:** README/design/release/changelog, `rg` for `TODO`/"not yet"/
"unsupported", manual checks in the interpreter and native builds on
x86-64/ARM64, a full `cargo test`, `cargo clippy -D warnings`, and every
example under `skn check`/`skn run`.

## Fixed

| Time | Finding | Fix and explanation |
|---|---|---|
| 22:44 | The interpreter lost buffered stdout on `exit`/`panic`. | `RuntimeError` gained an `output` field; `run`/`run_with_threads` preserve output up to the error, and the CLI prints it before the diagnostic. |
| 22:46 | `query` was lexed, but the parser only accepted `solve`. | `TokenKind::Query` is parsed as an alias for `Expr::Solve`; a parser test and usage in `logic_features.kn` were added. |
| 22:47 | The native shadow stack held 512 frames and silently truncated. | Increased to 4096 frames; runtime globals and heap-start were recalculated, and x86-64/ARM64 were verified. |
| 22:48 | The calculator did not support unary minus. | Added `Neg` to `Expr`; `parse_factor` parses `-factor`, and `eval` computes `0 - value`. |
| 22:50 | Native `div`/`mod` by zero produced SIGFPE instead of a Skein panic. | Codegen inserts a zero check, calls `pl_panic("division by zero")`, and traps; verified on x86-64/ARM64. |
| 22:52 | Native did not support list patterns or `..rest`. | Added `Inst::ListSlice`, runtime `pl_list_slice`, and list-pattern lowering; recursive `sum` works. |
| 22:53 | Native did not support or-patterns; the type checker did not verify that bindings matched. | Or-patterns expand into separate branches; the type checker compares binding sets and rejects mismatches. |
| 22:55 | Native rejected empty lists even with an annotation or parameter type. | `lower_expr_expected` uses the expected `Type::List`; `let xs: [Int] = []` and `f([])` work. |
| 22:56 | Native add/sub/mul overflowed silently; shifts were not parsed or checked. | Added `sadd/ssub/smul_overflow`, `div/mod` checks, and shift-range checks; `<<`/`>>` were added to the parser. |
| 22:58 | Native interpolation silently printed `{x}` as a literal. | Lowering now diagnoses `{`/`}` in native strings instead of producing incorrect output. |
| 22:58 | `skn run` could not run the type checker. | Added `skn run --check`; errors are printed with spans/suggestions before execution. |
| 23:03 | A native list pattern with several elements performed `ListIndex` before the length check and could crash on a short list. | Added `Inst::ListIndexSafe` + `pl_list_get_safe`; list patterns use the safe index, and `[a,b]` on `[1]` falls through. |
| 23:05 | `fn empty() -> [Int] { [] }` was not lowered even though the type was known from the signature. | `lower_block_expected` uses the return type for the tail expression; an empty list in a return works on x86-64/ARM64. |
| 23:06 | The type checker did not validate names in `"{x}"`; the error surfaced only at runtime. | `check_interpolation` validates the name/Show/suggestion; `pritnln` suggests `println`. |
| 23:08 | Checking the tail type broke `fn f() -> Int { panic(...) }`: Unit from a diverging call was treated as an error. | `expr_diverges`/`block_diverges` allow `panic`/`exit` in non-Unit returns; the native panic backtrace works again. |
| 23:09 | `skn run --threads 2 --check` did not recognize `--check` after `--threads`. | Flags are parsed in a loop in any order before program arguments. |
| 22:59 | After adding `RuntimeError.output`, clippy complained about the large `Err`. | `early_return` is boxed as `Box<Value>`; the error size is reduced and clippy is clean again. |

## Verified and left as intentional limitations

These are not defects but boundaries of the current design; they are recorded
in the README/design documents:

- **UTF-8:** strings are indexed by bytes and `Char` by code point; grapheme
  clusters and `&mut` on a string index are intentionally rejected.
- **Linearity:** affine types; `Task` is linear; generic `T` is treated as
  `Copy`.
- **Native subset:** Drop frees the per-process heap; shared-get/read/recv
  copy into the heap, while set/write/recv/update free the old arena value;
  handles in aggregates/containers/`spawn` are cloned with a refcount,
  getters copy into the heap, and set/write/recv/update free the old value;
  list builtins free/clone elements, and `ListConcat`/`StrConcat` free
  temporary containers/strings; boxed function locals containing references
  are freed. Native TCP uses a shared epoll fd with cached registration and
  eventfd wakeups on `cancel`; without eventfd it uses 5 ms polling, with
  eventfd a 1 s fallback. `cancel` gives 20 ms for a cooperative exit, then
  sends SIGTERM; blocking fs calls are cancelled by the same SIGTERM.
  Top-level `&temp` Ref boxes and immutable Refs in aggregates/returns are
  freed; valid borrowed `&mut` in aggregates/returns work, while owned
  `&mut temp` in those positions is rejected. Borrowed-source list pipelines
  are supported; exotic fold views are not. `clone(x)` and borrowing
  builtins (`len`, `str`, `print`/`println`, `type_of`, `assert_eq`,
  comparisons) do not move the source value; `bytes_to_str` copies Bytes
  into Str.
- **TCP:** blocking API; native uses a shared epoll reactor, cached
  registration, and eventfd cancellation; fs calls are not interrupted.
- **Allocator:** the main process uses 8 MiB; each fork task gets 4 MiB from
  a 64 MiB shared arena. Process heap: per-task magazine up to 256 B +
  address-ordered first-fit free-list with two-sided coalescing and
  top-rewind; shared arena: sorted free-list with coalescing and top-rewind.
- **ELF:** ELF64 little-endian, section table only; no program
  headers/relocations in the standard-library API.
- **M5:** positive strata use top-down SLG: per-relation tables, suspension
  of continuations, and resumption on every new answer. Strata with
  `cut`/`not` remain on the SCC-level bottom-up fallback. Answer subsumption
  applies restraint immediately and compacts tables after the fixpoint.
- **Diagnostics:** stable codes
  `SKN0001/SKN0002/SKN0100/SKN0101/SKN0102/SKN0103/SKN0104/SKN0105/SKN0106/`
  `SKN0107/SKN0108/SKN0109/SKN0110/SKN0111/SKN0112/SKN0113/SKN0114/`
  `SKN0200/SKN0300/SKN0301/SKN0400`,
  all owned by `pl-diagnostics` (`ErrorCode`), so a code cannot be invented at a
  call site; every type-checker site carries a category code, and the generic
  `SKN0100` is a reserved fallback that nothing emits today;
  multiple errors are collected across independent declarations/functions
  and at statement level inside a function. Multiple errors inside a single
  expression still produce only the first diagnostic.
- **`@send`/`@sync`:** checked on function parameters/returns and type
  fields; generic types get a conditional marker impl (all parameters must
  be Send/Sync). There is no explicit bounds syntax for type parameters yet.
- **Function types:** `fn(T) -> R` works in the interpreter and natively;
  named function pointers and non-capturing lambdas are supported.
  Capturing closures in native code produce an explicit diagnostic.
- **Namespaces:** `mod`/`use`/`pub`, group imports, and aliases; there are no
  runtime module objects, and the namespace remains flat.
- **Release:** a man page and optional GPG signing exist; the package
  manager/`skein.skn` manifest and LSP are still missing.

## M10 progress

M10a-f.54 are closed (see [m10-log.md](m10-log.md)):

- visibility for functions/types/traits/variants (`mod`/`use`/`pub`), and
  `skn run` with type checking;
- cooperative `cancel`, nonblocking TCP;
- DWARF v4 line info;
- native Char/Float/Bytes/fs, nested ADTs/records, interpolation, and Int
  format specs;
- epoll-wait and blocking TCP cancellation;
- envp/auxv, static TLS, and fatal signals;
- stratified tabling, native sequential async/text;
- a persistent epoll reactor with eventfd;
- SLG-style delta tabling with stratification;
- native endian operations, ELF magic, and ELF sections;
- native text remainder (`slice`/`replace`/`parse_float`/`fmt_fixed`/
  `split*`);
- native logic, parallel fork-based async, and the blocking pool;
- native stdlib, pipelines/lambdas, Option/Result/`?`, tuples, file handles,
  nested/recursive generic ADTs/functions, traits, modules, open records,
  stack effects, TCP/Chan/Shared/Mutex, printing, shared heap,
  references/borrowing, aggregate show/str, shared-arena chunk recycling,
  native Drop/free-list, shallow-free list containers, shared-arena
  copy-out/free, conservative handle Drop, native TCP epoll cancellation,
  handle refcount for function arguments/returns, full
  aggregate/container/spawn ownership, boxed-local Drop, list/text temporary
  ownership, owned temporary refs, non-ground logic answer tables,
  grammar/linker docs, owned aggregate/return refs, borrowed pipelines, and
  answer subsumption/compaction.

M10f is closed. The listed memory/pipeline/logic leftovers are resolved;
general limitations are listed above.

## Result

At the time of this audit: **217 tests**, clean clippy, every example passed
`check`/`run`, native x86-64 and ARM64 smoke tests passed, and panic
backtraces plus the new arithmetic checks were verified on both
architectures.

The current release gate is **330 tests**; see `docs/release.md`.

## Runtime hardening follow-up (2026-12-08)

**Scope:** `crates/pl-interp` — the runtime half of the audit. Ten defects where
a recoverable error became a hang, a killed process or an unbounded allocation.

### Fixed

| Finding | Fix and regression test |
|---|---|
| `recv` blocked in `Receiver::recv` while holding the channel mutex: a cancelled task never left the call, and every other receiver queued behind the same lock. | Waits in 50 ms slices, re-locking per attempt, with `check_cancelled()` between them. `recv_returns_when_the_task_is_cancelled`, `concurrent_receivers_are_not_behind_one_lock`. |
| `cancel` called `JoinHandle::join`: self-cancellation deadlocked, and cancelling a stuck target blocked the caller forever. | The target is marked, then waited on for at most 500 ms (`CANCEL_JOIN_TIMEOUT`) via `TaskHandle::join_within`; self-cancellation (`Arc::ptr_eq` on the cancel handle) returns without joining; an unresponsive target is detached. Covered by the two tests above plus `await_returns_when_the_waiting_task_is_cancelled`. |
| `await` waited without a cancellation check. | Same sliced wait as `recv`. `await_returns_when_the_waiting_task_is_cancelled`. |
| A panic in a blocking-pool job killed the thread; enough panics starved the pool and later jobs never ran. | `catch_unwind` per job, and the panic travels back to the caller as "blocking job panicked" instead of a disconnected channel. `executor::tests::panicking_blocking_jobs_do_not_starve_the_pool`. |
| `Mutex` guards were `lock().expect(...)`/`map_err`, so a poisoned lock bricked the runtime. | `executor::lock_or_recover` (`PoisonError::into_inner`) everywhere the runtime locks. `executor::tests::tasks_run_after_a_poisoned_lock`. |
| `mutex_update` held the guard across user code: re-entering the same mutex deadlocked. | The guard is still held (that is what keeps `mutex_update(m, x -> x + 1)` atomic), but locked mutexes are tracked per thread, so re-entry reports an error. `mutex_update_reentry_reports_an_error`. |
| `tcp_read`/`tcp_read_line`/`tcp_write` held the stream mutex while waiting in epoll; `tcp_accept` blocked in the kernel after wake-up. | Wait for readiness without the lock, then `recv`/`send` with `MSG_DONTWAIT` and `accept4` with `SOCK_NONBLOCK`; losers of the race loop back to the wait instead of sleeping in the kernel. `tcp_read_releases_the_stream_lock_while_waiting`. |
| One epoll reactor shared by the pool: `EPOLL_CTL_ADD` on an fd already registered returned `EEXIST`, `maxevents = 1` could hide an event, and readiness was not per-task. | The reactor is thread-local, registrations carry unique tokens, `EEXIST` falls back to `EPOLL_CTL_MOD`, registrations are removed by an RAII guard and each wait reads up to four events. `two_tasks_accept_from_the_same_listener`. |
| Unbounded `range`, `read_file`/`read_file_bytes`, `tcp_read_line` and task queue: OOM instead of an error. | Ceilings of 1M items, 512 MiB, 1 MiB and 16 384 queued tasks per worker. `range_refuses_oversized_lists`, `read_file_refuses_oversized_files`, `executor::tests::queued_tasks_are_capped`. |
| `elf_section_info` did unchecked arithmetic on file-supplied offsets. | `checked_mul`/`checked_add` and bounds checks throughout; a corrupted header is a `RuntimeError`. `elf_parser_rejects_corrupted_headers`. |
| `os_raise` accepted `SIGKILL`/`SIGSTOP`, which cannot be caught and take down (or freeze) the whole process — in tests, the runner. | Both are refused, as are signals outside `1..=SIGRTMAX`. `os_raise_refuses_signals_it_cannot_catch`. |

The gate also stopped being flaky: `runs_nonblocking_tcp` synchronises with the
program through a marker file instead of sleep ordering, and
`pl-project::discovers_nearest_manifest_from_nested_directory` canonicalises the
expected root (on Android `/data/data/...` is a symlink to `/data/user/0/...`).

### Native reads are bounded by the heap, and say so

The runtime stubs never allocated without bound: every allocation checks
`HEAP_END` first. The defect was the failure path — `.fs_oom` exited with code 1
and printed nothing, so a native `read_file` of a file larger than the then-16 MiB
heap looked like a crash. Both stubs now write `out of memory: the runtime heap is
exhausted` to stderr before exiting, which covers `read_file`/`read_stdin`,
`tcp_read_line` growth and every other allocation failure.

This means the native ceiling is the heap size (now 256 MiB), not the interpreter's
512 MiB — different memory models, not a divergence to fix. The post-hoc length
guards in `pl-codegen` stay as a backstop in case the heap grows; today the stub
refuses first, which is covered by
`reports_heap_exhaustion_when_reading_a_large_file`.

`runtime/gen_offsets.py` was rewritten so the stub pipeline works on any host: it
assembles both targets with `clang -target` and reads the objects with a small
Python ELF reader instead of `objcopy`/`objdump`/`nm`/`readelf`, which only handle
the host architecture. `runtime/build.sh` is now the single entry point (it
rebuilds both blobs and `offsets.rs`), and `build_aarch64.sh` is an alias.

### Still open
- **`RwLock` has no reentrancy hazard**, but it had the same two lock defects as
  `Mutex` and they are now fixed the same way: acquisition is cancellable
  (`try_read`/`try_write` + `check_cancelled`) and poison tolerant. Only `Mutex`
  needs reentry tracking, because only `mutex_update` runs user code under a
  guard.
- **God files:** `FunctionLowerer` in `crates/pl-ir/src/lib.rs` is ~9400 lines
  (`lower_expr`'s `Expr::Call` arm alone is 640); `pl-types` (8217) and
  `pl-codegen` (6983) are the same class.
- **Property/fuzz tests** for the lexer and parser (11 + 21 unit tests today).
- **`/tmp` hard-coded** in tests of `crates/pl-types/src/lib.rs`.
- **Unicode identifiers:** `docs/grammar.md` promises them, `pl-lexer`
  (`is_ident_start`) is ASCII-only, and `pl-types` accepts Unicode-alphanumerics in
  interpolation. Three sources disagree.
- **Docs:** `docs/design.md` still calls `pl-logic`/`pl-linker`/`pl-hir`/`pl-runtime`
  "planned" and claims "no libc and no `unsafe`", which is false for `pl-interp`
  (epoll/eventfd/`accept4`).
- **The differential test covers one architecture per run.** It now builds for
  the host (`Target::host()`) instead of being gated to x86-64, so ARM64 runs the
  47 cases for real; a CI run on `ubuntu-latest` still adds the x86-64 side, and a
  cross-target comparison needs qemu.
