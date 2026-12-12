#!/usr/bin/env python3
"""Checks `carrot new` and `carrot init` (stage 3, issues #228 and #354).

Needs a built driver. CARROT selects it, like tests/run_tests.py.

What it checks:
  * `carrot new app` creates exactly carrot.toml, src/main.ct, and .gitignore, with the documented contents, and
    prints one line naming the package;
  * the new package builds, runs, and prints its greeting (`carrot run`), and `carrot test` accepts it;
  * the executable `carrot build .` leaves in the package directory is covered by its .gitignore (the cached copy
    under `target/` is ignored by `/target/`, `spec/target.md` TG1);
  * an existing directory (empty or not), an existing file, and an existing package are refused with exit status 2,
    and the refusal leaves what was there untouched;
  * a nested path creates its parent directories and names the package after the last component;
  * an invalid name (not an identifier, a reserved word, `std`, no name) is refused with exit status 2 and creates
    nothing;
  * a missing name, an extra argument, and an unknown option are usage errors (exit status 2); `--help` exits 0;
  * `carrot new --lib` creates src/lib.ct instead of src/main.ct, with a .gitignore that covers only target/; the
    library's tests pass under `carrot test`, `carrot build` refuses it for lacking an entry point (the unchanged
    error), and a program that `use`s it runs (`carrot add --path`); `--lib` with `--bin` is a usage error that
    creates nothing;
  * `carrot init [<dir>]` writes the package into an existing directory and keeps its other files (the golden
    contents, the working directory by default, `..` named by its real name, `--lib`, and the program it writes runs);
  * `carrot init` refuses, before writing anything, when carrot.toml, the root module of its kind, or .gitignore
    already exists, when the directory does not exist or is a file, when `src` is a file, and when the name is
    invalid; the command line errors are the same as `new`'s.
"""

import sys
from pathlib import Path

import harness

problems = []
checks = 0


def add_problem(message: str) -> None:
    problems.append(message)


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        add_problem(message)


carrot = harness.require_carrot()

MANIFEST = '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2027"\n'
MAIN = 'fn main() {\n    println("hello, world")\n}\n'
GITIGNORE = "/target/\n/app\n/app.exe\n"
LIB = """// The root module of the library: other packages reach it as `use <name>`, and `carrot test` runs the
// tests below.

/// Adds two numbers.
fn add(a: i32, b: i32): i32 {
    a + b
}

test "add works" {
    assert_eq(add(2, 3), 5)?
}
"""
LIB_GITIGNORE = "/target/\n"
USER_PROGRAM = 'use greet.add\n\nfn main() {\n    println(add(2, 3).to_string())\n}\n'


def files_under(directory: Path) -> list:
    return sorted(p.relative_to(directory).as_posix() for p in directory.rglob("*") if p.is_file())


def new(run_dir: Path, *arguments):
    return harness.run([carrot, "new", *arguments], cwd=run_dir)


def init(run_dir: Path, *arguments):
    return harness.run([carrot, "init", *arguments], cwd=run_dir)


def out(result) -> str:
    return harness.text(result.stdout).replace("\r", "")


def err(result) -> str:
    return harness.text(result.stderr).replace("\r", "")


