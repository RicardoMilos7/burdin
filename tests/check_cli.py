#!/usr/bin/env python3
"""Checks the build tool's command surface (`spec/build-tool.md`, issue #338).

Needs a built driver. BURDIN selects it, like tests/run_tests.py.

What it checks:
  * the root `--help` is the golden command list: every command in scope, its summary, and the order;
  * `burdin help <command>` and `burdin <command> --help` work for every command in scope, and a representative
    command page is golden;
  * an unknown command exits 2, names the word, and suggests a near miss;
  * every Cargo command that is planned but not implemented is rejected as an unknown command;
  * `-V`/`--version` prints the documented metadata and takes no arguments;
  * `burdin completions <shell>` writes a script for each shell that names every command, alias, and option of the
    tree, parses in the shell when it is installed, and is refused for no shell or an unknown one (BT9);
  * `burdin man` writes roff pages for `burdin` and every command (golden for one), they match the help's options,
    and `--out` writes one file per page (BT9);
  * one fixture package goes through `build`, `run`, `check`, and `test`.
"""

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

# BT1: every command in scope, in the order the root help lists them.
COMMANDS = [
    "build",
    "run",
    "test",
    "check",
    "new",
    "init",
    "add",
    "fmt",
    "lint",
    "fix",
    "doc",
    "std",
    "bench",
    "watch",
    "repl",
    "debug",
    "profile",
    "fuzz",
    "clean",
    "ssr",
    "refactor",
    "expand",
    "asm",
    "bloat",
    "explain",
    "package",
    "vendor",
    "install",
    "update",
    "tree",
    "metadata",
    "login",
    "publish",
    "yank",
    "search",
    "bindgen",
    "lsp",
    "dap",
    "commands",
    "completions",
    "man",
    "help",
]

# BT2: Cargo commands that are planned but not implemented, and must be unknown today.
OUT_OF_SCOPE = [
    "remove",
    "owner",
    "logout",
    "uninstall",
    "info",
]

ROOT_HELP = """The Burdin compiler and toolchain

Usage: burdin [OPTIONS] [COMMAND]

Commands:
  build        Compile a file or package into an executable [alias: b]
  run          Build a program and run it [alias: r]
  test         Build and run the `test` blocks of a file or package [alias: t]
  check        Type-check a program and run the memory checks, without generating code [alias: c]
  new          Create a new package [alias: n]
  init         Create a package in an existing directory [alias: i]
  add          Add a path or git dependency to burdin.toml [alias: a]
  fmt          Format source files [alias: f]
  lint         Report common mistakes and style issues, and fix them [alias: l]
  fix          Apply the machine-applicable fixes of the compiler and the linter across a package [alias: fx]
  doc          Generate the documentation of a package [alias: d]
  std          Serve the standard library's documentation on localhost
  bench        Build and measure the `bench` blocks of a file or package [alias: bn]
  watch        Rerun check, build, test, or run whenever the sources change [alias: w]
  repl         Start an interactive session [alias: rp]
  debug        Build a program with debug info and start a debugger on it [alias: dbg]
  profile      Sample a program's CPU time and write a flame graph or profile
  fuzz         Build a `fuzz` target with libFuzzer and AddressSanitizer, and fuzz it [alias: fz]
  clean        Remove a package's build output, and with --cache its caches [alias: cl]
  ssr          Structural search and replace: match a pattern written as Burdin code across a package [alias: s]
  refactor     Refactor code: extract, inline, change a signature, or move an item [alias: rf]
  expand       Print the source after constants, derives, default arguments, and operators [alias: xp]
  asm          Print the assembly or LLVM IR of one function, with its source [alias: as]
  bloat        Report the size of each function, module, package, and generic in the executable [alias: bl]
  explain      Print the reference entry for an error code or lint [alias: ex]
  package      Write the package's reproducible archive to target/package [alias: pk]
  vendor       Copy the git dependencies into vendor/ for offline builds [alias: v]
  install      Build and install a package's binary targets into <root>/bin [alias: in]
  update       Update one or all dependencies in burdin.lock within their requirements [alias: up]
  tree         Print the dependency tree of a package [alias: tr]
  metadata     Emit machine-readable JSON metadata for editors and tooling [alias: md]
  login        Save a registry authentication token outside the repository [alias: lg]
  publish      Validate, package, and publish a package to a registry [alias: pb]
  yank         Mark a published package version as yanked (or unyanked with --undo) [alias: yk]
  search       Search the package registry [alias: sr]
  bindgen      Generate bindings: a module from a C header or Rust crate, or a C header for a package [alias: bg]
  lsp          Run the language server on standard input and output
  dap          Run the debug adapter on standard input and output
  commands     List every command, alphabetically
  completions  Print the shell completion script for bash, zsh, fish, or PowerShell
  man          Print a manual page in roff, or write them all to a directory
  help         Print the help of a command [alias: h]

Options:
  -V, --version  Print version info and exit
  -h, --help     Print help

See `burdin help <command>` for more information on a specific command.
"""

