# Packages: dependencies, `carrot.lock`, and `carrot add`

A package's `carrot.toml` names its dependencies; a dependency comes from a directory (`path`), from a git
repository (`git`), or from the official packages that ship with the compiler (`use <name>`), and `carrot.lock`
records the exact packages a build used, so the same checkout builds the same program tomorrow and on another
machine. `carrot add` edits the manifest and the lockfile together (stage 3; issues
#238 and #239). Features, dev-dependencies, and platform-specific dependencies (issues #340 and #341) select which of
those dependencies a build loads (PKG19-PKG33). The manifest schema (PKG51), lockfile versioning and merges
(PKG52), publish checks (PKG53), the semver lint (PKG54), `carrot remove` and the `carrot add` tables (PKG55),
the registry index (PKG56), `[patch]` overrides (PKG57), and the actionable-error rules (PKG58) are issues
#355-#361, #364, and #383. This file is the exact behavior, with a rule ID for each point and the tests that cover it.

The pieces live where the behavior belongs: the manifest parser and the lockfile format in the package loader
(`crates/carrot_query/src/package.rs`, `crates/carrot_query/src/lockfile.rs`), which reads a git dependency from the
checkout the lockfile pins and never fetches; resolution, the git cache, the checksum, and `carrot add` in the new
crate `carrot_pkg` (`git.rs`, `resolve.rs`, `add.rs`, `sha256.rs`); and the command line in the driver
(`crates/carrot_driver/src/add.rs`, and `sync_dependencies` in `main.rs`). The black-box check is
`carrot_test_driver check_packages`, run by every CI job with a built driver; `crates/carrot_pkg/tests/git.rs` and the unit
tests of both crates run under `cargo test --workspace`.

## The decisions

- **Three sources now, a registry later.** The design document says dependencies come "from a path or a git URL; a
  central registry is a later possibility". A `version` with no `path` or `git` is an error that says there is no
  registry yet (PKG2, PKG11), so the syntax is free for one. The third source is the official packages (PKG15): the
  formats and other libraries that live in this repository's `packages/` folder and ship with the compiler, so
  their version is the compiler's version and `use json` needs no registry, no network, and no manifest line.
- **Git is run, not linked.** Resolution runs the `git` executable, as cargo can. No new Rust dependency, and every
  URL form and credential helper git understands works.
- **The lockfile pins commits and hashes files.** A commit id already names a tree, but a checkout in the cache is
  just files on disk; the SHA-256 checksum proves they are still the files that commit had (PKG7). A path package
  is part of the same checkout as the entry package, so it is not hashed: hashing it would make every edit a stale
  lockfile. An official package is hashed too, because its files belong to the compiler, not to the checkout: a
  different compiler brings different files, and the lockfile says so (PKG17).
- **A path-only graph needs no lockfile.** There is nothing to pin, so a build does not create one, which keeps the
  example and test packages free of generated files. A graph with a git or an official package has something to
  pin, so a build writes one. Once a lockfile exists (or `carrot add` writes one) it is kept current (PKG6).
- **Every build keeps the lockfile current; `--locked` turns that into a check.** Like cargo: a build rewrites a
  lockfile that no longer matches the manifests, and `--locked` (for CI) fails instead and says why (PKG8).

## Manifest dependencies

**PKG1. A path dependency.** `name = { path = "../lib" }`, or the shorthand `name = "../lib"`: the package in that
directory, relative to the manifest that names it. `name` is how `use` reaches it; the package's own name comes from
its `[package] name`, and package names are unique in a graph. Tests: `carrot_test_driver check_packages`, the loader's unit
tests (`dependency_forms`).

**PKG2. A git dependency.** `name = { git = "<url>" }` builds the repository's default branch; at most one of
`branch = "<b>"`, `tag = "<t>"`, and `rev = "<commit>"` picks another commit. The repository's root is the package
unless `subdir = "<dir>"` selects a repository-relative subdirectory containing `carrot.toml` (so multiple
independently named packages can be used from one pinned repository commit). `subdir` is normalized with `/`
separators (dropping redundant `.` and empty segments); empty, root-only (`.`), absolute, NUL-containing, or
`..`-escaping paths are errors, and symlink escapes or missing/non-directory paths inside the checkout are rejected
with a diagnostic naming the selector. `path` and `git` together, two references, a reference or `subdir` without
`git`, an empty URL, and a table with neither source are errors naming the manifest line; a table with only `version`
says that there is no package registry yet. An unknown key in a dependency table is an error naming it, with the
closest known key as a suggestion (PKG51): a manifest written for a newer compiler therefore fails here rather than
being half-read. A script's inline manifest (`spec/scripts.md`, SC3) and `[rust.crates]` take only paths. Tests: the
loader's unit tests (`git_dependency_forms`, `invalid_dependency_tables_are_rejected`,
`scripts_and_rust_crates_take_only_paths`), `crates/carrot_query/src/lockfile.rs`
(`git_subdir_round_trips_and_distinguishes_packages`, `normalize_git_subdir_validates_and_normalizes`,
`git_package_dir_checks_existence_directory_and_escapes`), `crates/carrot_pkg/tests/git.rs`
(`monorepo_subdirectories_at_one_pinned_commit_are_added_locked_and_loaded`).

**PKG3. The git cache.** Git dependencies are kept under the Carrot home (`CARROT_HOME`, otherwise the platform's
application-data directory; `spec/scripts.md` SC6): `git/db/<key>` is a bare clone of the repository, and
`git/checkouts/<key>/<commit>` holds one commit's files, without a `.git` directory. `<key>` is the repository's last
path segment and a hash of its URL. A clone or checkout is written beside its final name and renamed, so an
interrupted one is never mistaken for a finished one. Git runs with line-ending conversion off, so a checkout has the
committed bytes on every platform. Tests: `crates/carrot_pkg/tests/git.rs`, `carrot_test_driver check_packages`.

**PKG4. Resolving a reference.** A reference that the lockfile does not pin resolves now: the bare clone is fetched
(every branch and tag), then the default branch is the clone's `HEAD`, a branch is `refs/heads/<b>`, a tag is
`refs/tags/<t>`, and a rev is any commit name git accepts (a rev the clone already has needs no fetch). A reference
the repository does not have is an error: `<url> has no tag nope`. Tests: `carrot_test_driver check_packages`.

## `carrot.lock`

**PKG5. The format.** The lockfile sits beside the entry package's `carrot.toml`, or, for a member of a
manifest-level workspace, beside the *workspace root's* manifest: one lockfile records the whole workspace graph
(`spec/workspaces.md`, WS14). It is a TOML file that carrot
writes and reads itself: a header comment, `version = 1`, and one `[[package]]` table per package of the graph, the
entry package included, sorted by name:

```toml
# carrot.lock: the exact packages this package builds with. It is generated by carrot;
# do not edit it by hand.
version = 1

[[package]]
name = "app"
version = "0.1.0"
dependencies = ["colors", "greet"]

[[package]]
name = "colors"
version = "1.0.0"
git = "https://example.com/colors.git"
tag = "v1"
commit = "4f6c0a7e4f1f1d3f0f2b8f9a5c1e7d2b3a4c5d6e"
checksum = "sha256:9b0c6f..."
dependencies = []

[[package]]
name = "greet"
version = "0.2.0"
dependencies = []
```

