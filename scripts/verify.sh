#!/bin/sh
# Full local release gate: fmt, clippy, tests, examples, native x86-64/ARM64.
#
# Every example under examples/ (recursively) is parsed, type-checked, run, and
# built for both targets. Examples in examples/network need a peer, so they are
# only checked and built. All cargo invocations use --locked: if a change needs
# a new dependency, update Cargo.lock in the same commit.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

TMPDIR=${TMPDIR:-/tmp}

QEMU_AARCH64=${QEMU_AARCH64:-}
if [ -z "$QEMU_AARCH64" ]; then
    if command -v qemu-aarch64-static >/dev/null 2>&1; then
        QEMU_AARCH64=qemu-aarch64-static
    elif command -v qemu-aarch64 >/dev/null 2>&1; then
        QEMU_AARCH64=qemu-aarch64
    fi
fi

cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# Every example, including nested directories such as examples/network.
EXAMPLES=$(find examples -type f -name '*.kn' | sort)

test -n "$EXAMPLES" || { echo "verify: no examples found" >&2; exit 1; }

for file in $EXAMPLES; do
    cargo run -q --locked -p pl-cli -- check "$file" >/dev/null
    # Examples under examples/network wait for a peer, so they are checked and
    # built but never run unattended.
    case "$file" in
        examples/network/*) continue ;;
    esac
    cargo run -q --locked -p pl-cli -- run "$file" --threads 3 < /dev/null >/dev/null
done

for file in $EXAMPLES; do
    cargo run -q --locked -p pl-cli -- build "$file" -o "$TMPDIR/pl-verify-x86" >/dev/null
    if [ -n "$QEMU_AARCH64" ]; then
        cargo run -q --locked -p pl-cli -- build "$file" --target aarch64 -o "$TMPDIR/pl-verify-arm" >/dev/null
    fi
    case "$file" in
        examples/network/*) continue ;;
    esac
    timeout 15 "$TMPDIR/pl-verify-x86" < /dev/null >/dev/null
    if [ -n "$QEMU_AARCH64" ]; then
        timeout 20 "$QEMU_AARCH64" "$TMPDIR/pl-verify-arm" < /dev/null >/dev/null
    fi
done

# Release binary smoke: the same code path users install/package.
cargo build --release --locked -p pl-cli
./target/release/skn --version
./target/release/skn check examples/base64.kn >/dev/null
./target/release/skn run examples/base64.kn "Hello" | grep -q "Hello -> SGVsbG8= -> Hello"
./target/release/skn run examples/hexdump.kn < /dev/null >/dev/null
printf "Hello" | ./target/release/skn run examples/hexdump.kn | grep -q "48 65 6c 6c 6f"
./target/release/skn build examples/base64.kn -o "$TMPDIR/pl-verify-release" >/dev/null
timeout 15 "$TMPDIR/pl-verify-release" "Hello" | grep -q "Hello -> SGVsbG8= -> Hello"
./target/release/skn build examples/hexdump.kn -o "$TMPDIR/pl-verify-hexdump" >/dev/null
printf "Hello" | "$TMPDIR/pl-verify-hexdump" | grep -q "48 65 6c 6c 6f"
if [ -n "$QEMU_AARCH64" ]; then
    ./target/release/skn build examples/base64.kn --target aarch64 -o "$TMPDIR/pl-verify-release-arm" >/dev/null
    timeout 20 "$QEMU_AARCH64" "$TMPDIR/pl-verify-release-arm" "Hello" | grep -q "Hello -> SGVsbG8= -> Hello"
    ./target/release/skn build examples/hexdump.kn --target aarch64 -o "$TMPDIR/pl-verify-hexdump-arm" >/dev/null
    printf "Hello" | timeout 20 "$QEMU_AARCH64" "$TMPDIR/pl-verify-hexdump-arm" | grep -q "48 65 6c 6c 6f"
fi

# Project-system smoke: init, build, run, check, clean.
PROJECT_ROOT=$(mktemp -d)
trap 'rm -rf "$PROJECT_ROOT"' EXIT
(
    cd "$PROJECT_ROOT"
    "$ROOT/target/release/skn" init demo >/dev/null
    cd demo
    "$ROOT/target/release/skn" build >/dev/null
    test -x out/bin/demo
    ./out/bin/demo | grep -q "hello, skein"
    "$ROOT/target/release/skn" build run | grep -q "hello, skein"
    "$ROOT/target/release/skn" check >/dev/null
    "$ROOT/target/release/skn" clean >/dev/null
    test ! -e out
)

echo "verify: ok"
