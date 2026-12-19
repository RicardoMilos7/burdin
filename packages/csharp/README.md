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

Only run code you trust. This synchronous boundary is not a sandbox and
does not impose a timeout or disk quota on the child. Never pass an arbitrary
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
From the repository root on Linux, put Carrot on PATH and point
`CARROT_PACKAGES` at this checkout's packages. Use a locally installed
.NET 8 SDK. The fixture's `NuGet.Config` disables remote package feeds.

```sh
export CARROT_PACKAGES="$PWD/packages"
DOTNET="$(command -v dotnet)"
OUT="$(mktemp -d)"
dotnet build packages/csharp/examples/managed -o "$OUT/managed" -p:BaseIntermediateOutputPath="$OUT/obj/"
carrot run --offline packages/csharp/examples/carrot-host -- "$DOTNET" "$OUT/managed/Demo.dll"
carrot build --offline packages/csharp/examples/native -o "$OUT/libcarrot_csharp_example.so"
dotnet "$OUT/managed/Demo.dll" "$OUT/libcarrot_csharp_example.so"
```

The native smoke test checks record layout, explicit disposal, GC finalization,
binary bytes including NUL, and typed errors. Linux x64 is verified; macOS
and Windows use their corresponding library suffixes and require native checks.
