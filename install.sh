#!/bin/sh
# Simple Skein installer: build skn and install it with the skein/pl aliases.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
PREFIX=${PREFIX:-$HOME/.local}
BINDIR="$PREFIX/bin"
SKIP_BUILD=0
UNINSTALL=0

usage() {
    echo "usage: $0 [--prefix DIR] [--skip-build] [--uninstall]"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix)
            [ $# -ge 2 ] || { usage >&2; exit 2; }
            PREFIX=$2
            BINDIR="$PREFIX/bin"
            shift
            ;;
        --prefix=*)
            PREFIX=${1#--prefix=}
            BINDIR="$PREFIX/bin"
            ;;
        --skip-build) SKIP_BUILD=1 ;;
        --uninstall) UNINSTALL=1 ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
    shift
done

if [ "$UNINSTALL" -eq 1 ]; then
    rm -f "$BINDIR/skn" "$BINDIR/skein" "$BINDIR/pl"
    echo "uninstalled from $BINDIR"
    exit 0
fi

if [ "$SKIP_BUILD" -eq 0 ]; then
    if ! command -v cargo >/dev/null 2>&1 && [ -x "$HOME/.cargo/bin/cargo" ]; then
        PATH="$HOME/.cargo/bin:$PATH"
        export PATH
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "error: cargo not found; install Rust 1.85+ first" >&2
        exit 1
    fi
    (cd "$ROOT" && cargo build --release --locked -p pl-cli)
fi

BIN="$ROOT/target/release/skn"
if [ ! -x "$BIN" ]; then
    echo "error: missing $BIN (run without --skip-build)" >&2
    exit 1
fi

mkdir -p "$BINDIR"
install -m 755 "$BIN" "$BINDIR/skn"
ln -sf skn "$BINDIR/skein"
ln -sf skn "$BINDIR/pl"

echo "installed: $BINDIR/skn"
echo "aliases: $BINDIR/skein, $BINDIR/pl"
