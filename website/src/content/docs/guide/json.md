---
title: Working with JSON
description: Use the official json package for typed serialization or bounded owned document values with read-only RFC 6901 JSON Pointers.
---

The official `json` package has two layers. The typed helpers `to_string`, `to_string_pretty`, and `from_str` read and
write Carrot types with `Serialize` and `Deserialize`. When a program only inspects a small part of JSON whose shape is
not known at compile time, `json.Document` and `json.Value` parse an owned, bounded value tree instead.

## Typed values

```carrot
use json

struct Server: Serialize, Deserialize {
    host: String
    port: u16
}

fn main() {
    let server = Server { host: "example.test".to_string(), port: 8080 }
    let text = json.to_string(&server).unwrap()
    let back = json.from_str<Server>(text.as_str()).unwrap()
    assert_eq(back.port, 8080)
}
```

## Document values

`json.parse_document` (or `json.Document.parse`) reads one complete JSON document. `Value` has six shapes: `Null`,
`Bool`, `Number`, `String`, `Array(List<Value>)`, and `Object(List<(String, Value)>)`. Object members keep their source
order, and duplicate member names are rejected with their line and column.

```carrot
use json

fn main() {
    let doc = json.Document.parse(r#"{"servers": [{"host": "a", "port": 8080}], "note": null}"#).unwrap()
    let port = doc.pointer("/servers/0/port").unwrap().unwrap()
    assert_eq(port.as_number().unwrap().as_i64(), Option.Some(8080))
    assert(doc.pointer("/servers/1").unwrap().is_none())
    assert(doc.pointer("/note").unwrap().unwrap().is_null())
}
```

`Document.parse` uses `Limits.default()`: 4 MiB of input bytes, nesting depth 100 (the root container is depth 1), and
100000 value nodes (scalars and containers, root included). `Limits.new` and `Document.parse_with_limits` set custom
bounds; exceeding a bound is a `DeError`, and the depth bound also bounds parser recursion.

```carrot
use json

fn main() {
    let limits = json.Limits.new(1024, 16, 1000)
    let doc = json.parse_document_with_limits("[1, 2]", limits).unwrap()
    assert_eq(doc.pointer("/1").unwrap().unwrap().as_number().unwrap().as_i64(), Option.Some(2))
}
```

A number keeps its exact JSON text in `Number.text`, so parsing never coerces every number to `f64`: `1`, `1.0`,
`1e0`, `-0`, and integers wider than 64 bits stay distinct and lossless. `Number.as_i64` and `Number.as_u64` accept
only plain integer tokens that fit (unsigned rejects a leading `-`); `Number.as_f64` returns a finite double or `None`.

## JSON Pointer

`Document.pointer` and `Value.pointer` evaluate a read-only RFC 6901 pointer. The empty pointer `""` is the root. A
non-empty pointer starts with `/`; `/` addresses the empty key and `//` addresses two empty keys. In a token `~1`
becomes `/` and `~0` becomes `~` in one pass (`~01` is `~1`); any other `~` escape is `PointerError.InvalidEscape`.
Array tokens are `0` or a non-zero digit followed by digits — leading zeros (`01`), signs, and non-digits are
`PointerError.InvalidIndex`. `-` and out-of-range indices are missing.

Resolution returns `Result<Option<Value>, PointerError>`, which distinguishes a missing path (`Ok(None)`) from a path
whose value is JSON `null` (`Ok(Some(Value.Null))`). Document values are read-only: mutation and RFC 6902 JSON Patch are
separate.

```carrot
use json

fn main() {
    let doc = json.Document.parse(r#"{"a/b": {"~": 1}, "null": null}"#).unwrap()
    assert_eq(doc.pointer("/a~1b/~0").unwrap().unwrap().as_number().unwrap().as_i64(), Option.Some(1))
    assert_eq(doc.pointer("/null").unwrap(), Option.Some(json.Value.Null))
    assert_eq(doc.pointer("/missing").unwrap(), Option.None)
    assert(doc.pointer("/~2").is_err())
}
```
