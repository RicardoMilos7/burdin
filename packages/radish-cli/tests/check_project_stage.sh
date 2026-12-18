#!/bin/sh
# Linux smoke for prebuilt staging and dist. Fixtures are headers, never run.
set -eu
radish=${1:?usage: check_project_stage.sh PATH_TO_INSTALLED_RADISH [--deb]}
deb_test=${2:-}
test "$deb_test" = "" || test "$deb_test" = "--deb"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src="$work/project with spaces"
mkdir -p "$src/assets" "$work/one-step" "$work/two-step" "$work/rejected"
if [ "$deb_test" = "--deb" ]; then
    mkdir "$work/deb-first" "$work/deb-again" "$work/deb-dist"
fi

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

[tool.radish.targets.linux-x86_64.providers.wgpu]
file = "x64-gpu"
version = "29.0.1.1"
license = "GPU-license.txt"

[tool.radish.targets.linux-aarch64.providers.wgpu]
file = "arm-gpu"
version = "29.0.1.1"
license = "GPU-license.txt"
TOML
printf 'GPU terms fixture\n' >"$src/GPU-license.txt"
printf 'Resource fixture\n' >"$src/assets/hello.txt"
elf "$src/x64-gpu" x86_64 library
elf "$src/arm-gpu" aarch64 library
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
    if [ "$deb_test" = "--deb" ]; then
        "$radish" deb "$stage" "$work/deb-first" --maintainer 'Example Packaging <maintainer@example.invalid>' \
            --depends 'libc6 (>= 2.34)' --depends libz1 --sha256 "$pin" >/dev/null
        "$radish" deb "$stage" "$work/deb-again" --maintainer 'Example Packaging <maintainer@example.invalid>' \
            --depends libz1 --depends 'libc6 (>= 2.34)' >/dev/null
        case "$arch" in
            x86_64) deb_arch=amd64 ;;
            aarch64) deb_arch=arm64 ;;
        esac
        deb_file="org.example.field_1.2.3_${deb_arch}.deb"
        cmp "$work/deb-first/$deb_file" "$work/deb-again/$deb_file"
        "$radish" dist "$src/carrot.toml" "$work/deb-dist" --target "$target" \
            --executable "$src/built-$arch" --format deb --maintainer 'Example Packaging <maintainer@example.invalid>' \
            --depends libz1 --depends 'libc6 (>= 2.34)' --sha256 "$pin" >/dev/null
        cmp "$work/deb-first/$deb_file" "$work/deb-dist/$deb_file"
        if command -v dpkg-deb >/dev/null 2>&1; then
            test "$(dpkg-deb --field "$work/deb-first/$deb_file" Architecture)" = "$deb_arch"
            test "$(dpkg-deb --field "$work/deb-first/$deb_file" Depends)" = 'libc6 (>= 2.34), libz1'
            dpkg-deb --contents "$work/deb-first/$deb_file" >"$work/deb-list"
            grep -F 'opt/org.example.field/bundle.json' "$work/deb-list" >/dev/null
            grep -F 'usr/share/applications/org.example.field.desktop' "$work/deb-list" >/dev/null
        fi
        if "$radish" deb "$stage" "$work/deb-first" --maintainer 'Example Packaging <maintainer@example.invalid>' >/dev/null 2>&1; then
            echo 'deb unexpectedly replaced an existing package' >&2
            exit 1
        fi
        cmp "$work/deb-first/$deb_file" "$work/deb-again/$deb_file"
    fi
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
if [ "$deb_test" = "--deb" ]; then
    if "$radish" dist "$src/carrot.toml" "$work/rejected" --target linux-x86_64 \
        --executable "$src/built-x86_64" --format deb >/dev/null 2>&1; then
        echo 'dist unexpectedly accepted a Debian package without a maintainer' >&2
        exit 1
    else
        test "$?" -eq 2
    fi
    if "$radish" dist "$src/carrot.toml" "$work/rejected" --target linux-x86_64 \
        --executable "$src/built-x86_64" --depends libz1 >/dev/null 2>&1; then
        echo 'dist unexpectedly accepted Debian-only flags for an archive' >&2
        exit 1
    else
        test "$?" -eq 2
    fi
    test -z "$(ls -A "$work/rejected")"
    icon_project="$work/icon-project"
    cp -R "$src" "$icon_project"
    sed '/^\[tool\.radish\]$/a icon = "app.png"
/^\[tool\.radish\.assets\]$/a "app.png" = "assets/app.png"' \
        "$src/carrot.toml" >"$icon_project/carrot.toml"
    # A one-pixel RGBA PNG with a text chunk. The fixture is never displayed.
    printf '%s' 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAFnRFWHRUaXRsZQBGaXh0dXJlIG1ldGFkYXRhjLEoTgAAAA1JREFUeJxj0DF3SgEAAkIBCsnTrQ4AAAAASUVORK5CYII=' \
        | base64 -d >"$icon_project/assets/app.png"
    mkdir "$work/deb-icon"
    "$radish" dist "$icon_project/carrot.toml" "$work/deb-icon" --target linux-x86_64 \
        --executable "$icon_project/built-x86_64" --format deb \
        --maintainer 'Example Packaging <maintainer@example.invalid>' >/dev/null
    if command -v dpkg-deb >/dev/null 2>&1; then
        icon_deb="$work/deb-icon/org.example.field_1.2.3_amd64.deb"
        dpkg-deb --contents "$icon_deb" >"$work/icon-deb-list"
        grep -F 'usr/share/pixmaps/org.example.field.png' "$work/icon-deb-list" >/dev/null
        grep -F 'opt/org.example.field/resources/assets/app.png' "$work/icon-deb-list" >/dev/null
    fi
    printf 'Radish installed Debian package smoke passed for both Linux architectures.\n'
fi
