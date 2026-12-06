# M10 — work log

Format: time, what was done, why, and what it yielded.

## 2026-12-07 02:40–03:20 — Skein 0.2.1 portability release

**What:** replaced the remaining hardcoded `/tmp` paths: the three file-write
tests in `pl-interp` use `std::env::temp_dir()`, the file/stream/write-mode and
ELF-patch examples derive their paths from `os_env("TMPDIR")` with a `/tmp`
fallback, and `scripts/verify.sh` writes scratch binaries to `$TMPDIR`.
Enabled the `x86` feature of `cranelift-codegen` so `skn build --target
x86_64` works on ARM64 hosts, and added a CLI test that builds both ELF
targets and checks `e_machine`. Bumped the workspace to 0.2.1.

**Why:** Termux/Android has no writable `/tmp`, so `cargo test`, four examples,
and the full verify gate failed despite the README claiming Termux support.
The x86 backend was only available through `host-arch`, so ARM64 hosts could
not emit x86-64 output even though the CLI advertised the target.

**What it gave:** `cargo test`, all examples, and `verify.sh` pass on Termux;
both cross-compilation directions work; 331 tests where the x86-64-gated
native modules apply (256 on an ARM64 host), clippy/fmt clean. Published the
`aarch64-linux-android` and `x86_64-unknown-linux-musl` tarballs with
checksums and tagged `v0.2.1`.

## 23:22–23:47 — Modular visibility of functions, types, traits, and variants

**What:** added `function_modules`, `qualified_functions`, `type_modules`,
`qualified_types`, `variant_types`, `trait_modules`,
`qualified_traits`, `module_imports`, `module_type_imports`,
`module_trait_imports`, and `current_module` to the type checker. `mod`/`use`
now affect the visibility of functions, types, variants, and traits:
private ones are accessible only inside the module (and to nested ones),
`pub` — by qualified path, `use path::name` gives an alias, `use path::*`
imports public names. `skn run` performs a type check by default; the old
behavior is available via `--no-check`.

**Why:** to close M10's main language-level gap: until then `pub`/`use`
were ignored, and all names were flat.

**What it gave:** `skn check` and `skn run` reject `elf::secret()` from
outside, `secret()` without `use`, `use elf::secret` for private; valid
`use elf::header` and `use elf::*` work. For types, private/pub, `use`, and
qualified paths are checked. Covered by
`checks_module_visibility_and_use`, `checks_module_type_visibility`,
`checks_module_variant_visibility`, `checks_module_trait_visibility`.

**Limitation:** trait methods remain global names rather than
full-fledged namespace methods.

## 23:26 — Task cancellation

**What:** `TaskState` got an `Arc<AtomicBool>` cancel flag; the builtin
`cancel(task)` was added. Cancellation checks were inserted into `eval_block`,
`while`, `for`, and cooperative `sleep`; `cancel` sets the flag and joins
the task. The type checker treats `cancel` as consuming `Task`.

**Why:** M6 left tasks without cancellation; long CPU/sleep tasks
could not be stopped.

**What it gave:** busy loops and `sleep(10000)` are cancelled and terminate;
`cancel(t); await t` is rejected as use-after-move. Covered by
`checks_task_cancellation`, `runs_task_cancellation`.

**Limitation:** cancellation is cooperative; blocking TCP/fs is not
interrupted; this is not preemptive cancellation.

## 23:29 — Nonblocking TCP

**What:** added `tcp_listener_nonblocking`, `tcp_stream_nonblocking`,
`tcp_accept_opt`, `tcp_read_opt`; `WouldBlock` returns `None`,
EOF/data — `Some`. Types `Option[TcpStream]`/`Option[Str]`.

**Why:** blocking TCP does not allow building an event loop and handling
multiple connections.

**What it gave:** the listener/stream can be polled without blocking;
a Rust test verifies `None` before the client, `Some` after connecting, and
data reads; works in the interpreter. Covered by
`checks_nonblocking_tcp`, `runs_nonblocking_tcp`.

**Limitation:** these are nonblocking primitives, not an epoll reactor, and
not cancellation of blocking read/write.

## 23:32 — DWARF line info

**What:** `pl-codegen` got the `gimli` dependency, `DebugFunction` in
`Options`, and a generator for `.debug_info/.debug_abbrev/.debug_line/
.debug_line_str/.debug_str`. `skn build` passes file/line/column for
each top-level function; the linker adds debug sections.

**Why:** the shadow-stack backtrace shows frames, but debuggers need
standard DWARF; this closes the debug-info part of M10.

