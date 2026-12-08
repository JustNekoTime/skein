# Contributing to Skein

Thanks for taking a look at Skein. The project is experimental and pre-1.0,
so feedback, bug reports, and focused patches are welcome.

## Development setup

Skein needs Rust 1.85+ on Linux x86-64 or ARM64. `rust-toolchain.toml`
selects `stable` with `rustfmt` and `clippy`; the declared MSRV is enforced by
the `msrv` CI job, which overrides that file and runs
`cargo check --workspace --all-targets --locked` on 1.85.0. Raising the MSRV
means bumping `rust-version` in the workspace manifest and this job together.

```sh
cargo build
cargo test
cargo run -p pl-cli -- run examples/hello.kn
```

Try the project workflow:

```sh
cargo run -p pl-cli -- init demo
cd demo
cargo run -p pl-cli -- build run
```

The full local gate is:

```sh
./scripts/verify.sh
```

It runs `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked
-- -D warnings`, `cargo test --workspace --locked`, checks and runs every
example, builds every example natively for x86-64 and (when
`qemu-aarch64-static` is available) ARM64, and smoke-tests the release binary.

All cargo invocations in the gate use `--locked`. If a change needs a new
dependency, update `Cargo.lock` in the same commit or the gate fails.

## Code style

- Run `cargo fmt --all` before committing.
- Keep `cargo clippy --all-targets -- -D warnings` clean.
- Add tests for behavior changes. Parser and type-checker changes usually
  need a unit test plus an example or CLI test.
- Do not add test-specific behavior to the compiler or runtime.
- Keep user-facing diagnostics in English and preserve the stable `SKN...`
  error codes.

## Examples

Every `examples/*.kn` file — including nested directories such as
`examples/network/` — is parsed, type-checked, and built by `verify.sh`, which
also runs the ones that do not need a peer process. If you add an example, make
sure it works in both the interpreter and the native backend, and put anything
that blocks on external input under `examples/network/` (or add it to the skip
list in `scripts/verify.sh`).

Note that `crates/pl-parser/tests/examples.rs` walks `examples/` recursively,
so a new example is covered by `cargo test` even before you run the full gate.

`crates/pl-cli/tests/differential.rs` runs every example twice — once through
`skn run` and once as a compiled binary — and requires identical stdout and exit
status, because the standard library is implemented separately in `pl-interp`
and in the native runtime. A new example must therefore be added to its `CASES`
table; if it genuinely cannot be compared between the backends (blocking on a
peer, output depending on the binary image), add it to `SKIPPED` with the
reason. `every_example_is_classified` fails on an unclassified example, so
coverage cannot shrink silently. When the two backends disagree, fix whichever
one is wrong instead of editing the expectation: nothing in that test is a
golden output.

## Dependencies

Dependabot opens weekly grouped PRs for the Rust dependencies and for the
actions used by CI. Cranelift upgrades need care: each minor release raises its
MSRV (0.121 needs 1.85, 0.138 needs 1.97), so treat a Cranelift bump as an MSRV
decision and update `rust-version` in `Cargo.toml` deliberately.

## Commits

Use short, imperative English commit messages, for example:

```text
Add native epoll cancellation for TCP reads
Fix empty-list lowering in return position
Document ARM64 cross-compilation
```

## Reporting issues

Include:

- the Skein version (`skn --version`),
- the host platform and target,
- the source that reproduces the problem,
- the exact command and output.

Please keep reports focused; a minimal reproducer is much easier to act on.
