#!/bin/sh
# Linux smoke for prebuilt staging and dist. Fixtures are headers, never run.
set -eu
radish=${1:?usage: check_project_stage.sh PATH_TO_INSTALLED_RADISH}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src="$work/project with spaces"
mkdir -p "$src/assets" "$work/one-step" "$work/two-step" "$work/rejected"

elf() {
    out=$1
    architecture=$2
    role=$3
    dd if=/dev/zero of="$out" bs=64 count=1 2>/dev/null
    printf '\177ELF\002\001\001' | dd of="$out" bs=1 conv=notrunc 2>/dev/null
    printf '\003\000' | dd of="$out" bs=1 seek=16 conv=notrunc 2>/dev/null
    case "$architecture" in
        x86_64) printf '\076\000' ;;
        aarch64) printf '\267\000' ;;
    esac | dd of="$out" bs=1 seek=18 conv=notrunc 2>/dev/null
    if [ "$role" = program ]; then
        printf '\064\022' | dd of="$out" bs=1 seek=24 conv=notrunc 2>/dev/null
    fi
}

cat >"$src/carrot.toml" <<'TOML'
[package]
name = "Field"
version = "1.2.3"
edition = "2027"

[tool.radish]
identifier = "org.example.field"
title = "Field Notes"

[tool.radish.assets]
"hello.txt" = "assets/hello.txt"

[tool.radish.targets.linux-x86_64.providers.sdl3]
file = "x64-sdl"
version = "3.2.28"
license = "SDL-license.txt"

[tool.radish.targets.linux-aarch64.providers.sdl3]
file = "arm-sdl"
version = "3.2.28"
license = "SDL-license.txt"
TOML
printf 'SDL terms fixture\n' >"$src/SDL-license.txt"
printf 'Resource fixture\n' >"$src/assets/hello.txt"
elf "$src/x64-sdl" x86_64 library
elf "$src/arm-sdl" aarch64 library
elf "$src/built-x86_64" x86_64 program
elf "$src/built-aarch64" aarch64 program

"$radish" stage --help | grep -F -- '--executable' >/dev/null
"$radish" dist --help | grep -F -- '--target' >/dev/null
for arch in x86_64 aarch64; do
    target="linux-$arch"
    stage="$work/stage-$arch"
    "$radish" stage "$src/carrot.toml" "$stage" --target "$target" --executable "$src/built-$arch" >"$work/staged"
    "$radish" verify "$stage" | grep -F "Verified $target" >/dev/null
    test -x "$stage/run"
    test -x "$stage/bin/Field"
    cmp "$stage/resources/assets/hello.txt" "$src/assets/hello.txt"
    pin=$(sed -n 's/^bundle.json SHA-256: //p' "$work/staged")
    test "${#pin}" -eq 64
    "$radish" archive "$stage" "$work/two-step" --sha256 "$pin" >/dev/null
    "$radish" dist "$src/carrot.toml" "$work/one-step" --target "$target" \
        --executable "$src/built-$arch" --sha256 "$pin" >/dev/null
    filename="Field-1.2.3-$target.tar.gz"
    cmp "$work/two-step/$filename" "$work/one-step/$filename"
    if "$radish" stage "$src/carrot.toml" "$stage" --target "$target" --executable "$src/built-$arch" >/dev/null 2>&1; then
        echo 'stage unexpectedly replaced an existing directory' >&2
        exit 1
    fi
    "$radish" verify "$stage" --sha256 "$pin" >/dev/null
    if "$radish" dist "$src/carrot.toml" "$work/rejected" --target "$target" \
        --executable "$src/built-$arch" --sha256 "$(printf '%064d' 0)" >/dev/null 2>&1; then
        echo 'dist unexpectedly ignored the manifest pin' >&2
        exit 1
    fi
done
if "$radish" stage "$src/carrot.toml" "$work/invalid" --target linux-aarch64 --executable "$src/built-x86_64" >/dev/null 2>&1; then
    echo 'stage unexpectedly accepted the wrong target machine' >&2
    exit 1
fi
test ! -e "$work/invalid"
test -z "$(ls -A "$work/rejected")"
printf 'Radish installed project stage and dist smoke passed for both Linux targets.\n'