**What it gave:** `readelf --debug-dump=decodedline/info` sees the CU and
`DW_TAG_subprogram`; `addr2line -e binary <addr>` returns
`file:line` without warnings (DWARF v4). Covered by
`emits_dwarf_line_info`.

**Limitation:** function starts are annotated, not every instruction;
there is no variable location/DWARF expression.

## 23:50–23:54 — Native Char

**What:** `Type::Char`/`ElemType::Char`, `Expr::Char`, Char literals in
`match`, Char lists, and `pl_println_char` with UTF-8 encoding on
x86-64/ARM64.

**Why:** the native subset supported Int/Bool/Str but not Char, even though
the type and literals were already in the language.

**What it gave:** native programs print ASCII and Unicode (`é`, `😀`),
do `match` on Char, and iterate over `[Char]`; added
`runs_native_char`, verified on both architectures.

**Limitation:** no Char↔Str in native and no Char interpolation.

## 23:55–23:56 — Native Str interpolation

**What:** `Expr::Str` in `pl-ir` parses `{name}` and `{{`/`}}`, concatenates
Str variables via `StrConcat`; format specs and non-Str values are
rejected with a diagnostic. `println` with interpolation goes through
`PrintStrValue`.

**Why:** native previously either printed `{x}` literally or forbade
any braces; string interpolation is a basic scenario.

**What it gave:** native programs print `hello, {name}!` and
`literal {braces}`; verified on x86-64/ARM64, covered by
`runs_native_str_interpolation`.

## 00:02–00:04 — Native Int interpolation

**What:** `pl_int_to_str` (x86-64/ARM64), `Inst::IntToStr`, and support for
`{n}` for Int in native interpolation. Float/format specs are still
rejected.

**Why:** Int is the most common case after Str; without it
`"n = {n}"` did not work in native.

**What it gave:** `n = 42, neg = -7` on both architectures; covered by
`runs_native_int_interpolation`.

## 00:05–00:06 — Native Bool/Char interpolation

**What:** `pl_bool_to_str`, `pl_char_to_str`, `Inst::BoolToStr`/
`CharToStr`; `{flag}` and `{ch}` work, Char is UTF-8 encoded.

**Why:** after Int, basic types remained; Bool/Char are often needed
in logs.

**What it gave:** `flag = true/false`, `char = é` in native on x86-64 and
ARM64. Float and format specs are still rejected.

## 23:35–23:56 — Verification

- 275 tests, `clippy -D warnings` clean; the example `examples/modules.kn`
  checks the visibility of functions/types/variants/traits.
- All examples pass `skn check`/`skn run`.
- Native x86-64/ARM64 smoke, DWARF verified manually with
  `readelf`/`addr2line`.

## 2026-12-05 17:47–18:01 — Shared arena: free-list and copy-out

**What:** the arena header was extended to 32 bytes: bump offset, chunk
free-list, small-lock, and small free-list. `pl_arena_alloc` uses
first-fit/split, `pl_arena_free` — top-rewind/merge; added
`ArenaFree`, `AllocHeap`, `HeapStrClone`, `deep_copy_to_heap`.
`shared_get`/`mutex_get`/`rw_read`/`recv` copy the value into the
per-process heap, while `mutex_set`/`rw_write`/`recv`/`mutex_update`
free the old arena value. Temporary heap values are also freed after
deep-copy into the shared arena.

**Why:** to close the limitation "shared-arena values live until the end of
the process" and the leak of temporary lists in `mutex_set`/`send`.

**What it gave:** 1M cycles of `mutex_set`/`mutex_get` + `send`/`recv` with
`[[Int]]` without OOM on x86-64/ARM64; 200k cycles of map/push/reverse.
The `runs_native_drop_reclaims_memory` test was extended.

## 2026-12-05 18:01–18:17 — Conservative Drop for handle types

**What:** handle types (`Shared`/`Mutex`/`RwLock`/`Chan`/TCP) got a
conservative Drop: if a handle does not "escape" the function, its
arena block, stored value, and heap wrapper are freed; if the handle
is passed to a user function, stored in an aggregate, or captured by
`spawn` — it remains alive until the end of the process. `deep_free` no longer
touches handle fields; escape marks are set in `emit` for `Call`,
aggregates, `HandleNew/Set`, `ChanSend`, `FieldStore`, `StoreRef`,
`Copy`, `FromRaw/ToRaw`, `FieldLoad`, `ListIndex`, `Await`.

