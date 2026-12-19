#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="$(mktemp -d)"
trap 'rm -rf -- "$out"' EXIT
: "${CARROT:=carrot}"
: "${CARROT_INTEROP:=$CARROT}"
cp -R "$here/annotated" "$out/project"
"$CARROT_INTEROP" interop --lang kotlin --module exports \
    --source "$out/project/src/exports.ct" --out "$out/generated"
cp "$out/generated/main.ct" "$out/project/src/main.ct"
"$CARROT" build --offline "$out/project" -o "$out/carrot-runner"
bash "$here/smoke-typed-linux.sh" "$out/carrot-runner" "$out/generated/CarrotExports.kt"
