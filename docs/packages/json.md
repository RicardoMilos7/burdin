# json

JSON reading and writing on the serialization framework (issue #255; `spec/serialization.md`).

Version `0.1.0`. Use it with `use json`; it is an official package, so `carrot.toml` needs no entry for it. The package's own guide is [`packages/json/README.md`](../../packages/json/README.md).

## Requirements

Nothing beyond the compiler.

## Worked example

Writes a struct as pretty JSON and reads it back.

```carrot
use json

struct Server: Serialize, Deserialize {
    host: String
    port: u16
    tags: List<String>
}

fn main() {
    let mut tags = List<String>.new()
    tags.push("primary".to_string())
    let server = Server { host: "example.test".to_string(), port: 8080, tags: tags }
    let text = json.to_string_pretty(server).unwrap()
    println(text)
    let back = json.from_str<Server>(text.as_str()).unwrap()
    assert_eq(back.port, 8080)
    assert_eq(back.tags.len(), 1)
}
```

Save it as `main.ct` and run it with `carrot run main.ct`, or copy the body into a package that declares `use json`. Every example in the package's doc comments is also compiled and run by `carrot test --doc`.

## Surface

Every public item and public method, in source order. Names are shown as `carrot doc` shows them: an item is `module.Name`, and a package whose root re-exports it (`use json.{Document, Value}`) also reaches it from the root. Each row's summary is the first sentence of the item's doc comment; the full text and the examples are on the generated site.

| Item | Signature | Summary |
| --- | --- | --- |
| `document.Limits` | `struct Limits : Copy, Clone, Eq, Debug` | Resource limits for parsing a JSON document. |
| `document.Limits.default` | `fn default(): Limits` | The default limits: 4 MiB of input, nesting depth 100, and 100000 nodes. |
| `document.Limits.new` | `fn new(max_bytes: usize, max_depth: usize, max_nodes: usize): Limits` | Custom limits. |
| `document.Number` | `struct Number : Clone, Eq, Debug` | A JSON number, kept as its exact source lexeme so document parsing never coerces every number to `f64`. |
| `document.Number.text` | `fn text(&self): str` | The number as it appeared in the JSON text. |
| `document.Number.as_i64` | `fn as_i64(&self): Option<i64>` | The number as an `i64`, when it is a plain integer token (no fraction or exponent) that fits. |
| `document.Number.as_u64` | `fn as_u64(&self): Option<u64>` | The number as a `u64`, when it is a non-negative plain integer token that fits. |
| `document.Number.as_f64` | `fn as_f64(&self): Option<f64>` | The number as a finite `f64`, or `None` when it does not fit a finite double. |
| `document.ValueKind` | `enum ValueKind : Copy, Clone, Eq, Debug` | The kind of a JSON document value. |
| `document.Value` | `enum Value : Clone, Eq, Debug` | One owned JSON document value. |
| `document.Value.kind` | `fn kind(&self): ValueKind` | The kind of this value. |
| `document.Value.is_null` | `fn is_null(&self): bool` | Whether this value is JSON `null`. |
| `document.Value.as_bool` | `fn as_bool(&self): Option<bool>` | The boolean, or `None` for any other kind. |
| `document.Value.as_str` | `fn as_str(&self): Option<str>` | A `str` view of the string, or `None` for any other kind. |
| `document.Value.as_number` | `fn as_number(&self): Option<Number>` | The number, or `None` for any other kind. |
| `document.Value.as_array` | `fn as_array(&self): Option<List<Value>>` | The array elements, or `None` for any other kind. |
| `document.Value.as_object` | `fn as_object(&self): Option<List<(String, Value)>>` | The object members in source order, or `None` for any other kind. |
| `document.Value.get` | `fn get(&self, key: str): Option<Value>` | The member named `key` of an object, or `None` when this is not an object or the key is missing. |
| `document.Value.pointer` | `fn pointer(&self, pointer: str): Result<Option<Value>, PointerError>` | Resolves an RFC 6901 JSON Pointer from this value. |
| `document.Document` | `struct Document : Clone, Eq, Debug` | An owned JSON document: one root value parsed with the document limits and duplicate-key policy. |
| `document.Document.parse` | `fn parse(text: str): Result<Document, DeError>` | Parses one JSON document with the default `Limits`. |
| `document.Document.parse_with_limits` | `fn parse_with_limits(text: str, limits: Limits): Result<Document, DeError>` | Parses one JSON document with custom `Limits`. |
| `document.Document.root` | `fn root(&self): &Value` | The document's root value. |
| `document.Document.pointer` | `fn pointer(&self, pointer: str): Result<Option<Value>, PointerError>` | Resolves an RFC 6901 JSON Pointer from the root. |
| `document.parse_document` | `fn parse_document(text: str): Result<Document, DeError>` | Parses one JSON document with the default `Limits`. |
| `document.parse_document_with_limits` | `fn parse_document_with_limits(text: str, limits: Limits): Result<Document, DeError>` | Parses one JSON document with custom `Limits`. |
| `document.PointerError` | `error enum PointerError : Clone, Eq, Debug` | An error from parsing or evaluating an RFC 6901 JSON Pointer. |
| `document.pointer_tokens` | `fn pointer_tokens(pointer: str): Result<List<String>, PointerError>` | Splits an RFC 6901 JSON Pointer into its unescaped reference tokens. |
| `json.Writer` | `struct Writer` | The JSON writer. |
| `json.Writer.new` | `fn new(): Writer` | A compact writer. |
| `json.Writer.new_pretty` | `fn new_pretty(): Writer` | A writer with two-space indentation. |
| `json.Writer.finish` | `fn finish(self): String` | The text written so far, ending the writer. |
| `json.Parser` | `struct Parser` | The JSON reader: a copy of the input and the byte offset of the next unread byte. |
| `json.Parser.new` | `fn new(text: str): Parser` | A reader over `text`. |
| `json.Parser.end` | `fn end(&mut self): Result<(), DeError>` | Checks that no non-whitespace text is left. |
| `json.to_string` | `fn to_string<T: Serialize>(value: &T): Result<String, DeError>` | Writes `value` as compact JSON. |
| `json.to_string_pretty` | `fn to_string_pretty<T: Serialize>(value: &T): Result<String, DeError>` | Writes `value` as JSON with two-space indentation and a final newline. |
| `json.from_str` | `fn from_str<T: Deserialize>(text: str): Result<T, DeError>` | Reads a value of type `T` from `text`. |
| `json.to_string_par` | `fn to_string_par<T: Serialize + Sync>(values: &List<T>): Result<List<String>, DeError>` | Writes each value in `values` as compact JSON in parallel, preserving order. |
| `json.to_string_pretty_par` | `fn to_string_pretty_par<T: Serialize + Sync>(values: &List<T>): Result<List<String>, DeError>` | Writes each value in `values` as pretty JSON in parallel, preserving order. |
| `json.from_str_par` | `fn from_str_par<T: Deserialize + Send>(inputs: &List<String>): Result<List<T>, DeError>` | Reads each JSON text in `inputs` into `T` in parallel, preserving order. |
| `json.to_ndjson_par` | `fn to_ndjson_par<T: Serialize + Sync>(values: &List<T>): Result<String, DeError>` | Encodes `values` in parallel as newline-delimited JSON (NDJSON), preserving order. |
| `json.from_ndjson_par` | `fn from_ndjson_par<T: Deserialize + Send>(text: str): Result<List<T>, DeError>` | Decodes newline-delimited JSON (NDJSON) in parallel, skipping blank lines, preserving order, and reporting the first error in input order. |
