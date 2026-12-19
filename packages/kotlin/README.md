# Kotlin / JVM interop

This package lets Carrot call a trusted local Kotlin application; the included
JNI example demonstrates the reverse direction without depending on JVM object
layout or starting an implicit JVM.

## Carrot → Kotlin

From a Carrot project that depends on the `kotlin` package:

```carrot
use std.time.Duration

use kotlin.Module

fn reverse(java: str, jar: str): Result<List<u8>> {
    let adapter = Module.new(java, jar)?
    let payload: [u8; 3] = [0, 255, 17]
    adapter.call_with_timeout(payload[0..3], Duration.from_secs(10))
}
```

Pass absolute paths to a locally installed Java executable and a trusted
executable JAR. The call launches Java directly, without a shell or installer.
The JAR receives two filesystem paths as arguments: an existing request file
and the location to create a response file before returning success. Both hold
raw binary bytes, with a 1 MiB limit in each direction and no base encoding.
Payload bytes do not appear in argv. Each call creates a fresh scratch
directory (mode `0700` on Linux/macOS, inherited access controls on Windows).
Choose a trusted, access-restricted temp location; payloads are written to disk
and normal cleanup is best-effort, not secure erasure. A nonzero exit is a typed
remote failure. `call` waits without a deadline. `call_with_timeout` starts
the deadline after the JVM is spawned, including JVM startup and request
handling. On timeout it terminates the owned process group/job, reaps the
direct child, and returns `CallError.TimedOut`. It does not time path/IO
preparation or response reading, and is not a sandbox or a limit on CPU,
memory, disk, or networking. Don't point it at untrusted JARs.

## Kotlin → Carrot

See [the JVM fixture](https://github.com/RicardoMilos7/carrot/tree/main/packages/kotlin/examples/jvm) for a reusable binding pattern. Load the
locally built adapter at application startup, then let each Kotlin session own
one native handle:

```kotlin
System.load("/absolute/path/to/libcarrot_jni.so")
Session(key = 42).use { session ->
    val translated = session.transform(byteArrayOf(0, 42, -1))
    check(translated.contentEquals(byteArrayOf(42, 0, -43)))
}
```

`Session` implements `AutoCloseable`; always use `use` or call `close`
explicitly. Methods and close synchronize on each session, and close is
idempotent. Separate sessions can run concurrently. The adapter copies Java
arrays, including embedded NUL, and makes one bulk Carrot ABI call per
nonempty request. It returns a fresh byte array, doesn't pin JVM memory or
retain Java references across calls, and doesn't create native threads.
A nonzero Carrot validation status for payloads over 1 MiB maps to Kotlin's
`InvalidPayload`; attempting to call a closed session yields
`IllegalStateException`. The bridge is built against the compiler-generated
C header rather than relying on Kotlin or Carrot object layouts.

With Linux, an installed JDK 21, Kotlin 2.2, a C compiler and Carrot on PATH:

```sh
export JAVA_HOME=/absolute/path/to/jdk
bash packages/kotlin/examples/jvm/smoke-linux.sh
# Optional with a local Gradle installation; this fixture uses no external Gradle plugins:
gradle --offline -p packages/kotlin/examples/jvm smoke
```

`CARROT`, `KOTLINC` and `CC` can select local tools; `JNI_HEADERS` can point to
matching local JNI headers. The smoke executes both real runtimes, checks
missing/malformed/oversized replies, remote status, deadline/cleanup and
JVM-option isolation, then exercises the JNI path under `-Xcheck:jni`,
including bulk bytes, independent sessions, concurrency and close races.
The shell runner verifies Linux; it does not claim macOS, Windows, or Android
packaging. No JVM embedding or Gradle download is included.

## Named, typed operations

Use the typed API for normal app values instead of writing byte serialization at
the call site. A request can be a record, and a response can be a number, string,
list, record, or other type supported by Carrot's JSON serializers:

```carrot
use kotlin.Module
use std.time.Duration

struct Scores : Serialize { values: List<i64> }

fn sum(module: &Module): Result<i64> {
    let request = Scores { values: List<i64>.from([8, 3, 5]) }
    module.invoke_with_timeout<Scores, i64>("sum", &request, Duration.from_secs(10))
}
```

A typed executable JAR receives `<operation> <request-file> <response-file>`.
Read exactly one UTF-8 JSON request, write one UTF-8 JSON result and exit zero;
on application failure exit nonzero without relying on a response file.
Carrot surfaces a nonzero exit as `CallError.Remote { code }`, an invalid
operation name as `InvalidMethod`, an invalid reply as `Protocol`, and an
expired supervised deadline as `TimedOut`. Payloads remain bounded to 1 MiB,
and typed replies to 64 nested JSON containers. The two-path raw-byte JAR
protocol and `call` APIs are unchanged.

For the other direction, the JVM-side [Runner source](https://github.com/RicardoMilos7/carrot/blob/main/packages/kotlin/jvm/src/main/kotlin/carrot/kotlin/Runner.kt)
uses kotlinx.serialization with an explicit, trusted compiled Carrot runner:

```kotlin
@kotlinx.serialization.Serializable
data class AddArgs(val left: Long, val right: Long)

val carrot = carrot.kotlin.Runner(java.nio.file.Path.of("/absolute/path/to/runner"))
val sum: Long = carrot.invoke<AddArgs, Long>("add", AddArgs(20, 22))
```

Generate the executable from annotated Carrot functions; the generator
exposes only the selected names and writes a binding manifest with their argument
and result types:

```carrot
annotation kotlin on fn

#[kotlin]
fn add(left: i64, right: i64): i64 { left + right }
```

Generate `main.ct`, `bindings.json`, and `CarrotExports.kt` with
`carrot interop --lang kotlin --module exports --source src/exports.ct --out generated`
from a package with the annotated functions in `src/exports.ct`. Build the
generated `main.ct` as the application entry point in that package. The
argument object keys in Kotlin's DTO match the annotated Carrot parameter
names. Compile `CarrotExports.kt` together with `Runner.kt` and the Kotlin
serialization plugin to call generated functions directly, with no handwritten
Kotlin argument classes or operation names:

```kotlin
val exports = CarrotExports(carrot)
val sum: Long = exports.add(20, 22)
```

Use the types supported by `carrot interop` for generated exports; the
separate typed JAR entry point supports any matching Carrot/Kotlin JSON DTO.

The JVM client maps nonzero statuses to `CallException.Remote`, rejects
invalid replies, and has a positive, configurable duration in milliseconds;
its deadline terminates the direct Carrot child, not an arbitrary process
tree. Supply matching kotlinx.serialization JSON/core JARs locally (the
fixture was tested with Kotlin 2.2.21 and kotlinx.serialization 1.9.0):

```sh
export KOTLINX_CORE_JAR=/absolute/path/to/kotlinx-serialization-core-jvm.jar
export KOTLINX_JSON_JAR=/absolute/path/to/kotlinx-serialization-json-jvm.jar
bash packages/kotlin/examples/jvm/smoke-typed-linux.sh
# Regenerate an annotation-driven runner and verify both directions:
bash packages/kotlin/examples/jvm/smoke-annotated-linux.sh
```

No dependency downloads happen during either smoke script.
