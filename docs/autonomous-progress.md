# Autonomous progress log

Format: time — commit — what was done — what it yielded — next step.
Work is done in local commits; each block can be reverted separately.

## 2026-12-07

### 02:40–03:20 — Skein 0.2.1 portability release
- Fixed Termux/Android portability: tests use `std::env::temp_dir()`;
  examples use `TMPDIR` with a `/tmp` fallback; `verify.sh` uses `$TMPDIR`.
- Enabled the x86 Cranelift backend so `--target x86_64` works on ARM64;
  added a cross-target ELF regression test.
- Packaged `skein-0.2.1-aarch64-linux-android.tar.gz` and
  `skein-0.2.1-x86_64-unknown-linux-musl.tar.gz` with `.sha256` checksums,
  tagged `v0.2.1`, published the GitHub release.
- Result: tests/clippy/fmt clean; `verify.sh` green on Termux; x86-64 musl
  compiler smoke-tested under `qemu-x86_64`.

## 2026-12-06

### 21:25–21:50 — Skein 0.2.0 release
- Bumped workspace to `0.2.0`; release notes cover the project system,
  `skn init`/`new`, `skein.skn`, build steps, discovery, and docs.
- Updated release/installation docs, man page, changelog, and logs.
- Packaged `skein-0.2.0-x86_64-unknown-linux-gnu.tar.gz` + `.sha256`,
  tagged `v0.2.0`, published GitHub release.
- Result: 330 tests, clippy/fmt clean, verify.sh green x86-64/ARM64, CI green.

### 20:45–21:25 — Project system: `skein.skn`, `skn init`, build steps
- Studied Zig's `build.zig`/`build.zig.zon`/`std.Build` workflow for the
  init, step, help, output-layout, and target-option shape.
- Added `pl-project`: `skein.skn` record manifest, validation, discovery,
  entry/output/binary paths; `SKN0400` manifest diagnostics.
- CLI: `skn init [name]` (alias `new`), project `build`
  (`install`/`run`/`check`/`clean`), `skn clean`, project `run`/`check`,
  and project-aware `build --help`.
- New projects: `skein.skn`, `src/main.kn`, `.gitignore`; output
  `out/bin/<name>`; `build run` cross-target guard.
- Added `docs/projects.md`, README/design/grammar/man updates, and a
  project smoke test in `verify.sh`.
- Result: 330 tests, clippy/fmt clean, verify green on x86-64 and ARM64.

### 20:20–20:45 — English public release and repository polish
- README, all docs, changelog, logs, example comments, CLI help, and
  diagnostics translated to English; no Cyrillic text remains.
- Diagnostic codes `PLxxxx` → `SKNxxxx`; sample output rebranded to Skein.
- Added CI workflow (fmt/clippy/tests/native x86-64+ARM64), CONTRIBUTING,
  CI badge, and package docs for the contribution guide.
- Fixed MIT copyright holder and man-page paths.
- Result: 313 tests, clippy/fmt clean, verify.sh green on x86-64 and ARM64.


### 20:00–20:20 — `skn` CLI, the Skein language, `.kn`
- Language: Skein; CLI: `skn` (aliases `skein`, `pl`); sources: `.kn`.
- `pl-cli` bin → `skn`; man `skn.1`; install/package symlinks.
- Examples renamed `.pl` → `.kn`; docs/README commands → `skn`.
- Release tar: `skein-...`; GPG: `SKEIN_GPG_KEY`.
- Result: 313 tests, verify.sh ok, all examples native x86-64/ARM64.

### 19:20–19:28 — Termux/ARM64 host-default target
- `skn build` without `--target` selects the host architecture.
- `docs/release.md`: Termux instructions (cross-compilation and building
  the compiler on the phone).
- Verified: ARM64 ELF from an x86-64 host works on Termux.
- Tests: 313, unchanged.

### 19:04–19:20 — hexdump without hardcoding: file/stdin
- `examples/hexdump.kn`: argument = file, no argument = stdin.
- Added `read_stdin_bytes() -> Bytes`: interpreter and native
  stub `pl_read_stdin` (x86-64/ARM64, buffer growth).
