---
title: Packages and modules
description: How a package is laid out, how files become modules, use and re-exports, priv, and dependencies.
---

A *package* is a folder with a `carrot.toml` manifest. A package is what `carrot build`, `run`, and `test` operate on,
and what other packages depend on. A *module* is a file inside a package. This chapter covers how they fit together.

## Package layout

```text
greeter/
  carrot.toml        the manifest: name, version, dependencies
  src/
    main.ct          the program's entry point (a binary package)
    util.ct          a module, reached as `util`
    shapes/
      square.ct      a module, reached as `shapes.square`
```

A package with a `src/main.ct` builds a program. A library package has `src/lib.ct` instead, and no `main`. Create either
kind with `carrot new <name>` or `carrot new <name> --lib`.

Each `.ct` file is a module. Its path, from `src/`, is its name: `src/shapes/square.ct` is `shapes.square`.

## use

A `use` line brings names into scope. Its forms:

```carrot fragment
use util                          // the module; call its items as util.name(...)
use util.{helper, Config}         // specific items, used directly
use shapes.square as sq           // the module under another name
use shapes.square.{area}          // a function from a module below another
```

The file `main.ct` below uses a module in the same package, and a function from another module in it:

```carrot
// src/util.ct
fn helper(n: i32): i32 {
    n * 2
}
```

```carrot fragment
// src/main.ct
use util.{helper}

fn main() {
    println("{helper(21)}")
}
```

Items are public to the rest of the package by default. Every file in a package can see every other file's items, so a
package can be split across files freely.

## priv

`priv` marks an item as private to its package. Other packages cannot name it, and the package's own files still can:

```carrot
priv fn secret(): i32 {
    41
}

fn answer(): i32 {
    secret() + 1
}
```

A `priv` item is also a way to keep an implementation detail out of a package's public surface. It does not guard
invariants between files of the same package; it only hides items from other packages.

## Dependencies

A package uses another by naming it in `[dependencies]`. A path dependency names a folder:

```toml
[package]
name = "app"
version = "0.1.0"

[dependencies]
geo = { path = "../geo" }
```

Shorthand works too: `geo = "../geo"`. The dependency's root module is reached by its name, so the program writes
`use geo.{area}` or `geo.area(...)`.

Carrot has no `pub`: every item is public unless it is marked `priv`, and every module of a library is reachable by its
path (`use geo.shapes.square.{Square}`). A `use` in the library's root module re-exports what it imports, so the program
can name it through the root:

```carrot fragment
// geo/src/lib.ct
use shapes.square.{Square, area}
```

```carrot fragment
// app/src/main.ct
use geo.{Square, area}

fn main() {
    let s = Square { side: 4 }
    println("area {area(&s)}")
}
```

Re-exporting keeps the library's internal layout free to change: programs that import through the root do not see
it move. An import the root needs only for itself is `priv use`, which is not re-exported.

## Official packages

The compiler ships with several official packages: `json`, `toml`, `csv`, `yaml`, `xml`, `http`, `tls`, `regex`,
`crypto`, `math`, [`simd`](/guide/simd/) (portable numeric vectors and masks), [`dns`](/guide/dns/) (DNS resolving, DNS over TLS and HTTPS, caching, and Happy Eyeballs), `compress` (gzip, zlib, zstd, LZ4, Snappy, Brotli, xz, bzip2), `archive` (ZIP, tar, and
RAR), and the database drivers `sqlite`, `postgres`, `mysql`, `mssql`, `redis`, and `mongodb` on the common `db`
interface (see the [databases example](/examples/databases/)). You do not declare them in `carrot.toml`. A `use` line loads one:

```carrot
use json

struct Server: Serialize, Deserialize {
    host: String
    port: u16
}

fn main() {
    let server = Server { host: "example.test".to_string(), port: 8080 }
    let text = json.to_string_pretty(&server).unwrap()
    println(text)
}
```

