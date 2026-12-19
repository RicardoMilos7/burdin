#!/usr/bin/env bash
# Build both slices of the same macOS platform, then package one universal archive.
set -euo pipefail
if [[ "$(uname -s)" != Darwin || $# != 1 || "$1" != /* || -e "$1" ]]; then
    echo "usage on macOS: build-xcframework.sh /absolute/new-output-directory" >&2
    exit 2
fi
root="$(cd -- "$(dirname -- "$0")" && pwd)"
out="$1"
mkdir -p "$out/include"
pkg="$out/carrot-src"
cp -R "$root/carrot" "$pkg"
carrot build --offline --target x86_64-apple-darwin "$pkg" -o "$out/x64.a"
cp "$pkg/CarrotBytes.h" "$out/include/"
carrot build --offline --target aarch64-apple-darwin "$pkg" -o "$out/arm64.a"
cmp "$pkg/CarrotBytes.h" "$out/include/CarrotBytes.h"
cp "$root/client/Sources/CarrotBytes/module.modulemap" "$out/include/"
xcrun lipo -create "$out/x64.a" "$out/arm64.a" -output "$out/libCarrotBytes.a"
xcrun lipo -verify_arch x86_64 arm64 "$out/libCarrotBytes.a"
xcodebuild -create-xcframework -library "$out/libCarrotBytes.a" -headers "$out/include" -output "$out/CarrotBytes.xcframework"
