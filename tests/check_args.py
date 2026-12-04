#!/usr/bin/env python3
"""Checks the `args` official package (stage 3, issue #561; spec/args.md).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * `parse` (the builder API: every argument's entry, or the error with its text) for every fixture under
    `tests/args/tool` and `tests/args/git`, and `into` (`derive Args` and `parse_into`) for every fixture under
    `tests/args/cli`, each against its `.expected` golden. A fixture is `NAME.argv` (one argument per line, `''` for
    an empty one), an optional `NAME.env` (variables set for the run), and `NAME.expected`;
  * the snapshots under `tests/args/text`: the help, the usage line, the four completion scripts, and the manual
    pages of the runner's commands, and compile-fail fixtures under `tests/args/invalid`;
  * the process-level behavior of `parse_env` and `parse_into` (ARG9): `--help` and `--version` print to standard
    output and exit 0, a usage error prints to standard error and exits 2;
  * the completion scripts parse in the shells that are installed (`bash -n`, `zsh -n`, `fish -n`, PowerShell's
    parser; each is skipped with a message when its shell is missing), and the bash script completes the words the
    model says it should; the manual pages are accepted by groff without warnings when groff is installed;
  * `use args` loads the package with no manifest entry, and `burdin.lock` pins it with `source = "official"` and the
    PKG7 checksum of its files; `--locked` accepts the pin, rejects a changed package by name, and a plain build
    re-pins it.

The package's own `test` items (the parsing rules, `validate`, and the derive) run in tests/check_source_tests.py.
"""

import hashlib
import os
import re
import shutil
import sys
from pathlib import Path

import harness

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


burdin = harness.require_burdin()

FIXTURES = harness.TESTS / "args"
RUNNER = FIXTURES / "runner"
PACKAGES = harness.ROOT / "packages"

# Fixture folder -> the runner arguments that come before the fixture's argument file.
PARSE_FOLDERS = {"tool": ["parse", "tool"], "git": ["parse", "git"], "cli": ["into"]}
# The variables a fixture may set; they are removed from the environment of every run so one fixture cannot leak.
FIXTURE_VARIABLES = ("TOOL_JOBS", "TOOL_QUIET", "GIT_LOG_N", "CLI_JOBS")
TEXTS = (
    "help-tool", "usage-tool", "help-git", "help-git-add", "help-cli", "bash", "zsh", "fish", "powershell",
    "tool-bash", "man-git", "man-tool",
)  # fmt: skip


def tree_checksum(directory: Path) -> str:
    """PKG7: `sha256:` and the SHA-256 of every file's path, a NUL, its length, a NUL, and its bytes, by path."""
    files = []
    for path in directory.rglob("*"):
        relative = path.relative_to(directory).as_posix()
        if path.is_file() and relative.split("/")[0] not in (".git", "target"):
            files.append((relative, path))
    digest = hashlib.sha256()
    for relative, path in sorted(files):
        data = path.read_bytes()
        digest.update(relative.encode() + b"\0" + str(len(data)).encode() + b"\0" + data)
    return "sha256:" + digest.hexdigest()


