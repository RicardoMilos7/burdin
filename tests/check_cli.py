#!/usr/bin/env python3
"""Checks the build tool's command surface (`spec/build-tool.md`, issue #338).

Needs a built driver. CARROT selects it, like tests/run_tests.py.

What it checks:
  * the root `--help` is the golden command list: every command in scope, its summary, and the order;
  * `carrot help <command>` and `carrot <command> --help` work for every command in scope, and a representative
    command page is golden;
  * an unknown command exits 2, names the word, and suggests a near miss;
  * every Cargo command that is planned but not implemented is rejected as an unknown command;
  * `-V`/`--version` prints the documented metadata and takes no arguments;
  * `carrot completions <shell>` writes a script for each shell that names every command, alias, and option of the
    tree, parses in the shell when it is installed, and is refused for no shell or an unknown one (BT9);
  * `carrot man` writes roff pages for `carrot` and every command (golden for one), they match the help's options,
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


carrot = harness.require_carrot()

# BT1: every command in scope, in the order the root help lists them.
COMMANDS = [
    "build",
    "run",
    "test",
    "check",
    "new",
    "init",
    "add",
    "remove",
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
    "audit",
    "deny",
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
    "owner",
    "logout",
    "uninstall",
    "info",
]

ROOT_HELP = """The Carrot compiler and toolchain

Usage: carrot [OPTIONS] [COMMAND]

Commands:
  build        Compile a file or package into an executable [alias: b]
  run          Build a program and run it [alias: r]
  test         Build and run the `test` blocks of a file or package [alias: t]
  check        Type-check a program and run the memory checks, without generating code [alias: c]
  new          Create a new package [alias: n]
  init         Create a package in an existing directory [alias: i]
  add          Add a path or git dependency to carrot.toml [alias: a]
  remove       Remove a dependency from carrot.toml and update carrot.lock [alias: rm]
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
  ssr          Structural search and replace: match a pattern written as Carrot code across a package [alias: s]
  refactor     Refactor code: extract, inline, change a signature, or move an item [alias: rf]
  expand       Print the source after constants, derives, default arguments, and operators [alias: xp]
  asm          Print the assembly or LLVM IR of one function, with its source [alias: as]
  bloat        Report the size of each function, module, package, and generic in the executable [alias: bl]
  explain      Print the reference entry for an error code or lint [alias: ex]
  package      Write the package's reproducible archive to target/package [alias: pk]
  vendor       Copy the git dependencies into vendor/ for offline builds [alias: v]
  install      Build and install a package's binary targets into <root>/bin [alias: in]
  update       Update one or all dependencies in carrot.lock within their requirements [alias: up]
  tree         Print the dependency tree of a package [alias: tr]
  audit        Audit dependencies for known vulnerabilities, yanked versions, or unsafe code
  deny         Check dependency licenses, sources, bans, and duplicate versions against [policy]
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

See `carrot help <command>` for more information on a specific command.
"""

NEW_HELP = """Create a new package

Usage: carrot new <name> [--lib | --bin]

Arguments:
  <name>  The package directory to create

Options:
      --lib   Create a library: src/lib.ct, which `carrot test` runs and other packages `use`
      --bin   Create a program: src/main.ct, which `carrot run` runs (the default)
  -h, --help  Print help

