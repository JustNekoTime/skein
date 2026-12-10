#!/bin/sh
# Build a release tarball for the host target.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
TARGET=$(rustc -vV | sed -n 's/^host: //p')
NAME="skein-${VERSION}-${TARGET}"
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

BIN="$ROOT/target/release/skn"
[ -x "$BIN" ] || { echo "missing $BIN (run without --skip-build)" >&2; exit 1; }

rm -rf "$STAGE"
mkdir -p "$STAGE/bin" "$STAGE/share/doc/skein" "$STAGE/share/examples/skein" "$STAGE/share/man/man1"

install -m 755 "$BIN" "$STAGE/bin/skn"
ln -sf skn "$STAGE/bin/skein"
ln -sf skn "$STAGE/bin/pl"
if command -v strip >/dev/null 2>&1; then
    strip "$STAGE/bin/skn" 2>/dev/null || true
fi

install -m 644 README.md changelog.md CONTRIBUTING.md LICENSE-MIT LICENSE-APACHE "$STAGE/"
install -m 644 docs/*.md "$STAGE/share/doc/skein/"
install -m 644 docs/skn.1 "$STAGE/share/man/man1/skn.1"
ln -sf skn.1 "$STAGE/share/man/man1/skein.1"
ln -sf skn.1 "$STAGE/share/man/man1/pl.1"
cp -R examples "$STAGE/share/examples/skein/"

# Stable tar metadata when git is available.
MTIME=0
if git rev-parse --git-dir >/dev/null 2>&1; then
    MTIME=$(git log -1 --format=%ct 2>/dev/null || echo 0)
fi

(
    cd "$STAGE"
    find . -type f ! -name SHA256SUMS -print | LC_ALL=C sort | while IFS= read -r file; do
        sha256sum "$file"
    done > SHA256SUMS
)

TARBALL="$DIST/$NAME.tar.gz"
# Reproducible metadata needs GNU tar; BusyBox tar has no --sort/--mtime/--owner,
# so the archive is still correct there, just not byte-reproducible.
if tar --version 2>/dev/null | grep -q "GNU tar"; then
    tar --sort=name --owner=0 --group=0 --numeric-owner \
        --mtime="@$MTIME" -C "$DIST" -czf "$TARBALL" "$NAME"
else
    echo "note: $(tar --version 2>/dev/null | head -n1); archive is not reproducible" >&2
    tar -C "$DIST" -czf "$TARBALL" "$NAME"
fi
(
    cd "$DIST"
    sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256"
)

if [ -n "${SKEIN_GPG_KEY:-}" ]; then
    gpg --batch --yes --local-user "$SKEIN_GPG_KEY" \
        --detach-sign --armor "$TARBALL"
    echo "signature: $TARBALL.asc"
fi

echo "package: $TARBALL"
echo "checksum: $TARBALL.sha256"
echo "binary: $STAGE/bin/skn"
