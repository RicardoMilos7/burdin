# `ini`

INI configuration file reader, comment- and order-preserving writer, and `Deserialize` integration for Burdin (issue #541).

## Features

- Sections (`[section]`) and global (root) keys before any section.
- Comments starting with `;` or `#` (full-line and inline).
- Single-quoted (`'...'`) and double-quoted (`"..."` with escapes `\n`, `\r`, `\t`, `\\`, `\"`, `\;`, `\#`) values.
- Configurable duplicate-key policy (`DuplicatePolicy.LastWins`, `DuplicatePolicy.FirstWins`, `DuplicatePolicy.Error`).
- Comment- and order-preserving `IniDocument` editing and serialization (`set`, `remove`, `add_comment`, `to_string`, `write_file`).
- Deserialization into Burdin structs via `ini.from_str<T>`, `ini.from_document<T>`, and `ini.from_file<T>`.

## Example

```burdin
use ini

struct Database : Deserialize {
    host: String,
    port: u16,
}

struct Config : Deserialize {
    app: String,
    database: Database,
}

fn main() {
    let text = "app = demo\n[database]\nhost = localhost\nport = 5432\n"
    let cfg = ini.from_str<Config>(text).unwrap()
    println("{cfg.app}: {cfg.database.host}:{cfg.database.port}")
}
```
