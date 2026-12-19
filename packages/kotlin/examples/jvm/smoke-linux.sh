#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="$(mktemp -d)"
trap 'rm -rf -- "$out"' EXIT
: "${CARROT:=carrot}" "${KOTLINC:=kotlinc}" "${CC:=cc}"
: "${JAVA_HOME:?Set JAVA_HOME to a local JDK 21}"
java="$JAVA_HOME/bin/java"
headers="${JNI_HEADERS:-$JAVA_HOME/include}"
"$CARROT" test --offline "$here/../.."
"$CARROT" test --offline "$here/native"
mkdir -p "$out/trusted adapters" "$out/call scratch"
workers="$out/trusted adapters"
"$KOTLINC" "$here/src/main/kotlin/demo/Worker.kt" -include-runtime -d "$workers/worker λ.jar"
for mode in "empty success" directory symlink oversized failure slow; do
    cp "$workers/worker λ.jar" "$workers/$mode.jar"
done
"$CARROT" build --offline "$here/caller" -o "$out/kotlin-caller"
# Bogus inherited options would make java fail before invoking Kotlin if forwarded.
TMPDIR="$out/call scratch" JAVA_TOOL_OPTIONS="-XX:nonexistentCarrotSmokeFlag" \
    _JAVA_OPTIONS="-XX:nonexistentCarrotSmokeFlag" JDK_JAVA_OPTIONS="-XX:nonexistentCarrotSmokeFlag" \
    "$out/kotlin-caller" "$java" "$workers/worker λ.jar"
if [[ -n "$(find "$out/call scratch" -mindepth 1 -print -quit)" ]]; then
    echo "Carrot did not clean up transient Kotlin call files" >&2
    exit 1
fi
"$CARROT" build --offline "$here/native" -o "$out/libkotlin_example_core.so"
"$CC" -std=c11 -Wall -Wextra -Werror -fPIC -shared \
    -I"$headers" -I"$headers/linux" -I"$here/native/include" \
    "$here/bridge.c" -L"$out" -Wl,-rpath,'$ORIGIN' -lkotlin_example_core -o "$out/libcarrot_jni.so"
"$KOTLINC" "$here/src/main/kotlin/demo/Native.kt" -include-runtime -d "$out/native.jar"
"$java" -Xcheck:jni -cp "$out/native.jar" demo.NativeSmoke "$out/libcarrot_jni.so"
