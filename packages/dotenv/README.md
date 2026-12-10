# `dotenv`

`.env` file reader, process-environment loader, and `Deserialize` integration for Burdin (issue #541).

## Features

- `KEY=value` entries with optional `export` prefix and `#` comments (full-line and inline).
- Single-quoted (`'...'`), double-quoted (`"..."`), and backtick-quoted (`` `...` ``) values, including multiline values.
- Double-quoted escape sequences (`\n`, `\r`, `\t`, `\\`, `\"`, `\$`).
- Variable expansion (`${VAR}`, `$VAR`, `${VAR:-default}`, `${VAR-default}`) in unquoted and double-quoted values, resolving against earlier `.env` entries first and then the process environment.
- Loading into the process environment without overriding variables already set (`load`, `load_file`, `load_str`), plus explicit override variants (`load_file_override`, `load_str_override`).
- Deserialization into Burdin structs via `dotenv.from_str<T>`, `dotenv.from_file<T>`, and `dotenv.from_map<T>`.

## Example

```burdin
use dotenv

struct Config : Deserialize {
    host: String,
    port: u16,
    debug: bool,
}

fn main() {
    let text = "HOST=localhost\nPORT=8080\nDEBUG=true\n"
    let cfg = dotenv.from_str<Config>(text).unwrap()
    println("{cfg.host}:{cfg.port} debug={cfg.debug}")
}
```