def write(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    harness.write_text(path, content)


def snapshot(directory: Path):
    def read(name):
        path = directory / name
        return harness.read_bytes(path) if path.exists() else None

    return read("burdin.toml"), read("burdin.lock")


def fixture_env(path: Path) -> dict:
    """The variables of a fixture's `.env` file."""
    variables = {}
    if path.is_file():
        for line in harness.read_text(path).splitlines():
            if line.strip():
                name, value = line.split("=", 1)
                variables[name] = value
    return variables


manifest_text = harness.read_text(PACKAGES / "args" / "burdin.toml")
check(re.search(r'^name = "args"$', manifest_text, re.M) is not None, 'packages/args does not declare `name = "args"`')
check(re.search(r'^version = "\d+\.\d+\.\d+"$', manifest_text, re.M) is not None, "packages/args has no version")
check((PACKAGES / "args" / "src" / "args.bd").is_file(), "packages/args has no src/args.bd")
readme = PACKAGES / "args" / "README.md"
check(readme.is_file() and "use args" in harness.read_text(readme), "packages/args/README.md is missing or does not show `use args`")
check((harness.ROOT / "spec" / "args.md").is_file(), "spec/args.md is missing")

with harness.temporary_dir("burdin-args-") as work:
    base_env = dict(os.environ)
    for variable in FIXTURE_VARIABLES:
        base_env.pop(variable, None)
    base_env["BURDIN_HOME"] = str(work / "home")
    official = work / "packages"
    shutil.copytree(PACKAGES, official)
    base_env["BURDIN_PACKAGES"] = str(official)

    def run_in(directory, *arguments):
        return harness.run([burdin, *arguments], cwd=directory, env=base_env)

    def out(result):
        return harness.text(harness.normalize(result.stdout))

    def err(result):
        return harness.text(harness.normalize(result.stderr))

    app = work / "app"
    shutil.copytree(RUNNER, app)
    built = run_in(app, "build", ".")
    check(built.returncode == 0, f"the args package did not build: {err(built)[:600]}")
    binary = harness.executable_in(app, "argskat")
    if not binary.is_file():
        binary = harness.executable_in(app / "target" / "burdin" / "debug" / "bin", "argskat")
    check(binary.is_file(), "`burdin build .` did not produce the runner")

    def run_binary(arguments, variables=None):
        environment = dict(base_env)
        environment.update(variables or {})
        return harness.run([binary, *arguments], cwd=app, env=environment)

    def expect_golden(name: str, result, golden: Path) -> None:
        check(golden.is_file(), f"{golden.relative_to(harness.TESTS)} is missing")
        if not golden.is_file():
            return
        check(result.returncode == 0, f"{name} ended with status {result.returncode}: {err(result)[:300]}")
        actual = harness.normalize(result.stdout)
        wanted = harness.normalize(harness.read_bytes(golden))
        check(actual == wanted, f"{name} printed {actual!r}, expected {wanted!r}")

    if binary.is_file():
        used = set()
        for folder, mode in PARSE_FOLDERS.items():
            fixtures = sorted((FIXTURES / folder).glob("*.argv"))
            check(len(fixtures) >= 15, f"tests/args/{folder} has too few fixtures ({len(fixtures)})")
            for fixture in fixtures:
                used.add(fixture.with_suffix(".expected"))
                variables = fixture_env(fixture.with_suffix(".env"))
                result = run_binary([*mode, str(fixture)], variables)
                expect_golden(f"{folder}/{fixture.name}", result, fixture.with_suffix(".expected"))

        for name in TEXTS:
            golden = FIXTURES / "text" / f"{name}.expected"
            used.add(golden)
            expect_golden(f"text {name}", run_binary(["text", name]), golden)

        # every golden belongs to a fixture or a snapshot
        for golden in FIXTURES.rglob("*.expected"):
            if "runner" not in golden.parts:
                check(golden in used, f"{golden.relative_to(harness.TESTS)} is not used by any check")

        # --- the process-level behavior of parse_env and parse_into (ARG9)
        helped = run_binary(["--help"], {"ARGSKAT_MODE": "env"})
        check(helped.returncode == 0, f"`--help` exited with {helped.returncode}")
        check(out(helped).startswith("Does things\n\nUsage: tool [OPTIONS] <FILES>..."), f"`--help` printed {out(helped)[:80]!r}")
        check(err(helped) == "", f"`--help` wrote to standard error: {err(helped)!r}")
        versioned = run_binary(["--version"], {"ARGSKAT_MODE": "env"})
        check(versioned.returncode == 0 and out(versioned) == "tool 1.2.0\n", f"`--version` printed {out(versioned)!r}")
        bad = run_binary(["--bogus", "a"], {"ARGSKAT_MODE": "env"})
        check(bad.returncode == 2, f"a usage error exited with {bad.returncode}, not 2")
        check(out(bad) == "", f"a usage error wrote to standard output: {out(bad)!r}")
        check(err(bad).startswith("error: unknown option '--bogus'\n"), f"a usage error printed {err(bad)[:80]!r}")
        fine = run_binary(["-v", "a", "b"], {"ARGSKAT_MODE": "env"})
        check(fine.returncode == 0 and out(fine).startswith("parsed\ncommand: tool\n"), f"`parse_env` printed {out(fine)[:60]!r}")
        check("files: values=[\"a\", \"b\"]" in out(fine), "`parse_env` did not read the process arguments")
        into = run_binary(["--name", "x", "add", "--name", "y"], {"ARGSKAT_MODE": "env-into"})
        check(into.returncode == 0 and 'cmd: Some(Add(AddArgs { name: "y", force: false }))' in out(into), f"`parse_into` printed {out(into)[:200]!r}")
        into_bad = run_binary(["-j", "nope", "--name", "x"], {"ARGSKAT_MODE": "env-into"})
        check(into_bad.returncode == 2 and "invalid value 'nope' for --jobs" in err(into_bad), f"`parse_into` of a bad value: {err(into_bad)[:120]!r}")

        # --- compile-fail definition errors (ARG4, ARG13)
        invalid_cases = {
            "dup_long.bd": ("E0226", "two fields use the same long option name"),
            "dup_short.bd": ("E0226", "two fields use the same short option name"),
            "bad_default.bd": ("E0226", "a default value is not one of the argument's choices"),
            "pos_with_sub.bd": ("E0226", "a command with subcommands cannot also take positional arguments"),
            "pos_after_repeated.bd": ("E0226", "a repeated positional argument must be last"),
            "unknown_field.bd": ("E0214", "src/main.bd:4:"),
            "conflict_annotations.bd": ("E0237", "src/main.bd:4:"),
        }
        invalid_dir = FIXTURES / "invalid"
        for filename, (code, needle) in sorted(invalid_cases.items()):
            pkg = work / f"invalid_{filename[:-3]}"
            (pkg / "src").mkdir(parents=True)
            write(pkg / "burdin.toml", f'[package]\nname = "invalid_{filename[:-3]}"\nversion = "0.1.0"\n')
            write(pkg / "src" / "main.bd", harness.read_text(invalid_dir / filename))
            res = run_in(pkg, "check", ".")
            check(res.returncode != 0, f"invalid/{filename} compiled unexpectedly")
            stderr_text = err(res)
            normalized_err = " ".join(stderr_text.replace("\\", "/").split())
            check(code in stderr_text and needle in normalized_err, f"invalid/{filename} did not report {code} / {needle!r}: {stderr_text[:300]!r}")

        # --- the scripts and pages parse in the tools that are installed
        scripts = work / "scripts"
        scripts.mkdir()
        for shell, suffix in (("bash", "bash"), ("zsh", "zsh"), ("fish", "fish"), ("powershell", "ps1")):
            (scripts / f"git.{suffix}").write_bytes(harness.normalize(harness.read_bytes(FIXTURES / "text" / f"{shell}.expected")))
        (scripts / "tool.bash").write_bytes(harness.normalize(harness.read_bytes(FIXTURES / "text" / "tool-bash.expected")))

        # On Windows `bash` resolves to the WSL launcher, which cannot read a Windows path, so bash is left to the other platforms.
        bash = harness.which("bash") if harness.PLATFORM != "windows" else None
        if bash:
            for name in ("git.bash", "tool.bash"):
                result = harness.run([bash, "-n", name], cwd=scripts)
                check(result.returncode == 0, f"`bash -n {name}` failed: {err(result)[:300]}")
            # Complete the words a user would type: COMP_WORDS is the line, COMP_CWORD the word being completed.
            cases = [
                (["git", ""], ["add", "commit", "log", "remote"]),
                (["git", "re"], ["remote"]),
                (["git", "-"], ["--dir", "--help", "--no-pager", "--verbose", "--version", "-C", "-V", "-h", "-v"]),
                (["git", "remote", ""], ["add", "remove"]),
                (["git", "remote", "remove", ""], ["backup", "origin"]),
                (["git", "log", "--format", ""], ["full", "oneline", "short"]),
                (["git", "add", "--f"], ["--force"]),
                (["git", "-v", "commit", "-"], ["--amend", "--help", "--message", "-h", "-m"]),
            ]
            for words, wanted in cases:
                quoted = " ".join(f"'{w}'" for w in words)
                program = (
                    "source ./git.bash\n"
                    f"COMP_WORDS=({quoted})\nCOMP_CWORD={len(words) - 1}\n_git\n"
                    "printf '%s\\n' \"${COMPREPLY[@]}\"\n"
                )
                (scripts / "complete.sh").write_bytes(program.encode())
                result = harness.run([bash, "complete.sh"], cwd=scripts)
                # Sorted here, not with `sort`, whose order follows the locale (macOS puts `-h` before `-V`); bash
                # sorts the candidates it shows, so only the set matters.
                got = sorted(out(result).split())
                wanted = sorted(wanted)
                check(got == wanted, f"bash completes {' '.join(words)!r} as {got}, expected {wanted}")
        else:
            print("bash is not usable here: skipping the bash completion checks")

        for shell, command in (("zsh", ["zsh", "-n", "git.zsh"]), ("fish", ["fish", "--no-execute", "git.fish"])):
            executable = harness.which(shell)
            if executable:
                result = harness.run([executable, *command[1:]], cwd=scripts)
                check(result.returncode == 0, f"`{shell}` rejected its completion script: {err(result)[:300]}")
            else:
                print(f"{shell} is not installed: skipping its syntax check")
        powershell = harness.which("pwsh") or harness.which("powershell")
        if powershell:
            parse = (
                "$e = $null; $t = $null; "
                "[System.Management.Automation.Language.Parser]::ParseFile((Resolve-Path 'git.ps1'), [ref]$t, [ref]$e) | Out-Null; "
                "if ($e.Count -gt 0) { $e | ForEach-Object { $_.ToString() }; exit 1 }"
            )
            result = harness.run([powershell, "-NoProfile", "-NonInteractive", "-Command", parse], cwd=scripts)
            check(result.returncode == 0, f"PowerShell rejected its completion script: {out(result)[:300]}{err(result)[:300]}")
        else:
            print("PowerShell is not installed: skipping its syntax check")

        groff = harness.which("groff")
        if groff:
            pages = harness.normalize(harness.read_bytes(FIXTURES / "text" / "man-git.expected")).decode().split("=== ")
            for chunk in pages[1:]:
                file_name, _, page = chunk.partition("\n")
                (scripts / file_name).write_bytes(page.encode())
                result = harness.run([groff, "-man", "-ww", "-z", file_name], cwd=scripts)
                check(result.returncode == 0 and err(result) == "", f"groff has a complaint about {file_name}: {err(result)[:300]}")
            check(len(pages) == 8, f"the git manual has {len(pages) - 1} pages, expected 7")
        else:
            print("groff is not installed: skipping the manual page check")

    # The lockfile pins the package's files with the official source (PKG15, PKG17).
    lock = harness.read_text(app / "burdin.lock")
    check('source = "official"' in lock, "burdin.lock does not record the official source")
    checksum = tree_checksum(official / "args")
    check(f'checksum = "{checksum}"' in lock, "burdin.lock does not pin the args package's files")
    locked = run_in(app, "build", ".", "--locked")
    check(locked.returncode == 0, f"`--locked` rejected the fresh lockfile: {err(locked)[:300]}")

    # A changed package is a difference the lockfile reports by name, and a plain build re-pins it (PKG17).
    before = snapshot(app)
    write(official / "args" / "src" / "util.bd", harness.read_text(official / "args" / "src" / "util.bd") + "\n// changed\n")
    changed = run_in(app, "build", ".", "--locked")
    check(changed.returncode == 1, f"`--locked` accepted a changed args package (status {changed.returncode})")
    check(
        "`args` is an official package whose files are not the ones burdin.lock pinned" in err(changed),
        f"`--locked` did not name the changed package: {err(changed)[:400]}",
    )
    check(snapshot(app) == before, "`--locked` changed burdin.toml or burdin.lock")
    repinned = run_in(app, "build", ".")
    check(repinned.returncode == 0, f"a plain build did not re-pin the changed package: {err(repinned)[:300]}")
    check(f'checksum = "{tree_checksum(official / "args")}"' in harness.read_text(app / "burdin.lock"), "the re-pin kept the old checksum")
    locked_again = run_in(app, "build", ".", "--locked")
    check(locked_again.returncode == 0, f"`--locked` rejected the re-pinned lockfile: {err(locked_again)[:300]}")

print(f"Checked the args package ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")
