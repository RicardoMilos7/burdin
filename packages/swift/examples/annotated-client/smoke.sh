#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
swift_package="$(cd "$here/../.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -R "$here/fixture/." "$work/"
cd "$work"
"${CARROT:-carrot}" interop --lang swift --module api --source src/api.ct --out src/generated
"${CARROT:-carrot}" build . --offline --bin exports -o "$work/carrot-exports"
"${SWIFTC:-swiftc}" -warnings-as-errors "$swift_package/sdk/GeneratedCarrotModule.swift" \
    src/generated/CarrotExports.swift "$here/main.swift" -o "$work/check"
"$work/check" "$work/carrot-exports"
