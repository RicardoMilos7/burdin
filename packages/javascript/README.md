# JavaScript interop: Node.js and Bun

Use `javascript.Module` for typed calls into local JavaScript, or
`javascript.LocalModule` for the binary transport.
To go in the other direction, build a Carrot shared library and load the
included [Node-API](https://nodejs.org/api/n-api.html) adapter from either
Node.js or Bun. The two paths are independent.

## Call JavaScript from Carrot

Use regular Carrot values as positional arguments and deserialize the return
value into a Carrot type. For example, a module exporting
`async function greet(name, loud) { return loud ? name.toUpperCase() : name; }`
can be called this way:

```carrot
use javascript.{Arguments, Module}

fn greet(runtime: str, module_path: str, name: String): Result<String> {
    let javascript = Module.new(runtime, module_path)?
    let mut args = Arguments.new()
    args.push(&name)?
    args.push(&true)?
    javascript.call<String>("greet", &args)
}
```

Arguments can have different types. Carrot structs and maps correspond to
JavaScript objects, lists to arrays, and optional values use JSON null.
The bridge awaits promises. It uses JSON internally, but callers never need
to serialize by hand. Numbers use JavaScript's finite double precision; integer
values must be safe JavaScript integers. Use strings for exact larger integers
or see the byte API below. Unsupported return values such as class instances,
cycles, getters, and `undefined` are rejected rather than silently converted.
The bridge accepts at most 64 positional arguments, 64 levels of nesting, and
1 MiB per direction. The caller can distinguish argument, result, type
decoding, missing export, and timeout errors.

### Access raw bytes

```carrot
use javascript.LocalModule

fn transform(runtime: str, module_path: str, input: [u8]): Result<List<u8>> {
    let handler = LocalModule.new(runtime, module_path, "transform")?
    handler.call(input)
}
```

Pass absolute paths to a locally installed Node or Bun executable and to a
trusted ES module. Name the export explicitly. The function receives a byte
array and returns a `Uint8Array` (or a promise for one); for text, decode and
encode UTF-8 at the boundary. Calls are one-shot and synchronous from Carrot,
not a shared JS heap or a sandbox. Each call is capped at 1 MiB in each
direction and cleans up its temporary directory. Missing exports, wrong result
types, oversized data, and module/function failures are distinct errors.
The bridge does not install dependencies or invoke a shell. Trusted modules
still run with normal process permissions and inherited environment, so they
can perform I/O. Calls allow up to 30 seconds for the spawned runtime by
default. Use `call_timeout(input, Duration.from_millis(...))` to change it.
The deadline includes module loading, promise settlement, and process shutdown.
It starts after spawning, and does not limit the time for local file I/O.
On timeout the subprocess library terminates the owned process group/job and
reaps the child; this is not a sandbox or a guarantee about detached processes.
Close timers and other open handles before returning. Standard streams are
discarded, not included in returned bytes or errors.

To run the example from the repository root, set `JS_RUNTIME` to the absolute
path from `command -v node` or `command -v bun`:

```sh
export CARROT_PACKAGES="$PWD/packages"
example=packages/javascript/examples/inbound
carrot run --offline "$example" -- "$JS_RUNTIME" "$PWD/$example/src/fixture.mjs"
```

## Call typed Carrot exports from Node or Bun

Pass the generated JavaScript export schema and the corresponding compiled
Carrot dispatcher to the async client. It exposes one method per annotated
operation, using the Carrot parameter names. For an export
`repeat(text: String, count: i32)`, call it with this shape:

```javascript
import { createBindings } from "./packages/javascript/src/carrot-client.mjs";

const carrot = createBindings("/absolute/path/to/carrot-dispatcher", schema);
const value = await carrot.repeat({ text: "café", count: 2 });
```

To generate a portable Node/Bun client with TypeScript signatures from the
same Carrot schema, run:

```sh
node packages/javascript/src/generate-client.mjs /path/to/schema.json ./generated-carrot
```

Import `connect` from `./generated-carrot/index.mjs` instead of passing the
schema at runtime. `connect("/absolute/path/to/carrot-dispatcher")` returns the
named methods; the companion declarations describe the parameters and return
types derived from the schema, including Carrot records, lists, and options.
The command takes a new directory and can also run under Bun.

The schema identifies operations and their named arguments; the compiled
dispatcher deserializes and validates the Carrot types. The returned value is
ordinary JavaScript JSON data. `CarrotModule.call(name, args)` is available
for code that selects a method at runtime. Both accept the same local trusted
runner, use a fresh subprocess with no shell, and cap JSON traffic at 1 MiB
each way. The default 30-second execution deadline can be overridden with
`{ timeoutMs: ... }`. Do not expose the runner to untrusted callers or use the
deadline as a sandbox. The client terminates the direct process on timeout;
it does not manage processes deliberately spawned by the runner.

Protocol v1 launches the runner with arguments `operation request.json response.json`
(the two paths are absolute and in a new private temporary directory). Requests
are UTF-8 JSON objects; successful calls return bare UTF-8 JSON at the response
path. Nonzero exit codes reject the request and discard any response. The
client raises a `CarrotCallError` with a stable `code` for invalid arguments,
limits, failed execution, invalid output, and timeout.

### Native C ABI / Node-API example

The example uses plain C ABI exports and Node-API v6. The C wrapper checks
argument types and lengths, then passes bytes to Carrot using a runtime-owned
output buffer. It neither keeps an input pointer nor hands a Carrot allocation
to a JavaScript finalizer. A rejected Carrot status becomes
`ERR_CARROT_TRANSFORM`. JavaScript imports the resulting `.node` file with
`require()` or `createRequire()` and calls `transform(Buffer, key)`.

The offline Linux build below takes already installed Node headers
(`NODE_INCLUDE` must contain `node_api.h`), a C compiler, and Carrot. Bun
loads the same addon; it does not need separate headers at runtime.

```sh
example=packages/javascript/examples/native
out=$(mktemp -d)
carrot build --offline "$example" -o "$out/libjs_native_fixture.so"
cc -std=c11 -O2 -Wall -Wextra -Werror -fPIC -shared \
  -I "$NODE_INCLUDE" "$example/addon.c" -L "$out" -ljs_native_fixture \
  -Wl,-rpath,'$ORIGIN' -o "$out/carrot.node"
node "$example/test.cjs" "$out/carrot.node"
bun "$example/test.cjs" "$out/carrot.node"
node "$example/generate-types.mjs" | diff -u "$example/index.d.ts" -
```

`schema.json` declares the small signature subset used to generate TypeScript
types. It does not derive a C ABI or automatically bind arbitrary JS objects.
The native fixture's build recipe is Linux-only; Windows/macOS linking,
worker threads, and packaged npm distribution are not covered by this example.

## Verify both directions offline

From the repository root, point the matrix at the local compiler, headers and
runtimes. Include all runtimes you want verified; each path is tested, not
silently skipped. The script builds both examples in a scratch directory,
runs both directions, generates and exercises the named typed client against a compiled hand-written
protocol fixture, and regenerates and compares the native TypeScript declarations
for every runtime.

```sh
NODE_INCLUDE=/path/to/node/include/node CARROT=/path/to/carrot \
  packages/javascript/test-matrix.sh /path/to/node22 /path/to/node24 /path/to/bun
```

The Linux matrix has passed on Node 22.23.1, Node 24.24.0, and Bun 1.3.8.
It checks exact-limit and oversized payloads, offset views, typed failures,
UTF-8/NUL and binary bytes, timeout of running code and open handles, and
native ownership across repeated calls. It does not substitute for running on
macOS/Windows or with worker threads.
