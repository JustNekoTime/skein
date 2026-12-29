# Skein known limitations

Current boundaries of the implementation, grouped by area. Entries that
used to live in per-milestone sections and have since been closed are gone;
the deep design notes are in [design.md](design.md).

### Interpreter and type system

- Pipelines are typed with row-polymorphic stack effects: values accumulate on
  the stack, each stage consumes the top values, and `..a` is preserved. The
  native backend lowers `map`/`where`/`fold`/`each`, sections and `\name`, but
  row-polymorphic effects (`add`/`dup`) stay interpreter-only.
- NLL covers direct references, copies, loops, `if`/`match` and saved lambdas;
  complex control flow is conservative, and closures that capture references
  cannot be returned from a function.
- Borrow splitting covers nested fields and indices; a dynamic index conflicts
  with any other borrow of the same root.
- Strings are indexed by bytes with UTF-8 boundary checks; `&mut` on a string
  index is rejected.
- Move state is merged across `if`/`match`; `return` verifies that linear values
  in scope have been consumed. Generic parameters `T` are treated as `Copy`, and
  a linear record must be annotated (`let t: Ticket = %{...}`).
- `skn run` executes the interpreter on a thread with a 128 MiB stack; recursion
  is bounded by `MAX_CALL_DEPTH = 512` and reports "call stack overflow".
- `sum`, `abs`, `int` and `float` are not overloaded for every numeric type.

### Native backend

- The native subset covers `Int`, `Bool`, `Char`, `Str`, `Bytes`, lists
  (including `[[T]]`), records, monomorphic and generic ADTs, tuples,
  pipelines/lambdas, `Option`/`Result`/`?`, file handles, `match` (ADT, tuple,
  list, or- and literal patterns, with guards falling through), printing,
  `show`/`str`, interpolation (scalars, Int format specs, `b"..."`) and ELF
  sections.
- All native integers are 64-bit; width suffixes are parsed but ignored.
  Add/sub/mul/div/mod and shifts are checked and report a `panic` diagnostic.
- Native async is fork-based: `spawn`/`async fn` run in separate processes and
  results travel through a pipe; the heap lives in a shared mmap arena.
- The native backtrace uses a shadow stack of names (4096 frames), not DWARF;
  when the shadow stack is full, frames are silently dropped. DWARF marks
  function starts only — there are no variable locations or DWARF expressions.
- The allocator is a per-process free-list plus bump allocation; task chunks are
  reused through an arena and native `Drop` frees owned values. Shared-arena
  values live until process exit.
- The runtime provides `_start`, `write`, `exit`, printing, heap, argv/envp/auxv,
  TLS, signals and `panic`; there is no unwinding.
- Target platforms are Linux x86-64 and ARM64. `skn build` without `--target`
  picks the host architecture, and both targets can be cross-built.

### Concurrency

- The work-stealing pool is task-level (per-worker deque plus stealing), not
  stackless coroutines: migration does not happen inside `await`.
- `Task` is linear: the handle must be awaited, and dropping a task without
  `await` is an error.
- `Mutex`/`RwLock` expose `mutex_get`/`mutex_set`/`mutex_update` and
  `rw_read`/`rw_write` with no guard objects; `Shared` is immutable.
  `mutex_update` holds the lock across its callback (that is what keeps counters
  atomic) and reports an error instead of deadlocking when the callback
  re-enters the same mutex.
- `cancel` interrupts blocking TCP through the epoll reactor and eventfd, and
  blocking fs calls through the blocking pool; the fs thread itself runs to
  completion.
- Native TCP keeps one epoll fd per process with cached registration and
  eventfd wakeups, falling back to polling without eventfd.
- `tcp_accept_opt`/`tcp_read_opt` are the non-blocking primitives; the blocking
  variants use the same reactor.

### Logic

- Positive tabling strata use top-down SLG with suspension/resumption and
  answer restraint; strata with `cut`/`not` fall back to SCC-level bottom-up
  evaluation, which is enough for the `ancestor` and grammar examples.
- `query goal` is an alias for `solve goal`; trailing `?` variables become
  solution fields and unbound query variables are filtered out.
- Relations are pure: I/O, mutation and linear values are absent from clauses by
  construction.
- The native backend lowers static `solve` to `[record]`; the engine itself
  lives in `pl-logic`.

### Standard library, files and diagnostics

- The standard library is implemented as interpreter builtins, not as `pl-std`
  modules. Namespaces support `mod`/`use`/`pub`, group imports and aliases, but
  there are no runtime module objects, and trait methods remain global names.
- `Bytes` is affine: reading functions take `&Bytes` and transforming functions
  (`bytes_patch`, `write_u32_le`, ...) return a new value rather than mutating.
- The ELF parser supports ELF64 little-endian and the section table only;
  program headers, relocations and in-place writes are not implemented.
  `elf_patch.kn` writes a copy into `TMPDIR` (or `/tmp`) and does not run it.
- `read_file`/`write_file` are UTF-8; arbitrary bytes go through
  `read_file_bytes`/`write_file_bytes`/`append_file_bytes`. The interpreter
  caps a read at 512 MiB, a TCP line at 1 MiB and `range` at 1M items. Native
  code is bounded by the
  256 MiB runtime heap instead and reports `out of memory: the runtime heap is
  exhausted` — different memory models, not a divergence.
- Diagnostics carry stable codes owned by `pl-diagnostics`
  (`SKN0001/0002/0100/0101/0102/0103/0104/0105/0106/0107/0108/0109/0110/0111/0112/0113/0114/`
  `0200/0300/0301/0400`), print a span and a
  suggestion, and collect several independent errors per `skn check` — per
  declaration and per function, at statement level. Only the first error inside
  a single expression is reported, and most type errors still share `SKN0100`.
