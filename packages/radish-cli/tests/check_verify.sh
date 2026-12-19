#!/bin/sh
# Exercise a trusted, already installed Radish CLI on disposable text fixtures.
set -eu
radish=${1:?usage: check_verify.sh PATH_TO_INSTALLED_RADISH [--archive]}
archive_test=${2:-}
test "$archive_test" = "" || test "$archive_test" = "--archive"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
stage="$work/fixture with spaces"

sha() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1"
    else
        shasum -a 256 "$1"
    fi | cut -d ' ' -f 1
}

fails() {
    code=$1
    expected=$2
    shift 2
    if "$radish" "$@" >"$work/stdout" 2>"$work/stderr"; then
        echo "expected Radish failure: $expected" >&2
        exit 1
    else
        actual=$?
    fi
    test "$actual" -eq "$code"
    grep -F "$expected" "$work/stderr" >/dev/null
}

mkdir -p "$stage/bin" "$stage/lib" "$stage/resources/licenses" "$stage/resources/assets"
printf 'app fixture\n' >"$stage/bin/Field"
printf 'launcher fixture\n' >"$stage/run"
printf 'provider fixture\n' >"$stage/lib/libwgpu_native.so"
printf 'license fixture\n' >"$stage/resources/licenses/wgpu.txt"
printf 'asset fixture\n' >"$stage/resources/assets/hello.txt"
cat >"$stage/bundle.json" <<JSON
{
  "name": "Field", "identifier": "org.example.field", "version": "1.2.3",
  "target": "linux-x86_64", "entrypoint": "run", "resources": "resources",
  "providers": {"wgpu": {"file": "lib/libwgpu_native.so", "version": "29.0.1.1", "license": "resources/licenses/wgpu.txt"}},
  "libraries": {}, "files": {
    "bin/Field": "$(sha "$stage/bin/Field")",
    "run": "$(sha "$stage/run")",
    "lib/libwgpu_native.so": "$(sha "$stage/lib/libwgpu_native.so")",
    "resources/licenses/wgpu.txt": "$(sha "$stage/resources/licenses/wgpu.txt")",
    "resources/assets/hello.txt": "$(sha "$stage/resources/assets/hello.txt")"
  }
}
JSON
digest=$(sha "$stage/bundle.json")
"$radish" --help | grep -F 'Offline Radish distribution tools' >/dev/null
"$radish" verify --help | grep -F -- '--sha256' >/dev/null
"$radish" verify "$stage" --sha256 "$digest" | grep -F "bundle.json SHA-256: $digest" >/dev/null
"$radish" verify "$stage" | grep -F 'Verified linux-x86_64: 5 files' >/dev/null
fails 2 'missing required argument' verify
fails 1 'bundle.json SHA-256 mismatch' verify "$stage" --sha256 "$(printf '%064d' 0)"
if [ "$archive_test" = "--archive" ]; then
    "$radish" archive --help | grep -F 'Make a portable archive' >/dev/null
    mkdir "$work/first" "$work/second" "$work/rejected"
    archive_name="Field-1.2.3-linux-x86_64.tar.gz"
    "$radish" archive "$stage" "$work/first" --sha256 "$digest" >"$work/packaged"
    grep -F "Archive SHA-256: $(sha "$work/first/$archive_name")" "$work/packaged" >/dev/null
    "$radish" archive "$stage" "$work/second" >/dev/null
    cmp "$work/first/$archive_name" "$work/second/$archive_name"
    fails 1 'refusing to overwrite' archive "$stage" "$work/first"
    cmp "$work/first/$archive_name" "$work/second/$archive_name"
    fails 1 'outside the stage' archive "$stage" "$stage"
    fails 1 'bundle.json SHA-256 mismatch' archive "$stage" "$work/rejected" --sha256 "$(printf '%064d' 0)"
    test -z "$(ls -A "$work/rejected")"
fi
printf 'extra fixture\n' >"$stage/extra.txt"
fails 1 'unlisted staged file: extra.txt' verify "$stage"
rm "$stage/extra.txt"
ln -s 'run' "$stage/linked"
fails 1 'linked staged entry: linked' verify "$stage"
rm "$stage/linked"
mv "$stage/resources/assets/hello.txt" "$work/copy"
fails 1 'bundle is missing listed files' verify "$stage"
mv "$work/copy" "$stage/resources/assets/hello.txt"
printf 'changed fixture\n' >"$stage/resources/assets/hello.txt"
fails 1 'SHA-256 mismatch: resources/assets/hello.txt' verify "$stage"
if [ "$archive_test" = "--archive" ]; then
    fails 1 'SHA-256 mismatch: resources/assets/hello.txt' archive "$stage" "$work/rejected"
    test -z "$(ls -A "$work/rejected")"
    printf 'Radish installed archive smoke passed.\n'
fi
printf 'Radish installed verifier smoke passed.\n'