NEW_HELP = """Create a new package

Usage: burdin new <name> [--lib | --bin]

Arguments:
  <name>  The package directory to create

Options:
      --lib   Create a library: src/lib.bd, which `burdin test` runs and other packages `use`
      --bin   Create a program: src/main.bd, which `burdin run` runs (the default)
  -h, --help  Print help

Creates <name>/burdin.toml, <name>/src/main.bd (or <name>/src/lib.bd with --lib), and <name>/.gitignore. It refuses a path that already exists.
"""

NEW_MAN = r""".TH BURDIN\-NEW 1 "" "burdin" "Burdin Manual"
.SH NAME
burdin\-new \- Create a new package
.SH SYNOPSIS
.nf
burdin new <name> [\-\-lib | \-\-bin]
.fi
.SH ALIASES
n
.SH ARGUMENTS
.TP
\fIname\fR
The package directory to create
.SH OPTIONS
.TP
\fB\-\-lib\fR
Create a library: src/lib.bd, which `burdin test` runs and other packages `use`
.TP
\fB\-\-bin\fR
Create a program: src/main.bd, which `burdin run` runs (the default)
.TP
\fB\-h\fR, \fB\-\-help\fR
Print help
.SH NOTES
Creates <name>/burdin.toml, <name>/src/main.bd (or <name>/src/lib.bd with \-\-lib), and <name>/.gitignore. It refuses a path that already exists.
.SH "SEE ALSO"
\fBburdin\fR(1)
"""


def run(*arguments, cwd=None):
    return harness.run([burdin, *arguments], cwd=cwd)


def stdout(result) -> str:
    return harness.text(result.stdout).replace("\r", "")


def stderr(result) -> str:
    return harness.text(result.stderr).replace("\r", "")


# BT4 and BT1: the root page is the golden command list, and every command has a page.
root = run("--help")
check(root.returncode == 0, f"`burdin --help` failed: {stderr(root)[:400]}")
check(stdout(root) == ROOT_HELP, f"`burdin --help` is not the golden command list:\n{stdout(root)}")

command_section = stdout(root).split("Commands:\n", 1)[1].split("\n\nOptions:", 1)[0]
listed = [line.strip().split()[0] for line in command_section.splitlines() if line.strip()]
check(listed == COMMANDS, f"the root help lists {listed}, expected {COMMANDS}")

for command in COMMANDS:
    # `help` has no page of its own: `burdin help help` and `burdin help` both print the command list.
    if command == "help":
        check(stdout(run("help", "help")) == stdout(root), "`burdin help help` is not the command list")
        continue
    page = run("help", command)
    check(page.returncode == 0, f"`burdin help {command}` failed: {stderr(page)[:300]}")
    check(
        f"usage: burdin {command}" in stdout(page).lower(),
        f"`burdin help {command}` does not name the command's usage:\n{stdout(page)[:300]}",
    )
    page = run(command, "--help")
    check(page.returncode == 0, f"`burdin {command} --help` failed: {stderr(page)[:300]}")
    check(
        f"usage: burdin {command}" in stdout(page).lower(),
        f"`burdin {command} --help` does not name the command's usage:\n{stdout(page)[:300]}",
    )