- `verify.sh`: examples with `/dev/null`, release/native smoke for
  stdin and file.
- Result: 313 tests, clippy/fmt clean, all examples native x86-64/ARM64.

### 18:36–18:52 — hexdump example
- `examples/hexdump.kn`: offset, 16 bytes hex, groups of 8, ASCII,
  padding; a demo file when there are no arguments, or the specified file when there is an argument.
- Works in interp + native x86-64/ARM64; test
  `runs_native_hexdump_example`.
- Result: 312 tests, clippy/fmt clean, all examples native x86-64/ARM64.

### 18:13–18:36 — base64 example, `clone` and borrow-builtins
- `examples/base64.kn`: encoder/decoder + round-trip; interp and native
  x86-64/ARM64 produce identical output.
- Native fixes: owned return through `if`/recursion, borrowed views
  of boxed locals, `bytes_to_str` now copies Bytes.
- `clone(x)` builtin; `len`/`str`/`print`/`println`/`type_of`/
  `assert_eq` and comparisons borrow their arguments.
- Result: 311 tests, clippy/fmt clean, all examples native x86-64/ARM64.

### 15:27–15:47 — remaining limits: SLG, diagnostics, lambdas, release
- Top-down SLG for positive strata: per-relation tables, suspension
  of continuations, resumption on every new answer; cut/not — fallback.
- Multi-error within a single function at statement level.
- `@send`/`@sync` on generic types — conditional marker impl.
- Native non-capturing lambdas via lifting into a synthetic function;
  capturing lambdas — explicit diagnostic.
- Release: man page `pl.1`, installation into `share/man/man1`,
  optional GPG signing.
- Result: 307 tests, clippy/fmt clean, examples native x86-64/ARM64.

### 15:00–15:27 — `@send`/`@sync`, function types, namespaces
- `@send`/`@sync` on functions/methods and non-generic types: checking
  parameters/return/fields and a marker impl.
- Function types `fn(T) -> R`: parser, type checker, interpreter;
  native `FuncAddr`/`CallIndirect` — named functions can be
  passed/returned/called indirectly on x86-64 and ARM64.
- Namespaces: `use m::{a, b}`, `use m::f as g`, nested modules,
  qualified names; aliases work in interp and IR.
- Native lambdas/closures as first-class values — a limitation.
- Result: 302 tests, clippy/fmt clean, examples native x86-64/ARM64.
- All five items are closed.

### 14:51–15:00 — multi-error diagnostics and error codes
- `pl-types::check_all` + `CheckReport`: errors from independent functions
  are collected rather than aborting the check at the first one.
- `pl-parser::parse_source_all`: recovery at the next
  top-level declaration, multiple `SKN0002`.
- Codes: `SKN0001` lex, `SKN0002` parse, `SKN0100` type, `SKN0101`
  unknown type/name, `SKN0103` move/borrow, `SKN0200` runtime,
  `SKN0300` IR, `SKN0301` native codegen.
- `skn check`/`skn build`/`skn run --check` print all errors;
  `skn parse` — partial AST and all errors.
- Result: 294 tests, clippy/fmt clean, examples native x86-64/ARM64.
- Next: language polish (`@send`/`@sync`, function types,
  namespaces) — closed by the following block.

### 14:42–14:51 — SLG answer restraint and suspension/resumption
- `add_rows` immediately removes rows covered by a new, more general
  answer row (incremental restraint).
- Unit tests: restraint, nested list-subsumption; interp test
  of a three-link cycle `a -> b -> c -> a` with base facts.
- Tabling: SCC-level suspension/resumption (partial tables +
  delta resumption); full top-down per-call SLG is not claimed.
- Result: 291 tests, clippy/fmt clean, examples native x86-64/ARM64.
- Next: diagnostics (multi-error and error codes).

