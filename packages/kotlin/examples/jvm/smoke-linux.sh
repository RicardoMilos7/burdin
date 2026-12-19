#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="$(mktemp -d)"
trap 'rm -rf -- "$out"' EXIT
: "${CARROT:=carrot}" "${KOTLINC:=kotlinc}" "${CC:=cc}"
: "${JAVA_HOME:?Set JAVA_HOME to a local JDK 21}"
java="$JAVA_HOME/bin/java"
headers="${JNI_HEADERS:-$JAVA_HOME/include}"
"$KOTLINC" "$here/src/main/kotlin/demo/Worker.kt" -include-runtime -d "$out/worker.jar"
"$CARROT" run --offline "$here/caller" -- "$java" "$out/worker.jar"
"$CARROT" build --offline "$here/native" -o "$out/libkotlin_example_core.so"
"$CC" -std=c11 -Wall -Wextra -Werror -fPIC -shared \
    -I"$headers" -I"$headers/linux" -I"$here/native/include" \
    "$here/bridge.c" -L"$out" -Wl,-rpath,'$ORIGIN' -lkotlin_example_core -o "$out/libcarrot_jni.so"
"$KOTLINC" "$here/src/main/kotlin/demo/Native.kt" -include-runtime -d "$out/native.jar"
"$java" -Xcheck:jni -cp "$out/native.jar" demo.NativeSmoke "$out/libcarrot_jni.so"
