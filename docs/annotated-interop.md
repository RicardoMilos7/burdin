# Export an ordinary Carrot function

Mark the functions you want to expose. These are normal Carrot functions, not C ABI functions:

```carrot
annotation python on fn

struct Report: Serialize, Deserialize {
    total: i64,
    messages: List<String>,
}

#[python]
fn summarize(total: i64, messages: List<String>): Report {
    Report { total, messages }
}
```

Save this as `src/api.ct` in your package. Make the bundled `json` package
available and declare an explicit binary target in `carrot.toml`:

```toml
[[bin]]
name = "interop-python"
path = "src/interop_python/main.ct"
```

Generate and build:

```sh
carrot interop --lang python --module api --source src/api.ct --out src/interop_python
carrot build . --bin interop-python -o ./interop-python
```

Choose the target annotation with `--lang python|javascript|csharp|swift|kotlin`.
Annotations can be declared locally or explicitly imported. A function can
carry more than one target marker. The generator parses, but never executes or
rewrites, your source. The build remains responsible for Carrot's ordinary type
and module checking. To regenerate, remove the generated output directory or
choose a new path; the command won't overwrite it.

The generator writes `main.ct` and `bindings.json`. The latter contains version
1 of the machine-readable contract: target language, Carrot import module,
function names and named parameter types, return type, whether the Carrot
function returns `Result`, and the fields and types of referenced records.
For Swift, C#, and Kotlin, the command also writes a host-language
`CarrotExports` file with normal named methods and typed records. Compile it
alongside the runtime client (`GeneratedCarrotModule.swift`,
`CarrotModule.cs`, or Kotlin `Runner.kt`). Python's `carrot_exports.load`
binds the JSON schema to named Python methods, and JavaScript's
`generate-client.mjs` emits a Node/Bun module with named methods and
TypeScript declarations.

These generated clients use a local executable boundary. They do not expose
arbitrary Carrot objects, callbacks, references, or a zero-copy native ABI.
Libraries that need the latter can still use the separate native shims.

Supported boundary types are `String`, `bool`, `i32`, `f64`, unit, recursive
`List<T>` and `Option<T>`, and concrete public structs declared in the same file
that derive `Serialize` and `Deserialize`. Record fields must be public and
cannot override their serialization names. `i64` is supported for Python,
C#, Swift and Kotlin; the JavaScript target rejects it rather than rounding
large values. Pass large integers as `String` in JavaScript. Integer fields
require plain JSON integer tokens (no decimal point or exponent); float fields
still accept both. This prevents a large integer from being rounded on input. Nested nullable
values that cannot be distinguished on the wire (such as `Option<Option<T>>`)
are not accepted. The standard JSON package rejects nonfinite floats.

### Process contract

Run the binary without a shell, with exactly three arguments:

1. Operation name, as listed in `bindings.json`.
2. Absolute path to a UTF-8 request JSON file.
3. Absolute path to a new response JSON file.

Requests are named JSON objects, e.g.
`{"total":9007199254740993,"messages":["done"]}`. Success writes bare JSON,
e.g. `{"total":9007199254740993,"messages":["done"]}`. A unit result writes
`null`. A `Result<T,E>` publishes the same JSON as `T` on success; an error
exits with status 3 without serializing the error's payload. Invalid input,
unknown operations and transport failures exit with status 2. Callers
must consider any nonzero exit a failed call, discard its result, and use
private per-call directories and a timeout. The runner caps request reads
and published responses at 1 MiB and never overwrites an existing response.