# `burdin commands` lists every command alphabetically, with its summary.
listing = run("commands")
check(listing.returncode == 0, f"`burdin commands` failed: {stderr(listing)[:300]}")
names = [line.split()[0] for line in stdout(listing).splitlines() if line.strip()]
check(names == sorted(COMMANDS), f"`burdin commands` lists {names}, expected {sorted(COMMANDS)}")
check(run("commands", "extra").returncode == 2, "`burdin commands extra` is not a usage error")

# A representative page is golden, so a change to the page format is visible.
new_help = run("help", "new")
check(stdout(new_help) == NEW_HELP, f"`burdin help new` is not the golden page:\n{stdout(new_help)}")

# BT4: help after `--` belongs to the program, not to `burdin`. Left without a target, `run` works on the working
# directory; checked in an empty directory, where there is no package to run.
with harness.temporary_dir("burdin-cli-empty-") as empty:
    program_help = run("run", "--", "--help", cwd=empty)
    check(program_help.returncode != 0, "`burdin run -- --help` ran without a package")
    check(
        "usage: burdin run" not in stdout(program_help).lower(),
        f"`burdin run -- --help` printed burdin's help:\n{stdout(program_help)[:300]}",
    )

# BT4: the short aliases name their commands: `burdin <alias> --help` is the command's page, and `burdin h <command>`
# is `burdin help <command>`.
for alias, command in [("b", "build"), ("r", "run"), ("t", "test"), ("c", "check")]:
    page = run(alias, "--help")
    check(page.returncode == 0, f"`burdin {alias} --help` failed: {stderr(page)[:300]}")
    check(
        f"usage: burdin {command}" in stdout(page).lower(),
        f"`burdin {alias} --help` is not `{command}`'s page:\n{stdout(page)[:300]}",
    )
help_by_alias = run("h", "run")
check(help_by_alias.returncode == 0 and stdout(help_by_alias) == stdout(run("help", "run")), "`burdin h run` is not `burdin help run`")

# BT4: an unknown command is a usage error with a suggestion for a near miss.
unknown = run("burld")
check(unknown.returncode == 2, f"`burdin burld` exited {unknown.returncode}, expected 2")
check("burld" in stderr(unknown), f"`burdin burld` does not name the word:\n{stderr(unknown)[:400]}")
check("build" in stderr(unknown), f"`burdin burld` gives no suggestion:\n{stderr(unknown)[:400]}")

# BT2: every planned-but-missing Cargo command is unknown today.
for command in OUT_OF_SCOPE:
    result = run(command)
    check(result.returncode == 2, f"`burdin {command}` exited {result.returncode}, expected 2")
    check(
        command in stderr(result) or command in stdout(result),
        f"`burdin {command}` does not name the command:\n{stderr(result)[:300]}",
    )

# BT4: the version.
version = run("--version")
check(version.returncode == 0, f"`burdin --version` failed: {stderr(version)[:300]}")
lines = stdout(version).splitlines()
for prefix in ["burdin ", "channel: ", "target: ", "llvm: ", "commit: ", "profile: "]:
    check(any(line.startswith(prefix) for line in lines), f"`burdin --version` is missing `{prefix}`:\n{stdout(version)}")
version_argument = run("--version", "build")
check(version_argument.returncode == 2, f"`burdin --version build` exited {version_argument.returncode}, expected 2")

# BT9: shell completions. Each script names every command, alias, and long option of the tree; the shell parses it
# when the shell is installed.
import re
import shutil

root_text = stdout(root)
command_aliases = {}
for line in command_section.splitlines():
    name = line.split()[0]
    match = re.search(r"\[alias: ([a-z]+)\]", line)
    command_aliases[name] = match.group(1) if match else None
