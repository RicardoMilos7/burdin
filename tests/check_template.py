#!/usr/bin/env python3
"""Checks the `template` official package (stage 3, issue #546; spec/template.md).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * `burdin test packages/template`, debug and release: the unit tests and the doc tests;
  * the cases in tests/template/cases: each folder holds a `main.txt` (plain text) or `main.html` (HTML, escaped by
    context) with the templates it includes and extends, an optional `data.json` for the context, and an optional
    `lenient` marker (undefined variables print as nothing). The driver renders `main.*` and prints the result, or
    `error: <name>:<line>:<column>: <message>`; `expected` is exactly that text (TP1-TP12);
  * the escaping corpus: every payload in tests/template/cases/xss/payloads.json is rendered into text, quoted and
    unquoted attributes, URLs, a script and a style, and the output is scanned as HTML for a script, an event handler
    attribute, or a `javascript:` URL (TP8);
  * `use template` loads the package with no manifest entry, and `burdin.lock` pins it (and `html` and `json`, which
    it uses) as official.

`--bless` rewrites the `expected` files from the compiler's output; review the diff before committing.
"""

import json
import shutil
import sys
from html.parser import HTMLParser

import harness
import pkgcheck

PROGRAM = """\
use template

fn main() {
    let args = env.args()
    let dir = args[1].clone()
    let data = match io.read_to_string("{dir}/data.json") {
        Result.Ok(text) => text,
        Result.Err(_) => String.from("{{}}"),
    }
    let ctx = match template.Context.from_json(data.as_str()) {
        Result.Ok(ctx) => ctx,
        Result.Err(e) => {
            print("context error: {e}")
            return
        },
    }
    let html = io.read_to_string("{dir}/main.html").is_ok()
    let mut engine = if html { template.Environment.html() } else { template.Environment.text() }
    engine.set_dir(dir.as_str())
    if io.read_to_string("{dir}/lenient").is_ok() {
        engine.set_strict(false)
    }
    match engine.render(if html { "main.html" } else { "main.txt" }, &ctx) {
        Result.Ok(text) => print(text),
        Result.Err(e) => print("error: {e}"),
    }
}
"""


class Scanner(HTMLParser):
    """Collects what a browser would run from an HTML document: a script, an event handler, a dangerous URL."""

    UNSAFE_TAGS = {"iframe", "object", "embed", "svg", "math", "frame", "frameset", "base", "meta", "link", "img", "form"}

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.found = []
        self.scripts = []
        self.in_script = False

    def handle_starttag(self, tag, attrs):
        if tag in self.UNSAFE_TAGS:
            self.found.append(f"<{tag}>")
        if tag == "script":
            self.in_script = True
            self.scripts.append("")
        for name, value in attrs:
            lowered = "".join((value or "").split()).lower()
            if name.startswith("on"):
                self.found.append(f"{tag} {name}")
            if name in ("href", "src", "action", "formaction", "poster") and lowered.startswith(("javascript:", "vbscript:", "data:")):
                self.found.append(f"{tag} {name}={lowered[:20]}")
            if name in ("href", "src") and lowered == "":
                pass

    def handle_endtag(self, tag):
        if tag == "script":
            self.in_script = False

    def handle_data(self, data):
        if self.in_script:
            self.scripts[-1] += data


def dangerous(output: str, payload: str) -> list:
    scanner = Scanner()
    scanner.feed(output)
    scanner.close()
    found = list(scanner.found)
    # Only the page's own two script elements may exist: the payload must not have started another one.
    if len(scanner.scripts) != 1:
        found.append(f"{len(scanner.scripts)} script elements")
    return found


c = pkgcheck.PackageCheck("template", PROGRAM)
CASES = harness.TESTS / "template" / "cases"
BLESS = "--bless" in sys.argv


def render(directory) -> str:
    result = c.run_driver(directory)
    c.check(result.returncode == 0, f"the template driver ended with status {result.returncode} for {directory.name}: {c.text(result.stderr)[:400]}")
    return result.stdout.decode("utf-8", "replace")


c.check_files()
c.run_package_tests()

with harness.temporary_dir("burdin-template-") as work:
    if c.build_driver(work):
        cases = sorted(p for p in CASES.iterdir() if p.is_dir() and p.name != "xss")
        c.check(len(cases) >= 35, f"tests/template/cases has {len(cases)} cases, wanted at least 35")
        for case in cases:
            expected = case / "expected"
            output = render(case)
            if BLESS:
                expected.write_bytes(output.encode("utf-8"))
                continue
            c.check(expected.is_file(), f"{case.name} has no `expected` file")
            if expected.is_file():
                wanted = expected.read_bytes().decode("utf-8")
                c.check(output == wanted, f"{case.name}: printed {output!r}, expected {wanted!r}")

        # The escaping corpus.
        xss = CASES / "xss"
        payloads = json.loads(harness.read_text(xss / "payloads.json"))
        c.check(len(payloads) >= 20, f"xss/payloads.json has {len(payloads)} payloads, wanted at least 20")
        for index, payload in enumerate(payloads):
            folder = work / f"xss{index}"
            folder.mkdir()
            shutil.copy(xss / "main.html", folder / "main.html")
            (folder / "data.json").write_text(json.dumps({"p": payload}), encoding="utf-8")
            output = render(folder)
            # The template has exactly one `<script>` element; `p` is written inside it as data.
            found = dangerous(output, payload)
            c.check(not found, f"xss payload {payload!r}: {found}: {output!r}")
            c.check(not output.startswith("error:"), f"xss payload {payload!r} was refused: {output!r}")
            if BLESS and index == 0:
                (xss / "expected").write_bytes(output.encode("utf-8"))
            elif index == 0:
                c.check((xss / "expected").is_file() and (xss / "expected").read_bytes().decode("utf-8") == output, "xss/expected differs from the output for the first payload")

        c.check_lock(pinned=("html", "json"))

sys.exit(c.finish("template package"))
