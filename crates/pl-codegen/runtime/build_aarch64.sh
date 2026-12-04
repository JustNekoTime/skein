#!/bin/sh
# Пересобрать stubs_aarch64.bin после правки stubs_aarch64.s.
set -eu
cd "$(dirname "$0")"
clang -target aarch64-linux-gnu -c stubs_aarch64.s -o stubs_aarch64.o
llvm-objcopy -O binary --only-section=.text stubs_aarch64.o stubs_aarch64.bin
rm -f stubs_aarch64.o
python3 gen_offsets.py