`version` is the package's `[package] version` and is left out when it has none; `dependencies` lists package names
(not `use` names). A git package also records its `git` URL, the `branch`, `tag`, or `rev` the manifest asked for
(none for the default branch), the normalized `subdir` when the dependency selects a repository subdirectory (left
out for root packages), the full `commit`, and the `checksum`. An official package records
`source = "official"` and the `checksum` (PKG17). Rendering is deterministic, so two lockfiles
of one graph are the same text. Tests: `crates/carrot_query/src/lockfile.rs` (`render_is_the_documented_text`,
`parse_reads_what_render_writes`), `carrot_test_driver check_packages` (golden lockfiles).

**PKG6. When the lockfile is written.** Before a package directory is loaded, `build`, `run`, `test`, `bench`,
`check`, and every other command that compiles a package resolve its graph. The lockfile is written when it exists
and no longer matches, or when there is none and the graph has a git or an official package. A graph of path
packages with no lockfile gets none; `carrot add` always writes one. A one-file target, a script, and the language server never write
a lockfile. Tests: `carrot_test_driver check_packages`, `resolve.rs` (`a_path_graph_resolves_to_sorted_packages`).

**PKG7. Pinning and the checksum.** A git dependency whose repository and reference the lockfile records builds
that commit: it is checked out if the cache does not have it (fetching it if needed), and a moved branch changes
nothing until the lockfile no longer pins it. The checksum is `sha256:` and the hexadecimal SHA-256 of every file of
the checkout except the top-level `.git` and `target` directories (build-script output) and the `carrot.lock` of the
package or of any nested package (generated metadata, not source; leaving it out means refreshing one lockfile does
not change the checksums other lockfiles record for that package), in byte order of their `/`-separated relative
paths, each contributing its path, a NUL, its length in decimal, a NUL, and its bytes. A checkout whose checksum
differs from the lockfile's is an error, with or without `--locked`, that says to delete the checkout so it is fetched
again. A lockfile written before this exclusion, whose checksum included the package's own `carrot.lock`, is still
accepted for its pinned commit and is rewritten to the current checksum on the next build without `--locked`; with
`--locked` it is reported as out of date. Tests: `carrot_test_driver check_packages`, `crates/carrot_pkg/tests/git.rs`,
`resolve.rs` (`checksums_cover_paths_and_contents_but_not_build_output`,
`checksums_ignore_the_packages_own_top_level_lockfile`).

**PKG8. `--locked` and `--frozen`.** `carrot build`, `run`, `test`, `bench`, and `check` take `--locked`: a
lockfile that would change is an error (exit status 1) that names every difference, and nothing is written.
`--frozen` is `--locked` plus `--offline` (PKG52): the build may neither rewrite the lockfile nor touch the
network:

```text
error: carrot.lock is out of date with carrot.toml, and --locked/--frozen forbids updating it:
  - `greet` is version 0.2.0 but carrot.lock records 0.1.0
run the command without --locked, or run `carrot update`, to update carrot.lock
```

The differences are a package missing from the lockfile, a package no longer in the graph, a changed version, a
changed source (path, git with its URL and reference, or official), a different commit, an official package whose
files are not the ones the lockfile pinned (PKG17), and changed dependencies. A git dependency the
lockfile does not record fails before anything is fetched. Without a lockfile, `--locked` passes for a path-only
graph (there is nothing to pin) and fails for one with a git or an official package. Tests: `carrot_test_driver check_packages`, `resolve.rs`
(`an_existing_lockfile_is_kept_current_and_locked_reports_why`, `differences_name_each_change`).

**PKG9. The loader reads the lockfile.** The package loader finds a git dependency in the checkout of the commit the
entry package's lockfile records for its repository and reference, everywhere in the graph. A git dependency the
lockfile does not record, or whose checkout is missing, is a load error that says to run `carrot build`; the loader
itself never runs git. Only an active dependency is loaded (PKG30), so only an active one needs its checkout. Tests: `crates/carrot_pkg/tests/git.rs`.

**PKG10. A lockfile from elsewhere.** A malformed lockfile is an error naming its line; a lockfile with another
format `version` is refused (`lockfile format version 2 is not supported`) and never overwritten. Keys the compiler
does not know are ignored. Tests: `lockfile.rs` (`malformed_lockfiles_are_rejected_with_a_line`,
`unknown_keys_are_ignored`), `carrot_test_driver check_packages`.

## `carrot add`

```text
carrot add [<name>] --path <dir> [--dev] [--optional] [--version <req>] [--features <list>]
             [--no-default-features] [--manifest-path <path>]
carrot add [<name>] --git <url> [--subdir <dir>] [--branch <b> | --tag <t> | --rev <commit>] [--dev] [--optional]
             [--version <req>] [--features <list>] [--no-default-features] [--manifest-path <path>]
carrot remove <name> [--manifest-path <path>]
```

The table and extras flags are PKG55; `remove` is defined there too.

**PKG11. The command line.** Exactly one of `--path` and `--git`; at most one of `--branch`, `--tag`, and `--rev`,
and only with `--git`; `--subdir <dir>` selects a repository-relative package directory and requires `--git`. `<name>` is the `use` name and defaults to the dependency's package name; it must be an
identifier that is not a reserved word and not `std`. A bare name with neither source is refused: if it is an
official package, the usage error says official packages are not declared and `use <name>` loads it (PKG15);
otherwise, it says there is no package registry yet, names the official packages (or says there are none), and asks
for `--path` or `--git`. `--manifest-path` names the `carrot.toml` to edit or its directory; without it, the nearest
`carrot.toml` at or above the working directory. Usage errors exit 2 and `--help` exits 0. Tests:
`carrot_test_driver check_packages`, `crates/carrot_driver/src/add.rs` unit tests.

**PKG12. The manifest edit.** `--path` is relative to the working directory and is written relative to the
manifest, with `/` separators: `greet = { path = "../greet" }`. `--git` writes the URL and the reference as given:
`colors = { git = "<url>", tag = "v1" }` (with `subdir = "<dir>"` when `--subdir` is given). The line goes after the last entry of `[dependencies]`, or the section is
appended to the end of the file; a dependency of the same name has its line replaced in place. Every other line,
comment, and blank line stays, and a file with `\r\n` line endings keeps them. Tests: `add.rs` unit tests,
`carrot_test_driver check_packages` (golden manifests).

