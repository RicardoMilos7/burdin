#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="$(mktemp -d)"
trap 'rm -rf -- "$out"' EXIT
: "${CARROT:=carrot}" "${KOTLINC:=kotlinc}"
: "${JAVA_HOME:?Set JAVA_HOME to a local JDK 21}"
: "${KOTLINX_CORE_JAR:?Set KOTLINX_CORE_JAR to a local kotlinx-serialization-core-jvm JAR}"
: "${KOTLINX_JSON_JAR:?Set KOTLINX_JSON_JAR to a local kotlinx-serialization-json-jvm JAR}"
compiler="$(readlink -f "$(command -v "$KOTLINC")")"
plugin="${KOTLIN_SERIALIZATION_PLUGIN:-$(dirname "$compiler")/../lib/kotlinx-serialization-compiler-plugin.jar}"
cp "$KOTLINX_CORE_JAR" "$out/core.jar"
cp "$KOTLINX_JSON_JAR" "$out/json.jar"
cp="$out/core.jar:$out/json.jar"
"$KOTLINC" -Xplugin="$plugin" -cp "$cp" -include-runtime \
    "$here/src/main/kotlin/demo/TypedWorker.kt" -d "$out/worker.jar"
printf 'Class-Path: core.jar json.jar\n' > "$out/classpath.mf"
"$JAVA_HOME/bin/jar" --update --file "$out/worker.jar" --manifest "$out/classpath.mf"
"$CARROT" run --offline "$here/typed-caller" -- "$JAVA_HOME/bin/java" "$out/worker.jar"

if [[ $# -gt 0 ]]; then
    sources=(
        "$here/../../jvm/src/main/kotlin/carrot/kotlin/Runner.kt"
        "$here/src/main/kotlin/demo/RunnerSmoke.kt"
    )
    if [[ $# -gt 1 ]]; then
        sources+=("$2" "$here/src/main/kotlin/demo/GeneratedSmoke.kt")
    fi
    "$KOTLINC" -Xplugin="$plugin" -cp "$cp" -include-runtime "${sources[@]}" -d "$out/runner-client.jar"
    "$JAVA_HOME/bin/java" -cp "$out/runner-client.jar:$cp" demo.RunnerSmoke "$1"
    if [[ $# -gt 1 ]]; then
        "$JAVA_HOME/bin/java" -cp "$out/runner-client.jar:$cp" demo.GeneratedSmoke "$1"
    fi
fi
