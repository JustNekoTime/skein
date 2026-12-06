#!/bin/sh
# Install pl into PREFIX (default: ~/.local).
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
PREFIX=${PREFIX:-$HOME/.local}
BINDIR="$PREFIX/bin"
DOCDIR="$PREFIX/share/doc/pl"
MANDIR="$PREFIX/share/man/man1"
UNINSTALL=0
SKIP_BUILD=0

while [ $# -gt 0 ]; do
    case "$1" in
        --uninstall) UNINSTALL=1 ;;
        --skip-build) SKIP_BUILD=1 ;;
        --prefix) PREFIX=$2; BINDIR="$PREFIX/bin"; DOCDIR="$PREFIX/share/doc/pl"; MANDIR="$PREFIX/share/man/man1"; shift ;;
        --prefix=*) PREFIX=${1#--prefix=}; BINDIR="$PREFIX/bin"; DOCDIR="$PREFIX/share/doc/pl"; MANDIR="$PREFIX/share/man/man1" ;;
        -h|--help)
            echo "usage: $0 [--prefix DIR] [--skip-build] [--uninstall]"
            exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

if [ "$UNINSTALL" -eq 1 ]; then
    rm -f "$BINDIR/pl"
    rm -rf "$DOCDIR"
    rm -f "$MANDIR/pl.1"
    echo "uninstalled from $PREFIX"
    exit 0
fi

cd "$ROOT"
if [ "$SKIP_BUILD" -eq 0 ]; then
    cargo build --release --locked -p pl-cli
fi
BIN="$ROOT/target/release/pl"
[ -x "$BIN" ] || { echo "missing $BIN" >&2; exit 1; }

mkdir -p "$BINDIR" "$DOCDIR" "$MANDIR"
install -m 755 "$BIN" "$BINDIR/pl"
install -m 644 README.md changelog.md LICENSE-MIT LICENSE-APACHE "$DOCDIR/"
install -m 644 docs/*.md "$DOCDIR/"
install -m 644 docs/pl.1 "$MANDIR/pl.1"

echo "installed: $BINDIR/pl"
echo "docs: $DOCDIR"
echo "man: $MANDIR/pl.1"
