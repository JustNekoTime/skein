#!/bin/sh
# Full local release gate: fmt, clippy, tests, examples, native x86-64/ARM64.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test

for file in examples/*.pl; do
    cargo run -q -p pl-cli -- check "$file" >/dev/null
    cargo run -q -p pl-cli -- run "$file" --threads 3 >/dev/null
done

for file in examples/*.pl; do
    cargo run -q -p pl-cli -- build "$file" -o /tmp/pl-verify-x86 >/dev/null
    timeout 15 /tmp/pl-verify-x86 >/dev/null
    if command -v qemu-aarch64-static >/dev/null 2>&1; then
        cargo run -q -p pl-cli -- build "$file" --target aarch64 -o /tmp/pl-verify-arm >/dev/null
        timeout 20 qemu-aarch64-static /tmp/pl-verify-arm >/dev/null
    fi
done

echo "verify: ok"
