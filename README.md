<p align="center">
  <img src="assets/logo.svg" alt="" width="96">
</p>

<h1 align="center">Carrot</h1>

<p align="center">
  <strong>A native systems language with value semantics and compile-time memory safety.</strong>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="https://ricardomilos7.github.io/carrot/">Documentation</a> ·
  <a href="https://ricardomilos7.github.io/carrot/api/">Standard library API</a>
</p>

Ownership and borrowing are checked within each function. Carrot has no garbage collector or
lifetime annotations. The compiler is written in Rust and targets LLVM 21. The language is a
personal experiment in active development.

## Quick start

**Install Carrot** on Linux or macOS.

```sh
curl -fsSL https://raw.githubusercontent.com/RicardoMilos7/carrot/main/install.sh | sh
```

On Windows, use PowerShell.

```powershell
irm https://raw.githubusercontent.com/RicardoMilos7/carrot/main/install.ps1 | iex
```

See the [installation guide](https://ricardomilos7.github.io/carrot/getting-started/installation/) for linker
requirements and installer options. If a release is unavailable, [build from source](#build-from-source).

**Save this as `hello.ct`.**

<!-- check-docs: stdout=hello, world -->
```carrot
fn main() {
    println("hello, world")
}
```
<!-- /check-docs -->

```console
$ carrot run hello.ct
hello, world
```

## Everyday commands

| Command | What it does |
| --- | --- |
| `carrot run hello.ct` | Compile and run a program. |
| `carrot build --release` | Build an optimized executable from the current package. |
| `carrot check` | Check types and ownership without compiling an executable. |
| `carrot test` | Run tests and doc tests. |
| `carrot bench` | Measure benchmarks. |
| `carrot fmt` | Format source files. |

Run `carrot --help` or browse the [CLI reference](https://ricardomilos7.github.io/carrot/reference/cli/) for more commands and options.

## Build from source

Install the [pinned Rust toolchain](rust-toolchain.toml), LLVM 21 with development files, and a C toolchain.
Set `LLVM_SYS_211_PREFIX` to the LLVM installation if Cargo cannot find it.

```console
$ cargo build
$ ./target/debug/carrot --version
```

On Windows, the executable is `target\debug\carrot.exe`. See the [platform support matrix](docs/platform-support.md).

## Explore the project

| Looking for | Start here |
| --- | --- |
| Language design | [Grammar](spec/grammar.md) · [Memory rules](spec/memory-rules.md) · [Roadmap](spec/stage1-subset.md) |
| Libraries and integrations | [Standard library](std/README.md) · [Official packages](packages/README.md) · [Editor setup](editors/README.md) · [Agent skill](skills/carrot/SKILL.md) |
| Working on Carrot | [Contributor architecture](website/src/content/docs/guide/contributor-architecture.md) · [Contributor guide](AGENTS.md) · [Conformance tests](tests/README.md) · [Release policy](docs/releasing.md) |
