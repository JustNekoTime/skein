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
  `SKN0001/SKN0002/SKN0100/SKN0101/SKN0103/SKN0105/SKN0106/SKN0107/SKN0200/SKN0300/SKN0301/SKN0400`;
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