with harness.temporary_dir("carrot-new-") as work:
    # The golden case: three files with exact contents, one line of output.
    created = new(work, "app")
    check(created.returncode == 0, f"`carrot new app` failed: {harness.text(created.stderr)[:400]}")
    check(
        harness.text(created.stdout).replace("\r", "") == "Created package `app` in app\n",
        f"`carrot new app` printed {harness.text(created.stdout)!r}",
    )
    app = work / "app"
    check(
        files_under(app) == [".gitignore", "carrot.toml", "src/main.ct"],
        f"`carrot new app` created {files_under(app) if app.is_dir() else 'nothing'}",
    )
    if app.is_dir():
        check(harness.read_text(app / "carrot.toml") == MANIFEST, "carrot.toml has unexpected contents")
        check(harness.read_text(app / "src" / "main.ct") == MAIN, "src/main.ct has unexpected contents")
        check(harness.read_text(app / ".gitignore") == GITIGNORE, ".gitignore has unexpected contents")
        check(
            b"\r" not in harness.read_bytes(app / "carrot.toml")
            and b"\r" not in harness.read_bytes(app / "src" / "main.ct"),
            "a generated file has CRLF line endings",
        )

        # The package works: it runs and prints its greeting, and `carrot test` accepts it (no tests, no failure).
        ran = harness.run([carrot, "run", app], cwd=work)
        check(ran.returncode == 0, f"`carrot run app` failed: {harness.text(ran.stderr)[:400]}")
        check(harness.text(ran.stdout).strip() == "hello, world", f"`carrot run app` printed {harness.text(ran.stdout)!r}")
        tested = harness.run([carrot, "test", app], cwd=work)
        check(tested.returncode == 0, f"`carrot test app` failed: {harness.text(tested.stderr)[:400]}")
        # `carrot build .` leaves the executable in the package directory, and the .gitignore names it. The build also
        # fills `target/` with the cached artifact (`spec/target.md`, TG1), which `/target/` ignores as a whole.
        built = harness.run([carrot, "build", ".", "--release"], cwd=app)
        check(built.returncode == 0, f"`carrot build .` failed: {harness.text(built.stderr)[:400]}")
        left = [
            name
            for name in files_under(app)
            if name not in (".gitignore", "carrot.toml", "src/main.ct") and not name.startswith("target/")
        ]
        ignored = harness.read_text(app / ".gitignore").split("\n")
        check(len(left) == 1, f"`carrot build .` left {left}, expected one executable")
        check(
            all("/" + name in ignored for name in left),
            f"the .gitignore does not cover the built executable {left}",
        )

    # Refusals: nothing that exists is overwritten.
    again = new(work, "app")
    check(again.returncode == 2, f"`carrot new app` over an existing package exited {again.returncode}, expected 2")
    check("already exists" in harness.text(again.stderr), "the refusal does not say the path already exists")
    if app.is_dir():
        check(harness.read_text(app / "carrot.toml") == MANIFEST, "a refused `new` changed carrot.toml")

    mine = work / "mine"
    (mine / "src").mkdir(parents=True)
    harness.write_text(mine / "src" / "main.ct", "my own program\n")
    refused = new(work, "mine")
    check(refused.returncode == 2, f"`carrot new` over a non-empty directory exited {refused.returncode}, expected 2")
    check(files_under(mine) == ["src/main.ct"], "a refused `new` added files to an existing directory")
    check(harness.read_text(mine / "src" / "main.ct") == "my own program\n", "a refused `new` overwrote a file")

    empty = work / "empty"
    empty.mkdir()
    refused = new(work, "empty")
    check(refused.returncode == 2, f"`carrot new` over an empty directory exited {refused.returncode}, expected 2")
    check(files_under(empty) == [], "a refused `new` added files to an empty directory")

    file = work / "file"
    harness.write_text(file, "not a directory\n")
    refused = new(work, "file")
    check(refused.returncode == 2, f"`carrot new` over a file exited {refused.returncode}, expected 2")
    check(harness.read_text(file) == "not a directory\n", "a refused `new` changed an existing file")

    # A nested path: the parents are created and the last component names the package.
    nested = new(work, str(Path("tools") / "cli"))
    check(nested.returncode == 0, f"`carrot new tools/cli` failed: {harness.text(nested.stderr)[:400]}")
    manifest = work / "tools" / "cli" / "carrot.toml"
    check(
        manifest.is_file() and 'name = "cli"' in harness.read_text(manifest),
        "`carrot new tools/cli` did not name the package `cli`",
    )

    # Invalid names are refused before anything is created.
    for bad, reason in [
        ("my-app", "not a valid package name"),
        ("2fast", "not a valid package name"),
        ("fn", "reserved word"),
        ("std", "standard library"),
        ("..", "cannot take a package name"),
    ]:
        before = sorted(p.name for p in work.iterdir())
        result = new(work, bad)
        check(result.returncode == 2, f"`carrot new {bad}` exited {result.returncode}, expected 2")
        check(reason in harness.text(result.stderr), f"`carrot new {bad}` did not say: {reason}")
        check(sorted(p.name for p in work.iterdir()) == before, f"`carrot new {bad}` created something")

    # The command line.
    missing = new(work)
    check(missing.returncode == 2, f"`carrot new` without a name exited {missing.returncode}, expected 2")
    check("usage:" in harness.text(missing.stderr), "`carrot new` without a name does not print the usage")
    extra = new(work, "one", "two")
    check(extra.returncode == 2, f"`carrot new one two` exited {extra.returncode}, expected 2")
    check(not (work / "one").exists(), "`carrot new one two` created a package")
    unknown = new(work, "--bogus")
    check(unknown.returncode == 2, f"`carrot new --bogus` exited {unknown.returncode}, expected 2")
    helped = new(work, "--help")
    check(helped.returncode == 0, f"`carrot new --help` exited {helped.returncode}, expected 0")
    check("carrot new <name>" in harness.text(helped.stdout), "`carrot new --help` does not print the usage")

