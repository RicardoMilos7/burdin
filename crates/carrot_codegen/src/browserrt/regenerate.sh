#!/bin/sh
# Compilers embedding this runtime do not need clang or a sysroot.
set -eu
cd "$(dirname "$0")"
LC_ALL=C "${CARROT_CLANG:-clang}" --target=wasm32-unknown-unknown -mbulk-memory -std=c11 \
    -ffreestanding -fno-builtin -fno-ident -fvisibility=hidden -O2 \
    -Wall -Wextra -Werror -S -emit-llvm heap.c -o heap.ll
