#!/bin/sh
# Rebuild both stub blobs (stubs.bin, stubs_aarch64.bin) and offsets.rs after
# editing stubs.s / stubs_aarch64.s.
#
# Both targets are assembled from the same host: the script calls
# `clang -target <triple>`, so an aarch64 machine produces the x86-64 blob and
# vice versa (a native `as` cannot). gen_offsets.py reads the objects with a
# small Python ELF reader instead of objcopy/objdump/nm/readelf, because the
# host binutils only understands the host architecture.
#
# Requires: clang (with the cross targets) and python3.
set -eu
cd "$(dirname "$0")"
python3 gen_offsets.py
