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

See [the JVM fixture](examples/jvm/) for a reusable binding pattern. Load the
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
