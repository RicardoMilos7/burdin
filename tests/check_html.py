#!/usr/bin/env python3
"""Checks the `html` official package (stage 3, issue #1309; spec/html.md).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * `burdin test packages/html`, debug and release: the unit tests, the doc tests, and the fuzz target's replay;
  * the golden trees: every tests/html/tree/*.html parses to exactly the tree in its `.expected` file (HTML1-HTML4);
  * the sanitizer corpus: every tests/html/sanitize/*.html is cleaned to exactly its `.expected` file, and no output
    holds a script tag, an event handler attribute, or a `javascript:` URL (HTML8-HTML12);
  * the parse-write-parse fixed point: writing a parsed tree and parsing it again gives the same tree, and cleaning
    cleaned output changes nothing;
  * `use html` loads the package with no manifest entry, and `burdin.lock` pins it with `source = "official"`.
"""

import re
import sys

import harness
import pkgcheck

PROGRAM = """\
use html

fn main() {
    let args = env.args()
    let text = String.from_utf8(fs.read(args[2].as_str()).unwrap()).unwrap()
    let mode = args[1].as_str()
    if mode == "tree" {
        print(html.parse(text.as_str()).dump())
    } else if mode == "sanitize" {
        println(html.sanitize(text.as_str()))
    } else if mode == "resanitize" {
        println(html.sanitize(html.sanitize(text.as_str()).as_str()))
    } else if mode == "reparse" {
        let first = html.parse(text.as_str())
        let again = html.parse(first.to_html().as_str())
        println("{}", first.dump() == again.dump())
    }
}
"""

c = pkgcheck.PackageCheck("html", PROGRAM)
FIXTURES = harness.TESTS / "html"

c.check_files()
c.run_package_tests()

with harness.temporary_dir("burdin-html-") as work:
    if c.build_driver(work):
        c.compare_fixtures("tree", FIXTURES / "tree", ".html", 15, "tests/html/tree")
        c.compare_fixtures("sanitize", FIXTURES / "sanitize", ".html", 10, "tests/html/sanitize")

        dangerous = re.compile(r"<\s*script|\son\w+\s*=|javascript:|vbscript:|<\s*iframe|<\s*object|<\s*embed", re.I)
        for fixture in sorted((FIXTURES / "sanitize").glob("*.html")):
            result = c.run_driver("sanitize", fixture)
            output = c.text(result.stdout)
            c.check(dangerous.search(output) is None, f"sanitize/{fixture.name}: dangerous markup survived: {output!r}")
            again = c.run_driver("resanitize", fixture)
            c.check(c.text(again.stdout) == output, f"sanitize/{fixture.name}: cleaning the cleaned output changed it")
        for fixture in sorted((FIXTURES / "tree").glob("*.html")):
            result = c.run_driver("reparse", fixture)
            c.check(c.text(result.stdout).strip() == "true", f"tree/{fixture.name}: write then parse is not a fixed point")

        c.check_lock()

sys.exit(c.finish("html package"))