### 14:07–14:42 — allocator magazine/coalescing and a shared epoll reactor
- Process heap: per-task magazine (16 bins × 4) for blocks ≤256 B;
  address-ordered free-list with two-sided coalescing, top-rewind and
  magazine flush when freeing the top block.
- Shared arena: sorted free-list, coalescing and top-rewind.
- Native TCP: one epoll-fd per process, cached registration
  (MOD → DEL+ADD), eventfd for `cancel`; 1 s fallback timeout,
  5 ms only without eventfd.
- Tests: `runs_native_allocator_reuse`, two TCP connections,
  TCP cancellation with a cloned listener.
- Result: 289 tests, clippy/fmt clean, examples native x86-64/ARM64.
- Next: true SLG restraint/suspension (item 3).

### 13:40–13:43 — mutable refs, borrowed pipelines, answer subsumption
- Mutable `&mut` in aggregates/returns: valid borrowed aliases
  (`[&mut x]`, `identity_mut`) work; an owned temporary `&mut temp`
  in an aggregate/return is rejected by a diagnostic instead of leaking.
- Borrowed-source pipelines: `map`/`where`/`head`/`last`/`reverse`/
  `take`/`drop`/`push`/`join` work from list fields without freeing
  someone else's container; pipeline stages `take(2)`/`drop(1)`/
  `push(x)`/`join(sep)` added.
- `pl-logic`: answer subsumption — new rows covered by an existing
  more general row are not added; a unit test
  `subsumption_prefers_general_answers` was added.
- Answer subsumption is completed by compaction: after fixpoint, tables
  remove rows covered by a more general one; a unit test was added.
- Result: 287 tests, clippy clean, all examples native x86-64/ARM64.
- The listed remaining items are closed.

### 13:25–13:40 — owned Ref in aggregates and returns
- Immutable `&T` in lists/records/ADTs is deep-copied into an owned Ref box;
  `deep_free` frees the inner value and the box. `Return` of an immutable Ref returns
  an owned copy; the caller marks the Call dst as owned. Mutable Ref remains
  transfer/leak.
- Result: 300k cycles of `&temp` in a list/record and `identity_ref` without OOM;
  the `runs_native_ref_ownership` test was extended.
- Remaining: mutable Ref in aggregates/returns, answer
  subsumption/restraint, borrowed-source pipelines.

### 13:06–13:25 — logic non-ground answers, grammar and linker docs
- `pl-logic`: answer tables store non-ground rows with variable
  canonicalization and freshening on lookup; `add_rows` no longer discards
  non-ground answers. A test for `query`/modules/non-ground answers
  in the interpreter and native logic was added.
- `docs/grammar.md` + golden AST `crates/pl-parser/tests/golden/` and
  parsing of all `examples/*.kn`.
- `docs/linker.md`: segments, symbols, x86-64/AArch64 relocations,
  ELF sections, and limitations.
- M5-polish/grammar/linker are marked closed; what remains is answer
  subsumption/restraint and owned Ref in aggregates/returns.
- Result: 283 tests (with golden), clippy clean.

### 12:45–13:06 — owned temporary refs and fs cancellation
- `&temp` Ref boxes gained ownership: `owned_refs`/
  `owned_boxed_refs`/`claimed_refs`; Drop frees inner + box,
  aliases do not double-free, `&local` remains borrowed.
- Temporary owned refs passed to a user function
  are freed after the statement; Return transfers ownership.
- Native fs cancellation is covered by a test: `read_file`/`write_file` on a FIFO
  are cancelled via SIGTERM after a grace period.
- Result: 280 tests, clippy clean, all examples native x86-64/ARM64.
- Remaining: owned Ref inside aggregates/returns, borrowed-source
  pipeline edge cases, M5-polish/grammar/linker.

## 2026-12-05

### 19:18–21:51 — full native ownership
- Handles: `HandleWrap` with arena wrappers; `deep_copy`/`deep_free`
  clone/release the refcount; user lists/records/ADTs
  clone handle fields, containers store arena wrappers, getters
  clone into the heap, `recv` transfers ownership.
