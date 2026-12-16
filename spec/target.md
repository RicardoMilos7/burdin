# The target directory and the artifact cache

Stage 3 (issue #353). A package's `target` directory holds everything a build writes besides the sources, and the
artifact cache keeps the executables that `build`, `run`, and `test` link so an unchanged package is not linked again.
This file is the exact behavior, with a rule ID for each point and the tests that cover it. The end-to-end rules are
covered by `carrot_test_driver check_target`, which runs a built driver with a deliberately broken linker: a build that hits the
cache still succeeds, and a build that must link fails. The pure parts are unit tests in
`crates/carrot_driver/src/artifact.rs`.

## The layout

**TG1. What lives where.** The output of a package's builds is `<package>/target/carrot/<profile>/`, where `<profile>`
is `debug` or `release`. Its entries are:

- `bin/<name>[.exe]` and `bin/<name>.fingerprint`: the executable of `build` and `run`, and the fingerprint it was built
  from (TG3);
- `test/<name>[.exe]` and `test/<name>.fingerprint`: the test binary of `test`, and its fingerprint;
- `src/` and `build.key`: the output of the package's build script and its cache key (`spec/build-scripts.md`, BS5);
- `rust/<crate>/`: the Rust crates' shims (`spec/rust-interop.md`, RI8);
- `test-failed.txt`: the record of failed tests that `--failed` reads (`spec/test-runner.md`).

Inside a workspace the members share the root's `target/` (`spec/workspaces.md`, WS19). Two directories are not per profile: `target/carrot/bench/` holds the
benchmark baselines (`spec/bench.md`), and `target/carrot/incremental/` holds what the front end checked, for the next
command (`spec/query.md`, QL13). Each kind of
artifact has its own directory, so the program and the test binary of one package never overwrite each other. There is
no `--target` option, so the directories are the only per-target split. Other entries under `target/` are not a
contract. A new package's `.gitignore` lists `/target/` (`carrot new`).
Tests: `carrot_test_driver check_target` (the layout, the profiles, and the kinds).

**TG2. What is cached.** `build`, `run`, and `test` of a package directory (a directory with a `carrot.toml`) use the
cache. Every other build links into its output as it always did, without reading or writing the cache:

- a build for another platform (`--target`, `spec/cross-compilation.md`, XC9), whose executable is not the host's;
- a debug build (`-g`), because the linker writes sidecar files beside the executable (the PDB, the Natvis file, and the
  dSYM bundle on macOS), and a copy would leave them behind;
- a build with `--emit` or `--emit-ir`, which writes files of its own;
- a build with `--pgo-use`, whose profile file is not an input the fingerprint reads;
- `bench` and `fuzz` builds, which are not programs the user runs again;
- a one-file target for `carrot build`. For `carrot run`, a script's binary is cached by content under
  `$CARROT_HOME/cache/scripts/` (`spec/scripts.md`, SC5), and a plain one-file target is cached by content under
  `$CARROT_HOME/cache/files/` (issue #1122).

Tests: `carrot_test_driver check_target` (`-g` links every time, and the cache is left alone); the unit test
`only_build_and_test_of_a_package_are_cached`.

**TG3. The fingerprint.** A fingerprint file is text. Its first line is `carrot-artifact-v3`, so a change to the format
makes every older fingerprint mismatch. Then come one line per input, in this order:

- `compiler <identity>`: the compiler's version, commit, LLVM version, and its own file's length and modification time,
  or its SHA-256 for a packaged release (`spec/ctlib.md`, CL17). It is the identity that BS5 uses for build scripts;
- `host <os> <arch>`;
- `profile <profile>`, `kind <kind>`, and `name <name>`, the package's name;
- `settings <key>`: the profile's code generation settings as `spec/profiles.md` spells the cache key
  (`opt=<n>;debug=<b>;debug-assertions=<b>;overflow-checks=<b>;panic=<strategy>`), so two profiles that write the
  same directory are still told apart;
- `options strip=<b> lto=<b> pgo-generate=<b> sanitize=<list>`, where `<list>` is `none` or the enabled
  sanitizers, comma-separated;
- `features <spec>`: the requested feature flags (`--no-default-features`, `--all-features`, and sorted `--features`);
- `package <name> overflow-checks=<b> debug-assertions=<b>` for each per-package override, in the manifest's order;
- `link-lib <name>` for each `--link-lib`, in the order given;
- `manifest <sha256> <path>` for the `carrot.toml` of each package in the closure;
- `dir <sha256> <path>` for the `src/` directory of each package in the closure (the SHA-256 of its sorted `.ct`
  relative paths), so adding or removing a module file invalidates the cache;
- `source <sha256> <path>` for each source file on disk the front end read, hashed as it was checked, so the generated
  modules of a build script and the output of `bindgen` are sources too. Virtual in-memory modules (such as the
  generated `features` module) are recorded as `virtual <sha256> <path>`. The embedded standard library is not listed;
  the compiler identity covers it;
- `input <sha256|missing> <path>` for each build input: the files `embed` read, the inputs a build script declared, and
  the sources of a Rust crate (the same list `--emit-deps` writes);
- `rust-lib <sha256|missing> <name>` for each Rust shim library the program links. A system library is a name, not a
  file, so it reads as `missing`;
- `warnings <sha256|none>`: the SHA-256 of the rendered human warnings saved beside the fingerprint in
  `<name>.warnings` (or `none` when the build had no warnings).

The last line is `artifact <sha256>`, the SHA-256 of the executable. A path inside the entry package is written relative
to its directory, and any other path is written absolute. A path is resolved before it is written, so two spellings of
one file name it the same way. Hashes are of file contents, never of modification times.
Tests: `carrot_test_driver check_target` (the fingerprint's shape and lines; a relative and an absolute spelling of one package
share an entry); the unit test `publishing_moves_the_staged_program_and_records_it`.

**TG4. Freshness.** Before running the front end for a cacheable `build` or `run` of a package directory (without
`--locked`, `--const-steps`, `--emit-deps`, or non-default diagnostic formats when warnings were recorded), the driver
reads the existing fingerprint and re-verifies every recorded line on disk: compiler identity, host, profile, settings,
options, features, manifests, `src/` directory listings, source files, build inputs, Rust libraries, warnings file, and
the executable's `artifact` hash (issue #1122). When every line matches, the driver skips the front end, code
generation, and linking, replays any recorded warnings to standard error (unless `-q`), and copies or runs the cached
executable. Under `-v`, it prints `phase cache: the executable is up to date, so the front end, codegen, and link are
skipped`. Whenever anything changed — including a new `.ct` file in `src/`, a manifest or source edit, a build input, a
profile or flag change, or a different compiler build — the full front end runs; a type error fails the build and leaves
the cache untouched. The exception is an edit that changed only private function bodies of the program's dependencies:
the edited packages are checked and compiled, and the program is linked from the objects of its last build, which the
cache keeps beside the record `<name>.relink` (`spec/ctlib.md`, CL16).
Tests: `carrot_test_driver check_target` (a fast hit skips the front end; a new module file forces a rebuild; warnings replay on a
fast hit; a type error with a cached program leaves the cache untouched).

**TG5. Publishing.** A build that must link writes its program to `bin/<name>.staging-<pid>[.exe]` (or `test/`), in the
cache directory, which is created then. Then:

1. If the link fails, the staging file is removed, the cache is left as it was, and the build fails as a link failure
   does (exit status 2). Nothing is published for a failed link.
2. Otherwise the old fingerprint is removed first, so it never vouches for the new executable.
3. The staging file is renamed over the executable. If Windows reports a virus block or removal (225 or 226)
   while checking or publishing the executable, the build stops with status 2. It must not retry by linking again
   or copying the staging file. Tested by `windows_virus_errors_stop_cache_fallback`.
4. The new fingerprint is written under a temporary name and renamed into place. A failure here is not an error: the
   next build links again.

The fingerprint is written last, so an interrupted build never leaves a fingerprint that vouches for a missing or
unfinished executable. A staging file left by an interrupted build stays where it is; the next build does not remove it.
Tests: `carrot_test_driver check_target` (a failed link leaves no executable, no fingerprint, and no staging file; the next build
publishes); the unit test `a_failed_move_publishes_nothing`.

**TG6. Copying out.** The executable a command asked for is a copy of the cached executable: the `-o` file, the default
`./<name>` of `build`, or the temporary executable `run` and `test` start. A copy onto the cached executable itself is
nothing to do. A cache that cannot be created is not a failed build: the program links straight into its output, as an
uncached build does. Tests: `carrot_test_driver check_target` (a `target` file where the directory belongs still builds and runs).

**TG7. When a rebuild happens.** The program is linked again when any of these holds:

- there is no executable, or no fingerprint;
- the fingerprint's body differs from this build's: an input in TG3 changed, was added, or was removed. This includes a
  changed compiler, a changed flag, a changed manifest, a changed source, a changed path dependency, and a changed build
  input;
- the executable does not hash to the `artifact` line (it was truncated, replaced, or damaged).

Modification times are not inputs: touching a file without changing it is a hit. The output path is not an input.
There is one executable per profile and kind, so a build whose inputs differ from the last cached build replaces it,
and going back to an earlier source or to other flags links again. Keeping several executables per profile is not done.
Tests: `carrot_test_driver check_target` (each case above, with the broken linker proving the link happened); the unit test
`a_changed_executable_or_fingerprint_is_not_fresh`.

**TG8. What is not an input.** These change the executable's bytes or the command's output, but not what the program
does, so they do not rebuild: the linker (`CARROT_CC`, `CARROT_LD`), the number of object files the code is split into
(`CARROT_CODEGEN_UNITS`), the thread count (`-j`), the compile-time step budget (a budget that is too small fails the
front end, which always runs), the diagnostic options, the program's arguments, and `carrot.lock`. The lockfile's commits
are checked out into the Carrot home and their files are sources, so the lockfile adds no input of its own.
Tests: `carrot_test_driver check_target` (a build with a broken `CARROT_CC` still hits).

## The object cache

Issue #243. The artifact cache above skips code generation when nothing changed. The object cache makes a build that
did change cheaper: each codegen unit's object file (`crates/carrot_codegen/src/split.rs`, issue #334) is kept under
a hash of its module, so only the units whose code changed are optimized and compiled again. The linker still runs
whenever the artifact cache misses. Code generation covers the whole program except the libraries' compiled code
(`spec/ctlib.md`, CL14). Each function the program compiles is owned by one unit, chosen by a hash of its symbol, and
each unit is lowered from the typed tree into an LLVM module of its own and compiled, on `-j` threads
(`crates/carrot_codegen/src/partition.rs`, issue #1483). A build that reads the whole module (`-g`, `--sanitize`,
instrumentation, `--emit` of IR, bitcode, or assembly, a library, and the libraries' archives) lowers the program into
one module and cuts it into units instead (`split.rs`). The object cache sits on top of either; it does not change
them.

**TG11. Where.** A cacheable build (TG2) keeps the objects of its units in `<package>/target/carrot/<profile>/objects/<kind>/`
(`kind` is `bin` or `test`, as in TG1), one file per unit named `<key>.o` (`<key>.obj` with MSVC), where `<key>` is
the 64-hex-digit hash of TG12. A build that is not cacheable never reads or writes it. So `-g`, `--emit`, `--pgo-use`,
bench, fuzz, one-file targets, and every build that always uses one unit for its own reasons (`--lto`, `--sanitize`,
`--pgo-generate`) do not use it.
Tests: `carrot_test_driver check_target` (the layout; a debug build writes no objects).

**TG12. The key.** The key hashes, in order: the format (`carrot-object-v1`), the compiler's identity (TG3's
`compiler` line), the optimization level, the target triple, and the unit's module as LLVM bitcode, taken after the
unit has been lowered (or cut out of the whole module) and before the optimizer runs. That module is the whole input of the
optimizer and the backend, so equal keys give equal objects. It contains the unit's own functions, a declaration of
everything another unit owns, and in a release build the small functions of other units that may be inlined; it also
carries the panic messages' file names and line numbers. Hashes are of contents, never of modification times.
Settings that change the code (debug assertions, overflow checks, per-package overrides) are already in the module, and
the linker and the thread count are not inputs (TG8).
A string constant is named by its contents, not by its place among the program's literals, so a literal added to one
function leaves the other units' modules as they were (issue #1483).
Tests: `carrot_test_driver check_target` (an edit that does not change the generated code reuses every object; a string
literal added to one function, on a line it already has, reuses the object of every other unit).

**TG13. A hit.** The unit's object is copied from the cache to where the unit's object would have been written, and the
optimizer and the backend do not run for that unit. The cached file is not rewritten. A build whose units all hit writes
the same executable as one that compiled them.
Tests: `carrot_test_driver check_target` (a trailing comment keeps every object's name, bytes, and modification time; the program
prints what it printed).

**TG14. A miss.** The unit is compiled and its object is stored under its key: written to a temporary name in the cache
directory and renamed, so an interrupted build or two builds at once never leave a half-written object under a key. A
cache that cannot be created or written is a miss, never a failed build.

**TG15. What a change rebuilds.** An edit to one function changes the module of the unit that owns it, and of any unit
that inlined it in a release build; every other unit's key is the same, so only those units are compiled. A function's
unit is chosen by a hash of its symbol, not by its place or size (issue #1483), so adding, removing, or growing a
function moves no other function; an edit that changes the number of units, which follows the size of the program,
rebuilds every unit. After a
build the cache keeps exactly the objects that build used and removes the others, as TG7 keeps one executable: going
back to an earlier source compiles again.
Tests: `carrot_test_driver check_target` (an edit to one function keeps the objects of other units, and the objects of the
earlier build are gone).

**TG16. Constant evaluation.** Evaluation results are not cached themselves (CE11): the front end always runs and its results are
in the module, so a result that changes changes the key of the units it reaches.

## Notes

**TG9. What dependencies share.** Git dependencies are shared through the Carrot home's checkouts (PKG3 in
`spec/packages.md`), and the checked and compiled form of every library, dependencies included, through the user's
library cache (`spec/ctlib.md`, CL13, CL14). What is in `target/carrot` is the package's own: its programs, its objects,
the per-package build script cache (BS5), and the Rust shims (RI8).

**TG10. Concurrent builds.** Two builds of one package may run at once. Each stages under its own process id, and the
last publish wins; two builds of the same inputs publish the same program. A rename over an executable that another
process is reading can fail on Windows; the build then copies its staged program to its output instead (TG5, TG6).

**Not done.** There is no `carrot clean`, and staging files of interrupted builds are not removed. Bench, fuzz, and
debug builds are not cached (TG2). There is no `--offline` mode, and there are no workspaces or registries to publish
to, so the parts of the issue's verification that name them do not apply to this compiler.
