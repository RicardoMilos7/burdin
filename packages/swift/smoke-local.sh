#!/usr/bin/env bash
# Run actual local Swift↔Carrot interop without package downloads.
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd -- "$root/../.." && pwd)
carrot=${CARROT:-carrot}
swift=${SWIFT:-swift}
swiftc=${SWIFTC:-swiftc}
cc=${CC:-cc}
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
export CARROT_PACKAGES=${CARROT_PACKAGES:-"$repo/packages"}

case "$(uname -s)" in
  Linux) suffix=so; missing=(-shared -fPIC) ;;
  Darwin) suffix=dylib; missing=(-dynamiclib) ;;
  *) echo "This smoke runner requires Linux or macOS." >&2; exit 2 ;;
esac

mkdir "$scratch/inbound" "$scratch/carrot"
cp "$root/examples/inbound/carrot.toml" "$scratch/inbound/"
cp -R "$root/examples/inbound/src" "$scratch/inbound/"
cp "$root/examples/outbound/carrot/carrot.toml" "$scratch/carrot/"
cp -R "$root/examples/outbound/carrot/src" "$scratch/carrot/"
cp -R "$root/examples/outbound/client" "$scratch/client"

provider="$scratch/libSwiftProvider.$suffix"
without_symbol="$scratch/libNoSwiftProvider.$suffix"
printf '%s\n' 'int no_swift_provider(void) { return 0; }' \
  | "$cc" -x c "${missing[@]}" - -o "$without_symbol"
"$swiftc" -emit-library -o "$provider" "$root/sdk/CarrotDispatch.swift" "$root/examples/inbound/Provider.swift"
"$carrot" test --offline "$root"
"$carrot" run --offline "$scratch/inbound" -- "$provider" "$without_symbol"
"$carrot" build --offline "$scratch/carrot" -o "$scratch/libCarrotBytes.a"
cp "$scratch/carrot/CarrotBytes.h" "$scratch/client/Sources/CarrotBytes/"
"$swift" test --package-path "$scratch/client" -Xlinker "$scratch/libCarrotBytes.a"
"$swift" run --package-path "$scratch/client" -Xlinker "$scratch/libCarrotBytes.a" Demo