- Spawn: all owned-memory captures are deep-copied into the child heap,
  cleaned up on exit; the parent state is restored after
  lowering the child; task slots are reused via a free-list.
- Match: per-arm shallow-free of the container if the source was not
  "claimed" by a pattern binding; field/index no longer move
  the base; recursive ADTs fixed (`sum`, calculator).
- List builtins: `map`/`where`/`take`/`drop`/`head`/`last`/`push`/
  `each`/`fold`/`sum`/`join` free/clone elements;
  `ListConcat`/`StrConcat` free temporary containers/strings.
- Boxed locals (functions with refs) gained Drop: unbox → deep_free →
  free box, with `moved_boxed`; `&` arguments are no longer boxed needlessly,
  temporary `&temp` values are freed after the statement/iteration.
- Result: 278 tests, clippy clean, all examples native x86-64/ARM64.
- Remaining: Ref boxes for user `&temp`, fs cancellation, and
  borrowed-source edge cases in pipelines.

### 19:14–19:18 — refcount of returned handles
- `Return` for a handle: if the value escaped (was taken from an aggregate/
  container), a refcount clone of the wrapper is returned; otherwise ownership
  is transferred. `Call dst` for a non-async handle no longer escapes.
- Result: 1M cycles of `make()`/`identity()` returning `Shared` without OOM
  on x86-64/ARM64; 277 tests.
- Remaining: handles in aggregates/`spawn` and temporary values of read-only
  builtins.

### 18:55–19:14 — refcount for function handle arguments
- The `Shared`/`Mutex`/`RwLock`/`Chan` blocks gained an atomic
  refcount; `HandleClone`/`HandleUnref`, `pl_handle_clone`/
  `pl_handle_unref`.
- Arguments of user functions are passed as wrapper clones with
  `+1` to the refcount; handle parameters belong to the caller/callee and
  are released on exit. `shared_get`/`mutex_get`/`recv`/aggregates/
  `spawn` still escape/leak.
- Result: 1M cycles of `shared`/`mutex`/`chan` passed to a helper function,
  without OOM on x86-64/ARM64; 277 tests.
- Remaining: handles in aggregates/returns/`spawn` and temporary values
  of read-only builtins.

### 18:17–18:55 — native TCP epoll and cooperative cancellation
- `pl_tcp_wait`: `epoll_wait` with a 5 ms timeout and a per-task
  cancel-flag check; used in `tcp_accept`/`tcp_read`/`tcp_read_line`/
  `tcp_write`.
- `TaskSelf` + a cancel flag in the shared arena per task; `pl_task_cancel`
  sets the flag, waits up to 20 ms, then sends SIGTERM; `pl_task_release`
  releases the flag.
- Fixed ARM `x30` with nested `bl`, preservation of the `tcp_read_line`
  index, and reload of the `tcp_write` length across epoll-wait.
- Result: native cancellation of blocking TCP without an immediate kill; 277
  tests; x86-64/ARM64.
- Remaining: refcount for escaped handles, copy-retaining elements.

### 18:01–18:17 — conservative Drop for handle types
- `Shared`/`Mutex`/`RwLock`/`Chan`/TCP are released if the handle did not
  escape the function; escape marks in `emit` for calls, aggregates,
  `HandleNew/Set`, `ChanSend`, `FieldStore/StoreRef`, `Copy`,
  `FromRaw/ToRaw`, `FieldLoad/ListIndex`, `Await`.
- `deep_free` does not touch handle fields; fixed a use-after-free when
  passing a Copy-handle to a function that does not use it.
- Result: 10M cycles of `shared`+`shared_get`, 1M Mutex/Chan creations without
  OOM on x86-64/ARM64; 276 tests.
- Remaining: handles that escaped into an aggregate/function/task live until the end
  of the process (a refcount is needed).

### 17:47–18:01 — shared arena free-list and copy-out
- Arena: 32-byte header (offset, chunk free-list, lock, small
  free-list); `pl_arena_alloc` first-fit/split, `pl_arena_free`
  top-rewind/merge.