# `carrot new --lib` and `--bin`: the library layout, its tests, and a program that uses it.
with harness.temporary_dir("carrot-new-lib-") as work:
    created = new(work, "--lib", "greet")
    check(created.returncode == 0, f"`carrot new --lib greet` failed: {err(created)[:400]}")
    check(out(created) == "Created library package `greet` in greet\n", f"`carrot new --lib` printed {out(created)!r}")
    greet = work / "greet"
    check(
        files_under(greet) == [".gitignore", "carrot.toml", "src/lib.ct"],
        f"`carrot new --lib greet` created {files_under(greet) if greet.is_dir() else 'nothing'}",
    )
    if greet.is_dir():
        check(
            harness.read_text(greet / "carrot.toml") == '[package]\nname = "greet"\nversion = "0.1.0"\nedition = "2027"\n',
            "a library's carrot.toml has unexpected contents",
        )
        check(harness.read_text(greet / "src" / "lib.ct") == LIB, "src/lib.ct has unexpected contents")
        check(
            harness.read_text(greet / ".gitignore") == LIB_GITIGNORE,
            "a library's .gitignore has unexpected contents",
        )

        # The library's tests pass; it has no program, so `carrot build` fails with the entry-point error.
        tested = harness.run([carrot, "test", greet], cwd=work)
        check(tested.returncode == 0, f"`carrot test greet` failed: {err(tested)[:400]}")
        check("1 passed, 0 failed" in out(tested), f"`carrot test greet` printed {out(tested)!r}")
        built = harness.run([carrot, "build", greet], cwd=work)
        check(built.returncode == 1, f"`carrot build greet` exited {built.returncode}, expected 1")
        check(
            "package `greet` has no entry point" in err(built) and "src/main.ct" in err(built).replace("\\", "/"),
            f"`carrot build greet` did not report the missing entry point: {err(built)[:400]}",
        )

        # A program uses the library as `use greet`, through a path dependency.
        program = new(work, "app")
        check(program.returncode == 0, f"`carrot new app` failed: {err(program)[:400]}")
        app = work / "app"
        added = harness.run([carrot, "add", "--path", "../greet"], cwd=app)
        check(added.returncode == 0, f"`carrot add --path ../greet` failed: {err(added)[:400]}")
        harness.write_text(app / "src" / "main.ct", USER_PROGRAM)
        ran = harness.run([carrot, "run", app], cwd=work)
        check(ran.returncode == 0, f"a program using the library failed: {err(ran)[:400]}")
        check(out(ran).strip() == "5", f"a program using the library printed {out(ran)!r}")

    flags = new(work, "--lib", "--bin", "both")
    check(flags.returncode == 2, f"`carrot new --lib --bin` exited {flags.returncode}, expected 2")
    check("cannot be used together" in err(flags), "`carrot new --lib --bin` did not say the flags conflict")
    check(not (work / "both").exists(), "`carrot new --lib --bin` created a package")

    explicit = new(work, "--bin", "tool")
    check(out(explicit) == "Created package `tool` in tool\n", f"`carrot new --bin` printed {out(explicit)!r}")
    check((work / "tool" / "src" / "main.ct").is_file(), "`carrot new --bin` did not create src/main.ct")

    refused = new(work, "--lib", "greet")
    check(
        refused.returncode == 2,
        f"`carrot new --lib` over an existing package exited {refused.returncode}, expected 2",
    )