long_options = {}
for command in COMMANDS:
    if command == "help":
        continue
    long_options[command] = set(re.findall(r"^\s+(?:-\w, )?(--[a-z0-9][a-z0-9-]*)", stdout(run("help", command)), re.M))
SCRIPTS = {}
for shell in ["bash", "zsh", "fish", "powershell"]:
    result = run("completions", shell)
    check(result.returncode == 0, f"`burdin completions {shell}` failed: {stderr(result)[:300]}")
    script = stdout(result)
    SCRIPTS[shell] = script
    check(stdout(run("completions", shell)) == script, f"`burdin completions {shell}` is not deterministic")
    check(script.startswith("#"), f"`burdin completions {shell}` does not start with a comment:\n{script[:100]}")
    for command in COMMANDS:
        check(re.search(rf"\b{command}\b", script) is not None, f"the {shell} script does not name `{command}`")
        alias = command_aliases[command]
        if alias:
            check(re.search(rf"(?<![\w-]){alias}(?![\w-])", script) is not None, f"the {shell} script has no alias `{alias}`")
    for command, options in long_options.items():
        for option in options:
            spelled = f"-l {option[2:]}" if shell == "fish" else option
            check(spelled in script, f"the {shell} script does not offer `{option}` of `{command}`")
    check(("-l version" if shell == "fish" else "--version") in script, f"the {shell} script does not offer `--version`")
check("complete -o filenames -F _burdin burdin" in SCRIPTS["bash"], "the bash script is not registered")
check(SCRIPTS["zsh"].startswith("#compdef burdin"), "the zsh script has no #compdef line")
check("complete -c burdin -n __fish_use_subcommand -a build" in SCRIPTS["fish"], "the fish script does not offer `build`")
check("Register-ArgumentCompleter -Native -CommandName 'burdin'" in SCRIPTS["powershell"], "the PowerShell script is not registered")

# The scripts parse in their shells (those installed here).
with harness.temporary_dir("burdin-completions-") as scratch:
    for shell, script in SCRIPTS.items():
        # PowerShell only dot-sources a `.ps1` file; any other extension is run as a program.
        file = scratch / f"burdin.{'ps1' if shell == 'powershell' else shell}"
        harness.write_text(file, script)
        syntax = {
            "bash": ["bash", "-n", str(file)],
            "zsh": ["zsh", "-n", str(file)],
            "fish": ["fish", "--no-execute", str(file)],
        }.get(shell)
        # On Windows `bash` resolves to the WSL launcher, which cannot read a Windows path.
        if syntax is not None and shutil.which(syntax[0]) and harness.PLATFORM != "windows":
            parsed = harness.run(syntax)
            check(parsed.returncode == 0, f"the {shell} script does not parse: {stderr(parsed)[:300]}")
    powershell = shutil.which("pwsh")
    if powershell:
        probe = (
            f". '{scratch / 'burdin.ps1'}'; "
            "foreach ($line in 'burdin bu', 'burdin build --rel', 'burdin completions ') { "
            "$r = TabExpansion2 -inputScript $line -cursorColumn $line.Length; "
            "($r.CompletionMatches | ForEach-Object CompletionText) -join ' ' }"
        )
        completed = harness.run([powershell, "-NoProfile", "-NonInteractive", "-Command", probe])
        lines = stdout(completed).splitlines()
        check(completed.returncode == 0 and lines[:1] == ["build"], f"PowerShell completes `burdin bu` as {lines!r}")
        check(lines[1:2] == ["--release"], f"PowerShell completes `burdin build --rel` as {lines!r}")
        check(lines[2:3] == ["bash fish powershell zsh"], f"PowerShell completes `burdin completions ` as {lines!r}")

    # bash completes through its own machinery when it is installed.
    if shutil.which("bash") and harness.PLATFORM != "windows":
        file = scratch / "burdin.bash"
        probe = (
            f"source '{file}'\n"
            'comp() { COMP_WORDS=("$@"); COMP_CWORD=$((${#COMP_WORDS[@]}-1)); _burdin; echo "${COMPREPLY[*]}"; }\n'
            "comp burdin bu\ncomp burdin build --rel\ncomp burdin help ex\ncomp burdin completions ''\n"
        )
        completed = harness.run(["bash", "-c", probe])
        check(
            stdout(completed).splitlines() == ["build", "--release", "expand explain", "bash zsh fish powershell"],
            f"bash completes {stdout(completed)!r}",
        )

