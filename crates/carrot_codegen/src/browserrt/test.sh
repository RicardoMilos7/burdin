#!/bin/sh
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT HUP INT TERM
"${CARROT_CLANG:-clang}" --target=wasm32-unknown-unknown -c heap.ll -o "$work/heap.o"
"${CARROT_WASM_LD:-wasm-ld}" --no-entry --export-memory --stack-first --fatal-warnings \
    --export=realloc --export=memcpy --export=memmove --export=memset --max-memory=16777216 -o "$work/heap.wasm" "$work/heap.o"
node heap_smoke.mjs "$work/heap.wasm"
"${CARROT_CLANG:-clang}" --target=wasm32-unknown-unknown -ffreestanding -O2 -c numeric_smoke.c -o "$work/numeric.o"
"${CARROT_WASM_LD:-wasm-ld}" --no-entry --export-memory --stack-first --fatal-warnings \
    -o "$work/numeric.wasm" "$work/heap.o" "$work/numeric.o"
"${CC:-cc}" -std=c11 -O2 numeric_oracle.c -o "$work/numeric_oracle"
node numeric_smoke.mjs "$work/numeric.wasm" "$work/numeric_oracle"
