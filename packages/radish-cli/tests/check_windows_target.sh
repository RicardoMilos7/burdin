#!/bin/sh
# Stage synthetic PE headers on Linux. No fixture is executed.
set -eu
radish=${1:?usage: check_windows_target.sh PATH_TO_INSTALLED_RADISH}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src="$work/project with spaces"
mkdir -p "$src/assets" "$work/one-step" "$work/two-step"

pe() {
    out=$1
    architecture=$2
    role=$3
    dd if=/dev/zero of="$out" bs=256 count=1 2>/dev/null
    printf 'MZ' | dd of="$out" bs=1 conv=notrunc 2>/dev/null
    printf '\240\000\000\000' | dd of="$out" bs=1 seek=60 conv=notrunc 2>/dev/null
    printf 'known fixture DOS stub' | dd of="$out" bs=1 seek=79 conv=notrunc 2>/dev/null
    case "$architecture" in
        x86_64) printf 'PE\000\000\144\206' ;;
        aarch64) printf 'PE\000\000\144\252' ;;
    esac | dd of="$out" bs=1 seek=160 conv=notrunc 2>/dev/null
    case "$role" in
        app) printf '\002\000\013\002' ;;
        library) printf '\002\040\013\002' ;;
    esac | dd of="$out" bs=1 seek=182 conv=notrunc 2>/dev/null
    printf 'tail' | dd of="$out" bs=1 seek=247 conv=notrunc 2>/dev/null
}

cat >"$src/carrot.toml" <<'TOML'
[package]
name = "Field"
version = "1.2.3"
edition = "2027"

[tool.radish]
identifier = "org.example.field"

[tool.radish.assets]
"hello.txt" = "assets/hello.txt"

[tool.radish.targets.windows-x86_64.providers.wgpu]
file = "x64-gpu"
version = "29.0.1.1"
license = "terms.txt"

[tool.radish.targets.windows-x86_64.providers.harfbuzz]
file = "x64-text"
version = "10.2.0"
license = "terms.txt"
loader_name = "libharfbuzz-0.dll"

[tool.radish.targets.windows-aarch64.providers.wgpu]
file = "arm-gpu"
version = "29.0.1.1"
license = "terms.txt"
TOML
printf 'Fixture license\n' >"$src/terms.txt"
printf 'Resource fixture\n' >"$src/assets/hello.txt"
pe "$src/built-x86_64" x86_64 app
pe "$src/built-aarch64" aarch64 app
pe "$src/x64-gpu" x86_64 library
pe "$src/arm-gpu" aarch64 library
pe "$src/x64-text" x86_64 library
for arch in x86_64 aarch64; do
    target="windows-$arch"
    stage="$work/stage-$arch"
    "$radish" stage "$src/carrot.toml" "$stage" --target "$target" --executable "$src/built-$arch" >"$work/staged"
    "$radish" verify "$stage" | grep -F "Verified $target" >/dev/null
    cmp "$stage/Field.exe" "$src/built-$arch"
    case "$arch" in
        x86_64) cmp "$stage/wgpu_native.dll" "$src/x64-gpu"; cmp "$stage/libharfbuzz-0.dll" "$src/x64-text" ;;
        aarch64) cmp "$stage/wgpu_native.dll" "$src/arm-gpu"; test ! -e "$stage/libharfbuzz-0.dll" ;;
    esac
    cmp "$stage/resources/assets/hello.txt" "$src/assets/hello.txt"
    tr -d '\r' <"$stage/run.cmd" >"$work/run.normalized"
    grep -Fx 'setlocal DisableDelayedExpansion' "$work/run.normalized" >/dev/null
    grep -Fx '"%~dp0Field.exe" %*' "$work/run.normalized" >/dev/null
    sed 's/$/\r/' "$work/run.normalized" >"$work/run.crlf"
    cmp "$stage/run.cmd" "$work/run.crlf"
    pin=$(sed -n 's/^bundle.json SHA-256: //p' "$work/staged")
    test "${#pin}" -eq 64
    "$radish" archive "$stage" "$work/two-step" --sha256 "$pin" >/dev/null
    "$radish" dist "$src/carrot.toml" "$work/one-step" --target "$target" \
        --executable "$src/built-$arch" --sha256 "$pin" >/dev/null
    filename="Field-1.2.3-$target.zip"
    cmp "$work/two-step/$filename" "$work/one-step/$filename"
    if command -v unzip >/dev/null 2>&1; then
        unzip -t "$work/one-step/$filename" >/dev/null
    fi
done
if "$radish" stage "$src/carrot.toml" "$work/bad" --target windows-aarch64 --executable "$src/built-x86_64" >/dev/null 2>&1; then
    echo 'Windows staging unexpectedly accepted the wrong target machine' >&2
    exit 1
fi
test ! -e "$work/bad"
printf 'Radish installed Windows-target stage and dist smoke passed on Linux.\n'
