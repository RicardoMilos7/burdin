#!/usr/bin/env python3
"""Checks the `markdown` official package (stage 3, issue #545; spec/markdown.md).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * `burdin test packages/markdown`, debug and release: the unit tests and the doc tests;
  * the CommonMark 0.31.2 specification's 652 examples (tests/markdown/commonmark.json), each rendered to exactly the HTML
    the specification gives, with raw HTML and every URL allowed (MD1-MD6);
  * the GFM extension examples (tests/markdown/gfm.json): tables, task list items, strikethrough, extended autolinks,
    and the tag filter (MD10, MD11);
  * the source spans: for every one of those examples, every node's span lies inside the source and inside its parent's
    span (MD7);
  * the golden trees (tests/markdown/ast): the tree dump with spans for blocks, inlines, a table, footnotes, task lists,
    and non-ASCII text;
  * the golden HTML of the safe defaults (tests/markdown/safe), of `RawHtml.Escape` (tests/markdown/escape), and of
    `RawHtml.Sanitize` (tests/markdown/sanitize), and that no output of the XSS corpus holds a script tag, an event handler
    attribute, or a `javascript:` URL (MD12-MD14);
  * `use markdown` loads the package with no manifest entry, and `burdin.lock` pins it (and `html`, which it uses) as
    official.

`--bless` rewrites the `.expected` files from the compiler's output; review the diff before committing.
"""

import json
import sys
from html.parser import HTMLParser

import harness
import pkgcheck

PROGRAM = """\
use markdown

fn check_node(doc: &markdown.Document, id: usize, parent: markdown.Span, problems: &mut List<String>) {
    let span = doc.span(id)
    if span.start > span.end || span.end > doc.source().len() {
        problems.push(format("{:?} {}..{} outside the source", doc.kind(id), span.start, span.end))
    }
    if span.start < parent.start || span.end > parent.end {
        problems.push(format("{:?} {}..{} outside its parent {}..{}", doc.kind(id), span.start, span.end, parent.start, parent.end))
    }
    for child in doc.children(id).iter() {
        check_node(doc, child, span, problems)
    }
}

fn main() {
    let args = env.args()
    let text = String.from_utf8(fs.read(args[2].as_str()).unwrap()).unwrap()
    let mode = args[1].as_str()
    let mut options = if mode == "commonmark" { markdown.Options.commonmark() } else { markdown.Options.new() }
    if mode == "commonmark" || mode == "gfm" || mode == "spans" {
        options.trusted()
    }
    if mode == "gfm" {
        options.tag_filter = true
    }
    if mode == "escape" {
        options.raw_html = markdown.RawHtml.Escape
    }
    if mode == "sanitize" {
        options.raw_html = markdown.RawHtml.Sanitize
    }
    let cases: List<String> = text.split("\\0").map(|s: str|: String { s.to_string() }).collect()
    let mut first = true
    for case in cases.iter() {
        if !first {
            print("\\0")
        }
        first = false
        if mode == "spans" {
            let doc = markdown.parse_with(case.as_str(), &options)
            let mut problems = List<String>.new()
            check_node(&doc, doc.root(), markdown.Span { start: 0, end: doc.source().len() }, &mut problems)
            print(problems.join("; "))
        } else if mode == "dump" {
            print(markdown.parse(case.as_str()).dump())
        } else {
            print(markdown.to_html_with(case.as_str(), &options))
        }
    }
}
"""

class Scanner(HTMLParser):
    """Collects what a browser would run from an HTML document: a script, an event handler, a dangerous URL."""

    UNSAFE_TAGS = {"script", "style", "iframe", "object", "embed", "svg", "math", "frame", "frameset", "base", "meta", "link"}

    def __init__(self):
        super().__init__()
        self.found = []

    def handle_starttag(self, tag, attrs):
        if tag in self.UNSAFE_TAGS:
            self.found.append(f"<{tag}>")
        for name, value in attrs:
            lowered = (value or "").strip().lower()
            if name.startswith("on"):
                self.found.append(f"{tag} {name}")
            if name in ("href", "src", "action", "formaction", "poster") and lowered.startswith(("javascript:", "vbscript:", "data:text")):
                self.found.append(f"{tag} {name}={lowered[:20]}")


def dangerous(output: str) -> list:
    scanner = Scanner()
    scanner.feed(output)
    scanner.close()
    return scanner.found


c = pkgcheck.PackageCheck("markdown", PROGRAM)
FIXTURES = harness.TESTS / "markdown"
BLESS = "--bless" in sys.argv


def spec_cases(name: str):
    return json.loads(harness.read_text(FIXTURES / name))


def run_cases(mode: str, cases: list, work):
    path = work / f"{mode}.cases"
    path.write_bytes("\0".join(cases).encode("utf-8"))
    result = c.run_driver(mode, path)
    c.check(result.returncode == 0, f"markdown driver ({mode}) ended with status {result.returncode}: {c.text(result.stderr)[:400]}")
    outputs = result.stdout.decode("utf-8", "replace").split("\0")
    c.check(len(outputs) == len(cases), f"markdown driver ({mode}) printed {len(outputs)} outputs for {len(cases)} cases")
    return outputs


def compare_folder(mode: str, folder: str, work):
    files = sorted((FIXTURES / folder).glob("*.md"))
    c.check(len(files) >= 1, f"tests/markdown/{folder} has no fixtures")
    for fixture in files:
        expected = fixture.with_suffix(".expected")
        output = run_cases(mode, [fixture.read_bytes().decode("utf-8")], work)[0]
        if BLESS:
            expected.write_bytes(output.encode("utf-8"))
            continue
        c.check(expected.is_file(), f"{folder}/{fixture.name} has no .expected file")
        if expected.is_file():
            wanted = expected.read_bytes().decode("utf-8")
            c.check(output == wanted, f"{folder}/{fixture.name}: printed {output!r}, expected {wanted!r}")


c.check_files()
c.run_package_tests()

with harness.temporary_dir("burdin-markdown-") as work:
    if c.build_driver(work):
        for mode, name, minimum in (("commonmark", "commonmark.json", 652), ("gfm", "gfm.json", 24)):
            examples = spec_cases(name)
            c.check(len(examples) >= minimum, f"tests/markdown/{name} has {len(examples)} examples, wanted {minimum}")
            outputs = run_cases(mode, [e["markdown"] for e in examples], work)
            failed = [e["example"] for e, out in zip(examples, outputs) if out != e["html"]]
            c.check(not failed, f"{mode}: {len(failed)} examples differ from the specification: {failed[:20]}")
            spans = run_cases("spans", [e["markdown"] for e in examples], work)
            bad = [(e["example"], s) for e, s in zip(examples, spans) if s]
            c.check(not bad, f"{mode}: spans outside the source or the parent: {bad[:5]}")

        compare_folder("dump", "ast", work)
        compare_folder("safe", "safe", work)
        compare_folder("escape", "escape", work)
        compare_folder("sanitize", "sanitize", work)

        for folder in ("safe", "escape", "sanitize"):
            for fixture in sorted((FIXTURES / folder).glob("xss*.md")):
                output = run_cases(folder, [fixture.read_bytes().decode("utf-8")], work)[0]
                c.check(not dangerous(output), f"{folder}/{fixture.name}: dangerous markup survived: {output!r}")

        c.check_lock(pinned=("html",))

sys.exit(c.finish("markdown package"))