Creates <name>/carrot.toml, <name>/src/main.ct (or <name>/src/lib.ct with --lib), and <name>/.gitignore. It refuses a path that already exists.
"""

NEW_MAN = r""".TH CARROT\-NEW 1 "" "carrot" "Carrot Manual"
.SH NAME
carrot\-new \- Create a new package
.SH SYNOPSIS
.nf
carrot new <name> [\-\-lib | \-\-bin]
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
Create a library: src/lib.ct, which `carrot test` runs and other packages `use`
.TP
\fB\-\-bin\fR
Create a program: src/main.ct, which `carrot run` runs (the default)
.TP
\fB\-h\fR, \fB\-\-help\fR
Print help
.SH NOTES
Creates <name>/carrot.toml, <name>/src/main.ct (or <name>/src/lib.ct with \-\-lib), and <name>/.gitignore. It refuses a path that already exists.
.SH "SEE ALSO"
\fBcarrot\fR(1)
"""


def run(*arguments, cwd=None):
    return harness.run([carrot, *arguments], cwd=cwd)


def stdout(result) -> str:
    return harness.text(result.stdout).replace("\r", "")


def stderr(result) -> str:
    return harness.text(result.stderr).replace("\r", "")


# BT4 and BT1: the root page is the golden command list, and every command has a page.
root = run("--help")
check(root.returncode == 0, f"`carrot --help` failed: {stderr(root)[:400]}")
check(stdout(root) == ROOT_HELP, f"`carrot --help` is not the golden command list:\n{stdout(root)}")

command_section = stdout(root).split("Commands:\n", 1)[1].split("\n\nOptions:", 1)[0]
listed = [line.strip().split()[0] for line in command_section.splitlines() if line.strip()]
check(listed == COMMANDS, f"the root help lists {listed}, expected {COMMANDS}")

for command in COMMANDS:
    # `help` has no page of its own: `carrot help help` and `carrot help` both print the command list.
    if command == "help":
        check(stdout(run("help", "help")) == stdout(root), "`carrot help help` is not the command list")
        continue
    page = run("help", command)
    check(page.returncode == 0, f"`carrot help {command}` failed: {stderr(page)[:300]}")
    check(
        f"usage: carrot {command}" in stdout(page).lower(),
        f"`carrot help {command}` does not name the command's usage:\n{stdout(page)[:300]}",
    )
    page = run(command, "--help")
    check(page.returncode == 0, f"`carrot {command} --help` failed: {stderr(page)[:300]}")
    check(
        f"usage: carrot {command}" in stdout(page).lower(),
        f"`carrot {command} --help` does not name the command's usage:\n{stdout(page)[:300]}",
    )

# `carrot commands` lists every command alphabetically, with its summary.
listing = run("commands")
check(listing.returncode == 0, f"`carrot commands` failed: {stderr(listing)[:300]}")
names = [line.split()[0] for line in stdout(listing).splitlines() if line.strip()]
check(names == sorted(COMMANDS), f"`carrot commands` lists {names}, expected {sorted(COMMANDS)}")
check(run("commands", "extra").returncode == 2, "`carrot commands extra` is not a usage error")

# A representative page is golden, so a change to the page format is visible.
new_help = run("help", "new")
check(stdout(new_help) == NEW_HELP, f"`carrot help new` is not the golden page:\n{stdout(new_help)}")

# BT4: help after `--` belongs to the program, not to `carrot`. Left without a target, `run` works on the working
# directory; checked in an empty directory, where there is no package to run.
with harness.temporary_dir("carrot-cli-empty-") as empty:
    program_help = run("run", "--", "--help", cwd=empty)
    check(program_help.returncode != 0, "`carrot run -- --help` ran without a package")
    check(
        "usage: carrot run" not in stdout(program_help).lower(),
        f"`carrot run -- --help` printed carrot's help:\n{stdout(program_help)[:300]}",
    )

# BT4: the short aliases name their commands: `carrot <alias> --help` is the command's page, and `carrot h <command>`
# is `carrot help <command>`.
for alias, command in [("b", "build"), ("r", "run"), ("t", "test"), ("c", "check")]:
    page = run(alias, "--help")
    check(page.returncode == 0, f"`carrot {alias} --help` failed: {stderr(page)[:300]}")
    check(
        f"usage: carrot {command}" in stdout(page).lower(),
        f"`carrot {alias} --help` is not `{command}`'s page:\n{stdout(page)[:300]}",
    )
help_by_alias = run("h", "run")
check(help_by_alias.returncode == 0 and stdout(help_by_alias) == stdout(run("help", "run")), "`carrot h run` is not `carrot help run`")

# BT4: an unknown command is a usage error with a suggestion for a near miss.
unknown = run("burld")
check(unknown.returncode == 2, f"`carrot burld` exited {unknown.returncode}, expected 2")
check("burld" in stderr(unknown), f"`carrot burld` does not name the word:\n{stderr(unknown)[:400]}")
check("build" in stderr(unknown), f"`carrot burld` gives no suggestion:\n{stderr(unknown)[:400]}")

# BT2: every planned-but-missing Cargo command is unknown today.
for command in OUT_OF_SCOPE:
    result = run(command)
    check(result.returncode == 2, f"`carrot {command}` exited {result.returncode}, expected 2")
    check(
        command in stderr(result) or command in stdout(result),
        f"`carrot {command}` does not name the command:\n{stderr(result)[:300]}",
    )

# BT4: the version.
version = run("--version")
check(version.returncode == 0, f"`carrot --version` failed: {stderr(version)[:300]}")
lines = stdout(version).splitlines()
for prefix in ["carrot ", "channel: ", "target: ", "llvm: ", "commit: ", "profile: "]:
    check(any(line.startswith(prefix) for line in lines), f"`carrot --version` is missing `{prefix}`:\n{stdout(version)}")
version_argument = run("--version", "build")
check(version_argument.returncode == 2, f"`carrot --version build` exited {version_argument.returncode}, expected 2")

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
    check(result.returncode == 0, f"`carrot completions {shell}` failed: {stderr(result)[:300]}")
    script = stdout(result)
    SCRIPTS[shell] = script
    check(stdout(run("completions", shell)) == script, f"`carrot completions {shell}` is not deterministic")
    check(script.startswith("#"), f"`carrot completions {shell}` does not start with a comment:\n{script[:100]}")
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
check("complete -o filenames -F _carrot carrot" in SCRIPTS["bash"], "the bash script is not registered")
check(SCRIPTS["zsh"].startswith("#compdef carrot"), "the zsh script has no #compdef line")
check("complete -c carrot -n __fish_use_subcommand -a build" in SCRIPTS["fish"], "the fish script does not offer `build`")
check("Register-ArgumentCompleter -Native -CommandName 'carrot'" in SCRIPTS["powershell"], "the PowerShell script is not registered")

# The scripts parse in their shells (those installed here).
with harness.temporary_dir("carrot-completions-") as scratch:
    for shell, script in SCRIPTS.items():
        # PowerShell only dot-sources a `.ps1` file; any other extension is run as a program.
        file = scratch / f"carrot.{'ps1' if shell == 'powershell' else shell}"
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
            f". '{scratch / 'carrot.ps1'}'; "
            "foreach ($line in 'carrot bu', 'carrot build --rel', 'carrot completions ') { "
            "$r = TabExpansion2 -inputScript $line -cursorColumn $line.Length; "
            "($r.CompletionMatches | ForEach-Object CompletionText) -join ' ' }"
        )
        completed = harness.run([powershell, "-NoProfile", "-NonInteractive", "-Command", probe])
        lines = stdout(completed).splitlines()
        check(completed.returncode == 0 and lines[:1] == ["build"], f"PowerShell completes `carrot bu` as {lines!r}")
        check(lines[1:2] == ["--release"], f"PowerShell completes `carrot build --rel` as {lines!r}")
        check(lines[2:3] == ["bash fish powershell zsh"], f"PowerShell completes `carrot completions ` as {lines!r}")

    # bash completes through its own machinery when it is installed.
    if shutil.which("bash") and harness.PLATFORM != "windows":
        file = scratch / "carrot.bash"
        probe = (
            f"source '{file}'\n"
            'comp() { COMP_WORDS=("$@"); COMP_CWORD=$((${#COMP_WORDS[@]}-1)); _carrot; echo "${COMPREPLY[*]}"; }\n'
            "comp carrot bu\ncomp carrot build --rel\ncomp carrot help ex\ncomp carrot completions ''\n"
        )
        completed = harness.run(["bash", "-c", probe])
        check(
            stdout(completed).splitlines() == ["build", "--release", "expand explain", "bash zsh fish powershell"],
            f"bash completes {stdout(completed)!r}",
        )

# BT9: no shell, a second word, and an unknown shell are usage errors.
for arguments, fragment in [([], "needs a shell"), (["bash", "zsh"], "takes one shell"), (["tcsh"], "unknown shell `tcsh`")]:
    result = run("completions", *arguments)
    check(result.returncode == 2, f"`carrot completions {' '.join(arguments)}` exited {result.returncode}, expected 2")
    check(fragment in stderr(result), f"`carrot completions {' '.join(arguments)}` says {stderr(result)[:200]!r}")
    check(stdout(result) == "", f"`carrot completions {' '.join(arguments)}` wrote to standard output")

# BT9: manual pages.
main_page = stdout(run("man"))
check(main_page.startswith('.TH CARROT 1 "" "carrot"'), f"`carrot man` does not open with .TH:\n{main_page[:200]}")
for command in COMMANDS:
    if command == "help":
        continue
    check(f"\\fBcarrot\\-{command}\\fR(1)" in main_page, f"`carrot man` does not list `carrot-{command}(1)`")
check(".SH ENVIRONMENT" in main_page and "CARROT_CC" in main_page, "`carrot man` has no ENVIRONMENT section")
for command in COMMANDS:
    if command == "help":
        continue
    page = stdout(run("man", command))
    check(page.startswith(f'.TH CARROT\\-{command.upper()} 1'), f"`carrot man {command}` does not open with .TH:\n{page[:120]}")
    check(f"\\fB\\-\\-help\\fR" in page, f"`carrot man {command}` does not document --help")
    for option in long_options[command]:
        check(option.replace("-", "\\-") in page, f"`carrot man {command}` does not document `{option}`")
    check(stdout(run("man", command_aliases[command] or command)) == page, f"`carrot man` of `{command}` differs by alias")
check(stdout(run("man", "new")) == NEW_MAN, f"`carrot man new` is not the golden page:\n{stdout(run('man', 'new'))}")
for arguments, fragment in [(["nope"], "`nope` is not a command"), (["new", "run"], "takes one command"), (["--out"], "needs a directory"), (["--bogus"], "unknown option")]:
    result = run("man", *arguments)
    check(result.returncode == 2 and fragment in stderr(result), f"`carrot man {' '.join(arguments)}` exited {result.returncode}: {stderr(result)[:200]!r}")
with harness.temporary_dir("carrot-man-") as pages:
    written = run("man", "--out", str(pages / "out"))
    check(written.returncode == 0, f"`carrot man --out` failed: {stderr(written)[:300]}")
    names = sorted(path.name for path in (pages / "out").iterdir())
    expected = sorted(["carrot.1"] + [f"carrot-{c}.1" for c in COMMANDS])
    check(names == expected, f"`carrot man --out` wrote {names}, expected {expected}")
    check((pages / "out" / "carrot.1").read_text(encoding="utf-8").replace("\r", "") == main_page, "carrot.1 is not `carrot man`")
    one = run("man", "run", "--out", str(pages / "one"))
    check(one.returncode == 0 and [p.name for p in (pages / "one").iterdir()] == ["carrot-run.1"], "`carrot man run --out` did not write one page")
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

with harness.temporary_dir("carrot-cli-") as work:
    app = work / "app"
    (app / "src").mkdir(parents=True)
    harness.write_text(app / "carrot.toml", MANIFEST)
    harness.write_text(app / "src" / "main.ct", MAIN)

    exe = work / ("appbin.exe" if harness.PLATFORM == "windows" else "appbin")
    built = run("build", "app", "-o", str(exe), cwd=work)
    check(built.returncode == 0, f"`carrot build app` failed: {stderr(built)[:600]}")
    check(exe.is_file(), f"`carrot build app` wrote no {exe.name}")

    ran = run("run", "app", cwd=work)
    check(ran.returncode == 0, f"`carrot run app` failed: {stderr(ran)[:400]}")
    check(stdout(ran).strip() == "42", f"`carrot run app` printed {stdout(ran)!r}")

    checked = run("check", "app", cwd=work)
    check(checked.returncode == 0, f"`carrot check app` failed: {stderr(checked)[:400]}")
    check(stdout(checked) == "", f"`carrot check app` printed {stdout(checked)!r}")

    tested = run("test", "app", cwd=work)
    check(tested.returncode == 0, f"`carrot test app` failed: {stderr(tested)[:400]}")
    check("1 passed" in stdout(tested), f"`carrot test app` printed {stdout(tested)!r}")

    # BT4: an unknown option is a usage error.
    bogus = run("build", "app", "--bogus", cwd=work)
    check(bogus.returncode == 2, f"`carrot build app --bogus` exited {bogus.returncode}, expected 2")
    check("unknown option" in stderr(bogus), f"`--bogus` is not reported:\n{stderr(bogus)[:300]}")
    # BT4: without a target the working directory is the target; outside a package there is nothing to build.
    outside = run("build", cwd=work)
    check(outside.returncode != 0, f"`carrot build` outside a package exited {outside.returncode}")

    # BT4: the target may be left out. In the package directory, `build`, `run`, and `test` need no argument, and
    # `test` takes a filter in its place.
    here = work / ("here.exe" if harness.PLATFORM == "windows" else "here")
    built_here = run("build", "-o", str(here), cwd=app)
    check(built_here.returncode == 0 and here.is_file(), f"`carrot build` in the package failed: {stderr(built_here)[:400]}")
    ran_here = run("run", cwd=app)
    check(
        ran_here.returncode == 0 and stdout(ran_here).strip() == "42",
        f"`carrot run` in the package printed {stdout(ran_here)!r}: {stderr(ran_here)[:300]}",
    )
    tested_here = run("test", "doubles", cwd=app)
    check(
        tested_here.returncode == 0 and "1 passed" in stdout(tested_here),
        f"`carrot test doubles` in the package printed {stdout(tested_here)!r}: {stderr(tested_here)[:300]}",
    )

    # BT4: the aliases run the same commands.
    aliased_run = run("r", "app", cwd=work)
    check(
        aliased_run.returncode == 0 and stdout(aliased_run).strip() == "42",
        f"`carrot r app` printed {stdout(aliased_run)!r}: {stderr(aliased_run)[:300]}",
    )
    aliased_test = run("t", cwd=app)
    check(
        aliased_test.returncode == 0 and "1 passed" in stdout(aliased_test),
        f"`carrot t` in the package printed {stdout(aliased_test)!r}: {stderr(aliased_test)[:300]}",
    )

print(f"check_cli: {checks} checks")
sys.exit(harness.report_problems(problems))
