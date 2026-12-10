# Official packages

The official packages ship with the compiler. A program reaches one with `use <name>`, and no `burdin.toml` entry is needed. A build records each official package in `burdin.lock` with `source = "official"` and a `checksum` of its files (`spec/packages.md`).