**Why:** to close the leak of immutable `Shared` cells and handle blocks in
loops and to remove use-after-free/double-free when a Copy handle
was passed to a function that did not use it.

**What it gave:** 10M cycles of `shared([i])` + `shared_get`, 1M cycles of
creating `Mutex`/`Chan` without OOM on x86-64/ARM64; `handle_ignore`
no longer crashes; handle alias/copy semantics are preserved. Test
`runs_native_handle_copy_semantics`, drop test extended; 276 tests.

**Limitation:** a handle that has gone into an aggregate/function/task is not
freed; it needs a refcount or escape analysis with cloning.

## 2026-12-05 18:17–18:55 — Native TCP epoll and cooperative cancellation

**What:** added `pl_tcp_wait(fd, events)` — `epoll_wait` with a 5 ms
timeout and a per-task cancel flag check; used in `tcp_accept`,
`tcp_read`, `tcp_read_line`, `tcp_write`. `TaskSelf` remembers the
current task in a per-process global, the cancel flag is allocated in the
shared arena per task. `pl_task_cancel` sets the flag, waits up to 20 ms
for `wait4(WNOHANG)` with nanosleep, then sends SIGTERM; `pl_task_release`
frees the flag.

**Why:** native TCP used only blocking syscalls and
was cancelled by an immediate SIGTERM; an epoll wait and cooperative
cancellation were needed, as in the interpreter.

**What it gave:** `cancel` of a blocking `tcp_accept`/`tcp_read`/`read_line`/
`write` terminates the task without an immediate kill; 277 tests, all
native examples on x86-64/ARM64. Fixed ARM `x30` on nested `bl`,
the saving of the `tcp_read_line` index, and the reload of the `tcp_write` length across epoll wait.

**Limitation:** fs calls are still not interrupted; when cancelling
a task that has not reached a TCP wait, SIGTERM is still used after 20 ms.

## 2026-12-05 18:55–19:14 — Refcount of function handle arguments

**What:** blocks of `Shared`/`Mutex`/`RwLock`/`Chan` got an atomic
refcount (`Shared` — offset 8, Mutex/RwLock — 16, Chan — 544);
added `HandleClone`/`HandleUnref`, stubs `pl_handle_clone`/
`pl_handle_unref`. Arguments of user functions are passed as wrapper
clones with `+1` to the refcount; handle parameters belong to the callee and
are freed on exit (`HandleUnref`, at zero — free the block and
stored value).

**Why:** a handle passed to a helper function previously escaped and
lived until the end of the process; the loop `shared([i])` + `use_shared(s)` exhausted the
arena.

**What it gave:** 1M cycles of `shared`/`mutex`/`chan` passed to a
helper function without OOM on x86-64/ARM64; 277 tests, all examples.
Limitation: handles in aggregates/returns/`spawn` and temporary
values of read-only builtins still live until the end of the process.

## 2026-12-05 19:14–19:18 — Refcount of returned handles

**What:** `Return` for a handle checks the escape set: if the value
is taken from an aggregate/container, a refcount clone of the wrapper is returned
(`HandleClone` + `AdtMake`); otherwise ownership is transferred. `Call dst` for
a non-async handle is no longer marked escaped.

**Why:** a handle returned from a function previously remained alive until
the end of the process; the `make()`/`identity()` loop exhausted the arena.

**What it gave:** 1M cycles of `make()`/`identity()` with `Shared[[Int]]` without OOM
on x86-64/ARM64; 277 tests. Limitation: handles in aggregates/`spawn`
and temporary values of read-only builtins still live until the end of the process.

## 2026-12-05 19:18–21:51 — Full native ownership

**What:** `HandleWrap` moves handle wrappers into the arena; `deep_copy` and
`deep_free` clone/free the refcount handle in all aggregates.
User lists/records/ADTs clone handle fields; containers
(`Shared`/`Mutex`/`Chan`) store arena wrappers, getters clone into the
heap, `recv` transfers ownership. Spawn deep-copies all owned-memory
captures into the child heap, cleans them up on exit, and restores the
parent state; task slots got a free-list. Match frees the container per arm (if the source is not
claimed by a pattern binding),
field/index do not move the base. List builtins (`map`/`where`/`take`/
`drop`/`head`/`last`/`push`/`each`/`fold`/`sum`/`join`) got
element ownership; `ListConcat`/`StrConcat` free temporary
containers/strings. Boxed locals (functions with refs) got Drop:
unbox → deep_free → free box, with `moved_boxed`; `&` arguments are not
boxed needlessly, temporary `&temp` are freed after the statement.

