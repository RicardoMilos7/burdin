#!/bin/sh
# Offline, bidirectional fixture. Requires a local .NET 8 SDK and Carrot.
set -eu
examples=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$examples/../../.." && pwd)
dotnet=${DOTNET:-$(command -v dotnet)}
carrot=${CARROT:-$(command -v carrot)}
case "$dotnet" in /*) ;; *) echo "DOTNET must be an absolute path" >&2; exit 2 ;; esac
case "$carrot" in /*) ;; *) echo "CARROT must be an absolute path" >&2; exit 2 ;; esac
case "$(uname -s)" in
    Linux) library=libcarrot_csharp_example.so ;;
    Darwin) library=libcarrot_csharp_example.dylib ;;
    *) echo "Use the manual native-library recipe in the README for this OS" >&2; exit 2 ;;
esac
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
trap 'exit 1' HUP INT TERM
export CARROT_PACKAGES="$repo/packages"
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1
# A space in the DLL path exercises actual argument quoting, not shell injection.
managed="$out/managed fixture"
"$dotnet" build "$examples/managed" -o "$managed" -p:BaseIntermediateOutputPath="$out/obj/" -warnaserror
mkdir "$out/protocol"
"$carrot" build --offline "$examples/carrot-host" -o "$out/carrot-managed-check"
# .NET may create debugger sockets in TMPDIR; disable those for this fixture.
TMPDIR="$out/protocol" DOTNET_EnableDiagnostics=0 "$out/carrot-managed-check" "$dotnet" "$managed/Demo.dll"
if [ -n "$(find "$out/protocol" -name '.tmp*')" ]; then
    echo "fixture left temporary protocol files behind" >&2
    find "$out/protocol" -name '.tmp*' >&2
    exit 1
fi
"$carrot" build --offline "$examples/native" -o "$out/$library"
"$dotnet" "$managed/Demo.dll" "$out/$library"
"$dotnet" "$managed/Demo.dll" --typed-carrot "$out/carrot-managed-check"
