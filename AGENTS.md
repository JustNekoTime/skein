# Agent notes for Skein

## Start here

- Writing Skein code, examples, or tests? Read **`docs/llm.md`** first — it is
  the compact current language and stdlib reference. Use `docs/grammar.md` for
  the full grammar; open `docs/design.md` only for design history/context.
- Working on the compiler? The crate map below and `CONTRIBUTING.md` are
  usually enough; search the specific crate instead of reading all of
  `pl-types` or `pl-codegen`.
- During coding, prefer compact feedback:
  - `skn check --short file.kn` — one line per diagnostic.
  - `skn check --json file.kn` — one compact JSON object on stdout.
  - `skn build file.kn -o /tmp/out --quiet` — only errors on failure.
  - `skn doc <name>` / `skn stdlib` — exact builtin signatures from the type
    checker; do not guess stdlib names or borrows.

## Commands

```sh
cargo check --workspace --all-targets --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
./scripts/verify.sh   # full gate: fmt, clippy, tests, examples x86-64/ARM64
```

During iteration, run the smallest relevant test, e.g.
`cargo test -p pl-cli --test run_cli` or `skn check --short examples/foo.kn`.
Before finishing a change, run the full test suite (and `verify.sh` when the
change affects codegen, runtime, examples, or the CLI).

## Repository map

```text
crates/
  pl-lexer/       tokens, spans, lexer
  pl-diagnostics/ Span, ErrorCode (SKNxxxx), Diagnostic
  pl-ast/         AST
  pl-parser/      recursive descent parser (+ golden and example tests)
  pl-types/       HM types, traits, records, moves/linear/borrow/NLL, stdlib
  pl-interp/      tree-walking interpreter, async, logic, stdlib builtins
  pl-logic/       relations, unification, SLG tabling
  pl-ir/          core IR and AST lowering
  pl-project/     skein.skn manifest and project discovery
  pl-codegen/     Cranelift, x86-64/ARM64 syscalls, DWARF, ELF linker
  pl-cli/         skn CLI: lex/parse/check/doc/run/build/clean
docs/
  llm.md          compact reference for LLM code generation (start here)
  history.md      implementation history and roadmap (moved out of README)
  limitations.md  current implementation boundaries
  grammar.md      current grammar
  design.md       full design notes and milestone history
  projects.md     project manifest and CLI project behavior
examples/         canonical, tested Skein programs (kept in sync with both backends)
```

## Conventions

- Keep `README.md` short and user-facing: put history/roadmap in
  `docs/history.md`, current boundaries in `docs/limitations.md`, and compact
  LLM guidance in `docs/llm.md`. Avoid dumping milestone logs back into README.
- New builtins must be registered in **both** `pl-types/src/stdlib.rs` and the
  interpreter, and lowered/runtime-supported in native code where applicable.
  `skn doc` reads signatures from `pl-types`, so update the type registry first.
- Preserve stable diagnostic codes (`SKN0001`, `SKN0101`, ...) and existing
  human diagnostic format; new formats are additive (`--short`, `--json`).
- Examples are tested by `pl-parser/tests/examples.rs` and
  `pl-cli/tests/differential.rs`: every new `examples/*.kn` must be added to
  the differential `CASES` list (or `SKIPPED` with a written reason).
- Keep source ASCII (English comments/messages). Run `cargo fmt` after edits;
  Rust edition 2024, MSRV 1.85, no new dependencies without updating
  `Cargo.lock` and keeping `--locked` working.