**Why:** to close residual leaks/double-frees in aggregates,
containers, spawn, text functions, and functions with refs.

**What it gave:** 278 tests, clippy clean; all native examples x86-64/ARM64,
including calculator/tokenizer. Added test
`runs_native_full_handle_ownership`, drop test extended.

**Limitation:** user `&temp` Ref boxes, fs cancellation, and
borrowed-source edge cases in pipelines are not yet covered.

## 2026-12-06 12:45–13:06 — Owned temporary refs and fs cancellation

**What:** `&temp` Ref boxes got ownership: `owned_refs`,
`owned_boxed_refs`, `claimed_refs`; Drop frees the inner value and
box, alias does not lead to double-free, `&local` remains
borrowed. Temporary owned refs passed to a user
function are freed after the statement; `Return` transfers ownership.
Added native test `cancels_native_blocking_file_io` for
`read_file`/`write_file` on a FIFO.

**Why:** to close the leak of Ref boxes from `&temp` and pin down
cancellation of blocking fs.

**What it gave:** 280 tests, clippy clean, all native examples
x86-64/ARM64. Remaining: owned Ref inside aggregates/returns,
borrowed-source pipelines, M5-polish/grammar/linker.

## 2026-12-06 13:06–13:25 — Non-ground logic answers, grammar, and linker docs

**What:** answer tables of `pl-logic` now store non-ground rows:
variables are canonicalized (`__tN`) for deduplication and freshening
(`__c{call}_...`) on lookup. Added tests `query`/modules/
non-ground answers in the interpreter and native logic. Created
`docs/grammar.md` with a golden AST (`crates/pl-parser/tests/golden/`) and
parsing of all `examples/*.kn`, as well as `docs/linker.md` with segment layout,
symbol table, and supported x86-64/AArch64
relocations.

**Why:** to close M5-polish in the supported subset and
the non-runtime grammar/linker items.

**What it gave:** 283 tests, clippy clean. M5-polish, grammar, and the linker
are marked closed; answer subsumption/restraint and owned Ref
in aggregates/returns remain.

## 2026-12-06 13:25–13:40 — Owned Ref in aggregates and returns

**What:** an immutable `&T`, when packed into a list/record/ADT, is deep-copied
into an owned Ref box; `deep_free` for an immutable Ref frees the inner and box.
Return of an immutable Ref returns an owned copy, the caller marks Call dst
owned. A mutable Ref remains transfer/leak.

**Why:** to close owned Ref inside aggregates and returns.

**What it gave:** 300k cycles of `&temp` in a list/record and `identity_ref` without
OOM; test `runs_native_ref_ownership` extended. Remaining: mutable Ref,
answer subsumption/restraint, borrowed-source pipelines.

## 2026-12-06 13:40–13:43 — Mutable refs, borrowed pipelines, answer subsumption

**What:** valid borrowed `&mut` in aggregates/returns (`[&mut x]`,
`identity_mut`) work; an owned temporary `&mut temp` in an aggregate or
return is rejected with a diagnostic. Borrowed-source pipelines
are supported for `map`/`where`/`head`/`last`/`reverse`/`take`/`drop`/
`push`/`join`; added pipeline stages `take(2)`/`drop(1)`/`push(x)`/
`join(sep)`. `pl-logic` got answer subsumption: a new row is not
added if an existing more general one covers it.

**Why:** to close the last memory/pipeline/logic residuals.

**What it gave:** answer subsumption was completed with table compaction after
the fixpoint; 287 tests, clippy clean, all native examples x86-64/ARM64.
The listed residuals are closed.

## 2026-12-06 14:07–14:42 — Allocator magazine/coalescing and a shared epoll reactor

**What:** the process heap got a per-task magazine (16 bins × 4) for
blocks ≤256 B and an address-ordered free-list with two-sided coalescing,
top-rewind, and magazine flush when freeing the top block. The shared
arena was switched to a sorted free-list with coalescing and top-rewind.
Native TCP uses one epoll fd per process, cached registration
(MOD with DEL+ADD fallback), and eventfd wakeup on `cancel`; 1 s
fallback timeout, 5 ms polling remains only without eventfd.
Added tests `runs_native_allocator_reuse`, two TCP connections,
and TCP cancellation with a cloned listener.

**Why:** to remove O(n) search and fragmentation, epoll creation on every
wait, and 5 ms busy-poll on cancellation.