# `carrot init`: the package goes into an existing directory, and nothing that exists is overwritten.
with harness.temporary_dir("carrot-init-") as work:
    # An existing directory with other files: they are kept, and the program it gets runs.
    proj = work / "proj"
    (proj / "src").mkdir(parents=True)
    harness.write_text(proj / "README.md", "notes\n")
    harness.write_text(proj / "src" / "helper.ct", "fn helper() {}\n")
    initialized = init(work, "proj")
    check(initialized.returncode == 0, f"`carrot init proj` failed: {err(initialized)[:400]}")
    check(
        out(initialized) == "Initialized package `proj` in proj\n",
        f"`carrot init proj` printed {out(initialized)!r}",
    )
    check(
        files_under(proj) == [".gitignore", "README.md", "carrot.toml", "src/helper.ct", "src/main.ct"],
        f"`carrot init proj` left {files_under(proj)}",
    )
    if proj.is_dir():
        check(harness.read_text(proj / "README.md") == "notes\n", "`carrot init` changed README.md")
        check(
            harness.read_text(proj / "src" / "helper.ct") == "fn helper() {}\n",
            "`carrot init` changed src/helper.ct",
        )
        check(harness.read_text(proj / "src" / "main.ct") == MAIN, "`carrot init` wrote unexpected src/main.ct")
        check(
            harness.read_text(proj / "carrot.toml") == '[package]\nname = "proj"\nversion = "0.1.0"\nedition = "2027"\n',
            "`carrot init` wrote unexpected carrot.toml",
        )
        check(
            harness.read_text(proj / ".gitignore") == "/target/\n/proj\n/proj.exe\n",
            "`carrot init` wrote unexpected .gitignore",
        )
        ran = harness.run([carrot, "run", proj], cwd=work)
        check(ran.returncode == 0 and out(ran).strip() == "hello, world", f"`carrot run proj` printed {out(ran)!r}")

    # No directory argument: the working directory, named after its own directory.
    here = work / "here"
    here.mkdir()
    library = init(here, "--lib")
    check(library.returncode == 0, f"`carrot init --lib` failed: {err(library)[:400]}")
    check(
        out(library) == "Initialized library package `here` in .\n",
        f"`carrot init --lib` printed {out(library)!r}",
    )
    check(
        files_under(here) == [".gitignore", "carrot.toml", "src/lib.ct"],
        f"`carrot init --lib` created {files_under(here)}",
    )
    tested = harness.run([carrot, "test", "."], cwd=here)
    check(
        tested.returncode == 0 and "1 passed, 0 failed" in out(tested),
        f"the initialized library's tests failed: {out(tested)[:300]}",
    )

    # `..` is the parent directory, and the package takes the parent's real name.
    inner = work / "outer" / "inner"
    inner.mkdir(parents=True)
    parent = init(inner, "..")
    check(parent.returncode == 0, f"`carrot init ..` failed: {err(parent)[:400]}")
    check(out(parent) == "Initialized package `outer` in ..\n", f"`carrot init ..` printed {out(parent)!r}")
    check((work / "outer" / "carrot.toml").is_file(), "`carrot init ..` did not write into the parent")

    # A program and a library root do not clash: `init` (a program) adds src/main.ct beside an existing src/lib.ct.
    both = work / "both"
    (both / "src").mkdir(parents=True)
    harness.write_text(both / "src" / "lib.ct", "fn f() {}\n")
    kept = init(work, "both")
    check(kept.returncode == 0, f"`carrot init` beside a library root failed: {err(kept)[:400]}")
    check((both / "src" / "main.ct").is_file(), "`carrot init` beside a library root did not write src/main.ct")

    # Refusals: a file that would be created already exists. Nothing else is written, and the file is kept.
    for index, (clash, flags) in enumerate(
        [("carrot.toml", []), ("src/main.ct", []), (".gitignore", []), ("src/lib.ct", ["--lib"])]
    ):
        name = f"clash{index}"
        target = work / name
        (target / "src").mkdir(parents=True, exist_ok=True)
        harness.write_text(target / clash, "mine\n")
        refused = init(work, *flags, name)
        check(refused.returncode == 2, f"`carrot init` over {clash} exited {refused.returncode}, expected 2")
        check(
            "already exists" in err(refused) and clash in err(refused).replace("\\", "/"),
            f"the refusal over {clash} did not name it: {err(refused)[:300]}",
        )
        check(harness.read_text(target / clash) == "mine\n", f"a refused `init` changed {clash}")
        check(files_under(target) == [clash], f"a refused `init` over {clash} wrote {files_under(target)}")

    # The directory itself: a missing one, a file, a `src` that is a file, and an invalid name.
    missing = init(work, "missing")
    check(
        missing.returncode == 2 and "does not exist" in err(missing),
        f"`carrot init missing` gave {err(missing)[:200]!r}",
    )
    check(not (work / "missing").exists(), "`carrot init missing` created the directory")
    harness.write_text(work / "afile", "x\n")
    as_file = init(work, "afile")
    check(
        as_file.returncode == 2 and "is not a directory" in err(as_file),
        f"`carrot init afile` gave {err(as_file)[:200]!r}",
    )
    check(harness.read_text(work / "afile") == "x\n", "a refused `init` changed a file")
    blocked = work / "blocked"
    blocked.mkdir()
    harness.write_text(blocked / "src", "not a directory\n")
    refused = init(work, "blocked")
    check(refused.returncode == 2, f"`carrot init` over a `src` file exited {refused.returncode}, expected 2")
    check(files_under(blocked) == ["src"], f"`carrot init` over a `src` file wrote {files_under(blocked)}")
    bad = work / "my-app"
    bad.mkdir()
    refused = init(work, "my-app")
    check(
        refused.returncode == 2 and "not a valid package name" in err(refused),
        f"`carrot init my-app` gave {err(refused)[:200]!r}",
    )
    check(files_under(bad) == [], "a refused `init` of an invalid name wrote files")

    # The command line.
    flags = init(work, "--lib", "--bin", "proj")
    check(
        flags.returncode == 2 and "cannot be used together" in err(flags),
        "`carrot init --lib --bin` was not refused",
    )
    extra = init(work, "proj", "other")
    check(
        extra.returncode == 2 and "unexpected argument `other`" in err(extra),
        "`carrot init proj other` was not refused",
    )
    unknown = init(work, "--bogus")
    check(unknown.returncode == 2, f"`carrot init --bogus` exited {unknown.returncode}, expected 2")
    helped = init(work, "--help")
    check(helped.returncode == 0 and "carrot init" in out(helped), "`carrot init --help` does not print the usage")

print(f"Checked `carrot new` and `carrot init` ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")
