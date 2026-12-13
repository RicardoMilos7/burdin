---
title: Contributor architecture
description: How the Carrot compiler is organized and how language changes move through the repository.
---

This guide is for someone making a change to Carrot itself. It follows one change from the behavior decision to the
compiler and its verification. The repository's [AGENTS.md](https://github.com/RicardoMilos7/carrot/blob/main/AGENTS.md)
is the working agreement; the checked-in tests and specifications define behavior.

## Where the truth lives

Start with `tests/README.md` for test conventions, diagnostic codes, and settled decisions. The conformance tests in
`tests/` are the executable behavior contract. `spec/grammar.md` defines accepted syntax and
`spec/memory-rules.md` defines ownership behavior; when a spec disagrees with a test, flag the disagreement instead of
guessing. The other `spec/` files define their named features. `spec/stage1-subset.md` records the milestone plan and
design rationale. Website pages explain the current user-facing behavior, while `AGENTS.md` records the contributor
workflow and current repository map.

The order matters: a language decision and its test should be settled before implementation. Update the relevant spec
and test together when behavior changes, then update website documentation in the same change if users can observe it.

## Crate boundaries and data flow

The compiler is a Rust workspace under `crates/` (`Cargo.toml` includes `crates/*`). Its main language pipeline is:

```text
source -> carrot_syntax -> carrot_sema -> carrot_tir -> carrot_check -> carrot_codegen -> LLVM
```

In practice, `carrot_syntax` lexes and parses into syntax trees; `carrot_sema` resolves names and types and builds the
typed intermediate representation in `carrot_tir`; `carrot_check` enforces function-local ownership and related
checks; and `carrot_codegen` lowers checked programs to LLVM. `carrot_diag` supplies diagnostics throughout the stack.
`carrot_interp` supports compile-time evaluation. `carrot_driver` owns the `carrot` command line and connects these
pieces. Keep dependencies flowing forward through the compiler: syntax, then semantic analysis, checking, and codegen.
`carrot_tir` is shared vocabulary; diagnostics sit below the other crates. Nothing before codegen should depend on
LLVM.

Other crates have separate responsibilities, including formatting (`carrot_fmt`), linting (`carrot_lint`), docs
(`carrot_doc`), queries (`carrot_query`), packages (`carrot_pkg`), the language server (`carrot_lsp`), and the debug
adapter (`carrot_dap`). See `AGENTS.md` for the maintained crate map. When a new responsibility has a clear boundary,
give it a crate and add it to the workspace map rather than growing an unrelated crate.

## Taking a milestone from test to driver

Work on the earliest relevant milestone that is not already complete. Read its tests and referenced spec first. A
typical language change crosses these layers:

1. Add or update a conformance case in the milestone folder. Use a run test for accepted behavior and a compile-fail
   case for a diagnostic; do not weaken a test to fit an implementation.
2. Update the grammar and syntax tree/parser in `carrot_syntax` if the language gains syntax.
3. Update name resolution, typing, or lowering to the typed representation in `carrot_sema` and `carrot_tir` as
   needed.
4. Implement the function-local semantic rule in `carrot_check` when the behavior concerns ownership or checking.
5. Add or change LLVM lowering in `carrot_codegen` only for runtime behavior that needs generated code. Use C interop
   when it can express a platform operation without a compiler primitive.
6. Connect user-facing commands or package behavior in `carrot_driver` or the crate that owns that tool.
7. Update the relevant spec and website reference or guide. Each Carrot example in the site must be a checked `carrot`
   block; use a fragment only for an example that cannot stand alone.

Not every change touches every layer. For example, a diagnostic wording fix may need only the diagnostic and its
golden test, while a new parser construct generally needs syntax, semantics, and an end-to-end conformance test.

## Registering diagnostics

Before using a new error code, register it in the error-code table in `tests/README.md` and explain which rule owns it.
Implement the diagnostic in the crate that detects the error, using `carrot_diag`'s code and span types. Give the primary
span a short label, label related source locations, and keep the rule explanation in the message. Add a compile-fail
fixture with the registered code; if wording or source labels matter, cover them with a diagnostic golden test. Prefer
an existing code when the error belongs to an established category. `E9000` means unsupported compiler behavior and is
not a registry code; its audit lives in `tests/check_e9000.py`.

## Useful starting points

From the repository root, these commands locate the right layer and check the common contributor requirements:

```sh
rg --files crates tests spec
python3 tests/check_tests.py
cargo fmt --all --check
cargo test
```

For a focused behavior check, run the relevant milestone with `python3 tests/run_tests.py <milestone> -v` (for example,
`m05`). The full conformance suite is `python3 tests/run_tests.py`; it runs debug tests by default, and
`python3 tests/run_tests.py --release` checks the release profile. The exact focused test depends on the change. Before
finishing a website edit, run `bun run check:examples` and `bun run check:links` from `website/`. See `AGENTS.md` for
the area-specific checks and the definition of done.

## Further reading

- [Conformance tests](https://github.com/RicardoMilos7/carrot/blob/main/tests/README.md)
- [Grammar](https://github.com/RicardoMilos7/carrot/blob/main/spec/grammar.md) and [memory rules](https://github.com/RicardoMilos7/carrot/blob/main/spec/memory-rules.md)
- [Stage 1 plan](https://github.com/RicardoMilos7/carrot/blob/main/spec/stage1-subset.md)
- [Repository working agreement](https://github.com/RicardoMilos7/carrot/blob/main/AGENTS.md)
