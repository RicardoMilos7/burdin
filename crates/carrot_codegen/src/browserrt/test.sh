#!/bin/sh
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT HUP INT TERM
"${CARROT_CLANG:-clang}" --target=wasm32-unknown-unknown -c heap.ll -o "$work/heap.o"
"${CARROT_WASM_LD:-wasm-ld}" --no-entry --export-memory --stack-first --fatal-warnings \
    --export=realloc --export=memmove --max-memory=16777216 -o "$work/heap.wasm" "$work/heap.o"
node heap_smoke.mjs "$work/heap.wasm"
