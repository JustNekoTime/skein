#!/bin/sh
# Build a release tarball for the host target.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
TARGET=$(rustc -vV | sed -n 's/^host: //p')
NAME="pl-${VERSION}-${TARGET}"
DIST="$ROOT/dist"
STAGE="$DIST/$NAME"
SKIP_BUILD=0

case "${1:-}" in
    --skip-build) SKIP_BUILD=1 ;;
    "") ;;
    *) echo "usage: $0 [--skip-build]" >&2; exit 2 ;;
esac

if [ "$SKIP_BUILD" -eq 0 ]; then
    cargo build --release --locked -p pl-cli
fi

BIN="$ROOT/target/release/pl"
[ -x "$BIN" ] || { echo "missing $BIN (run without --skip-build)" >&2; exit 1; }

rm -rf "$STAGE"
mkdir -p "$STAGE/bin" "$STAGE/share/doc/pl" "$STAGE/share/examples/pl"

install -m 755 "$BIN" "$STAGE/bin/pl"
if command -v strip >/dev/null 2>&1; then
    strip "$STAGE/bin/pl" 2>/dev/null || true
fi

install -m 644 README.md changelog.md LICENSE-MIT LICENSE-APACHE "$STAGE/"
install -m 644 docs/*.md "$STAGE/share/doc/pl/"
cp -R examples "$STAGE/share/examples/pl/"

# Stable tar metadata when git is available.
MTIME=0
if git rev-parse --git-dir >/dev/null 2>&1; then
    MTIME=$(git log -1 --format=%ct 2>/dev/null || echo 0)
fi

(
    cd "$STAGE"
    find . -type f -print | LC_ALL=C sort | while IFS= read -r file; do
        sha256sum "$file"
    done > SHA256SUMS
)

TARBALL="$DIST/$NAME.tar.gz"
tar --sort=name --owner=0 --group=0 --numeric-owner \
    --mtime="@$MTIME" -C "$DIST" -czf "$TARBALL" "$NAME"
(
    cd "$DIST"
    sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256"
)

echo "package: $TARBALL"
echo "checksum: $TARBALL.sha256"
echo "binary: $STAGE/bin/pl"
