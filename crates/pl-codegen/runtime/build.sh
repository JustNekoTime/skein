#!/bin/sh
# Пересобрать stubs.bin после правки stubs.s.
set -eu
cd "$(dirname "$0")"
as --64 stubs.s -o stubs.o
objcopy -O binary --only-section=.text stubs.o stubs.bin
rm -f stubs.o
python3 gen_offsets.py
