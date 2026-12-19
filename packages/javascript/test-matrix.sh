#!/bin/sh
# Offline real-runtime integration suite. No dependency installation.
set -eu

if [ "$#" -lt 1 ]; then
    echo "Usage: NODE_INCLUDE=/absolute/node/include [CARROT=carrot] $0 /absolute/node [/absolute/bun ...]" >&2
    exit 2
fi
: "${NODE_INCLUDE:?Set NODE_INCLUDE to the directory containing node_api.h}"
test -f "$NODE_INCLUDE/node_api.h"
if [ "$(uname -s)" != Linux ]; then
    echo 'The combined matrix builds the Linux Node-API fixture; see README for inbound-only checks.' >&2
    exit 2
fi
pkg=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export CARROT_PACKAGES="${CARROT_PACKAGES:-$(dirname -- "$pkg")}"
export CARROT_JOBS="${CARROT_JOBS:-1}"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
trap 'exit 1' HUP INT TERM
mkdir "$scratch/inbound" "$scratch/native" "$scratch/dispatcher"
cp "$pkg/examples/inbound/carrot.toml" "$scratch/inbound/"
cp -R "$pkg/examples/inbound/src" "$scratch/inbound/"
cp "$pkg/examples/dispatcher/carrot.toml" "$scratch/dispatcher/"
cp -R "$pkg/examples/dispatcher/src" "$scratch/dispatcher/"
cp "$pkg/examples/native/carrot.toml" "$scratch/native/"
cp -R "$pkg/examples/native/src" "$scratch/native/"
"${CARROT:-carrot}" build --offline "$scratch/inbound" -o "$scratch/inbound-example"
"${CARROT:-carrot}" build --offline "$scratch/dispatcher" -o "$scratch/carrot-dispatcher"
"${CARROT:-carrot}" build --offline "$scratch/native" -o "$scratch/libjs_native_fixture.so"
"${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror -fPIC -shared \
    -I "$NODE_INCLUDE" "$pkg/examples/native/addon.c" -L "$scratch" -ljs_native_fixture \
    -Wl,-rpath,'$ORIGIN' -o "$scratch/carrot.node"

n=0
for runtime do
    n=$((n + 1))
    case "$runtime" in
      /*) test -x "$runtime";;
      *) echo "Use an absolute runtime executable path: $runtime" >&2; exit 2;;
    esac
    "$runtime" --version
    "$scratch/inbound-example" "$runtime" "$scratch/inbound/src/fixture.mjs"
    generated="$scratch/generated-$n"
    "$runtime" "$pkg/src/generate-client.mjs" "$pkg/examples/dispatcher/schema.json" "$generated"
    grep -F '"repeat"(args: { "text": string; "count": number; }): Promise<CarrotTypes["Repeated"]>;' "$generated/index.d.mts"
    "$runtime" "$pkg/examples/dispatcher/test.mjs" "$scratch/carrot-dispatcher" "$generated/index.mjs"
    "$runtime" "$pkg/examples/native/test.cjs" "$scratch/carrot.node"
    "$runtime" "$pkg/examples/native/generate-types.mjs" > "$scratch/index.d.ts"
    diff -u "$pkg/examples/native/index.d.ts" "$scratch/index.d.ts"
done
