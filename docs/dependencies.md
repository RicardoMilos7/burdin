# Dependencies and licenses

Carrot's compiler depends on a small, reviewed set of Rust crates and on LLVM. This page records the
policy and the review; the checked, per-crate record is [`tests/dependencies.txt`](../tests/dependencies.txt),
and [`carrot_test_driver check_deps`](../tests/driver/src/validators.ct) enforces it in every CI job (issue #449).

## Policy

- **Direct external dependencies are deliberately chosen.** `inkwell` wraps LLVM 23, `clap` declares the
  `carrot` command tree and renders its help, and `libc` supplies
  the host's C type layouts: `carrot_codegen` reads `struct stat` and `struct dirent` through it for
  the directory and metadata operations (issue #411). At build time `cc`, already used by `llvm-sys`,
  compiles the official GPU, font and UI shims for the driver. Every other external crate is a transitive
  dependency of one of them, and adding a direct dependency is a deliberate change reviewed like any
  other. The optional `cranelift` feature adds the pinned codegen, frontend, module, native, object
  and JIT crates. LLVM and the original dependencies remain available without that feature.
- **Exact pins in the manifests, resolved versions in the lockfile.** An external requirement is written
  `=x.y.z`, never a range. `Cargo.lock` is committed and records the resolved version, the crates.io
  source, and the checksum of every crate, so a build is reproducible and a changed crate cannot pass
  unnoticed. Transitive versions selected by incompatible dependency requirements are each audited.
  No git or path patches exist outside the workspace.
- **Permissive licenses only.** Every identifier in a crate's SPDX license expression must be MIT,
  MIT-0, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, 0BSD, Zlib, BSL-1.0, Unlicense, CC0-1.0,
  Unicode-3.0, or Unicode-DFS-2016, or the expression must contain the exact term
  `Apache-2.0 WITH LLVM-exception`. A copyleft license (GPL, LGPL, AGPL, MPL, EPL, ...) fails the check,
  including when it appears as one branch of an `OR`, so the project never has to choose that branch.
  The historical `MIT/Apache-2.0` spelling is recognized only for the reviewed `bitflags 1.3.2`
  and `fallible-iterator 0.3.0` entries; their literal metadata is still compared.
- **The license strings are not taken on trust.** CI loads locked metadata for all features and then
  requires `cargo metadata --all-features --locked --offline` to succeed in the audit. That
  re-reads each crate's license from its own metadata, proves the lockfile is still current with the
  manifests (`--locked`), and fails when the reviewed inventory differs.
- **No vendoring.** LLVM, the C library, and the C compiler driver come from the host toolchain and
  are not copied into the repository. The build links the LLVM 23 shared library, so the distributed
  program depends on it at run time; `carrot --version` prints the linked LLVM version.
- **OpenSSL is a system library of one package, never of the compiler.** The official `tls` package links the host's
  OpenSSL 3 (`libssl`, `libcrypto`; Apache-2.0) through the `[link]` table of its optional `openssl_link` package, which
  the `openssl` feature of `tls` enables (on by default; `spec/tls.md`, TLS7). The compiler, `std`, and every other
  package link nothing new, a program that does not depend on `tls` (or turns its `openssl` feature off) does not need
  OpenSSL, and OpenSSL is not copied into the repository. On Windows the `tls` package uses SChannel, which ships with the
  system, so no OpenSSL is linked, copied, or downloaded there (`spec/tls.md`, TLS1). The installation steps per platform
  are in `packages/tls/README.md`.

## Review

The crate families, from [`tests/dependencies.txt`](../tests/dependencies.txt):

| Crates | License | Why |
| --- | --- | --- |
| `inkwell`, `inkwell_internals` | Apache-2.0 | The LLVM backend bindings and their derive macros. `carrot_codegen` is the only crate that uses them, and they are the reason the compiler needs LLVM. |
| `llvm-sys` | MIT | The raw LLVM C API under `inkwell`; its build script finds `llvm-config` and probes the toolchain. |
| `anyhow`, `cc`, `find-msvc-tools`, `lazy_static`, `regex-lite`, `semver`, `shlex` | MIT OR Apache-2.0 | Build-time support for `llvm-sys`: error types, the C toolchain probe, process-wide configuration, `llvm-config` parsing, version comparison, and flag quoting. The driver's build script also uses `cc` to compile the official package shims. None of these crates is linked into the compiler. |
| `bitflags`, `libc`, `thiserror`, `thiserror-impl` | MIT OR Apache-2.0 | Runtime support inside `inkwell` and `llvm-sys`: attribute flags, C types, and error types. `libc` is also a direct dependency of `carrot_codegen`, which reads the host's `struct stat` and `struct dirent` layouts from it so metadata and directory listings use the exact C offsets, of `carrot_bindgen`, which opens libclang with `dlopen`/`dlsym` (`LoadLibraryA`/`GetProcAddress` on Windows) so no libclang is linked into the compiler, and a dev-dependency of `carrot_tir`, whose tests check the I/O error tables against the host's `errno` constants. |
| `clap`, `clap_builder`, `clap_lex`, `anstyle`, `strsim` | MIT OR Apache-2.0; `strsim` MIT | The `carrot` command tree in `carrot_driver` (`src/cli.rs`): the command list, each command's `--help`, and the suggestion for a mistyped command. Only the builder API is enabled, without the `color`, `wrap_help`, and `derive` features, so no terminal or proc-macro crates come with it. |
| `proc-macro2`, `quote`, `syn`, `unicode-ident` | (MIT OR Apache-2.0), the identifier tables also Unicode-3.0 | Macro plumbing of the two derive crates. Compile-time only. |
| `cranelift-*`, `regalloc2`, `wasmtime-internal-*` | Apache-2.0 WITH LLVM-exception | Optional code generation, register allocation, object output, and in-process JIT support. |
| Other optional Cranelift dependencies | See the per-version inventory | Codegen tables and utilities, object encoding, and target-conditional memory and link APIs. Windows dependencies in the lockfile do not imply that Carrot distributes the backend on Windows. |

LLVM itself, which is not a Rust crate and is not in `Cargo.lock`, is distributed under
Apache-2.0 WITH LLVM-exception. The Linux and macOS jobs install LLVM 23 from apt.llvm.org and
Homebrew; the Windows job uses the official LLVM release archive.

## Adding or updating a dependency

1. Write the exact version in `Cargo.toml` (or `[workspace.dependencies]`), and build so `Cargo.lock`
   records the resolution.
2. Review the crate: maintenance, license, build scripts, and whether the standard library or an
   existing crate would do instead.
3. Add or change its line in [`tests/dependencies.txt`](../tests/dependencies.txt) with its license
   and why the compiler needs it.
4. Run `carrot_test_driver check_deps` (CI runs it with `CARROT_DEPS_REQUIRE_METADATA=1` after `cargo build`).

The audit covers provenance, pinning, and licenses. It is not a vulnerability scanner: it does not
fetch the RustSec advisory database. A security review of a dependency change is still a review step,
and running `cargo audit` locally is a reasonable extra check (it is deliberately not a CI dependency
because it needs the advisory database over the network).