# BT9: no shell, a second word, and an unknown shell are usage errors.
for arguments, fragment in [([], "needs a shell"), (["bash", "zsh"], "takes one shell"), (["tcsh"], "unknown shell `tcsh`")]:
    result = run("completions", *arguments)
    check(result.returncode == 2, f"`burdin completions {' '.join(arguments)}` exited {result.returncode}, expected 2")
    check(fragment in stderr(result), f"`burdin completions {' '.join(arguments)}` says {stderr(result)[:200]!r}")
    check(stdout(result) == "", f"`burdin completions {' '.join(arguments)}` wrote to standard output")

# BT9: manual pages.
main_page = stdout(run("man"))
check(main_page.startswith('.TH BURDIN 1 "" "burdin"'), f"`burdin man` does not open with .TH:\n{main_page[:200]}")
for command in COMMANDS:
    if command == "help":
        continue
    check(f"\\fBburdin\\-{command}\\fR(1)" in main_page, f"`burdin man` does not list `burdin-{command}(1)`")
check(".SH ENVIRONMENT" in main_page and "BURDIN_CC" in main_page, "`burdin man` has no ENVIRONMENT section")
for command in COMMANDS:
    if command == "help":
        continue
    page = stdout(run("man", command))
    check(page.startswith(f'.TH BURDIN\\-{command.upper()} 1'), f"`burdin man {command}` does not open with .TH:\n{page[:120]}")
    check(f"\\fB\\-\\-help\\fR" in page, f"`burdin man {command}` does not document --help")
    for option in long_options[command]:
        check(option.replace("-", "\\-") in page, f"`burdin man {command}` does not document `{option}`")
    check(stdout(run("man", command_aliases[command] or command)) == page, f"`burdin man` of `{command}` differs by alias")
check(stdout(run("man", "new")) == NEW_MAN, f"`burdin man new` is not the golden page:\n{stdout(run('man', 'new'))}")
for arguments, fragment in [(["nope"], "`nope` is not a command"), (["new", "run"], "takes one command"), (["--out"], "needs a directory"), (["--bogus"], "unknown option")]:
    result = run("man", *arguments)
    check(result.returncode == 2 and fragment in stderr(result), f"`burdin man {' '.join(arguments)}` exited {result.returncode}: {stderr(result)[:200]!r}")
with harness.temporary_dir("burdin-man-") as pages:
    written = run("man", "--out", str(pages / "out"))
    check(written.returncode == 0, f"`burdin man --out` failed: {stderr(written)[:300]}")
    names = sorted(path.name for path in (pages / "out").iterdir())
    expected = sorted(["burdin.1"] + [f"burdin-{c}.1" for c in COMMANDS])
    check(names == expected, f"`burdin man --out` wrote {names}, expected {expected}")
    check((pages / "out" / "burdin.1").read_text(encoding="utf-8").replace("\r", "") == main_page, "burdin.1 is not `burdin man`")
    one = run("man", "run", "--out", str(pages / "one"))
    check(one.returncode == 0 and [p.name for p in (pages / "one").iterdir()] == ["burdin-run.1"], "`burdin man run --out` did not write one page")
    groff = shutil.which("groff")
    if groff:
        for path in (pages / "out").iterdir():
            rendered = harness.run([groff, "-man", "-Tutf8", "-ww", "-z", str(path)])
            check(rendered.returncode == 0 and stderr(rendered) == "", f"groff rejects {path.name}: {stderr(rendered)[:300]}")