**PKG13. Resolution and the report.** The dependency is resolved (a git reference to a commit, which is checked
out), it must be a package (a `carrot.toml` at its root), and the whole graph is then resolved against the new
manifest, keeping every commit the lockfile already pins except the added dependency's, which builds the commit
just resolved (so adding a branch dependency again moves it to the branch's head). Then `carrot.toml` and `carrot.lock` are written and one
line is printed: `Added dependency `greet` (path ../greet)` or `Added dependency `colors` (git <url>, tag v1,
commit 4f6c0a7e4f1f)`; `Replaced` when the name was already a dependency. Tests: `carrot_test_driver check_packages`.

**PKG14. A failed `add` changes nothing.** A missing path, a directory that is not a package, a reference the
repository does not have, an invalid name, a package that would depend on itself, and any error resolving the graph
exit 1 and leave `carrot.toml` and `carrot.lock` as they were. Tests: `carrot_test_driver check_packages`.

## Official packages

The packages in this repository's `packages/` folder (formats such as `json` and `toml`, and later libraries) are
official: each is an ordinary Carrot package with its own `carrot.toml` and `src/`, and they ship with the compiler
(the release archive and the installers put the folder beside the executable, PKG16). They are part of the standard
library's surface: a source imports one with `use <name>` and needs no `[dependencies]` entry (PKG15). Their version
is the compiler's version.

**PKG15. The official source.** An official package is never declared in `carrot.toml`: `name = true`,
`name = { official = true }`, and every other attempt to name one in a dependency table are errors that say how to
reach it instead:

```text
error: carrot.toml:4: dependency `json`: official packages are not declared in `carrot.toml`; `use json` loads it
```

**Implicit official dependencies.** A package that writes `use json` reaches the official `json` with no
`[dependencies]` line; the same holds with `use json.{Value}`, `use json as j`, and `priv use json`. The compiler
reads every `.ct` file under each loaded package's `src/` and keeps the first name of every `use` declaration that is
an official package, is not a path or git dependency the manifest already declares under that name, is not the
package's own name, and is not one of the package's own top-level modules (a local `src/json.ct` wins). Each such name
becomes a dependency of the package with default features. The module a `use` binds hides a prelude value of the same
name in that module: after `use args`, `args.Command.new("x")` names the package's type, not a field of `std.env`'s
`args()` function, which stays reachable as `env.args()` (test `m08_modules/unit/src/use_hides_prelude_value.ct`). Only the packages a
source imports join the build: an official package the program never imports is not loaded, checked, linked, or
pinned. A one-file target is scanned by its own text. A module produced by a build script is
not on disk when the package is loaded, so a generated module cannot bring an official package in on its own; a
hand-written file of the package that imports it loads the package for all its modules (PKG18).

An official package may import another the same way: `http`'s source writes `use tls`, so a program that uses `http`
has `tls` in its graph, pinned in `carrot.lock` beside `http` (both with `source = "official"` and their own
checksums), and links `tls`'s native libraries (PKG34); the program names `tls` itself only to `use` its types.
A script's inline manifest (`spec/scripts.md`, SC3) and `[rust.crates]` take only paths. A version string alone stays
reserved for a future registry (PKG2). Package names are unique in a graph (PKG1), so an official package and a path
or git package of the same name cannot be used together. Tests: the loader's unit tests
(`official_packages_are_not_declared`), `carrot_test_driver check_packages`, `carrot_test_driver check_http` (the lockfile of a program
that uses `http` pins `tls` too).

**PKG16. Where the official packages are.** The first of these that is a directory is the root; each of its
subdirectories that has a `carrot.toml` is the official package of that name, and no later place is searched:

1. the directory `CARROT_PACKAGES`, when the variable is set (and then only that one, so a mistyped value finds no
   packages instead of silently finding the installed ones);
2. `packages/` beside the directory of the `carrot` executable (`<exe dir>/../packages`: the installed layout is
   `bin/carrot` and `packages/`);
3. `packages/` in the directory of the executable (`<exe dir>/packages`: an unpacked release archive);
4. in a debug build of the compiler only, the `packages/` folder of the repository the compiler was built from
   (a build from a checkout needs no setup; a release build embeds no build path, so releases stay reproducible).

The loader and the resolver look the same way, so what resolves is what loads. An official dependency when there is
no root is an error that lists the places looked in. Tests: the loader's unit tests
(`official_roots_are_searched_in_order`), `carrot_test_driver check_packages` (which sets `CARROT_PACKAGES` to a fixture
folder, so it does not depend on the real packages), `carrot_test_driver check_release` (the archive and the installers).

**PKG17. Pinning an official package.** An official package is a package of the lockfile like any other, with
`source = "official"` instead of a `git` origin, and a `checksum`: the SHA-256 of its files computed as PKG7 does,
from the compiler's directory for it (leaving out the package's own `carrot.lock` and those of any nested packages,
so refreshing one lockfile does not change the checksums in others). A graph with an official package has something to pin, so a build writes the
lockfile when there is none (PKG6). The files are not immutable the way a checkout is (a newer compiler brings
newer packages), so a checksum that differs is not an error in itself: it is a difference like a changed version.
A build without `--locked` rewrites the lockfile; `--locked` fails and says that the official package is not the
one `carrot.lock` pinned. An official package a source imports implicitly (PKG15) is a dependency of the graph just
like a declared one, so the lockfile pins it too, and the entry package's own `dependencies` list names it. Tests:
`carrot_test_driver check_packages` (golden lockfile, `--locked`, and the implicit dependency),
`carrot_test_driver check_lockfiles` (every committed lockfile under `packages/`, `tests/`, and `benches/` is
current, excluding fixtures that are stale on purpose by name), `lockfile.rs` (`render_is_the_documented_text`),
`resolve.rs` (`an_official_package_is_pinned_by_its_files`,
`checksums_ignore_the_packages_own_top_level_lockfile`).

```toml
[[package]]
name = "json"
version = "0.1.0"
source = "official"
checksum = "sha256:3d5f1c..."
dependencies = []
```

**PKG18. The missing-dependency help.** A `use` of a name that resolves to nothing, when the name is an official
package that the importing package does not load, keeps its error (E0002, `unknown module `json``) and gains a help
line: `` `json` is an official package: `use json` in a hand-written file of this package loads it for the whole
package (a generated module cannot load it on its own) ``. An ordinary `use` no longer reaches this, because the scan
of PKG15 loads the package; it happens when the only reference is in a module a build
script produced. The dependency edge belongs to the package, not to one module, so once any hand-written file imports
the package, a generated module may use it too. A one-file target and a script have no other file to add it in, so
they get no such help. Tests: `carrot_test_driver check_packages`, the checker's unit tests
(`unknown_module_names_an_official_package`).

## Cleaning, packaging, vendoring, and offline builds

The package tools are `carrot clean`, `carrot package`, `carrot vendor`, and the `--offline` flag. They live in the
driver (`clean.rs`, `pack.rs`, `vendor.rs`) over the new modules of `carrot_pkg` (`archive.rs` for the archive and its
file selection, `vendor.rs` for the copies, and `git::restore` for offline checkouts). The black-box check is
`carrot_test_driver check_package_tools`; `crates/carrot_pkg/tests/vendor.rs` and the unit tests of `archive.rs` run under
`cargo test --workspace`.

**PKG19. `carrot clean`.** `carrot clean [<dir>] [--cache]` removes the `target` directory of the package in `<dir>`
(default: the working directory), which holds everything a build writes: executables, generated modules and build
script output, and the test, bench, and documentation output. `<dir>` must hold a `carrot.toml`; otherwise the command
exits 1 and says so. It prints `Removed <path>`, or `Nothing to remove: <path> does not exist`. With `--cache` it also
removes `cache/` (compiled single-file scripts, `spec/scripts.md` SC6) and `git/` (the git cache, PKG3) under the
Carrot home, and prints each path it removed. It never removes `vendor/` (PKG23): that copy is what an offline build
needs. Cleaning a cache costs only time: the next build fetches or recompiles what it needs. Tests:
`carrot_test_driver check_package_tools`.