The compiler reads each `use` in your files and loads only the official packages they name. A package you never import
is not built, checked, or pinned in `carrot.lock`. Writing `json = true` in `carrot.toml`, or running `carrot add json`,
is an error that points you to `use json`. The [packages reference](https://github.com/RicardoMilos7/carrot/blob/main/spec/packages.md)
describes how the compiler finds official packages and how `carrot.lock` pins them.

## Git dependencies and reproducible builds

Add a package from a Git repository with `carrot add`. Choose a branch, tag, or commit when needed:

```console
$ carrot add colors --git https://example.com/colors.git --tag v1
$ carrot add colors --git https://example.com/colors.git --branch stable
$ carrot add colors --git https://example.com/colors.git --rev 4f6c0a7
$ carrot add alpha --git https://example.com/mono.git --tag v1 --subdir packages/alpha
```

The command records the URL, selected reference, and optional `subdir` in `carrot.toml`, resolves a commit, and writes that commit and a
SHA-256 checksum to `carrot.lock`. Commit the lockfile with the manifest. The checksum covers the package's source
files, not its own top-level `carrot.lock`, the `.git` directory, or `target/`, so refreshing a package's lockfile
does not change the checksum other lockfiles record for it. A normal build keeps the lockfile current;
`--locked` makes a stale or missing lockfile an error without changing it. `carrot test` uses the same pins for its
ordinary tests and its doc tests, and honors `--locked`, `--offline`, and `--frozen` for both. Git dependency tables may also include a
SemVer `version` requirement to check that the package's declared version is compatible:

```toml
[dependencies]
colors = { git = "https://example.com/colors.git", tag = "v1", version = "^1.0" }
alpha = { git = "https://example.com/mono.git", tag = "v1", subdir = "packages/alpha" }
beta = { git = "https://example.com/mono.git", tag = "v1", subdir = "packages/beta" }
```

Use `subdir` to depend on independently named packages inside one monorepo at the same pinned commit; omit `subdir`
for a package at the repository root. `subdir` must be a relative path inside the repository (no leading `/`, no drive
prefix, no `..`, and not `.`). Both `carrot.lock` and `carrot vendor` preserve the chosen directory for locked and
offline builds.

To prepare an air-gapped build, run `carrot vendor` from the package or workspace root. It copies pinned Git
dependencies into `vendor/`; then build with `--offline`. For a workspace, the lockfile and `vendor/` belong beside
the workspace root manifest, and `-p <name>` selects a member:

```console
$ carrot vendor .
$ carrot run . -p app --locked --offline
```

Path dependencies are already local and are not copied by `carrot vendor`.

The editor helps with them. Typing the start of a package's name offers it (`htt` offers `http`). Accepting a completion
from a package that the file does not load adds its `use` line for you: `http.Cli` accepting `Client` adds `use http`,
and a bare `Client` accepting `http.Client` inserts `Client` and adds `use http.Client`. Writing `http.Client` without that `use` gets a quick fix titled "import http" that
adds it, and a bare `Client` gets "import http.Client", which adds `use http.Client`.

## Libraries

A library package has `src/lib.ct` and no `src/main.ct`. By default it has no build output: other Carrot packages
compile its source into their own programs. To build an artifact that programs in other languages can link, set the
`[lib]` table in `carrot.toml`:

```toml
[lib]
kind = "static"             # "source" (the default), "static", or "shared"
c-header = "include/greet.h" # optional: a C header of the exported functions
```

- `static` writes an archive: `libNAME.a` on Linux and macOS, `NAME.lib` on Windows.
- `shared` writes a shared library: `libNAME.so` on Linux, `libNAME.dylib` on macOS, and `NAME.dll` with `NAME.lib` on
  Windows.
- The exports are the `extern "C" fn` items that are not `priv`. A `priv` function has no C symbol.
- `carrot build` writes the artifact and, with `c-header`, the header. `carrot run` refuses a library, since it has
  nothing to run.
- A static or shared library must not have a `src/main.ct`. An invalid `[lib]` table is error E0265.

A C program links the artifact like any other library. For a static library on Linux, add `-lm`. The
[library specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/library.md) lists every rule.

## Features

A package can declare optional capabilities in `[features]` and mark dependencies as `optional = true`:

```toml
[dependencies]
greet = { path = "../greet", default-features = false, features = ["loud"] }
extra = { path = "../extra", optional = true }

[features]
default = ["fast"]
fast = ["dep:extra"]
slow = ["greet/polite"]
```

- `default` is enabled unless the caller or `--no-default-features` turns it off.
- Each item in a feature list enables another feature of this package, an optional dependency (`"dep:extra"` or `"extra"`),
  or a feature on a dependency (`"greet/polite"`, which also enables `greet` if it is optional).
- Features unify across the dependency graph: each package is built once with the union of every feature requested for it.

For any package with `[features]` or an optional dependency, the compiler generates an in-memory `features` module with
one `bool` constant per declared feature and per optional dependency. Code imports those constants and branches on them
with a compile-time `if` (see [compile-time evaluation](/guide/const-evaluation/#an-if-with-a-compile-time-condition)):

```carrot fragment
use features.{fast, extra}

fn main() {
    if fast {
        println("fast mode")
    }
    if extra {
        println("extra enabled")
    }
}
```

Because `features` is generated for those packages, a source file named `src/features.ct` is an error in them. Select
features on the command line with `--features <list>`, `--no-default-features`, and `--all-features`. The
[packages specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/packages.md) has the exact rules.

## Target-specific dependencies and libraries

A target table applies only on one host platform. The platform is a plain name — `windows`, `linux`, `macos`, or
`unix` (Linux and macOS) — followed by the table kind: `dependencies`, `dev-dependencies`, or `link`. For example a
package can link `advapi32` on Windows and `dl` on Unix:

```toml
[target.windows.link]
libs = ["advapi32"]

[target.unix.link]
libs = ["dl"]

[target.unix.dependencies]
helper = { path = "../helper" }
```

A dependency whose platform does not match the host is not loaded. Target tables are additive: `[link]` libraries
and the matching `[target.<platform>.link]` libraries are all passed to the linker, in file order without duplicates.
Quoted `[target.'cfg(...)'.link]`-style tables are rejected with the plain header to write instead. The
[packages specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/packages.md) has the exact rules.

## Version requirements

A `path` or `git` dependency may declare a SemVer 2.0.0 `version` requirement using caret (`^1.2.0` or bare `1.2.0`),
tilde (`~1.2.0`), wildcard (`1.*`), exact (`=1.2.3`), or comparison comparators (`>=1.2.0, <2.0.0`). Commas are
logical AND inside one alternative, and `||` separates alternatives (logical OR), so `^1.2.0 || ~2.4` accepts either
line:

```toml
[dependencies]
util = { path = "../util", version = "^1.2.0 || ~2.4" }
```

During dependency resolution, every requirement on a package is unified and checked against the resolved package's
`[package] version`. When multiple versions are available, the backtracking solver uses minimal-version selection and
source precedence (`path > git > official > registry`), and reports all conflicting dependents and requirements if no
version matches.

The `semver` official package exposes the same parser and matcher to Carrot code, so a program can read a version or
test a requirement with the meaning the build tool uses:

```carrot
use semver.{Version, VersionReq}

fn main() {
    let version = Version.parse("1.4.2+build.7").unwrap()
    let req = VersionReq.parse("^1.2.3 || ~1.4").unwrap()
    assert(req.matches(&version))
    assert(!req.matches(&Version.parse("2.0.0").unwrap()))
}
```

## Checking a package

`carrot check` type-checks a package without building it, and `carrot build` builds it. Commands accept a package
directory or a single `.ct` file. In a directory that holds several packages (a *workspace*), `-p <name>` selects one.
The [workspaces specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/workspaces.md) covers that case.

## Source replacement, updating, and registries

- **Source replacement and offline builds**: configure `[source.<name>]` with `replace-with` in `.carrot/config.toml` (or `<CARROT_HOME>/config.toml`, or `CARROT_CONFIG`) to redirect git URLs or registries to a local mirror or a vendored `directory = "vendor"`. Combine with `carrot vendor` and `--offline` for air-gapped builds.
- **Inspecting and updating**: run `carrot update [-p <name>] [--dry-run]` to re-resolve dependencies in `carrot.lock`, `carrot tree` to visualize the dependency graph, and `carrot metadata` to emit machine-readable JSON for editors and tooling.
- **Publishing and searching**: store credentials outside your repository with `carrot login <token>` (or set `CARROT_REGISTRY_TOKEN` in CI), then use `carrot publish`, `carrot yank <name>@<version> [--undo]`, and `carrot search <query>`.

For a local registry, `carrot owner add <package> <account>` and `carrot owner remove <package> <account>` update its
owner list; both require registry credentials. `carrot owner list <package>` prints the current list. Use
`carrot info <package>` to inspect the latest non-yanked version, and `carrot logout [--registry <name>]` to clear
saved credentials. These commands accept `--registry <dir>` where applicable. Installed tools can be removed with
`carrot uninstall <package> [--root <dir>]`, which removes only binaries recorded by `carrot install`.

```console
$ carrot owner add colors alice --registry ./registry --token "$CARROT_REGISTRY_TOKEN"
$ carrot owner list colors --registry ./registry
$ carrot info colors --registry ./registry
$ carrot logout
$ carrot uninstall colors
```

## Managing dependencies

`carrot add` edits `carrot.toml` and `carrot.lock` together, preserving every other line and comment:

```console
$ carrot add geo --path ../geo
$ carrot add testkit --path ../testkit --dev
$ carrot add colors --git https://example.com/colors.git --tag v1 --version "^1.0" --features loud
$ carrot remove geo
```

`--dev` declares in `[dev-dependencies]`; `--optional`, `--version`, `--features`, and `--no-default-features`
write the same keys by hand. There is no `--build` table: a package's `build.ct` uses its normal
`[dependencies]`. A failed `add` or `remove` changes neither file. Typos are answered with the closest name:
removing `geoo` suggests `geo`, and a misspelled manifest key such as `versoin` suggests `version`.

```toml
[patch]
geo = { path = "../geo-fork" }
```

A `[patch]` table in the entry package (or its workspace root) replaces a dependency with a fork or a local
checkout wherever the graph reaches it. The lockfile records the override (`source = "patch"`), and an entry
nothing reaches warns at sync time instead of being silently kept.

## The manifest and the lockfile

`carrot.toml` has a fixed schema: an unknown section or key is an error at its line, naming the closest known
name. `[package]` carries `name`, `version`, `edition`, `license`, `authors`, `description`, `repository`,
`homepage`, `readme`, `keywords`, `categories`, `include`, and `exclude`. Arrays and inline tables may span
lines.

`carrot.lock` (format version 1) is deterministic: packages sorted by name, so two lockfiles of one graph are
the same text. Commit it for applications and workspaces. A build rewrites a stale lockfile;
`--locked` refuses and names every difference, and `--frozen` is `--locked` plus `--offline`. When two branches
both update the lockfile, identical records merge, conflicting ones are reported with both records — keep one
and run `carrot update`.

## Publishing

`carrot publish` requires a SemVer `version`, a `description`, and a `license` in `[package]`; a missing
`repository` or readme warns. It refuses a dirty git working tree unless `--allow-dirty`. `--dry-run` lists
exactly the files that would be uploaded. When the registry holds an earlier version, publish compares the
public API (the items that are not `priv`) with it: removing a function or changing a signature under a patch
or minor bump prints a warning such as `breaking API change under a patch bump from 0.1.0 to 0.1.1: fn gone was
removed`, and the publish still succeeds. A registry is a directory of `index/<name>.json` files and tar
archives (an `https://` registry is refused by name); tokens come from `--token`, `CARROT_REGISTRY_TOKEN`, or
`carrot login`. Publishing can be exercised against a local registry directory. A dry run checks package
metadata and the archive without credentials; a real publish uses a token and writes the archive and index
there:

```console
$ carrot publish --dry-run
$ carrot publish --registry ./registry --token "$CARROT_REGISTRY_TOKEN"
$ carrot search colors --registry ./registry
```

The package tools guide in the [CLI reference](/reference/cli/#packages-and-dependencies) lists the available
registry commands and options.
