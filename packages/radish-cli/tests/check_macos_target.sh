#!/bin/sh
# Stage synthetic Mach-O headers on Linux. No fixture is executed.
set -eu
radish=${1:?usage: check_macos_target.sh PATH_TO_INSTALLED_RADISH}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src="$work/project with spaces"
mkdir -p "$src/assets" "$work/one-step" "$work/two-step"

macho() {
    out=$1
    architecture=$2
    role=$3
    dd if=/dev/zero of="$out" bs=64 count=1 2>/dev/null
    printf '\317\372\355\376' | dd of="$out" bs=1 conv=notrunc 2>/dev/null
    case "$architecture" in
        x86_64) printf '\007\000\000\001' ;;
        aarch64) printf '\014\000\000\001' ;;
    esac | dd of="$out" bs=1 seek=4 conv=notrunc 2>/dev/null
    case "$role" in
        app) printf '\002\000\000\000' ;;
        library) printf '\006\000\000\000' ;;
    esac | dd of="$out" bs=1 seek=12 conv=notrunc 2>/dev/null
    printf 'fixture tail' | dd of="$out" bs=1 seek=48 conv=notrunc 2>/dev/null
}

cat >"$src/carrot.toml" <<'TOML'
[package]
name = "Field"
version = "1.2.3"
edition = "2027"

[tool.radish]
identifier = "org.example.field"
title = "Field & Notes <preview>"

[tool.radish.assets]
"hello.txt" = "assets/hello.txt"

[tool.radish.targets.macos-x86_64.providers.wgpu]
file = "x64-gpu"
version = "29.0.1.1"
license = "terms.txt"

[tool.radish.targets.macos-aarch64.providers.wgpu]
file = "arm-gpu"
version = "29.0.1.1"
license = "terms.txt"
TOML
printf 'Fixture license\n' >"$src/terms.txt"
printf 'Resource fixture\n' >"$src/assets/hello.txt"
macho "$src/built-x86_64" x86_64 app
macho "$src/built-aarch64" aarch64 app
macho "$src/x64-gpu" x86_64 library
macho "$src/arm-gpu" aarch64 library
for arch in x86_64 aarch64; do
    target="macos-$arch"
    stage="$work/stage-$arch"
    "$radish" stage "$src/carrot.toml" "$stage" --target "$target" --executable "$src/built-$arch" >"$work/staged"
    "$radish" verify "$stage" | grep -F "Verified $target" >/dev/null
    contents="$stage/Field.app/Contents"
    cmp "$contents/MacOS/Field" "$src/built-$arch"
    case "$arch" in
        x86_64) cmp "$contents/Frameworks/libwgpu_native.dylib" "$src/x64-gpu" ;;
        aarch64) cmp "$contents/Frameworks/libwgpu_native.dylib" "$src/arm-gpu" ;;
    esac
    cmp "$contents/Resources/assets/hello.txt" "$src/assets/hello.txt"
    test -x "$contents/MacOS/run"
    grep -F '<string>Field &amp; Notes &lt;preview&gt;</string>' "$contents/Info.plist" >/dev/null
    grep -F '<string>org.example.field</string>' "$contents/Info.plist" >/dev/null
    pin=$(sed -n 's/^bundle.json SHA-256: //p' "$work/staged")
    test "${#pin}" -eq 64
    "$radish" archive "$stage" "$work/two-step" --sha256 "$pin" >/dev/null
    "$radish" dist "$src/carrot.toml" "$work/one-step" --target "$target" \
        --executable "$src/built-$arch" --sha256 "$pin" >/dev/null
    filename="Field-1.2.3-$target.tar.gz"
    cmp "$work/two-step/$filename" "$work/one-step/$filename"
done
if "$radish" stage "$src/carrot.toml" "$work/bad" --target macos-aarch64 --executable "$src/built-x86_64" >/dev/null 2>&1; then
    echo 'macOS staging unexpectedly accepted the wrong target machine' >&2
    exit 1
fi
test ! -e "$work/bad"
printf 'Radish installed macOS-target stage and dist smoke passed on Linux.\n'