**PKG20. `carrot package`.** `carrot package [<dir>]` writes an archive of the package to
`target/package/<name>-<version>.tar` (a USTAR tar, uncompressed; an existing archive is replaced) and prints
`Packaged <n> files into <path> (sha256:<hex>)`, the SHA-256 of the archive (`file` when `<n>` is 1). The package needs `[package] version`:
without one the command exits 1 and says so. The archive holds regular files only; a symbolic link among the selected
files is an error that names it. Tests: `carrot_test_driver check_package_tools`, `archive.rs` (`tar_header_layout`).

**PKG21. Which files are packaged.** Without `[package] include`, every file under the package directory is selected
except the top-level `.git`, `target`, and `vendor` directories. With `include = [...]`, only the files matching one of
its patterns are selected, and the top-level directories above are then not excluded by default (a pattern names
them). `exclude = [...]` removes the files matching one of its patterns from the selection. `carrot.toml` is always
selected, and `target/package/` never is. A pattern is a `/`-separated path relative to the package: `*` matches any
run of characters within one path segment, `?` one character, and `**` as a whole segment matches zero or more
segments. A pattern matches a file when it matches the file's path or the path of a directory containing it, so
`docs` selects `docs/a.md`. Both keys are one-line arrays of strings (`include = ["src/**", "README.md"]`); an empty
pattern, a pattern that starts with `/`, or a value that is not an array of strings is an error naming the line. Tests:
`archive.rs` (`patterns_match_segments_and_directories`, `selection_defaults_and_overrides`),
`carrot_test_driver check_package_tools`.

**PKG22. Reproducible archives.** The same tree gives the same bytes on every host and at every time. Entries are
sorted by their path's bytes; directories have no entries of their own; every header has mode `0644`, uid and gid `0`,
empty user and group names, modification time `0`, no device numbers, and no PAX extension. A path of up to 100 bytes
is the name; a longer one is split at a `/` into a prefix of up to 155 bytes and a name of up to 100 bytes, and a path
that fits neither is an error naming the file. The archive ends with two zero blocks. Tests: `archive.rs`
(`tar_header_layout`, `identical_trees_give_identical_bytes`), `carrot_test_driver check_package_tools` (repacking after the
modification times change gives the same checksum).

**PKG23. `carrot vendor`.** `carrot vendor [<dir>]` resolves the package's graph as a build does (writing
`carrot.lock` when it is missing or out of date), then copies every git package of the lockfile in full into
`<dir>/vendor/<name>/`: the files PKG7 hashes, that is everything except the top-level `.git` and `target` and
package `carrot.lock` files. Each copy's checksum must equal the lockfile's before the command succeeds. Official packages are not copied, because they ship
with the compiler, and path packages are read where they are, as always. The directory `vendor/` is carrot's: the
file `vendor/carrot-vendor.txt` lists the names it wrote (a header comment, then one name per line). A run removes the
directories that file lists and writes the current set. A `vendor/<name>` directory that the file does not list is an
error (exit 1) that says to move it aside: carrot never overwrites or removes what it did not write. A graph with no
git package prints `No git dependencies to vendor` and removes what an earlier run wrote. The success line is
`Vendored <n> packages into <path>` (`package` when `<n>` is 1). Like a build, vendoring fetches what the git cache lacks. Tests:
`crates/carrot_pkg/tests/vendor.rs`, `carrot_test_driver check_package_tools`.

**PKG24. `--offline`.** `carrot build`, `run`, `test`, `bench`, and `check` take `--offline`: the build contacts no
network. A git package the lockfile pins is read from the git cache when its checkout is there, as always; when it is
not, it is restored into the cache from `vendor/<name>` (PKG23), and the restored files are checked against the
lockfile's checksum like any checkout (PKG7). When neither has the checkout, the command exits 1 and names both places
and says to run `carrot vendor` with network access. A git dependency the lockfile does not record is an error under
`--offline`, because a reference cannot be resolved without the network. `--offline` combines with `--locked`.
Tests: `crates/carrot_pkg/tests/vendor.rs`, `carrot_test_driver check_package_tools` (the build succeeds after the cache and the
source repository are deleted, and fails without a vendored copy).

Doc tests inherit these lockfile and network settings (#1783): each generated doc-test package is seeded from the
documented package's pinned lockfile (its workspace root's, or its own), resolved into a temporary lockfile without
rewriting the project's `carrot.lock`. Its examples therefore build from the same pinned git commits as the package's
ordinary tests, `--locked`/`--offline`/`--frozen` apply to their resolution, and a missing cached checkout is a setup
failure (exit 1, before any test is reported) rather than a compile error a `compile_fail` example could accept.
Tests: `crates/carrot_driver/tests/build_tool_pkgs.rs` (`issue_1783_doc_tests_reuse_pinned_dependencies`).

## Dependency tables, features, and targets

A build selects a part of the graph the manifests describe: the dependencies its features enable, the dev-dependencies
of a test build, and the dependencies of its own platform. The lockfile does not change with that selection (PKG33).

**PKG25. The dependency tables.** A manifest has three kinds of dependency table: `[dependencies]` (every build),
`[dev-dependencies]` (the entry package's test, bench, and fuzz builds, PKG26), and
`[target.<platform>.dependencies]` or `[target.<platform>.dev-dependencies]` (the builds on the platforms the target
table names, PKG27). An entry
takes the source of PKG1-PKG2 (an official package is not a dependency source; PKG15), and the optional keys
`optional = true|false` (default `false`),
`default-features = true|false` (default `true`), and `features = ["a", "b"]` (default none). Other keys are
errors naming the key, with the closest known key suggested (PKG51). A name may be declared once per manifest, in any table: a second declaration is an error naming its line. `optional`
on a dev-dependency is an error, because a feature cannot enable a dev-dependency. A `features` list or a
`default-features` key is checked when the dependency is active (PKG30). Tests: the loader's unit tests
(`dependency_tables_are_parsed`), `carrot_test_driver check_features`.

**PKG26. Dev-dependencies.** The entry package's dev-dependencies are loaded by the builds that compile its tests:
`carrot test`, `carrot bench`, `carrot fuzz`, and `carrot check --tests`. In those builds they are visible to every module
of the entry package, as its normal dependencies are: a test names one by its package name (`testkit.answer()`), because
test items are stripped from a normal build while a module-level `use` would be read by every build. In every other
build of the entry package (`build`, `run`, and `check` without `--tests`) their sources are not loaded: not read, not
compiled, not checked, and not linked, so a dev-dependency whose source has a syntax error does not stop `carrot
build`. Their manifests are still resolved for the lockfile (PKG33), so a missing path, an unreachable git repository,
or a manifest that does not parse is an error in every build. A dependency's own dev-dependencies are never loaded, whatever the command: they are not part of the graph
a dependency contributes. Tests: `carrot_test_driver check_features`.

**PKG27. Target-specific dependencies.** A `[target.<platform>.<kind>]` table applies on the host the compiler runs on,
which is the target it builds for (`std/src/target.ct`). `<platform>` is a plain unquoted name: `windows`, `linux`,
`macos`, or `unix` (Linux and macOS). `<kind>` is `dependencies`, `dev-dependencies`, or `link`. Other target headers
(a quoted `[target.'cfg(...)'.<kind>]` table, a bare target triple, an unknown platform, or an unknown kind) are errors
reported with their manifest line; a quoted table that names one of the platforms suggests the plain header to write.
A dependency whose platform does not hold is not loaded, and its features and optional-ness do not matter (PKG30).
Tests: the loader's unit tests (`platform::tests::the_platforms_match_their_hosts`,
`platform::tests::unknown_platforms_are_errors`, `dependency_tables_are_parsed`,
`target_and_dev_dependencies_are_not_read_by_a_build`), `carrot_test_driver check_features`.