**What it gave:** 289 tests, clippy/fmt clean, all native examples
x86-64/ARM64. Next — true SLG restraint/suspension.

## 2026-12-06 14:42–14:51 — SLG answer restraint and suspension/resumption

**What:** `add_rows` applies answer restraint immediately — a new more
general row removes already added more specific ones. Added
unit tests for restraint/nested subsumption and an interp test of the three-link
cycle `a -> b -> c -> a` with base facts. Recorded that tabling
uses SCC-level suspension/resumption: recursive subgoals see
partial tables and are resumed by delta iterations.

**Why:** to close the restraint/suspension part of SLG-like tabling
without undocumented promises of full top-down SLG.

**What it gave:** 291 tests, clippy/fmt clean, native examples x86-64/ARM64.

## 2026-12-06 14:51–15:00 — multi-error diagnostics and error codes

**What:** `pl-types::check_all` collects errors of independent functions into
`CheckReport`; `pl-parser::parse_source_all` recovers at the
next top-level declaration and returns multiple parse errors.
The CLI prints all diagnostics with codes `SKN0001` (lex), `SKN0002`
(parse), `SKN0100` (type), `SKN0101` (unknown type/name), `SKN0103`
(move/borrow), `SKN0200` (runtime), `SKN0300` (IR), `SKN0301` (native
codegen). `skn parse` shows the partial AST and all errors.

**Why:** one error per run slowed development and hid
independent problems.

**What it gave:** 294 tests, clippy/fmt clean, native examples x86-64/ARM64.

## 2026-12-06 15:00–15:27 — `@send`/`@sync`, function types, and namespaces

**What:** `@send`/`@sync` are parsed for functions, methods, and types.
The type checker checks function parameters/return and type fields; for
non-generic types a marker impl is generated. Function types
`fn(T, ...) -> R` are parsed, checked, and work in the interpreter;
native got `Inst::FuncAddr`/`Inst::CallIndirect` and supports
named function pointers, higher-order functions, and returning functions
on x86-64/ARM64. Namespaces got group imports
`use m::{a, b}`, aliases `use m::f as g`, nested modules, and
qualified names; aliases are resolved in the interpreter and IR.

**Why:** to close language polish: attributes, function types, and
namespaces.

**What it gave:** 302 tests, clippy/fmt clean, native examples x86-64/ARM64.
Native lambdas/closures as first-class values remain a limitation.

## 2026-12-06 15:27–15:47 — Remaining limits: SLG, diagnostics, lambdas, release

**What:** positive tabling strata were switched to top-down SLG:
per-relation tables, suspension of continuations on recursive subgoals, and
resumption on every new answer; strata with `cut`/`not` remain on
the SCC fallback. The type checker collects several errors within one function
at the statement level. `@send`/`@sync` on generic types generate a conditional
marker impl. Native supports non-capturing lambdas (lifting into
a synthetic function + function pointer); capturing lambdas produce an explicit
diagnostic. Release got a man page and optional GPG signing.

**Why:** to close residual limitations after the five main items.

**What it gave:** 307 tests, clippy/fmt clean, native examples x86-64/ARM64.

## 2026-12-06 18:13–18:36 — Base64 example, `clone`, and borrow semantics

**What:** added `examples/base64.kn` with encoder/decoder and round-trip.
Along the way, native bugs were fixed: returning an owned value through
`if`/recursion is no longer freed when the function exits; borrowed-view
boxed locals do not get into temp-free; `pl_bytes_to_str` copies
Bytes instead of returning a view. Added `clone(x)`, and `len`, `str`,
`print`/`println`, `type_of`, `assert_eq`, and comparisons borrow
arguments instead of moving them.

**Why:** to test the language on a real task and remove the discovered
ownership defects/ergonomic barriers.

**What it gave:** 311 tests, clippy/fmt clean, all native examples
x86-64/ARM64, base64 works the same in interp and native.

## 2026-12-06 18:36–18:52 — Hexdump example

**What:** added `examples/hexdump.kn`: offset `%08x`, 16 bytes in hex
grouped by 8, ASCII column, and padding. Without arguments it creates a
demo file `/tmp/pl_hexdump_demo.bin` and prints its dump; with an argument
it dumps the specified file. Added native test `runs_native_hexdump_example`.

**Why:** another real format output, a check of file I/O, bytes,
interpolation with format specs, and loops.

**What it gave:** 312 tests, clippy/fmt clean, all native examples
x86-64/ARM64; hexdump is the same in interp and native.

## 2026-12-06 19:04–19:20 — Hexdump without hardcoding: file/stdin