- `ArenaFree`/`AllocHeap`/`HeapStrClone`/`deep_copy_to_heap`;
  shared_get/read/recv copy into the heap, set/write/recv/update
  free the old arena value; temporary heap values after a
  shared-copy are freed.
- Result: 1M cycles of mutex/chan with `[[Int]]` without OOM on x86-64/ARM64.
- Remaining: immutable Shared cells/handle blocks and epoll.
### 17:38–17:47 — copy-retaining builtins shallow-free
- list-builtins (`map`/`where`/`fold`/`each`/`push`/`reverse`/`take`/
  `drop`/`head`/`last`/`sum`/`join`) free the source container.
- Removed the leak of the old list accumulator in `map`/`where` and `value_to_str`;
  `int`/`float`/`read_file`/`write_file`/`str_bytes` and Str/Bytes operations
  return ownership.
- Result: 200k cycles of map/push/reverse without OOM; the drop test was extended.
- Remaining: shared-arena refcount/Drop and the epoll reactor.

### 17:17–17:38 — `08cf3ad` Native Drop and allocator free-list
- Per-process free-list (`pl_alloc` first-fit/split, `pl_free` top-rewind),
  automatic Drop of owned locals/parameters/bindings, recursive
  freeing of Str/Bytes/lists/records/ADTs, read-only builtins
  return ownership.
- Result: 5M cycles with allocations, `len(s)`, `consume(s)`, `s + "c"`,
  `int(s)` without OOM.

### 16:37–17:17 — `15fb08d` Shared arena: chunk free-list and deep-copy
- Arena header `[offset, free_list]`, task chunks are returned and
  reused, deep-copy of results/shared aggregates.
- Result: 100 sequential spawn/await, `Chan[[Int]]`, `Mutex[[Str]]`.

### 16:21–16:37 — `64c399f` Aggregate show/str, refs in aggregates, return-only generics
- `show`/`str` for lists/tuples/records/ADTs, `println` of ADTs,
  `ElemType::Ref`, inference of `T` from the expected type.
- Result: `show([1,2])`, `show(Some(3))`, `[&Int]`, `fn empty[T]() -> [T]`.

### 15:58–16:21 — `d8723fd` Native generics, traits, modules, open records, stack effects
- Monomorphization of generic functions, trait resolution, collection from modules,
  row-polymorphic records, stack-effect pipelines, printing tuples/lists.
- Result: all `examples/*.kn` build and run natively.

### 15:32–15:58 — `9521d3c` Native references and borrowing
- `Type::Ref`, `BoxNew`/`LoadRef`/`StoreRef`, `&`/`&mut`/`*`,
  borrow splitting by fields/indexes/strings, ref parameters/returns.
- Result: `borrow*.pl`, `nll.pl`, `return_ref.pl`, `elf_patch.pl` in native.

### 15:10–15:32 — `4b91502` Native polish
- `print`, inference of `T` for `chan()`, recursive generic ADTs, record aliases,
  safe list patterns, a shared main heap, Float without trailing zeros.
- Result: native `calculator.pl`, `linear_record.pl`, `linear_loop.pl`.

### 15:05–15:10 — `0b7ac89` Native TCP, shared primitives, type_of
- TCP on raw syscalls, `Chan`/`Shared`/`Mutex`/`RwLock`, `type_of` shapes.
- Result: `async_channel.pl`, `shared_state.pl`, TCP echo in native.

### 14:27–15:05 — `7a48326` Native nested lists and generic ADTs
- `[[T]]`, `Type::NestedList`, generic ADT monomorphization.
- Result: matrices, `Box[T]`/`Pair[A,B]`/`Maybe[T]` in native.

### 13:46–14:27 — `ad91339` Native file handles
- `open`/`create`/`read`/`write`/`append`/`read_line`/`read_bytes`/`seek`/`truncate`/`close`.
- Result: streaming fs-stdlib in native, roundtrip on x86-64/ARM64.