**PKG28. Declaring features.** The `[features]` table names the package's features: `name = ["item", ...]` lists what
enabling the feature turns on. A feature name is an identifier that is not a keyword, because it names a constant of the
`features` module (PKG32). An item is one of:

- the name of a feature of this package;
- `"dep:x"`, which enables the optional dependency `x`;
- `"x/feature"`, which enables `feature` in the dependency `x`, and enables `x` as well when `x` is optional;
- the name of an optional dependency, which enables it: every optional dependency is an implicit feature of its name.

`default` is the feature enabled by default (PKG29); it is an ordinary feature in every other respect, and a package
without it has no default features. A feature may enable features in a cycle. When the manifest is read, an item that is
none of these is an error naming its line (`feature `fast` enables `ok`, which is not a feature or an optional
dependency`); so is `dep:x` for a dependency that is not optional, `x/feature` for a name that is not a dependency, and
a dev-dependency named by any item. A feature named like an optional dependency is an error, because the two share one
constant. Tests: the loader's unit tests (`feature_tables_are_parsed_and_checked`), `carrot_test_driver check_features`.

**PKG29. Selecting features.** The features a build enables for the entry package are: `default`, when the package
declares it and `--no-default-features` is not given; the features `--features` names; and, with `--all-features`,
every declared feature and every optional dependency. `--features` takes a comma- or space-separated list and may repeat;
each item is as in PKG28, and an item naming a feature the entry package does not declare is an error (`package `app` has
no feature `x``). With `--all-features`, `--no-default-features` changes nothing. Tests: `carrot_test_driver check_features`.

**PKG30. Active dependencies and unification.** A dependency is active in a build when its table applies to the build
(PKG26), its platform holds (PKG27), and it is not optional or an enabled item names it (PKG28). An active dependency
enables its `features` list, and `default` unless `default-features = false`. Features unify across the graph: a package
has one feature set, the union of every request from the entry package and from every active dependent, and an enabled
feature stays enabled. Enabling a feature can activate an optional dependency and request features of another, so the
set is a fixed point: it is computed until no package gains a feature or a dependency. A request for a feature the
dependency does not declare is an error, naming the dependency and the feature, when the dependency is active; a request
for an inactive dependency is ignored. Dependency cycles in the active graph are errors (PKG1). Tests: the loader's unit
tests (`features_unify_across_the_graph`; `target_and_dev_dependencies_are_not_read_by_a_build` for an inactive
request), `carrot_test_driver check_features`.

**PKG31. The command line.** `build`, `run`, `check`, `test`, `bench`, and `fuzz` take `--features <list>`,
`--no-default-features`, and `--all-features` (PKG29). A one-file target (a single `.ct` file or a script) has no features:
these flags on one are an error with exit status 1. `carrot watch` passes them to each run it starts. Tests:
`carrot_test_driver check_features` (the flags and the refusal), `carrot_test_driver check_watch` (the pass-through).

**PKG32. The `features` module.** A package whose manifest has a `[features]` table, or an optional dependency, has a
generated module `features`. It is written in memory and holds one constant per declared feature and per optional
dependency, sorted by name, each true exactly when the build enables it:

```text
const default: bool = true
const fast: bool = false
const json: bool = true
```

A module's declarations are importable unless marked `priv`, and Carrot has no `pub` (`spec/grammar.md`), so the
constants carry no visibility word. Code reads one as `use features.fast` (or `use features` and then
`features.fast`), and in a compile-time `if` condition (`spec/const-eval.md`, CE4). The module is an ordinary module of its package: it is
checked and documented with it. A source module named `features` in such a package is an error, because the name is
taken: rename the module. A package with neither a `[features]` table nor an optional dependency has no such module,
and `use features` in it is an unknown module. Tests: the loader's unit tests
(`features::tests::the_module_lists_constants_sorted_and_once`), `carrot_test_driver check_features`.

**PKG33. The lockfile pins every package a build could use.** `carrot.lock` pins the potential graph, not the active one:
every dependency of every package the graph reaches, optional ones and every target's included, plus the entry package's
dev-dependencies and what they reach, but never a dependency's dev-dependencies (PKG26). Features, the platform, and the
command never change the lockfile, so one lockfile serves every platform and every feature set. Every build resolves the
potential graph, so a git dependency that is not active in a build is still fetched and checksummed (PKG8 applies to it)
and needs the network the first time, but it is not loaded. A package's `dependencies` field lists the names the walk
reaches from it: each of its normal, optional, and target dependencies, and, for the entry package only, its
dev-dependencies. A dependency's own dev-dependencies appear nowhere in the lockfile. Tests: `carrot_test_driver check_features`
(the golden lockfile), `resolve.rs` (`the_lockfile_pins_the_potential_graph`).
## Native libraries

**PKG34. The `[link]` table.** A package that calls a C library (through `extern "C"`, `spec/stdlib.md`) names it in its
manifest, so a program that depends on the package links it without a `--link-lib` of its own:

```toml
[link]
libs = ["z"]

[target.unix.link]
libs = ["ssl", "crypto"]

[target.windows.link]
libs = ["libssl", "libcrypto"]
```

`[link]` has one key, `libs`, an array of strings; any other key is an error that names it and its line. A name is a
library as `--link-lib` takes it: `ssl` becomes `-lssl` on Unix and `ssl.lib` with MSVC, and a value with a path
separator or a library or object file extension names that file as it is. A name that is empty, starts with `-`, or
contains a space is an error (`write ssl, not -lssl or a command line`). `[target.<platform>.link]` takes the plain
platform names of PKG27 (a bad platform is an error with its line) and applies on the platform the compiler builds for.
The tables are **additive**: a package's libraries on a platform are `[link]`'s followed by the matching target tables',
in file order, without duplicates; a target table does not replace `[link]`. There is no `search` key: a library in an
unusual place is found through the linker's variables (`LIBRARY_PATH`, `LIB`) or `CARROT_CC` flags.