**What:** `examples/hexdump.kn` no longer creates a demo file. With an
argument it dumps the file, without arguments it reads stdin. Added
builtin `read_stdin_bytes() -> Bytes`: the interpreter reads stdin to
EOF, the native stub `pl_read_stdin` does the same on fd 0 with buffer growth
(x86-64 and ARM64). `verify.sh` runs the examples with `/dev/null` and
smoke-tests stdin/file on the release binary.

**Why:** to remove the hardcoding and get a proper Unix filter.

**What it gave:** 313 tests, clippy/fmt clean, all native examples
x86-64/ARM64; `printf "Hello" | skn run examples/hexdump.kn` works.

## 2026-12-06 19:20–19:28 — Termux/ARM64 host-default target

**What:** `skn build` without `--target` picks the host architecture:
`aarch64` on Termux/ARM64, `x86_64` on x86-64. Added a Termux instruction
to `docs/release.md`: cross-compiling a program from an x86-64
host and building the compiler itself on the phone.

**Why:** on the phone, `skn build` should not produce an
x86-64 ELF by default.

**What it gave:** an ARM64 ELF built on x86-64 runs on Termux;
313 tests, clippy/fmt clean.

## 2026-12-06 20:00–20:20 — CLI `skn`, the Skein language, `.kn`

**What:** the language is officially called Skein; the CLI binary is `skn` with
the aliases `skein` and `pl`; sources are `*.kn`, configs are `*.skn`.
`pl-cli` builds `skn`, man page `skn.1`, install/package create
symlinks, the release tarball is called `skein-<version>-<target>`,
the GPG variable is `SKEIN_GPG_KEY`. All examples were renamed `.pl` →
`.kn`, commands in README/release were updated to `skn`.

**Why:** to fix the language name and a short, convenient CLI command.

**What it gave:** 313 tests, verify.sh ok, all native examples x86-64/ARM64.

## 2026-12-06 20:20–20:45 — English public release

**What:** README, design/grammar/linker/release/limitations docs, the
changelog and work logs, example comments, CLI help, and compiler/runtime
diagnostics were translated to English. Diagnostic codes were renamed
`PLxxxx` → `SKNxxxx`, and sample program output was rebranded to Skein.
Added a CI workflow, `CONTRIBUTING.md`, a CI badge, and package documentation
for the contribution guide; fixed the MIT copyright holder and man-page paths.

**Why:** make the first public GitHub release readable for an international
audience and run the full verification gate from CI.

**What it gave:** 313 tests, clippy/fmt clean, `./scripts/verify.sh` green on
x86-64 and ARM64 (including qemu), repository ready for the public push.

## 2026-12-06 20:45–21:25 — Project system

**What:** added the `pl-project` crate and `skein.skn` manifest. The manifest
is a Skein record literal with `name`, `version`, `entry`, `output`, and
`description`; `Manifest` validates fields and paths, and `Project` discovers
the nearest manifest and computes entry/output/binary paths. The CLI gained
`skn init [name]` (alias `new`), project build steps
(`install`/`run`/`check`/`clean`), `skn clean`, project `run`/`check`, and
project-aware `build --help`. New projects get `skein.skn`, `src/main.kn`,
and `.gitignore`; builds write `out/bin/<name>` and reserve `.skein-cache/`.
Added `docs/projects.md`, README/design/grammar/man updates, and a
project smoke test in `verify.sh`.

**Why:** make the `.skn` extension useful and give Skein a Zig-inspired
project experience: init, build steps, discovery, help, and cross-target
options. Zig's `build.zig`/`build.zig.zon` and `std.Build` were studied for
the shape; Skein uses a declarative record manifest first, with a future
`build.kn` for custom build graphs.

**What it gave:** 330 tests (17 project tests), clippy/fmt clean,
`verify.sh` green on x86-64 and ARM64.

## 2026-12-06 21:25–21:50 — Skein 0.2.0 release

**What:** bumped the workspace to `0.2.0`, added the project system release
notes, updated the release/installation docs and man page, packaged
`skein-0.2.0-x86_64-unknown-linux-gnu.tar.gz` with a SHA-256 checksum, tagged
`v0.2.0`, and published the GitHub release.

**Why:** the project system is a new user-facing feature and the 0.1.0 release
predates it; a minor release keeps the published artifacts consistent with
`main`.

**What it gave:** 330 tests, clippy/fmt clean, `verify.sh` green on x86-64 and
ARM64, CI green, and a downloadable 0.2.0 release.
