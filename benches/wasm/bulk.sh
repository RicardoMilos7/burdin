#!/bin/sh
# Usage: CARROT_CLANG=/path/to/clang CARROT_WASM_LD=/path/to/wasm-ld bulk.sh [optimized-ref]
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
optimized=${1:-$(git -C "$root" log -1 --format=%H --fixed-strings --grep='Use browser bulk memory instructions')}
test -n "$optimized"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
clang=${CARROT_CLANG:-clang}
linker=${CARROT_WASM_LD:-wasm-ld}
source=crates/carrot_codegen/src/browserrt/heap.ll
git -C "$root" show "$optimized^:$source" > "$work/baseline.ll"
git -C "$root" show "$optimized:$source" > "$work/bulk.ll"
"$clang" --target=wasm32-unknown-unknown -ffreestanding -fno-builtin -O2 -c "$here/bulk.c" -o "$work/bench.o"
for variant in baseline bulk; do
    "$clang" --target=wasm32-unknown-unknown -O2 -c "$work/$variant.ll" -o "$work/$variant.o"
    "$linker" --no-entry --export=carrot_alloc --export-memory --strip-all \
        "$work/bench.o" "$work/$variant.o" -o "$work/$variant.wasm"
done
cp "$here/bulk.mjs" "$work/"
wc -c "$work"/baseline.wasm "$work"/bulk.wasm
"${NODE:-node}" "$work/bulk.mjs"