A build links the libraries of **every package in its graph** (the entry package, dependencies, and what they reach, as
loaded by PKG25-PKG27 and PKG30, so an inactive optional or target dependency contributes nothing). They are merged,
without duplicates, into the list `--link-lib` makes, after the command line's and in dependency order, and the program
links them in `carrot build`, `run`, `test` (its doc tests and `--mutate`'s mutants included), `bench`, and `fuzz`. They are part of the build's cache fingerprint, so
changing a list relinks. `carrot check` and the other commands that do not link ignore the table. A package with no
`[link]` table is unchanged. A missing library is the linker's error, which names it. Tests: the loader's unit tests
(`link_tables_select_libraries_by_host`), `carrot_test_driver check_link` (a dependency's libraries reach the link and fail it by
name, a table for another platform does not, and the manifest errors), `tests/s3_tls/link` (the `tls` package builds and
runs against the system OpenSSL with no `--link-lib`).

## Binary targets and `carrot install`

**PKG35. Binary targets (`[[bin]]` and `src/bin/*.ct`).** A package may declare binary targets with `[[bin]]`
tables in `carrot.toml` (`name = "..."`, optional `path = "..."`) and by placing `.ct` files in `src/bin/<name>.ct` or
`src/bin/<name>/main.ct`, in addition to `src/main.ct` (whose binary name is `[package] name`). Files under
`src/bin/` are binary entry points, not library modules; when building one binary target, `src/main.ct` and the other
binary entry files are excluded so their `main` functions do not collide, while the package's remaining modules under
`src/` remain available.

**PKG36. `carrot install`.** `carrot install --path <dir>` or `carrot install --git <url> [--branch <b> | --tag <t> | --rev <commit>]`
builds the selected binary targets (`--bin <name>` or `--bins`, defaulting to all) in the `release` profile (or
`--profile <name>`) and copies the executables into `<root>/bin`. `--version <ver>` checks that the resolved package's
`[package] version` matches. Without `--force`, refusing to overwrite an existing binary in `<root>/bin` exits 1.
`--list` prints the installed packages recorded in `<root>/installed.toml`. A bare package name without `--path` or
`--git` reports that there is no package registry yet.

**PKG37. Install root, cache, `PATH`, and the standard library.** The install root is `--root <dir>`, then
`CARROT_INSTALL_ROOT`, then `CARROT_HOME` (or the platform application-data directory). Git sources are cached under
`<home>/git/` (removed by `carrot clean --cache`), and path sources build under their `target/` directory. Unless
`--no-modify-path`, `--root`, or `CARROT_NO_MODIFY_PATH` is set, `carrot install` adds `<root>/bin` to the user's `PATH`
(in `HKCU\Environment` on Windows, or the shell startup file on Unix) when it is not already present. Installed
binaries are self-contained with respect to `std`: the standard library (`std`, `alloc`, `io`, `fs`, etc.) and any
official packages are compiled statically into the executable, so no runtime `std` directory is needed. Tests:
`carrot_test_driver check_install` and `crates/carrot_driver/src/install.rs` unit tests.

## SemVer version requirements and solving

A dependency table (`path` or `git`) may include a `version = "<req>"` key specifying a Cargo-compatible SemVer 2.0.0
requirement (issue #344). A `version` alone without `path` or `git` remains an error until a package registry exists
(PKG2).

**PKG38. Requirement syntax.** `version` accepts `||`-separated alternatives (logical OR), each a comma-separated
list of comparators (logical AND) using caret (`^1.2.3`, or bare `1.2.3`), tilde (`~1.2.3`), wildcard (`*`, `1.*`,
`1.2.*`), exact (`=1.2.3`), and comparison (`>`, `>=`, `<`, `<=`) operators with full or partial versions. A version
satisfies a requirement when it satisfies every comparator of at least one alternative; an empty alternative or an
empty comparator is an error. Pre-release versions match only when, within the satisfying alternative, at least one
comparator explicitly names a pre-release tag on the same `major.minor.patch`. Malformed requirement syntax is a
manifest error naming the line. The official `semver` package (`packages/semver`, `spec/semver.md`) implements the
same grammar and matching rules, and both are checked against the fixtures in `tests/semver`. Tests:
`crates/carrot_query/src/semver.rs` (including `the_shared_fixtures_agree_with_the_carrot_package`),
`crates/carrot_driver/tests/version_solving.rs`.

**PKG39. Version solving, unification, and minimal-version selection.** The version solver (`crates/carrot_pkg/src/solver.rs`)
uses a deterministic backtracking constraint solver rather than a pure greedy pass (which fails on diamond constraints)
or a full CDCL SAT solver. Every package name in the graph is unified to a single version. When multiple candidate
versions satisfy all requirements, **minimal-version selection (MVS)** picks the lowest matching version by default.
Tests: `crates/carrot_pkg/src/solver.rs`.

**PKG40. Source precedence.** When the same package is available from multiple sources, precedence is
`path > git > official > registry`. Higher-precedence sources win before version selection runs. Tests:
`crates/carrot_pkg/src/solver.rs` (`source_precedence_prefers_path_over_git_over_registry`).

**PKG41. Conflict diagnostics.** When no version satisfies every requirement on a package (or a resolved `path`/`git`
package's `[package] version` is missing, invalid SemVer, or fails any dependent's requirement), resolution fails with
exit status 1 and a structured diagnostic naming the package, every dependent and its requirement, and the available
version(s). Tests: `crates/carrot_pkg/src/solver.rs`, `crates/carrot_driver/tests/version_solving.rs`.

## Content-addressed package cache and source replacement

**PKG42. Content-addressed package cache.** Extracted packages can be stored under `<CARROT_HOME>/cache/pkg/<sha256>/`,
keyed by their PKG7 tree checksum (`crates/carrot_pkg/src/cache.rs`). Writes are atomic (temp sibling + rename), and
reads verify the cached tree's checksum; a corrupt entry is removed automatically so callers can recover by re-fetching
or restoring from `vendor/`. Tests: `crates/carrot_pkg/src/cache.rs`.

**PKG43. Source replacement and mirrors.** `.carrot/config.toml` (or `<CARROT_HOME>/config.toml`, or `CARROT_CONFIG`)
may declare `[source.<name>]` tables with `replace-with = "<target>"`, pointing to a target with `directory = "<dir>"`
(vendored-source mode), `git = "<mirror-url>"`, or `registry = "<dir-or-url>"`. Checksums in `carrot.lock` are still
verified against the replaced source. Tests: `crates/carrot_pkg/src/source.rs`,
`crates/carrot_driver/tests/build_tool_pkgs.rs`.

## Updating, inspecting, and metadata

**PKG44. `carrot update`.** `carrot update [<dir>] [-p|--package <name>] [--dry-run] [--offline]` re-resolves one or
all git dependencies within their manifest requirements and updates `carrot.lock`. Updating a single package preserves
every other package's pinned commit. Tests: `crates/carrot_driver/tests/build_tool_pkgs.rs`.

**PKG45. `carrot tree`.** `carrot tree [<dir>] [--depth <n>] [--duplicates] [--invert <pkg>] [--edges <normal|dev|all>]`
prints the resolved dependency graph as a tree, deduplicating repeated subtrees with `(*)`. Tests:
`crates/carrot_driver/tests/build_tool_pkgs.rs`.

**PKG46. `carrot metadata`.** `carrot metadata [<dir>] [--format-version 1] [--no-deps]` emits machine-readable JSON
describing `workspace_root`, `target_directory`, `workspace_members`, `packages` (targets, features, dependencies), and
the `resolve` graph for editors and tooling. Tests: `crates/carrot_driver/tests/build_tool_pkgs.rs`.

## Registry authentication, publish, yank, and search

**PKG47. `carrot login` and credentials.** `carrot login <token> [--registry <name-or-url>]` stores credentials in
`<CARROT_HOME>/credentials.toml` (outside any repository, mode `0600` on Unix). CI environments may set
`CARROT_REGISTRY_TOKEN` instead. Tests: `crates/carrot_driver/tests/build_tool_pkgs.rs`.

**PKG48. `carrot publish`.** `carrot publish [<dir>] [--registry <dir>] [--token <token>] [--dry-run]
[--allow-dirty]` validates the publish metadata of PKG53 (`[package] version` as valid SemVer, a description and
a license), builds the reproducible archive (PKG20-PKG22), runs the semver lint of PKG54, verifies
authentication, rejects duplicate versions, and writes the archive and index entry to the registry. Tests:
`crates/carrot_driver/tests/build_tool_pkgs.rs`, `crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG49. `carrot yank`.** `carrot yank <name>@<version> [--undo] [--registry <dir>] [--token <token>]` marks a
published version as yanked (or unyanked with `--undo`) in the registry index. Tests:
`crates/carrot_driver/tests/build_tool_pkgs.rs`.

**PKG50. `carrot search`.** `carrot search [<query>] [--limit <n>] [--registry <dir>]` searches the registry index for
non-yanked packages matching `<query>` by name or description. Tests: `crates/carrot_driver/tests/build_tool_pkgs.rs`.

**PKG51. The manifest schema.** `carrot.toml` is parsed as the TOML subset this section defines, by the parser in
`crates/carrot_query/src/package.rs` (`parse_manifest_text`, `parse_document`). The hand-written minimal parser
and its unknown-key shortcuts are gone: an unknown section, an unknown key, a second definition of a section, or
a value of the wrong type is an error naming the manifest line, with the closest known name as a suggestion
(PKG58). The sections are `[package]`, `[dependencies]`, `[dev-dependencies]`, `[features]`, `[build]`, `[link]`,
`[lint]`, `[lib]`, `[rust]`, `[rust.crates]`, `[fmt]`, `[test]`, `[workspace]`, `[workspace.package]`,
`[workspace.dependencies]`, `[patch]` (PKG57), `[profile.<name>]` (and its `.package.<pkg>` form), the
`[target.<platform>.<kind>]` tables of PKG25/PKG27/PKG34, and the `[[bin]]` array. `[package]` has the keys
`name`, `version`, `carrot-version`, `edition`, `license`, `authors`, `description`, `repository`, `homepage`, `readme`,
`keywords`, `categories`, `include`, and `exclude`; `name`, `version`, `carrot-version`, `edition`, `license`, `description`,
`repository`, `homepage`, and `readme` are quoted strings, the rest arrays of quoted strings. `[build]` has only
`allow`, `[fmt]` only `exclude`, `[test]` only `tags`, `exclude-tags`, `parallel`, and `jobs`, `[rust]` only
`toolchain`, `[link]` only `libs` (PKG34), `[workspace]` only `members`, `exclude`, and `default-members`, and
`[[bin]]` only `name` and `path`. The tables whose keys are names in their own right — `[dependencies]` and its
kin, `[features]`, `[lint]`, `[lib]`, and `[rust.crates]` — stay open in their keys and are validated for those
keys by their own rules, as before; a dependency table's *value* keys are closed (PKG2, PKG25). `[workspace.package]`
may hold only the four inheritable keys (WS15). A value may span lines when its brackets are open (an array or
inline table over several lines is one logical line, reported at its first line); comments run to the end of a
line outside a string. Top-level dotted keys other than `name.workspace = true` are not part of the subset.
There is no `toml` crate dependency: the parser is the language's own, shared by the loader, the resolver, and
the tools that read a manifest without loading a package (`manifest_patches`, `manifest_profiles`). Tests: the
loader's unit tests (`manifest_schema_is_strict_with_spans_and_suggestions`,
`comments_are_ignored_but_unknown_sections_are_errors`), `crates/carrot_driver/tests/build_tool_issues.rs`.

`[tool.radish]` and its subtables are reserved for the offline Radish app stager (`spec/ui-platform.md`). The
compiler ignores their values: this namespace cannot declare dependencies, inherit workspace settings, or change
build configuration. Other unknown tool sections still fail the manifest check. The stager validates the values
when producing a bundle.

**PKG52. Lockfile versioning, merges, and `--frozen`.** The lockfile format version is `1` (PKG5): a lockfile
with another version is refused and never overwritten. Rendering is deterministic — packages sorted by name,
one `[[package]]` per package — so two lockfiles of one graph are the same text. When requirements change, the
next sync rewrites the lockfile (PKG6) unless `--locked` or `--frozen` forbids it (PKG8): `--frozen` is
`--locked` plus `--offline`, the reproducible-build flag pair. A merge of two lockfiles is read as one graph:
identical records for a package coalesce, a second bare `version = 1` header is kept once, and text merge
conflict markers (`<<<<<<<`, `=======`, `>>>>>>>`) are an error naming the line and the way out. Two different
records for one package are a conflict, reported with both records; the resolution is to keep one record and run
`carrot update`, never a silent pick. Whether to commit the lockfile: commit it for applications and workspace
roots (it is their reproducibility record); a library's lockfile is harmless to commit and is ignored by the
resolver of a package that depends on the library, which pins its own graph. Tests: `lockfile.rs`
(`merged_lockfiles_coalesce_identical_records`, `malformed_lockfiles_are_rejected_with_a_line`),
`crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG53. Publish checks and package metadata.** `carrot publish` requires, as errors naming the manifest line to
add: a valid SemVer `[package] version` (PKG48), a non-empty `description`, and a non-empty `license`. A
`repository` is a warning when missing or empty; a `readme` key must name a file that exists (an error), and a
missing `README.md` with no `readme` key is a warning. `[package] include`/`exclude` select the archive's files
as for `carrot package` (PKG21). Before packaging, the working tree must be clean: if the package directory is
in a git repository with uncommitted changes under it, the publish refuses, lists them (at most five, then a
count), and names `--allow-dirty`; a directory that is not a repository has nothing to be dirty against. A
version already in the registry — yanked or not — is rejected as a duplicate (PKG48). `--dry-run` writes nothing
to the registry and lists exactly what would be uploaded: the `Verified <name>@<version> (<checksum>)` line,
then `Would publish <n> file(s) to <registry>:` (or `(no registry is configured)`) and one indented relative
path per archived file, followed by any warnings on standard error. Tests:
`crates/carrot_driver/tests/build_tool_pkgs.rs`, `crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG54. Semver compatibility checking.** When a registry is configured and holds an earlier version of the
package being published, `carrot publish` compares the package's public API with that version's archive and
warns — it never fails the publish. The public API is the top-level declarations that are not `priv`: functions
by normalized signature, structs by field names and types, enums by variants, type aliases, and constants by
type (`crates/carrot_pkg/src/semver_check.rs`). Breaking means an item removed, a signature changed, a struct
field removed or retyped, or an enum variant removed or changed. The warning names the bump kind: a patch bump
(`1.2.3` -> `1.2.4`, and any `0.x` patch bump) or a minor bump at `>= 1.0` may not hide a breaking change; a
major bump, and a `0.x` minor bump, may. The previous version compared against is the greatest published
version below the one being published; with none, there is no warning. Tests: `semver_check.rs` unit tests,
`crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG55. `carrot remove` and the `carrot add` tables.** `carrot remove <name> [--manifest-path <path>]` (alias
`rm`) deletes the one manifest line declaring `name` — in `[dependencies]`, `[dev-dependencies]`, a
`[target.<platform>.<kind>]` dependency table, `[workspace.dependencies]`, or `[patch]` — preserving every
other line, comment, and blank line and the file's line endings, then re-resolves the graph and rewrites
`carrot.lock` when the graph pins anything or a lockfile exists, printing `Removed dependency \`<name>\` (from
[<section>])`. Removing a `[patch]` entry goes through the same edit. An undeclared name is an error listing the
declared dependencies with the closest suggested (PKG58); an official package's error says to remove the `use`
instead. A failed remove changes neither file. `carrot add` takes `--dev` (declare in `[dev-dependencies]`),
`--optional`, `--version <req>`, `--features <list>` (repeatable), and `--no-default-features`, for both
`--path` and `--git` sources; the extras are written into the one inline table. `--dev` with `--optional` is an
error, and an unparsable `--version` is an error before anything is written. There is no `--build`: a package's
`build.ct` is part of the package and uses its normal `[dependencies]`, so `--build` is refused with that
explanation rather than inventing a build-dependency table. Tests: `add.rs` unit tests,
`crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG56. The registry index and authentication.** A registry is a directory (a `file://` URL names one too):
`index/<name>.json` holds a JSON array of `{name, version, checksum, description, yanked, archive}` entries,
`owners/<name>.json` holds the package's JSON string array of owners (PKG60), and
`archives/<name>-<version>.tar` the reproducible archive of PKG20-PKG22. An `http://`/`https://` registry
is refused with that description and the directory form as the alternative; a sparse-HTTP index is a later
format, not this one. Authentication resolves in this order: `--token`, `CARROT_REGISTRY_TOKEN`, the token
`carrot login` saved for the registry (or `default`) in `<CARROT_HOME>/credentials.toml` (mode `0600` on Unix,
outside any repository), then `[registry] token` in the config of PKG43/BT5. The client commands that query the
index are `carrot search` (PKG50), `carrot info` (PKG62), `carrot owner` (PKG60), `carrot yank` (PKG49), and the
duplicate-version check of `carrot publish`;
consuming a registry package as a dependency is not part of v1 — a `version`-only dependency is still the error
of PKG2, and `carrot add <name>` by name still says there is no registry to look it up in beyond these commands.
Tests: `crates/carrot_driver/tests/build_tool_pkgs.rs`, `crates/carrot_driver/tests/build_tool_issues.rs`
(the HTTP refusal).

**PKG57. Dependency overrides: `[patch]`.** A `[patch]` table in the entry package's manifest, or in its
workspace root's (a virtual root's is read on its own), replaces a dependency wherever the graph reaches it:
`name = { path = "../fork" }` or `name = { git = "<url>", tag = "<t>" }`, keyed by package name. It matches a
dependency by its `use` name or by the name of the package its own source resolves to; the patched package must
really be that package, or resolution fails naming both. A patch entry takes only a `path` or `git` source —
`optional`, `default-features`, `features`, and `version` belong to the dependency it replaces. The same entry
from the entry package and its root is one override; two different sources for one package are ambiguous and an
error naming both manifests. The lockfile records the override: the package's entry carries `source = "patch"`
(and, for a git patch, its `git`/`commit`/`checksum`), and a patched graph is pinned even when it is otherwise
path-only (PKG6, PKG52). An entry no dependency reaches is a warning printed by the sync (`warning: \`[patch]\`
entry \`<name>\` ... is not used`), suppressed by `-q`; resolution still succeeds. The loader applies the same
override (it is how the patched package is found to load), so resolver and loader cannot disagree. Tests:
`resolve.rs` (`a_patch_replaces_a_dependency_and_unused_patches_warn`),
`crates/carrot_driver/tests/build_tool_issues.rs`, `lockfile.rs` (`a_patched_package_round_trips`).

**PKG58. Actionable errors and suggestions.** The build tool's errors explain the cause and name the command that
fixes it, in the compiler's diagnostic style (a span where the format has one, never a bare `file:line:` in
prose). The cases: a typo'd manifest key or section suggests the closest known name (`did_you_mean` in
`carrot_query::package`, editing distance two or a shared prefix); a missing dependency path names the manifest,
the path, and `carrot remove <name>`; a wrong binary, example, test, or bench target name lists the available
targets with the closest suggested; a stale lockfile names every difference and ends with the update command
(PKG8); a version conflict names every dependent and requirement (PKG41); an undeclared `carrot remove` name
lists the declared dependencies with the closest suggested (PKG55); a merge-conflicted lockfile says to keep one
record and run `carrot update` (PKG52); a publish missing metadata names the exact manifest line to add (PKG53).
Tests: the unit tests of each owning module and `crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG59. `carrot logout`.** `carrot logout [--registry <name-or-url>]` removes the named token from
`<CARROT_HOME>/credentials.toml`; with no registry it removes all saved tokens and deletes the file when empty. It does
not affect `CARROT_REGISTRY_TOKEN` or tokens in config files. Removing a token that is not saved succeeds and reports
that there were no saved credentials. Tests: `crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG60. `carrot owner`.** `carrot owner add <package> <owner>` and `remove` update a local registry's
`owners/<package>.json` list, and `owner list <package>` prints it. Add/remove require a token resolved like `yank`;
list does not. A package must exist in the registry index. Duplicate additions are idempotent; removing an absent
owner is an error. Tests: `crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG61. `carrot uninstall`.** `carrot uninstall <package> [--root <dir>]` removes the installed binaries recorded for
that package in `<root>/installed.toml` and removes the package record. The root is `--root`, `CARROT_INSTALL_ROOT`, or
the normal install home, using the same precedence as `carrot install`. Missing packages and filesystem failures are
errors; untracked files are never removed. Tests: `crates/carrot_driver/tests/build_tool_issues.rs`.

**PKG62. `carrot info`.** `carrot info <package> [--registry <dir>]` prints the latest non-yanked registry version,
description when present, checksum, and owner names when any are recorded. It requires no token. A missing package or
one with no non-yanked versions is an error. Tests: `crates/carrot_driver/tests/build_tool_issues.rs`.

## Not yet

- Official packages in a script's inline manifest.
- `carrot add --target <platform>`: declaring into a target table is by hand for now (the `--dev` table of
  PKG55 is written for you).
- Weak features (`dep?/feature`), and a resolver that does not unify features across the graph.
- Compressed archives, and `--offline` for `carrot add`. Vendoring copies no path packages.
- Doc tests build each example as its own package, so an example of a package with git dependencies resolves them
  for that example instead of reading the documented package's lockfile.

**PKG63. Minimum compiler version.** A package may declare `carrot-version` in its
`[package]` table:

```toml
[package]
name = "example"
carrot-version = "0.10.1"
```

This is a minimum, not a toolchain selection or an exact pin. It must be one full
SemVer version, not a range. A missing field imposes no minimum. The field cannot
be inherited from `[workspace.package]`. The running compiler checks each package
it loads for the build, including active direct and transitive dependencies,
before compiling source or running any build scripts. A failed requirement
reports the manifest, declaration line, package, required version and running
version. It works offline and never installs or upgrades a compiler.

Comparison uses SemVer precedence and the version reported by `carrot --version`.
Build metadata is ignored; `0.10.1-nightly.20261219` is older than `0.10.1`, while
`0.10.2-nightly.20261219` is newer than `0.10.1`. An explicit prerelease floor is
allowed. Use the toolchain configuration documented in [Toolchains](toolchain.md)
to select an installed compiler instead.
