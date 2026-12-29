# Skein implementation history and roadmap

Moved out of the README to keep the front page compact. The design
rationale lives in [design.md](design.md); current boundaries live in
[limitations.md](limitations.md).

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
  `read_file_bytes`/`write_file_bytes`/`append_file_bytes`/
  `read_stdin_bytes`, `Bytes` with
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