# BT7: one fixture package through build, run, check, and test.
MANIFEST = '[package]\nname = "app"\nversion = "0.1.0"\n'
MAIN = """fn double(x: i32): i32 {
    x * 2
}

fn main() {
    println("{}", double(21))
}

test "doubles" {
    assert_eq(double(2), 4)?
}
"""

with harness.temporary_dir("burdin-cli-") as work:
    app = work / "app"
    (app / "src").mkdir(parents=True)
    harness.write_text(app / "burdin.toml", MANIFEST)
    harness.write_text(app / "src" / "main.bd", MAIN)

    exe = work / ("appbin.exe" if harness.PLATFORM == "windows" else "appbin")
    built = run("build", "app", "-o", str(exe), cwd=work)
    check(built.returncode == 0, f"`burdin build app` failed: {stderr(built)[:600]}")
    check(exe.is_file(), f"`burdin build app` wrote no {exe.name}")

    ran = run("run", "app", cwd=work)
    check(ran.returncode == 0, f"`burdin run app` failed: {stderr(ran)[:400]}")
    check(stdout(ran).strip() == "42", f"`burdin run app` printed {stdout(ran)!r}")

    checked = run("check", "app", cwd=work)
    check(checked.returncode == 0, f"`burdin check app` failed: {stderr(checked)[:400]}")
    check(stdout(checked) == "", f"`burdin check app` printed {stdout(checked)!r}")

    tested = run("test", "app", cwd=work)
    check(tested.returncode == 0, f"`burdin test app` failed: {stderr(tested)[:400]}")
    check("1 passed" in stdout(tested), f"`burdin test app` printed {stdout(tested)!r}")

    # BT4: an unknown option is a usage error.
    bogus = run("build", "app", "--bogus", cwd=work)
    check(bogus.returncode == 2, f"`burdin build app --bogus` exited {bogus.returncode}, expected 2")
    check("unknown option" in stderr(bogus), f"`--bogus` is not reported:\n{stderr(bogus)[:300]}")
    # BT4: without a target the working directory is the target; outside a package there is nothing to build.
    outside = run("build", cwd=work)
    check(outside.returncode != 0, f"`burdin build` outside a package exited {outside.returncode}")

    # BT4: the target may be left out. In the package directory, `build`, `run`, and `test` need no argument, and
    # `test` takes a filter in its place.
    here = work / ("here.exe" if harness.PLATFORM == "windows" else "here")
    built_here = run("build", "-o", str(here), cwd=app)
    check(built_here.returncode == 0 and here.is_file(), f"`burdin build` in the package failed: {stderr(built_here)[:400]}")
    ran_here = run("run", cwd=app)
    check(
        ran_here.returncode == 0 and stdout(ran_here).strip() == "42",
        f"`burdin run` in the package printed {stdout(ran_here)!r}: {stderr(ran_here)[:300]}",
    )
    tested_here = run("test", "doubles", cwd=app)
    check(
        tested_here.returncode == 0 and "1 passed" in stdout(tested_here),
        f"`burdin test doubles` in the package printed {stdout(tested_here)!r}: {stderr(tested_here)[:300]}",
    )

    # BT4: the aliases run the same commands.
    aliased_run = run("r", "app", cwd=work)
    check(
        aliased_run.returncode == 0 and stdout(aliased_run).strip() == "42",
        f"`burdin r app` printed {stdout(aliased_run)!r}: {stderr(aliased_run)[:300]}",
    )
    aliased_test = run("t", cwd=app)
    check(
        aliased_test.returncode == 0 and "1 passed" in stdout(aliased_test),
        f"`burdin t` in the package printed {stdout(aliased_test)!r}: {stderr(aliased_test)[:300]}",
    )

print(f"check_cli: {checks} checks")
sys.exit(harness.report_problems(problems))
