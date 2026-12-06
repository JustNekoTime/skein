# Contributing to Skein

Thanks for taking a look at Skein. The project is experimental and pre-1.0,
so feedback, bug reports, and focused patches are welcome.

## Development setup

Skein needs Rust 1.85+ on Linux x86-64 or ARM64.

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

It runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test`, checks and runs every example, builds every example natively for
x86-64 and (when `qemu-aarch64-static` is available) ARM64, and smoke-tests
the release binary.

## Code style

- Run `cargo fmt --all` before committing.
- Keep `cargo clippy --all-targets -- -D warnings` clean.
- Add tests for behavior changes. Parser and type-checker changes usually
  need a unit test plus an example or CLI test.
- Do not add test-specific behavior to the compiler or runtime.
- Keep user-facing diagnostics in English and preserve the stable `SKN...`
  error codes.

## Examples

Every `examples/*.kn` file is parsed, type-checked, run, and built by
`verify.sh`. If you add an example, make sure it works in both the
interpreter and the native backend.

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
