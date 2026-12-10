# `config`

Declarative layered configuration loading for Burdin (issue #542).

Merges configuration from defaults, files (TOML, JSON, YAML, INI, `.env`), environment variables, and CLI flags into typed structs via `derive Config, Deserialize`.

## Features

- **Declarative derive**: `#[Config(...)]` and `#[Field(...)]` annotations on structs, composed automatically across nested `Config` structs.
- **Full `std.serialize` interop**: works with `#[rename("...")]`, `#[rename_deserialize("...")]`, `#[deny_unknown_fields]`, `#[default]`, and other `std.serialize` annotations.
- **Defined precedence**: defaults < files (in order added) < environment variables < CLI flags.
- **Merge rules**: nested tables deep-merge key-by-key; lists replace by default (`ListMerge.Replace`) or append (`ListMerge.Append`, configurable globally or per field via `#[Field(list_merge: "append")]`).
- **Environment mapping**: configurable `env_prefix` and `env_separator` (e.g. `APP_SERVER__PORT` -> `server.port`), plus per-field `#[Field(env: "CUSTOM_VAR")]`.
- **Provenance errors**: every `ConfigError` reports the dotted field path, source kind, file path, and 1-based line number of the bad value.
- **Reloading**: `ConfigWatcher<T>` (`MyConfig.watch()` or `loader.watch()`) tracks file changes via `poll()` and `reload()`, preserving the last valid configuration if a reload fails.

## Example

```burdin
use config.{Config, Field}
use std.serialize.rename

struct ServerConfig : Config, Deserialize, Clone {
    #[Field(default: "127.0.0.1", flag: "host")]
    host: String

    #[rename("listen_port")]
    #[Field(default: "8080", flag: "port", short: 'p')]
    port: u16

    #[Field(default: "4", env: "WORKERS")]
    workers: u32
}

#[Config(
    file: "config.toml",
    optional_file: "config.local.yaml",
    env_prefix: "APP",
    env_separator: "__",
)]
struct AppConfig : Config, Deserialize, Clone {
    #[Field(default: "my-app")]
    name: String

    #[Field(default: "false", flag: "debug", short: 'd')]
    debug: bool

    #[Field(default: "[]", list_merge: "append")]
    tags: List<String>

    server: ServerConfig
}

fn main() {
    let cfg = AppConfig.load().unwrap()
    println("{cfg.name} listening on {cfg.server.host}:{cfg.server.port}")
}
```
