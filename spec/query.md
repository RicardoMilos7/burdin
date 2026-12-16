# `carrot_query`: the compiler as a library

The query-based compiler library of stage 3 (issue #241, sub-issues #645-#649). The front end answers questions
about a package — the syntax tree of a file, the diagnostics, the type of an expression — and remembers every answer,
so a second question about an edited program costs only what the edit can affect. The command line is one client
(the `carrot` binary runs its `build`, `run`, `test`, and `lint` front end through it), and a language server is the
other. This file is the exact behavior, with a rule ID for each point and the tests that cover it.

The crate is `crates/carrot_query`. It depends on `carrot_syntax`, `carrot_sema`, `carrot_check`, and
`carrot_interp`, and never on `carrot_codegen`, so a tool that wants the checker does not link LLVM. The command
line keeps the code generation, the driver, and the package layout handling (`package.rs`, moved here from the driver
so the library can open a package too).

```
Db::open / Db::from_files / Db::from_workspace   the inputs: a package on disk, or files in memory
db.set_file(path, text)                           an edit
db.analyze()                                      parse -> declare -> check bodies -> memory checks -> const evaluation
analysis.diagnostics / analysis.program           the answer
db.stats() / db.counters()                        what the analysis did
```

## The engine

**QL1. An in-house memo, not salsa.** The memo is a table of results keyed by fingerprints, in two places:
`carrot_sema::CheckCache` for checked bodies (it shares the checker's private state), and `carrot_query::Db` for
parsing and for the pipeline around the checker. Salsa and its relatives want `Send + Sync` values in their storage;
`carrot_tir::Program` and the checker's registries are `Rc`/`RefCell` graphs, and the compiler holds no lock anywhere
today. Making them thread-safe would be a change to every stage for a cache that is used from one thread at a time,
and the repository takes no new external dependency without a decision. The memo is therefore a plain table with a
128-bit fingerprint per key, and it is enough: the questions are few, the keys are small, and the answers are what
the compiler already computed.

| Query | Key | Answer |
| --- | --- | --- |
| `parse(file)` | the file's text | the syntax tree and its syntax diagnostics |
| `type_check(item)` | the item's identity, the text of its declaration span, the declaration fingerprint, the pass chain | the typed function or constant, its diagnostics, its closures, its instantiation requests, and the registry changes it made |
| memory checks of a body | the body cache entry it came from, the program fingerprint, the summaries of its callees | its return-origin summaries pass by pass, its moves and ownership events, and its diagnostics |
| compile-time evaluation | none: the whole program | the evaluated program |
| `diagnostics()` | every file | every diagnostic, in the order the batch compiler reports them |

**QL2. Granularity.** A file's parse is keyed by its text. A function or constant body is keyed by the text of its
declaration span (so a body edit misses and a comment elsewhere hits), by the declaration fingerprint, and by the
pass chain (the registries and the generic instances the checker had when it checked the body). The declaration
fingerprint is the text of every file with the parser-recorded body spans blanked out: an edit inside a body does not
change it, and an edit to a signature, a type, an interface, an impl, an import, or a constant's initializer does.
A body that is replayed contributes its diagnostics, closures, instantiation requests, and registry changes to the
new run, with its spans moved to their new positions.

**QL3. The memory checks, and what is not incremental.** The memory checks (`carrot_check`) are memoized per body
(issue #1482). Every function and closure of a checked program comes from one entry of the body cache, and the cache
gives the program a fingerprint of everything but its bodies: the declaration fingerprint and the pass chain at the
start and the end of the last pass, which cover the generic instances, the concrete types behind `impl Interface`
returns, and the registries the bodies filled (`carrot_sema::BodyKeys`). The memo keeps what the checks found in each
body under the entry it came from, and drops it all when the fingerprint changes. A body that comes from the same entry
in a program with the same fingerprint reads the same code and the same signatures and types; what can still differ
is the return-origin summary of a function it calls, because a changed body changes its own summary. So:

- the return-origin fixpoint replays, pass by pass, the summaries a function had before when it and every checked
  function it reaches are unchanged, and computes the rest (which gives the fixpoint of a full run, whatever order the
  summaries settle in);
- a body keeps its return-origin, move, and borrow results when every function it calls ended with the summary it
  had before, and is checked again otherwise.

The kept results hold spans, which move with the text as the body cache's do; an edit that touches one drops it. A
program checked without the body cache (one with syntax errors, or with `Options::no_cache`) is checked in
full. `crates/carrot_query/tests/incremental.rs` shows a body edit checking that body alone, a changed summary
checking an unchanged caller again, and a kept error moving with its function; the equivalence test (QL4) compares
every step with a fresh database.

Compile-time evaluation (`carrot_interp`) is a whole-program pass on every analysis: it rewrites the program. It is
measured by the benchmark (`QL9`), and it is cheap next to a cold analysis on the packages the tests use. It does not
repeat the work for a library (`spec/ctlib.md`, CL11): a constant of `std` or an official package is evaluated only
when an evaluation reads it, unless the caller sets `Options::every_const`, as the driver does for a command that
generates code. Neither do the memory checks: a library's bodies passed them when it was checked.

The other documented limit: a declaration edit rechecks every body, because type and function ids are baked into the
typed tree. A body edit rechecks one body.

## Parity

**QL4. One implementation.** `carrot build`, `carrot run`, `carrot test`, and `carrot lint` run their front end
through `Db::from_workspace` and `Db::analyze` (the driver's `front_end`), so a tool and the command line cannot
disagree about a program. The driver asks once and exits, so its memo is the one QL13 keeps on disk; where there is none
(a single file, or `CARROT_INCREMENTAL=0`), it passes `Options::no_cache`.

The answer of a database that has been edited all along is the answer of a fresh one:

- `crates/carrot_query/tests/equivalence.rs` generates edit sequences (deleted and duplicated lines, inserted
  comments, swapped operators and literals, added functions) from the conformance corpus and compares the rendered
  diagnostics and a digest of the typed program with a fresh database after every step, and again after restoring
  the original text. Every step is also answered by a new database that starts from the file the step before it kept
  (QL13). `CARROT_EQUIV_FILES` and `CARROT_EQUIV_STEPS` scale it; CI runs a larger sweep in release.
- `crates/carrot_driver/tests/parity.rs` runs every conformance test that must fail to compile (`//@ compile-fail`
  and `//@ test-compile-fail`) through the `carrot` binary and through `Db::open`, and requires the same set of
  `(file, line, code)` error diagnostics. Packages whose build script or grants fail are the driver's build phase
  and are covered by `carrot_test_driver check_build_scripts`.

## What an edit makes the database redo

**QL5. Counters.** `Db::stats()` describes the last analysis: `files_parsed` (paths), `bodies_reparsed` (paths whose
syntax tree was updated by reparsing one body), `files_reused`, `bodies_checked` (names, each once),
`body_checks` (every check, including a generic body checked again in a later pass), `bodies_reused`, `passes`,
`memory_checked`, and `memory_reused`. `Db::counters()` sums every analysis so far.

`crates/carrot_query/tests/incremental.rs` pins the behavior: the first analysis checks every body of the program
and takes the libraries' from the cache (`spec/ctlib.md`, CL11); an analysis with
no edit parses and checks nothing; a body edit rechecks exactly that body and reparses the body, not the file; a body
that grows moves the functions after it without checking them; a new error is reported at its new position and
disappears when fixed; a cached diagnostic follows its function when an earlier body grows; a signature edit
rechecks the callers; adding an item rechecks what can see it; and a syntax error is reported while the other modules
are still checked, and the fix costs one body. A program with syntax errors is checked without the cache, and
that check leaves the answers of the last checked program in place (`spec/check.md`, CK4).

## Reparsing one body

**QL6. The body-only reparse.** The parser records the span of every function and test body block in
`ast::File::bodies`. When an edit lies strictly inside one of those spans, the new text of that block is still
exactly one well-formed block, the old file had no syntax errors, and exactly one function owns the block, the file's
tree is the old tree with every span after the edit moved and that one body replaced. The moved spans come from
`carrot_syntax::spans::map_spans`, a walk that visits every span the parser produces (a unit test compares a shifted
tree with a parse of the shifted text over the whole conformance corpus). A comment in a body, a changed expression,
and a body with more lines than before all take this path.

Anything else is a full parse: an edit in a signature, between items, or that unbalances the braces; a file that had
syntax errors; the body of `main` (the parser rewrites it to return a `Result`); a body that mentions `select` (the
names `select` generates count the `select`s before it in the file); and a span with more or fewer than one owner.
`crates/carrot_query/tests/reparse.rs` compares the memoized tree with a full parse (the printed tree, every span
included) after each of these edits, and covers each fallback.

## Methods created on demand

**QL12. Lazy methods.** A batch build (`Options::lazy_methods`, set by the driver for every command except `--emit`)
registers the inherent methods of a concrete instance of a `std` or dependency type by name only. The function is
created, its signature resolved, and its body made available to the demand walk when a lookup names the method: the
lookup answers "not yet" and asks for it, the drain creates it, and the pass is repeated, as for any other generic instance. The methods of the same type that the created body names (`.name`) are
created with it, which saves the passes that would ask for them one at a time. A hello-world program creates about
6,000 functions instead of 8,000.

Interface methods (and every inherent method with an interface method's name), the root package's methods, symbolic
instances, and the members the compiler looks up itself (`clone`, `eq`, `lt`, `hash_from`, `default`, `iter`,
`into_iter`, `next`, `to_string`, `into`, `as_slice`, `size`, `align`, `from`, `try_from`, the allocator methods, and
`drop`) are always created with their type. A name that exists only as a deferred method is still a member: it is a
duplicate for a later declaration, an available method in "no method" help, and a reason to prefer the method over
an extension of the same name.

The result is the same program: a run that reports an error inside a library is repeated without lazy methods (and from
source, `spec/ctlib.md`, CL11), so a program with errors gets exactly the diagnostics an eager run reports. An error in
the program's own files does not depend on which library methods exist. A run with the cache enabled (a language server) ignores
the option. The conformance suite runs with it on; `crates/carrot_sema` has unit tests for a deferred method that is
called, one that is never created, and an error that is reported identically.

## The tool API

**QL7. Plain data, byte offsets.** The methods a tool calls return owned strings, byte offsets, and paths; a tool
depends on `carrot_query` and never on `carrot_tir` or the checker's internals. Positions are byte offsets into the
text `Db::file_text` returns; `Db::line_col` converts one to a 1-based line and column. Types are printed as the
source writes them, without the module path the checker uses to disambiguate.

- `Db::syntax_tree(path)` — a lossless `SyntaxTree`: the tokens, the trivia between them (white space, line
  comments, `///` documentation comments, and block comments), the tree the compiler checks, and the file's syntax
  diagnostics. Tokens and trivia tile the file, and `rebuild()` gives the text back.
- `Analysis::diagnostics_of(path)` — the diagnostics that point into one file.
- `Analysis::resolve_at(path, offset)` — the name at a position: a local, a parameter, a function, or a constant,
  with where it is declared and its type (or the function's signature).
- `Analysis::type_at(path, offset)` — the innermost expression that contains the position and its type.
- `Analysis::signature_of(path, offset)` — the function or method whose declaration contains the position, with its
  parameters (name, type, convention, default), its result, and a display form.
- `Analysis::ownership_of(path, offset)` — the innermost function or closure whose body contains the position: the
  places it moves out of (with the field path and whether the checker proved the local is dead there), the locals it
  owns, and the parameters a second-class result derives from.
- `Analysis::ownership_events(path)` — the ownership events of every function and closure written in `path`, in
  source order (`spec/check.md`, CK10): the move, copy, borrow, drop, drop flag, argument convention, and derived
  clone the memory checks recorded, with the local's name, the field path, and the event's location. `ownership_at(path,
  offset)` is the same for the innermost function at a position; `carrot_query::function_ownership` translates one
  typed function for the command line. Nothing is recomputed: the events are `Function::events`.
- `Analysis::statements_of(path, function)` — a body's statements in order, the tail expression counted as one more:
  a `let` with the names it binds and their types, an expression statement with its type and whether that type is
  `()` or `!`. The REPL reads these to see what an input appended and whether to print it (`spec/repl.md`, RP5).
- `Analysis::expr_facts(path, lo, hi)` — the expression with exactly that span: its type, and every local it
  mentions in source order, merged per name, with whether the mention borrows or borrows `mut`. `:ownership` uses
  it (`spec/repl.md`, RP9).
- `Analysis::members_of_type(ty)` — the fields and variants of the struct or enum a printed type names, and the
  methods whose qualified name starts with it, for completion after `.` (`spec/repl.md`, RP13).

The navigation questions a language server asks of a whole program (`navigate.rs`; `spec/lsp.md` reads them):

- `Analysis::occurrences()` — every resolved name in every body (the standard library's too), once per span and
  name, with its kind and declaration. The span is the expression that resolves: the name for a path, the whole call
  for a call, and the literal for the calls an interpolated string makes.
- `Analysis::locals(path)` — the locals and parameters bound in a file, in source order, with their types and
  whether they are `mut`.
- `Analysis::calls()` — every call: the caller (a closure's calls belong to the function it is written in, and a test
  is shown by its name), the callee and its declaration, the call's span, and, for each argument written in the
  call, the parameter it binds.
- `Analysis::functions()` — every function and method once (a generic one by its declaration), with its signature.
- `Analysis::tests()` — the entry package's `test` items with their full path as `carrot test --list` prints it
  (`module.name`, or the name in the entry module), the name's span, and whether they are `[ignore]`d.
- `Db::modules()` and `Db::packages()` — every file's package and module path, and every package's name,
  directory, dependencies, root module, and whether it is the entry or the embedded standard library.

`crates/carrot_query/tests/api.rs` answers a fixture package probe by probe and compares the answers with
`tests/fixtures/api.golden`; `CARROT_QUERY_UPDATE=1` rewrites the golden file after a deliberate change. The same
test checks that tokens and trivia tile the file, that a body edit updates the tree, that diagnostics are grouped by
file, and that a position outside a body has no type and no name. `tests/navigate.rs` pins the navigation questions on
the same fixture.

## Cancellation, budget, and memory

**QL8. Stopping, and staying small.** `Db::cancel_handle()` returns a `CancelHandle` (an `Arc<AtomicBool>`) that
another thread can set. The database polls it between files, between bodies, and between stages; the analysis then
returns `Result.Err(Cancelled)` and clears the flag, so the next analysis is a fresh request and the database stays usable.

`Db::set_budget(Budget { bodies })` caps how many checked bodies the memo keeps (40,000 by default, enough for the
standard library and a large program). At the end of every analysis the least recently used bodies beyond the budget
are forgotten; a forgotten body is checked again when it is needed, never answered wrongly. `Db::forget()` drops the
whole memo. Nothing is interned in a global table: every string, tree, and typed body lives in the memo and is freed
with it, so a database that is dropped leaves nothing behind.

`crates/carrot_query/tests/stress.rs` covers cancelling before an analysis and from another thread, the budget's
eviction (with a smaller budget, the answer is still the fresh one), and two thousand keystroke edits that each
recheck one body and keep the memo inside the budget. `crates/carrot_query/tests/memory.rs` uses a counting global
allocator to show that two thousand edits with a budget a hundred entries above the first analysis stay within
8 MiB of the memory the first analysis used.

## Benchmarks

**QL9. The keystroke benchmark.** `cargo bench -p carrot_bench -- query` measures the path a language server takes on
a generated package (`generate_package`): `query/SIZE` is one keystroke-sized edit inside a function body followed by
a full analysis, and `query-cold/SIZE` is the first analysis of the same package. `small`, `medium`, and `large` use
one, two, and four modules. The run also prints how many bodies one keystroke rechecked. `--smoke` runs the same
path with generous time budgets and fails unless exactly one body is rechecked, and the cases are part of the
baseline comparison of `carrot_test_driver bench_regression`.

**QL10. Position queries beside a syntax error** (issue #1015). A file with a syntax error has a partial tree: the parser
recovers at the statement (it skips to the end of the line) and at the item (it skips to the next item keyword), and keeps
an unfinished expression that ends its statement: a dangling dot (`p.`) is reported once and kept as `p`, and a call whose
arguments stop at a line that cannot continue them (`f(a,` and a `let` on the next line) is kept with the arguments read.
The checker checks that tree like any other (an error type in one expression suppresses the errors that follow it and
never stops the next body), but `Analysis::program` stays `None`, because nothing may build or run it. The program it
checked is kept in `Analysis::partial`, and the position queries read it through `typed()`: `type_at`, `resolve_at`,
`signature_of`, `members_of_type`, `locals`, and `functions` answer for every statement and item the parser kept, so a
syntax error elsewhere (or in another statement of the same function) does not take them away. `Analysis::has_types()`
says whether such a program exists and `Analysis::is_partial()` whether it is the partial one. The queries that need a
whole program (ownership, references and occurrences, match cases, statements, tests, and anything that edits) keep
reading `program` only, so they answer nothing beside a syntax error. A statement the parser could not read is simply not
in the partial program; a tool that needs its meaning (the line being typed) asks the last analysis that had a program
(`spec/lsp.md`, LS21).
Tests: `position_queries_answer_beside_a_syntax_error` (`crates/carrot_query/tests/api.rs`) and the parser's
`a_dangling_dot_keeps_its_receiver` and `an_unclosed_call_is_kept_with_the_arguments_read` (`carrot_syntax`).

**QL11. Persistent standard-library cache** (issue #1118). Across invocations, the checker persists the checked
standard-library constants so a warm run does not re-check them. The checked libraries of `spec/ctlib.md` (CL11-CL13),
which hold everything else, are kept in `libraries/` in the same places, under keys of their own.

- **Key.** A SHA-256 digest of the cache format version, the compiler version and build identity (the running binary's
  size and modification time, its SHA-256 for a packaged release (`spec/ctlib.md`, CL17), or `CARROT_STD_CACHE_BUILD_ID`
  when set), the target triple, the checking flags
  (`traces` / release), and every standard-library module's path and source text. Any change to any of these produces
  a different key and triggers a cold check.
- **Location.** Read beside the toolchain first (`<exe_dir>/lib/carrot/std-<key16>.bstd` when present and matching),
  otherwise in the directory `CARROT_STD_CACHE_DIR` names, when it is set (the conformance runner shares one among
  its tests), otherwise under `<cache_root>/std/<key16>.bstd`, where `<cache_root>` is `$CARROT_HOME/cache` when `CARROT_HOME` is
  set, else `$XDG_CACHE_HOME/carrot`, else `$HOME/.cache/carrot`. `CARROT_NO_STD_CACHE=1` disables reading and writing
  the cache.
- **Integrity.** Every cache file carries a magic header, the full 32-byte key, and a SHA-256 digest of its payload.
  A corrupt, truncated, or mismatched file is ignored and rebuilt atomically (written to a temporary file and renamed).
  Spans are remapped to the current `FileId`, so diagnostics pointing into `std` render with the exact file and line.
- **Consumers.** `carrot_sema::check_cached` loads and populates the cache automatically, so `carrot check`,
  `carrot build`, `carrot run`, `carrot lsp`, and `carrot repl` all share it.

**QL13. The memo between processes** (issue #1487). `carrot build`, `run`, `check`, `test`, `bench`, `fuzz`, and
`debug` keep the memo in a file, so the next command checks only what an edit changed. The commands that only read a
package (`fix`, `lint`, `doc`, `expand`, `asm`, and `bloat`) neither read nor write it. There is no daemon: a
process reads the file, and replaces it when it is done. `Options::keep_in` names the file; the database then serves one
analysis.

- **What is kept.** For the entry package and the dependencies that no library holds (`spec/ctlib.md`): the text and the
  syntax tree of each file, each checked function and constant body, and the results of its memory checks. The keys are
  the ones of QL2 and QL3, so a hit means what it means in one process. Libraries have their own cache (QL11, CL13), and
  compile-time evaluation runs on every analysis (QL3).
- **Reuse.** A file whose text is the one its tree was made from is not parsed. For a file that changed, the old and the
  new text give the edit, and the kept bodies and results move across it: offsets in a body are relative to its
  declaration, and a body that the edit touches is dropped. A body that holds a line or a column number (a trace frame,
  an assertion) is dropped when the edit changes that number. A changed declaration, or a new file, checks every body again and keeps
  the trees.
- **`embed` and fixture files.** A body that used `embed` is kept with the hash of each file it read, and a hit reads
  them again. The contents of the files that `#[cases_from]` and `#[files]` name are part of every key. A body that could
  not read its file is not kept.
- **What a process may not assume.** A kept value means the same in another process: a `str` const argument is a hash of
  its text and is written with the text. An error of an instance that is reported at a call (`spec/reflection.md`, RFL15)
  is not kept, because the call belongs to another body.
- **Location.** `<target>/carrot/incremental/<package>-<build|test>-<hash>.ctincr` (`spec/target.md`, TG1). The hash
  covers everything that gives other answers: the profile's checks, the features, the binary target, and the target
  triple. `carrot clean` removes it. A single file, `--emit`, and a command that checks an edited copy of the sources
  keep nothing, and `CARROT_INCREMENTAL=0` switches the file off.
- **Validity.** The file names the compiler that wrote it, the packages and options it was written for, and a checksum.
  A file that is missing, damaged, or of another compiler is no file, and the program is checked from nothing.
- **Writing.** The file is written after the memory checks, when something changed, to a temporary name and renamed. A
  kept body that was not read is written back as the bytes it was. A program with a syntax error leaves the file alone, so
  the run that fixes it reuses what was kept. A file that cannot be written is not an error. After 256 runs that each
  continued the same file the bodies are checked again, which drops the strings that edits left behind.

Under `-v`, the `check bodies` line counts the bodies that were checked and the ones that were kept.

Tests: `crates/carrot_query/tests/keep.rs` (each rule above), the equivalence test (QL4), and
`carrot_test_driver check_target` (the command line: an edit of one body checks one body, errors are reported by every
run, a damaged file, changed cases, and `CARROT_INCREMENTAL=0`).

## Tests and commands

```
cargo test -p carrot_query              the query tests (unit, incremental, keep, reparse, equivalence, API, stress, memory)
cargo test -p carrot_driver --test parity   every failing conformance test, library against the command line
cargo bench -p carrot_bench -- query        the keystroke benchmark
cargo bench -p carrot_bench -- --smoke      the CI guard, including the incremental path
```
