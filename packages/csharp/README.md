# C# interop
Call a built, trusted local C# program from Carrot, or call a compiled Carrot
shared library from C# with .NET's source-generated P/Invoke. This example
uses .NET 8 and does not install dependencies or require a network.
The two directions have different boundaries: a process and a native C ABI.

## Carrot calls C#
In your package, write `use csharp`. Call
`csharp.call(dotnet, assembly, operation, input)` with absolute paths to the
`dotnet` executable and the built console adapter. The return value is
`Result<List<u8>>`. For example:

```carrot
use csharp

fn main(): Result<()> {
    let payload = List<u8>.from([1, 0, 255])
    let output = csharp.call(
        "/absolute/path/to/dotnet",
        "/absolute/path/to/Demo.dll",
        "reverse",
        payload.as_slice(),
    )?
    assert_eq(output, List<u8>.from([255, 0, 1]))
    Result.Ok(())
}
```

The adapter receives exactly three arguments: operation, request-file path,
response-file path. Implement an explicit operation dispatcher. Read the
request bytes and write response bytes to the supplied path; exit 0 on success
or return a nonzero application status. NUL and non-UTF-8 bytes survive
unchanged. There is no shell, implicit code generation, package installation,
or host probing. Inputs and returned payloads are capped at 1 MiB. The
temporary files are cleaned up when the call returns. OS errors propagate as
errors; adapter exit status is available in `InteropError.Failed`.
A successful adapter that produces no response file (or a directory in its
place) returns `InteropError.InvalidResponse`; a zero-byte file is valid.
An oversized input or response returns `InteropError.TooLarge`.

Use `csharp.call_with_timeout(dotnet, assembly, operation, input, timeout)`
with a `std.time.Duration` (for example `Duration.from_secs(10)`) for an
execution deadline. The subprocess package terminates and reaps the owned
child on timeout and this API returns `InteropError.TimedOut`. The timer
covers waiting for the launched adapter, not temp-file I/O or startup before
launch. Plain `call` has no deadline. The adapter's stdout is discarded and
stderr remains available for diagnostics. A typed protocol can be built on
top: define your operation names, serialize the request/response explicitly,
and reserve the exit code for failures to produce a response.

Only run code you trust. This synchronous boundary is not a sandbox and
does not impose a disk quota on the child. Never pass an arbitrary
assembly chosen by untrusted inputs. Build third-party source as an explicit
step before selecting its output DLL.

## C# calls Carrot
Build a Carrot package with `[lib] kind = "shared"` and C ABI exports. Declare
each exported signature with `LibraryImport`, keeping managed and native
layouts explicit. The sample uses:

- `StructLayout(LayoutKind.Sequential)` for a record of two signed 32-bit
  values. This matches the Carrot C-layout record; no CLR object crosses.
- `SafeHandle` for an opaque native allocation. Calls take the handle type,
  and `ReleaseHandle` calls Carrot's own free function. Neither the CLR nor
  the system allocator frees Carrot-owned bytes.
- A pointer and explicit length for binary data. Managed arrays are pinned
  only for the call. The native code neither aliases nor retains them.
  A typed status reports invalid arguments; no exceptions cross the ABI.

## Run both directions
Run the checked-in offline fixture with Carrot and a .NET 8 SDK on PATH
(or set `CARROT` and `DOTNET` to absolute executable paths):

```sh
sh packages/csharp/examples/check.sh
```

The shell runner selects the platform library filename on Linux or macOS,
builds in a disposable output directory, and runs real calls in both
directions. The fixture's `NuGet.Config` disables remote package feeds.

The equivalent manual commands for Linux, useful when adapting the test to
another OS, are:

```sh
export CARROT_PACKAGES="$PWD/packages"
DOTNET="$(command -v dotnet)"
OUT="$(mktemp -d)"
dotnet build packages/csharp/examples/managed -o "$OUT/managed" -p:BaseIntermediateOutputPath="$OUT/obj/"
carrot run --offline packages/csharp/examples/carrot-host -- "$DOTNET" "$OUT/managed/Demo.dll"
carrot build --offline packages/csharp/examples/native -o "$OUT/libcarrot_csharp_example.so"
dotnet "$OUT/managed/Demo.dll" "$OUT/libcarrot_csharp_example.so"
```

The fixture checks C-layout records, multiple independent native handles,
repeated disposal, access after disposal, GC finalization, null and oversized
buffer handling, empty and 1 MiB process calls, binary bytes including NUL,
argument quoting, malformed responses, exit status, timeout, a successful
follow-up call, and temporary protocol cleanup. Linux x64 is verified; macOS (`.dylib`) and Windows (`.dll`)
still need native runs.
