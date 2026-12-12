#!/usr/bin/env python3
"""Checks every Carrot code block in the agent skill (`skills/carrot/`) against the compiler (issue #1288).
Needs a built driver. Usage: tests/check_skill.py [-v]

CARROT selects the driver, like tests/run_tests.py. CARROT_PACKAGES is set to this repository's `packages/` folder
unless the environment already names one, so a block that writes `use args` or `use json` reads the packages in this
checkout.

The rules follow the website's example check (`website/scripts/check-examples.mjs`), so a block reads the same in both
places. For each ```carrot block in `skills/carrot/SKILL.md` and `skills/carrot/references/*.md`:

  * a block whose info string says `fragment` (```carrot fragment) is not checked: it is a piece of a program, such
    as a few statements, that does not compile on its own;
  * a block whose info string says `fails E0123` must fail to compile, and the compiler's output must name that code.
    These are the blocks that show a mistake next to its fix;
  * a block with `test "..."` items is run with `carrot test`, which also fails on a leak;
  * any other block is run with `carrot run` when it has `fn main`, and type-checked with `carrot check` (with an empty
    `fn main` appended) when it does not. A program's standard input is two short lines of text (STDIN below), so a
    block that reads standard input has something to read.

Each block runs in its own empty directory, as a `carrot test` test does.

The skill tells an agent how to write Carrot, so an example that stops compiling teaches the wrong thing. The checks
print one line per problem and exit with status 1 when there is any.
"""

import os
import re
import sys
from pathlib import Path

import harness

SKILL = harness.ROOT / "skills" / "carrot"
BLOCK = re.compile(r"^```carrot([^\n]*)\n(.*?)^```[ \t]*$", re.MULTILINE | re.DOTALL)
CODE = re.compile(r"^E[0-9]{4}$")
STDIN = b"first line\nsecond line\n"

problems = []
verbose = "-v" in sys.argv[1:]


def skill_files():
    files = [SKILL / "SKILL.md"]
    files.extend(sorted((SKILL / "references").glob("*.md")))
    return [path for path in files if path.is_file()]


def blocks(path: Path):
    """Yields (line, info words, source) for every ```carrot block of a Markdown file."""
    text = harness.read_text(path)
    for match in BLOCK.finditer(text):
        line = text.count("\n", 0, match.start()) + 1
        yield line, match.group(1).split(), match.group(2)


def output_of(result) -> str:
    return harness.text(result.stdout or b"") + harness.text(result.stderr or b"")


def check_block(carrot: str, env, work: Path, index: int, where: str, info, source: str) -> bool:
    if "fragment" in info:
        return False
    expected = [word for word in info if CODE.match(word)]
    if "fails" in info and not expected:
        problems.append(f"{where}: a `fails` block names no error code (```carrot fails E0123)")
        return True
    has_main = re.search(r"\bfn\s+main\s*\(", source) is not None
    has_tests = re.search(r'^\s*test\s+"', source, re.MULTILINE) is not None
    if not has_main:
        source = f"{source}\nfn main() {{}}\n"
    folder = work / f"block-{index}"
    folder.mkdir()
    path = folder / "main.ct"
    harness.write_text(path, source)
    if "fails" in info:
        command = "check"
    elif has_tests:
        command = "test"
    elif has_main:
        command = "run"
    else:
        command = "check"
    result = harness.run([carrot, command, path], cwd=folder, env=env, timeout=300, input=STDIN)
    output = output_of(result)
    if "fails" in info:
        if result.returncode == 0:
            problems.append(f"{where}: expected {', '.join(expected)}, but the block compiles")
        else:
            for code in expected:
                if code not in output:
                    problems.append(f"{where}: expected {code}, got:\n{output.rstrip()}")
    elif result.returncode != 0:
        problems.append(f"{where}: `carrot {command}` exited with status {result.returncode}:\n{output.rstrip()}")
    if verbose:
        print(f"{where}: carrot {command}")
    return True


def main() -> int:
    carrot = harness.require_carrot(
        2, "error: compiler driver not found. Build it first or set CARROT=/path/to/carrot"
    )
    env = dict(os.environ)
    env.setdefault("CARROT_PACKAGES", str(harness.ROOT / "packages"))
    env["NO_COLOR"] = "1"
    checked = 0
    index = 0
    with harness.temporary_dir("carrot-skill-") as work:
        for path in skill_files():
            relative = path.relative_to(harness.ROOT).as_posix()
            for line, info, source in blocks(path):
                index += 1
                if check_block(carrot, env, work, index, f"{relative}:{line}", info, source):
                    checked += 1
    if checked == 0:
        problems.append("skills/carrot: no ```carrot code block was found")
    status = harness.report_problems(problems)
    if status == 0:
        print(f"All {checked} Carrot code blocks in the skill check out.")
    return status


if __name__ == "__main__":
    sys.exit(main())
