# C# interop
Call a built, trusted local C# program from Carrot, or call a compiled Carrot
shared library from C# with .NET's source-generated P/Invoke. This example
uses .NET 8 and does not install dependencies or require a network.
The two directions have different boundaries: a process and a native C ABI.

## Typed methods in both directions

### Carrot → C#

Compile a small .NET 8 console adapter and explicitly register its callable
methods. Add the checked-in [Dispatcher.cs](https://github.com/RicardoMilos7/carrot/blob/main/packages/csharp/managed/Dispatcher.cs) to your
project; it has no NuGet dependencies.

```csharp
using Carrot.Interop;
using System.Text.Json.Serialization;

return new Dispatcher()
    .Add<RenameArgs, string>("rename", args => args.Name.Trim())
    .Run(args);

record RenameArgs([property: JsonRequired] string Name);
```

Open the built DLL once on the Carrot side and call its named method:

```carrot
use csharp

struct RenameArgs : Serialize {
    name: String,
}

fn rename(dotnet: str, adapter: str, name: String): Result<String> {
    let module = csharp.Module.open(dotnet, adapter)?
    let arguments = RenameArgs { name }
    module.invoke<RenameArgs, String>("rename", &arguments)
}
```

Records, strings, bools, number widths compatible with the matching DTO,
lists, and nullable results use the normal JSON mapping. Keep JSON field
names aligned (the .NET helper uses camelCase); use `JsonPropertyName` to
choose a different .NET field name. Mark required inputs with
`JsonRequired` and validate domain constraints in the method. Throw a
`RemoteFault(code, message)` for a caller-safe domain failure. Carrot
receives `InteropError.Remote` with that code and message; invalid replies,
process failures and timeouts are separate errors. `Module` defaults to a
30-second execution deadline; `set_timeout` changes future calls. Each call
starts a fresh process, so it does not share mutable managed state.

### C# → Carrot

Add [CarrotModule.cs](https://github.com/RicardoMilos7/carrot/blob/main/packages/csharp/managed/CarrotModule.cs) to your project, then give
`CarrotModule` the absolute path to the compiled Carrot export runner. A
request DTO names the method's Carrot arguments; the result type names the
expected output. You do not read or write protocol files:

```csharp
var carrot = new CarrotModule("/absolute/path/to/carrot-exports");
string result = carrot.Invoke<LabelArgs, string>("echo-label", new("hi"));

record LabelArgs(string Text);
```

`CarrotMethodException` reports a nonzero runner status separately from JSON
and OS errors. The test runner includes a handwritten dispatcher solely to
verify the request/response contract without the export generator. The
managed client also works with a generated runner using that contract:
three argv entries (method, absolute request path, absolute response path),
an argument object, and an unwrapped JSON result on success. Use the native
ABI below for in-process calls or opaque long-lived handles.

## Low-level binary adapter: Carrot calls C#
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

## Native ABI: C# calls Carrot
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

The fixture also calls multiple named methods both ways with real records,
strings, integers, bools, arrays, nullable results, and errors. It checks C-layout records, multiple independent native handles,
repeated disposal, access after disposal, GC finalization, null and oversized
buffer handling, empty and 1 MiB process calls, binary bytes including NUL,
argument quoting, malformed responses, exit status, timeout, a successful
follow-up call, and temporary protocol cleanup. Linux x64 is verified; macOS (`.dylib`) and Windows (`.dll`)
still need native runs.
