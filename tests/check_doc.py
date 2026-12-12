#!/usr/bin/env python3
"""Checks `carrot doc` (issues #234, #467, #468, #469, #656, #657, #658). Needs a built driver.
Usage: tests/check_doc.py [--update]

CARROT selects the driver, like tests/run_tests.py; otherwise target/{debug,release}/carrot is used. `--update` rewrites
the golden files under tests/doc/expect/ from the current output (review the diff before committing it).

What it checks (spec/doc.md has the rules, DC1-DC28, and names the checks that cover each):
  * the command line: usage errors exit with status 2, a package that does not compile is not documented;
  * the site of the fixture package tests/doc/geometry: the exact set of files, every page against its golden file, and the
    integrity of the whole site (every `href` and `src` leads to a file, every `#fragment` to an `id`, nothing leaves
    the site);
  * the type page (issue #658): operators written as `a + b`, derived and implemented interfaces, extension methods with
    their origin and the `use` they need, and the methods of a specific generic instance;
  * private items (issue #469): left out by default, shown and marked with `--private`, and the root module's re-exports;
  * intra-doc links (issue #468): the diagnostics (file, line, code) are exactly the `//~` markers of the fixtures under
    tests/doc/links -- `D0001` for a link that names nothing and `D0002` for a link to a `priv` item -- and
    `--deny-warnings` turns them into a failure;
  * the search index (issue #467) parses and names the items, their members, and the modules;
  * the JSON output (issue #656): the golden file, the schema version, determinism, and the same facts as the site;
  * examples (DC28): the programs under a package's `examples/` directory get one page, an overview section, search
    entries, and JSON entries; a package without them gets none;
  * the coverage report and the `missing_docs` lint (issue #657): the golden report, and the lint and the report list
    the same undocumented items;
  * markup in a doc comment stays text; the output directory is never an unrelated directory, and a second run removes
    the pages of items that are gone;
  * serving (DC26, DC27): `carrot doc --serve` and `carrot std` write the site, listen on a free port of 127.0.0.1
    (or the one `--port` names), serve its pages with their types, redirect a directory to its `/`, and never serve a
    file outside the site; `carrot std` keeps its site out of the working directory.
"""

import difflib
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

import harness

problems = []
checks = 0

DOC = harness.TESTS / "doc"
EXPECT = DOC / "expect"
UPDATE = "--update" in sys.argv[1:]
COMMON = ["--no-color", "--diagnostic-format=short"]
MARKER = re.compile(r"//~ ((?:D[0-9]{4}[ ]*)+)")
DIAGNOSTIC = re.compile(r"^(.+?):([0-9]+):([0-9]+): (warning|error)\[(D[0-9]{4})\]")

carrot = harness.require_carrot(
    2, "error: compiler driver not found. Build it first or set CARROT=/path/to/carrot"
)


def add_problem(message: str) -> None:
    problems.append(message)


def check(condition: bool, message: str) -> bool:
    global checks
    checks += 1
    if not condition:
        add_problem(message)
    return condition


def doc(args, cwd=None):
    """Runs `carrot doc`; stdout, stderr, and the exit status."""
    result = harness.run([carrot, "doc", *args], cwd=cwd)
    out = harness.text(harness.normalize(result.stdout))
    err = harness.text(harness.normalize(result.stderr))
    return out, err, result.returncode


def diff(expected: str, actual: str, label: str) -> str:
    lines = difflib.unified_diff(
        expected.splitlines(), actual.splitlines(), f"expected {label}", f"actual {label}", lineterm="", n=2
    )
    return "\n".join(list(lines)[:40])


def golden(path: Path, actual: str, label: str) -> None:
    """Compares `actual` with the golden file (or writes it with --update)."""
    global checks
    checks += 1
    if UPDATE:
        path.parent.mkdir(parents=True, exist_ok=True)
        harness.write_text(path, actual)
        return
    if not path.is_file():
        add_problem(f"{label}: missing golden file {path.relative_to(harness.ROOT).as_posix()} (run with --update)")
        return
    expected = harness.read_text(path)
    if expected != actual:
        add_problem(f"{label}: differs from {path.relative_to(harness.ROOT).as_posix()}\n{diff(expected, actual, label)}")


def site_files(site: Path):
    return sorted(
        p.relative_to(site).as_posix() for p in site.rglob("*") if p.is_file() and p.name != ".carrot-doc"
    )


def page(site: Path, relative: str) -> str:
    return harness.read_text(site / relative)


# --- The command line ---------------------------------------------------------------------------------------------

GEOMETRY = DOC / "geometry"

# Without a target the working directory is the target, so outside a package there is nothing to document.
with harness.temporary_dir("carrot-doc-empty-") as empty:
    out, err, status = doc([], cwd=empty)
    check(status == 1 and "carrot.toml" in err, f"cli: no target outside a package: exit {status}: {err.strip()[:300]}")

for label, args in [
    ("an unknown option", [str(GEOMETRY), "--frobnicate"]),
    ("a second target", [str(GEOMETRY), str(GEOMETRY)]),
    ("an unknown format", [str(GEOMETRY), "--output-format", "pdf"]),
    ("--coverage with -o", [str(GEOMETRY), "--coverage", "-o", "x"]),
    ("--output-format without a value", [str(GEOMETRY), "--output-format"]),
    ("--std with a target", ["--std", str(GEOMETRY)]),
    ("--std with -p", ["--std", "-p", "geometry"]),
    ("--std with --workspace", ["--std", "--workspace"]),
    ("--std with -o and --coverage", ["--std", "--coverage", "-o", "x"]),
    ("--port without --serve", [str(GEOMETRY), "--port", "8080"]),
    ("--open without --serve", [str(GEOMETRY), "--open"]),
    ("--serve with --coverage", [str(GEOMETRY), "--serve", "--coverage"]),
    ("--serve with json", [str(GEOMETRY), "--serve", "--output-format", "json"]),
    ("--port out of range", [str(GEOMETRY), "--serve", "--port", "70000"]),
    ("--port not a number", [str(GEOMETRY), "--serve", "--port", "http"]),
]:
    out, err, status = doc(args)
    check(status == 2, f"cli: {label}: expected exit status 2, got {status}: {err.strip()[:300]}")
    check("usage:" in err and "carrot doc" in err, f"cli: {label}: the usage text is missing: {err.strip()[:300]}")

with harness.temporary_dir("carrot-doc-errors-") as work:
    out, err, status = doc([str(DOC / "errors" / "type_error.ct"), "-o", str(work / "site"), *COMMON])
    check(status == 1, f"errors: a package that does not compile: expected exit status 1, got {status}")
    check("could not check" in err and "error[E" in err, f"errors: the compile error is not reported: {err.strip()[:300]}")
    check(not (work / "site").exists(), "errors: a package that does not compile has no site")

# --- The site of the fixture package ------------------------------------------------------------------------------

EXPECTED_FILES = [
    "collections/index.html",
    "collections/struct.Stack.html",
    "extras/index.html",
    "index.html",
    "lib/const.PI.html",
    "lib/fn.distance_squared.html",
    "lib/fn.undocumented.html",
    "lib/index.html",
    "search-index.js",
    "shapes/error.GeometryError.html",
    "shapes/index.html",
    "shapes/interface.Shape.html",
    "shapes/struct.Circle.html",
    "shapes/struct.Point.html",
    "src/collections.html",
    "src/extras.html",
    "src/lib.html",
    "src/shapes.html",
    "static/doc.css",
    "static/search.js",
]
GOLDEN_SUFFIXES = (".html", ".js")


def docs_of(text: str) -> str:
    """The doc comment of a page: the first `<div class="docs">` and its body."""
    start = text.find('<div class="docs">')
    if start < 0:
        return ""
    return text[start:text.find("</div>", start)]


def check_site_integrity(site: Path, label: str, allow_external: bool = False, ignore=()) -> None:
    """Every link in the site leads to a file and an anchor that exist, and nothing leaves the site."""
    ids = {}
    for html in site.rglob("*.html"):
        ids[html.resolve()] = set(re.findall(r'id="([^"]+)"', harness.read_text(html)))
    for html in sorted(site.rglob("*.html")):
        text = harness.read_text(html)
        for attribute, value in re.findall(r'\b(href|src)="([^"]*)"', text):
            if value in ignore:
                continue
            where = f"{label}: {html.relative_to(site).as_posix()}: {attribute}=\"{value}\""
            if re.match(r"^[a-z][a-z0-9+.-]*:", value):
                check(allow_external and value.startswith(("http://", "https://")), f"{where} leaves the site")
                continue
            path, _, fragment = value.partition("#")
            target = (html.parent / path).resolve() if path else html.resolve()
            if not check(target.is_file(), f"{where} leads to a missing file"):
                continue
            if fragment and target.suffix == ".html":
                check(fragment in ids.get(target, set()), f"{where} leads to a missing anchor")


with harness.temporary_dir("carrot-doc-site-") as work:
    site = work / "site"
    out, err, status = doc([str(GEOMETRY), "-o", str(site), *COMMON])
    check(status == 0, f"site: expected exit status 0, got {status}: {err.strip()[:400]}")
    check("warning" not in err and "error" not in err, f"site: the fixture has no diagnostics: {err.strip()[:400]}")
    check(f"doc: wrote {len(EXPECTED_FILES)} files to" in err, f"site: unexpected summary: {err.strip()[:300]}")
    check(out == "", f"site: nothing goes to standard output, got {out[:100]!r}")
    files = site_files(site)
    check(files == EXPECTED_FILES, f"site: the files are not the expected ones:\n{diff(chr(10).join(EXPECTED_FILES), chr(10).join(files), 'files')}")
    for relative in files:
        if relative.endswith(GOLDEN_SUFFIXES) and not relative.startswith("static/"):
            golden(EXPECT / "geometry" / relative, page(site, relative), f"site/{relative}")
    check('aria-label="Carrot logo"' in page(site, "index.html"), "site: missing the shared Carrot logo")
    # The assets are compiled into the binary and copied; they must be there and be what the pages name.
    check(page(site, "static/doc.css").lstrip().startswith("/*"), "site: static/doc.css is not the stylesheet")
    check("CARROT_DOC_INDEX" in page(site, "static/search.js"), "site: static/search.js is not the search script")
    check_site_integrity(site, "site")
    for relative in files:
        if relative.endswith(".html"):
            text = page(site, relative)
            check("<script src=\"http" not in text and "<link rel=\"stylesheet\" href=\"http" not in text,
                  f"site: {relative}: loads something from another server")
            check(text.startswith("<!DOCTYPE html>") and "<title>" in text, f"site: {relative}: not a complete page")

    # Pages under a directory reach the assets with the right number of `../`.
    check('href="../static/doc.css"' in page(site, "shapes/struct.Point.html"), "site: nested page: stylesheet path")
    check('href="static/doc.css"' in page(site, "index.html"), "site: root page: stylesheet path")

    # --- The type page (issue #658) ---
    point = page(site, "shapes/struct.Point.html")
    check('<code class="operator">a + b</code>' in point, "type page: the Add impl is shown as `a + b`")
    check('<code class="operator">-a</code>' in point, "type page: the Neg impl is shown as `-a`")
    check("Add.add" not in point, "type page: an operator is not shown as `Add.add`")
    for derived in ("Copy", "Eq", "Debug"):
        check(f'id="impl.{derived}"' in point and "badge\">derived" in point, f"type page: derived {derived} is listed")
    check('id="impl.Add"' in point and 'id="impl.Neg"' in point, "type page: implemented interfaces are listed")
    check('id="extension.doubled"' in point, "type page: the extension method is listed")
    check("import it with <code>use shapes.doubled</code>" in point, "type page: the extension names the `use` it needs")
    check("declared in module <code>shapes</code>" in point, "type page: the extension names its module")
    check('id="field.x"' in point and 'id="field.tag"' not in point, "type page: the private field is hidden")
    circle = page(site, "shapes/struct.Circle.html")
    check('id="method.new"' in circle and 'id="method.secret"' not in circle, "type page: the private method is hidden")
    check('href="../shapes/interface.Shape.html"' in circle, "type page: an implemented interface of the package links to its page")
    check('id="method.area"' in circle, "type page: the methods of an implemented interface are listed")
    check('id="extension.diameter"' in circle and "use extras.diameter" in circle, "type page: an extension from another module")
    stack = page(site, "collections/struct.Stack.html")
    check("badge\">for <code>Stack&lt;i32&gt;</code>" in stack, "type page: the method of a specific instance is marked")
    check(stack.count("badge\">for <code>") == 1, "type page: only the specific instance's methods are marked")
    shape = page(site, "shapes/interface.Shape.html")
    check("Required methods" in shape and "Provided methods" in shape, "interface page: required and provided methods")
    error = page(site, "shapes/error.GeometryError.html")
    check("NegativeRadius(f64) &quot;radius {0} must not be negative&quot;" in error, "error page: the variant shows its message")
    extras = page(site, "extras/index.html")
    check("fn String.shout(&amp;self): String" in extras, "module page: an extension on a type of the standard library")
    # --- Re-exports and the root module (issue #469) ---
    root = page(site, "lib/index.html")
    check("use <a href=\"../shapes/struct.Circle.html\">shapes.Circle</a>" in root, "re-exports: a root `use` of an item links to it")
    check("use <a href=\"../shapes/index.html\">shapes</a>" in root, "re-exports: a root `use` of a module links to it")
    check("Re-exported by <code>geometry</code>" in circle, "re-exports: the item says who re-exports it")
    check("<h1>Package <span class=\"name\">geometry</span></h1>" in page(site, "index.html"), "overview: the package name")
    # --- Links in doc comments (issue #468) ---
    overview = page(site, "index.html")
    check('<a href="shapes/struct.Circle.html">Circle</a>' in overview, "links: [Type] through a re-export")
    check('<a href="shapes/interface.Shape.html">shapes.Shape</a>' in overview, "links: [module.Type]")
    check('<a href="shapes/struct.Circle.html#method.area"><code>Circle.area</code></a>' in overview, "links: [`Type.method`]")
    distance = page(site, "lib/fn.distance_squared.html")
    check('href="../shapes/error.GeometryError.html#variant.NegativeRadius"' in distance, "links: [Type.Variant]")
    check('href="../shapes/struct.Circle.html#method.new"' in distance, "links: [Type.method]")
    check("<pre><code class=\"language-carrot\">" in distance, "docs: an untagged code block is Carrot")
    check("<h3 id=\"doc-errors\">Errors</h3>" in distance, "docs: a `# Errors` heading")

    # --- The search index (issue #467) ---
    index_text = page(site, "search-index.js")
    prefix = "window.CARROT_DOC_INDEX = "
    ok = check(index_text.startswith(prefix) and index_text.rstrip().endswith("];"), "search: the index is a script that sets one global")
    if ok:
        entries = json.loads(index_text[len(prefix):].rstrip().rstrip(";"))
        paths = {e["p"]: e for e in entries}
        for wanted, kind in [
            ("shapes.Circle", "struct"),
            ("shapes.Circle.area", "method"),
            ("shapes.Point.x", "field"),
            ("shapes.GeometryError.NegativeRadius", "variant"),
            ("shapes.Point.add", "operator"),
            ("shapes.Point.doubled", "extension method"),
            ("collections", "module"),
            ("geometry.PI", "constant"),
        ]:
            check(paths.get(wanted, {}).get("k") == kind, f"search: {wanted} is not indexed as a {kind}")
        check(paths.get("shapes.Circle", {}).get("u") == "shapes/struct.Circle.html", "search: the url of an item")
        check(paths.get("shapes.Circle.new", {}).get("u") == "shapes/struct.Circle.html#method.new", "search: the url of a member")
        check(all(set(e) == {"n", "p", "k", "u", "d"} for e in entries), "search: every entry has the same fields")

# --- Private items --------------------------------------------------------------------------------------------------

with harness.temporary_dir("carrot-doc-private-") as work:
    site = work / "site"
    out, err, status = doc([str(GEOMETRY), "-o", str(site), "--private", *COMMON])
    check(status == 0, f"private: expected exit status 0, got {status}: {err.strip()[:400]}")
    files = site_files(site)
    check("lib/fn.helper.html" in files, "private: --private documents the `priv` function")
    helper = page(site, "lib/fn.helper.html") if "lib/fn.helper.html" in files else ""
    check("badge\">private" in helper, "private: a `priv` item is marked")
    point = page(site, "shapes/struct.Point.html")
    check('id="field.tag"' in point and "badge\">private" in point, "private: --private shows the private field, marked")
    check('id="method.secret"' in page(site, "shapes/struct.Circle.html"), "private: --private shows the private method")
    check("private" in page(site, "lib/index.html"), "private: the module page marks the private item")
    check_site_integrity(site, "private site")

# --- Intra-doc links ------------------------------------------------------------------------------------------------


def markers_of(path: Path):
    found = []
    for number, line in enumerate(harness.read_text(path).split("\n"), 1):
        match = MARKER.search(line)
        if match:
            for code in match.group(1).split():
                found.append((path.name, number, code))
    return sorted(found)


def diagnostics_of(err: str):
    found = []
    for line in err.split("\n"):
        match = DIAGNOSTIC.match(line)
        if match:
            found.append((Path(match.group(1)).name, int(match.group(2)), match.group(5)))
    return sorted(found)


for fixture, extra in [("broken.ct", []), ("private.ct", [])]:
    path = DOC / "links" / fixture
    with harness.temporary_dir("carrot-doc-links-") as work:
        out, err, status = doc([str(path), "-o", str(work / "site"), *extra, *COMMON])
        check(status == 0, f"links: {fixture}: warnings do not fail the run: got {status}: {err.strip()[:300]}")
        expected, actual = markers_of(path), diagnostics_of(err)
        check(expected == actual, f"links: {fixture}: diagnostics differ from the //~ markers\n  expected {expected}\n  actual   {actual}")
        out, err, status = doc([str(path), "-o", str(work / "site2"), "--deny-warnings", *extra, *COMMON])
        check(status == 1, f"links: {fixture}: --deny-warnings: expected exit status 1, got {status}")
        check("(--deny-warnings)" in err, f"links: {fixture}: --deny-warnings does not say why it failed: {err.strip()[:300]}")
        check((work / "site2" / "index.html").is_file(), f"links: {fixture}: the site is written even when --deny-warnings fails")
        check_site_integrity(work / "site", f"links {fixture}", allow_external=True, ignore=("docs/guide.md",))

with harness.temporary_dir("carrot-doc-links-") as work:
    site = work / "site"
    doc([str(DOC / "links" / "broken.ct"), "-o", str(site), *COMMON])
    text = page(site, "index.html")
    check(text.count('class="broken-link"') == 1, f"links: the module doc marks its one broken link, got {text.count('class=\"broken-link\"')}")
    broken = sum(
        harness.read_text(p).count('class="broken-link"') for p in site.rglob("*.html")
    )
    check(broken == 6, f"links: the site marks the six broken links, got {broken}")
    check('<a href="struct.Target.html">Target</a>' in text, "links: the module doc links [Target]")
    good = docs_of(page(site, "fn.good.html"))
    check(good.count('<a href="struct.Target.html') == 6, f"links: fn.good: six links to Target, got {good.count('<a href=\"struct.Target.html')}")
    check('href="struct.Target.html#field.value"' in good, "links: a link to a field")
    check('<span class="external-link">i32</span>' in good, "links: a primitive type is not a link")
    check('<span class="external-link">List</span>' in good, "links: a standard library type is not a link")
    not_links = docs_of(page(site, "fn.not_links.html"))
    check("[ ] [1] [a b] <code>[Missing]</code> [Missing]" in not_links, "links: brackets that are not links stay text")
    check('<a href="docs/guide.md">real file</a>' in not_links, "links: a file address is an ordinary link")
    check('<a href="https://example.org">https://example.org</a>' in not_links, "links: an autolink")
    private_site = work / "private"
    doc([str(DOC / "links" / "private.ct"), "-o", str(private_site), "--private", *COMMON])
    check('href="struct.Secret.html"' in page(private_site, "fn.visible.html"), "links: --private makes a link to a priv item work")

# --- The JSON output --------------------------------------------------------------------------------------------------

with harness.temporary_dir("carrot-doc-json-") as work:
    out, err, status = doc([str(GEOMETRY), "--output-format", "json", *COMMON])
    check(status == 0, f"json: expected exit status 0, got {status}: {err.strip()[:300]}")
    golden(EXPECT / "geometry.json", out, "json")
    try:
        data = json.loads(out)
    except ValueError as e:
        add_problem(f"json: the output is not valid JSON: {e}")
        data = None
    if data is not None:
        check(data["format_version"] == 1 and data["package"] == "geometry" and data["private_items"] is False, "json: header")
        modules = {m["name"]: m for m in data["modules"]}
        check(sorted(modules) == ["collections", "extras", "geometry", "shapes"], f"json: the modules are {sorted(modules)}")
        shapes = {i["name"]: i for i in modules["shapes"]["items"]}
        point = shapes["Point"]
        check(point["path"] == "shapes.Point" and point["kind"] == "struct", "json: item path and kind")
        check(point["signature"] == "struct Point: Copy, Eq, Debug", "json: item signature")
        check(point["span"] == {"file": "src/shapes.ct", "line": 6, "column": 8, "end_line": 6, "end_column": 13}, f"json: item span {point['span']}")
        check([f["name"] for f in point["fields"]] == ["x", "y"], "json: the private field is left out")
        check([o["display"] for o in point["operators"]] == ["a + b", "-a"], "json: operators")
        check([e["name"] for e in point["extensions"]] == ["doubled"], "json: extensions")
        check(point["extensions"][0]["origin"] == {"module": "shapes", "import": "use shapes.doubled"}, "json: extension origin")
        check([i["interface"] for i in point["implementations"]] == ["Copy", "Eq", "Debug", "Add", "Neg"], "json: implementations")
        check(point["reexported_by"] == ["geometry"], "json: reexported_by")
        error = shapes["GeometryError"]
        check(error["kind"] == "error enum" and len(error["variants"]) == 2, "json: error enum and variants")
        stack = {i["name"]: i for i in modules["collections"]["items"]}["Stack"]
        check([(m["name"], m["instance"]) for m in stack["methods"]] == [("new", None), ("push", None), ("total", "Stack<i32>")], "json: generic instance methods")
        root_module = modules["geometry"]
        check([r["path"] for r in root_module["reexports"]] == ["shapes.Circle", "shapes.GeometryError", "shapes.Point", "shapes.Shape", "collections.Stack", "shapes"], "json: re-exports")
        check({r["status"] for r in root_module["reexports"]} == {"item", "module"}, "json: re-export targets")
        check(root_module["root"] is True and modules["shapes"]["root"] is False, "json: the root module")
        links = modules["geometry"]["links"]
        check(
            [(l["target"], l["status"]) for l in links]
            == [("Circle", "item"), ("shapes.Shape", "item"), ("GeometryError", "item"), ("Circle.area", "item"), ("Stack", "item")],
            f"json: module links {links}",
        )
        check(links[3]["path"] == "shapes.Circle.area", "json: a resolved link's path")
    again, _, _ = doc([str(GEOMETRY), "--output-format", "json", *COMMON])
    check(again == out, "json: two runs give the same text")
    target = work / "api.json"
    stdout, err, status = doc([str(GEOMETRY), "--output-format", "json", "-o", str(target), *COMMON])
    check(status == 0 and stdout == "" and harness.read_text(target) == out, "json: -o writes the same text to a file")
    out_private, _, _ = doc([str(GEOMETRY), "--output-format", "json", "--private", *COMMON])
    private_data = json.loads(out_private)
    check(private_data["private_items"] is True, "json: --private is recorded")
    names = {i["name"] for m in private_data["modules"] for i in m["items"]}
    check("helper" in names, "json: --private includes the private function")
    check("helper" not in {i["name"] for m in data["modules"] for i in m["items"]}, "json: the private function is left out by default")

# --- Examples (DC28) --------------------------------------------------------------------------------------------------

SHOWCASE = DOC / "showcase"
with harness.temporary_dir("carrot-doc-examples-") as work:
    site = work / "site"
    out, err, status = doc([str(SHOWCASE), "-o", str(site), *COMMON])
    check(status == 0 and err.strip() == "doc: wrote 8 files to " + str(site), f"examples: site: {status} {err.strip()[:300]}")
    files = site_files(site)
    check("examples.html" in files, "examples: the site has an examples page")
    for relative in ("examples.html", "index.html", "search-index.js"):
        golden(EXPECT / "showcase" / relative, page(site, relative), f"examples/{relative}")
    check_site_integrity(site, "examples")
    examples_page = page(site, "examples.html")
    # In name order, the dot directory and the directory with no `.ct` file are not examples.
    ids = re.findall(r'<h2 id="example-([^"]+)"', examples_page)
    check(ids == ["hello", "quick", "tour"], f"examples: the examples are {ids}")
    check("<p>Prints a greeting.</p>" in examples_page, "examples: the leading comment describes an example with no README")
    check("A guided tour" in examples_page and "This comment is not the description" in examples_page
          and examples_page.count("<p>This comment is not the description") == 0, "examples: a README is the description")
    check("&lt;escaped&gt;" in examples_page and "<escaped>" not in examples_page, "examples: markup in an example stays text")
    check(examples_page.index("src/main.ct") < examples_page.index("src/util.ct"), "examples: main.ct comes first, then the other files")
    check('href="examples.html#example-tour"' in page(site, "index.html"), "examples: the overview links to each example")
    check('href="../examples.html"' in page(site, "lib/index.html"), "examples: the sidebar of a module page links to the page")
    index_js = page(site, "search-index.js")
    check('"k":"example"' in index_js and '"u":"examples.html#example-hello"' in index_js, "examples: the search index lists them")
    out, err, status = doc([str(SHOWCASE), "--output-format", "json", *COMMON])
    data = json.loads(out)
    check([e["name"] for e in data["examples"]] == ["hello", "quick", "tour"], "examples: json lists them")
    tour = data["examples"][2]
    check([f["path"] for f in tour["files"]] == ["src/main.ct", "src/util.ct"] and tour["description"].startswith("# A guided tour"),
          f"examples: json files and description: {tour['files']}")
    again, _, _ = doc([str(SHOWCASE), "--output-format", "json", *COMMON])
    check(again == out, "examples: json: two runs give the same text")
    # A package with no `examples/` directory gets no page and no entry anywhere.
    geometry_site = work / "geometry"
    doc([str(GEOMETRY), "-o", str(geometry_site), *COMMON])
    check("examples.html" not in site_files(geometry_site), "examples: no examples directory, no page")
    check('id="examples"' not in page(geometry_site, "index.html"), "examples: no examples directory, no overview section")
    check('"examples": []' in doc([str(GEOMETRY), "--output-format", "json", *COMMON])[0], "examples: json has an empty list without them")

# --- Coverage and the lint --------------------------------------------------------------------------------------------

out, err, status = doc([str(GEOMETRY), "--coverage", *COMMON])
check(status == 0, f"coverage: expected exit status 0, got {status}: {err.strip()[:300]}")
golden(EXPECT / "coverage.txt", out, "coverage")
coverage_missing = sorted(
    (path.split("/")[-1], int(line)) for path, line in re.findall(r"^  (\S+?):([0-9]+)  ", out, re.M)
)
lint = harness.run([carrot, "lint", str(GEOMETRY), "-A", "all", "-W", "missing_docs", *COMMON], merge=True)
lint_text = harness.text(harness.normalize(lint.stdout))
lint_missing = sorted(
    (Path(m.group(1)).name, int(m.group(2)))
    for m in re.finditer(r"^(.+?):([0-9]+):[0-9]+: warning\[L0017\]", lint_text, re.M)
)
check(lint_missing != [] and lint_missing == coverage_missing, f"coverage: the lint and the report list different items\n  lint     {lint_missing}\n  coverage {coverage_missing}")
out, err, status = doc([str(DOC / "links" / "broken.ct"), "--coverage", *COMMON])
check("main" not in out, "coverage: `main` is not a public item to document")
check("broken  7/7 (100%)" in out, f"coverage: a one-file target's module is the package: {out.strip()[:300]}")

# --- The standard library (DC24) --------------------------------------------------------------------------------------

with harness.temporary_dir("carrot-doc-std-") as work:
    site = work / "site"
    out, err, status = doc(["--std", "-o", str(site), *COMMON])
    check(status == 0, f"std: expected exit status 0, got {status}: {err.strip()[:400]}")
    check("warning" not in err and "error" not in err, f"std: the standard library has no doc diagnostics: {err.strip()[:400]}")
    check(out == "", f"std: nothing goes to standard output, got {out[:100]!r}")
    files = site_files(site)
    check(f"doc: wrote {len(files)} files to" in err, f"std: unexpected summary: {err.strip()[:300]}")
    overview = page(site, "index.html")
    check("<h1>Package <span class=\"name\">std</span></h1>" in overview, "std: the overview names the package `std`")
    for module in ("iter", "fs", "io", "list", "deque"):
        check(f'href="{module}/index.html"' in overview, f"std: the overview lists the module `{module}`")
        check(f"{module}/index.html" in files, f"std: the module page {module}/index.html is written")
    check("deque/struct.Deque.html" in files and "iter/interface.Iterator.html" in files, "std: item pages are written")
    deque = page(site, "deque/struct.Deque.html")
    check("<h1>" in deque and "Deque" in deque and 'id="method.push_back"' in deque, "std: the Deque page lists its methods")
    # `List` and `Map` implement the iteration protocol with impl blocks in std (issues #1129, #1130), so their pages
    # list `Iterable` and `FromIterator` like any other collection's.
    list_page = page(site, "list/struct.List.html")
    for impl in ["Iterable&lt;T&gt;", "Iterable&lt;&amp;T&gt;", "FromIterator&lt;T&gt;"]:
        check(f'id="impl.{impl}"' in list_page, f"std: the List page lists `{impl}`")
    map_page = page(site, "map/struct.Map.html")
    for impl in ["Iterable&lt;(&amp;K, &amp;V)&gt;", "FromIterator&lt;(K, V)&gt;"]:
        check(f'id="impl.{impl}"' in map_page, f"std: the Map page lists `{impl}`")
    iterator = page(site, "iter/interface.Iterator.html")
    check('id="method.peekable"' in iterator and "peekable(self)" in iterator, "std: `peekable` is on the Iterator page")
    index = page(site, "search-index.js")
    check('"u":"fs/index.html"' in index and '"n":"peekable"' in index, "std: the search index names the modules and methods")
    check_site_integrity(site, "std site", allow_external=True)
    # No broken links in the standard library's own doc comments: a warning would fail the run.
    out, err, status = doc(["--std", "-o", str(work / "strict"), "--deny-warnings", *COMMON])
    check(status == 0, f"std: --deny-warnings passes: {status} {err.strip()[:300]}")

    # JSON: the same package, its files named as the standard library's own (`src/<module>.ct`).
    out, err, status = doc(["--std", "--output-format", "json", *COMMON])
    check(status == 0, f"std json: expected exit status 0, got {status}: {err.strip()[:300]}")
    try:
        data = json.loads(out)
    except ValueError as e:
        add_problem(f"std json: the output is not valid JSON: {e}")
        data = None
    if data is not None:
        check(data["package"] == "std" and data["format_version"] == 1, f"std json: header {data['package']}")
        modules = {m["name"]: m for m in data["modules"]}
        check({"iter", "fs", "io", "list", "deque"} <= set(modules), f"std json: the modules are {sorted(modules)}")
        check(modules["iter"]["file"] == "src/iter.ct", f"std json: the module's file is {modules['iter']['file']}")
        # The standard library has no root module: every module is reached by its own name (`std.io.IoError`).
        roots = [m["name"] for m in data["modules"] if m["root"]]
        check(roots == [] and "std" not in modules, f"std json: no root module, got {roots}")
        iterator = {i["name"]: i for i in modules["iter"]["items"]}["Iterator"]
        check("peekable" in [m["name"] for m in iterator["methods"]], "std json: `peekable` is a method of Iterator")
    # `--coverage` reports on the standard library too.
    out, err, status = doc(["--std", "--coverage", *COMMON])
    check(status == 0 and "documentation coverage of std" in out, f"std coverage: {status} {out.strip()[:200]} {err.strip()[:200]}")
    # With no `-o` the site goes to `target/doc/std` in the working directory.
    out, err, status = doc(["--std", *COMMON], cwd=work)
    check(status == 0 and (work / "target" / "doc" / "std" / "index.html").is_file(), f"std: default location: {status} {err.strip()[:200]}")

# --- Markup stays text ------------------------------------------------------------------------------------------------

with harness.temporary_dir("carrot-doc-escape-") as work:
    site = work / "site"
    out, err, status = doc([str(DOC / "safety" / "escape.ct"), "-o", str(site), *COMMON])
    check(status == 0, f"escape: expected exit status 0, got {status}: {err.strip()[:300]}")
    text = page(site, "fn.hostile.html")
    check("&lt;script&gt;alert(1)&lt;/script&gt;" in text and "<script>alert" not in text, "escape: a script tag in a doc comment is text")
    check("javascript:" not in text.replace("&lt;", "<").split("<a ")[0] or 'href="javascript:' not in text, "escape: no javascript: address")
    check('href="javascript:' not in text, "escape: a javascript: link is dropped")
    check("<img" not in text, "escape: an HTML tag in a doc comment is text")
    check('href="https://example.org/a?b=1&amp;c=2"' in text, "escape: an ordinary link keeps its address, escaped")
    check("&lt;b&gt;not bold&lt;/b&gt; &amp; more" in text, "escape: code block text is escaped")
    check_site_integrity(site, "escape site", allow_external=True)

# --- The output directory ------------------------------------------------------------------------------------------------

with harness.temporary_dir("carrot-doc-output-") as work:
    # A directory with other files in it is not overwritten.
    unrelated = work / "unrelated"
    unrelated.mkdir()
    harness.write_text(unrelated / "index.html", "mine\n")
    out, err, status = doc([str(GEOMETRY), "-o", str(unrelated), *COMMON])
    check(status == 2 and "not empty" in err, f"output: a directory that holds other files is refused: {status} {err.strip()[:200]}")
    check(harness.read_text(unrelated / "index.html") == "mine\n", "output: the refused directory is unchanged")
    # An empty directory is fine, and a second run replaces the pages of items that are gone.
    package = work / "pkg"
    shutil.copytree(GEOMETRY, package)
    site = work / "site"
    site.mkdir()
    out, err, status = doc([str(package), "-o", str(site), *COMMON])
    check(status == 0, f"output: an empty directory is used: {status} {err.strip()[:200]}")
    check((site / "lib" / "fn.undocumented.html").is_file(), "output: first run")
    source = package / "src" / "lib.ct"
    harness.write_text(source, harness.read_text(source).replace("fn undocumented() {}\n", ""))
    out, err, status = doc([str(package), "-o", str(site), *COMMON])
    check(status == 0, f"output: second run: {status} {err.strip()[:200]}")
    check(not (site / "lib" / "fn.undocumented.html").exists(), "output: the page of a removed item is removed")
    check((site / "lib" / "fn.distance_squared.html").is_file(), "output: the other pages remain")
    check_site_integrity(site, "second run")
    # The default place is <package>/target/doc, and a single file puts it beside the file.
    out, err, status = doc([str(package), *COMMON])
    check(status == 0 and (package / "target" / "doc" / "index.html").is_file(), f"output: default location: {status} {err.strip()[:200]}")
    single = work / "single"
    single.mkdir()
    shutil.copy(DOC / "links" / "broken.ct", single / "broken.ct")
    out, err, status = doc([str(single / "broken.ct"), *COMMON])
    check(status == 0 and (single / "target" / "doc" / "index.html").is_file(), f"output: a single file's default location: {status} {err.strip()[:200]}")
    single_index = page(single / "target" / "doc", "index.html")
    check("<h1><span class=\"kind\">package</span>" in single_index, "output: a one-file target's page is the overview")

# --- Serving (DC26, DC27) ---------------------------------------------------------------------------------------------

SERVING = re.compile(r"doc: serving (.+) at (http://127\.0\.0\.1:([0-9]+)/)")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


FETCH = urllib.request.build_opener(NoRedirect)


def fetch(url: str, method: str = "GET"):
    """The status, headers, and body of one request; an error status is an answer too."""
    try:
        with FETCH.open(urllib.request.Request(url, method=method), timeout=30) as response:
            return response.status, response.headers, response.read()
    except urllib.error.HTTPError as e:
        return e.code, e.headers, e.read()


def serve(args, cwd=None, env=None, command="doc"):
    """Starts `carrot <command> <args>`, waits for its address, and returns the process, the directory it serves,
    the base URL, the port, and what it printed before serving."""
    process = subprocess.Popen(
        [str(carrot), command, *args], cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    printed = []
    deadline = time.monotonic() + 300
    while time.monotonic() < deadline:
        line = process.stderr.readline()
        if not line:
            break
        text = harness.text(line).rstrip()
        printed.append(text)
        match = SERVING.search(text)
        if match:
            return process, Path(match.group(1)), match.group(2), int(match.group(3)), printed
    process.kill()
    process.wait()
    return None, None, None, None, printed


def stop(process) -> None:
    process.kill()
    process.wait()
    process.stdout.close()
    process.stderr.close()


def check_served(base: str, site: Path, label: str) -> None:
    status, headers, body = fetch(base)
    check(status == 200 and headers.get("Content-Type", "").startswith("text/html"), f"{label}: / is {status}")
    check(body == (site / "index.html").read_bytes(), f"{label}: / is the site's index.html")
    status, headers, body = fetch(base + "search-index.js")
    check(status == 200 and "javascript" in headers.get("Content-Type", ""), f"{label}: the search index: {status}")
    status, headers, _ = fetch(base + "static/doc.css", method="HEAD")
    check(status == 200 and "text/css" in headers.get("Content-Type", ""), f"{label}: HEAD of the stylesheet: {status}")
    status, _, _ = fetch(base + "missing.html")
    check(status == 404, f"{label}: a missing page is 404, got {status}")
    status, _, _ = fetch(base + ".carrot-doc")
    check(status == 404, f"{label}: the marker file is not served, got {status}")
    status, _, _ = fetch(base + "%2e%2e/%2e%2e/%2e%2e/etc/passwd")
    check(status in (400, 404), f"{label}: a path out of the site is refused, got {status}")
    status, _, _ = fetch(base, method="POST")
    check(status == 405, f"{label}: POST is refused, got {status}")


with harness.temporary_dir("carrot-doc-serve-") as work:
    # `carrot doc --serve` on a package: the site is written where `-o` says, then served on a free port.
    site = work / "site"
    process, served, base, port, printed = serve([str(GEOMETRY), "-o", str(site), "--serve", *COMMON])
    if check(process is not None, f"serve: the address was never printed: {printed[-5:]}"):
        try:
            check(any("doc: wrote" in line for line in printed), f"serve: the site is written first: {printed}")
            check(served == site.resolve(), f"serve: serves {served}, expected {site.resolve()}")
            check(port != 0, "serve: a free port is chosen")
            check_served(base, site, "serve")
            # A directory is redirected to its `/`, so the relative links of its index resolve.
            module = next(p.name for p in sorted(site.iterdir()) if p.is_dir() and (p / "index.html").is_file())
            status, headers, _ = fetch(base + module)
            check(status == 301 and headers.get("Location") == f"/{module}/", f"serve: /{module} redirects: {status}")
            status, _, body = fetch(base + module + "/")
            check(status == 200 and body == (site / module / "index.html").read_bytes(), f"serve: /{module}/: {status}")
        finally:
            stop(process)
        # `--port` names the port; a port that is taken is an error with status 1.
        process, _, base, again, printed = serve([str(GEOMETRY), "-o", str(site), "--serve", "--port", str(port), *COMMON])
        if check(process is not None and again == port, f"serve: --port {port} is used: {printed[-3:]}"):
            try:
                taken = harness.run([carrot, "doc", str(GEOMETRY), "-o", str(work / "other"), "--serve", "--port", str(port), *COMMON], timeout=300)
                check(taken.returncode == 1 and f"cannot listen on 127.0.0.1:{port}" in harness.text(taken.stderr), f"serve: a taken port: {taken.returncode} {harness.text(taken.stderr)[-300:]}")
            finally:
                stop(process)

    # `carrot std`: the standard library, under CARROT_HOME rather than the working directory.
    home = work / "home"
    env = dict(os.environ, CARROT_HOME=str(home))
    process, served, base, port, printed = serve([], cwd=work, env=env, command="std")
    if check(process is not None, f"std: the address was never printed: {printed[-5:]}"):
        try:
            check(served.is_relative_to(home.resolve() / "cache" / "doc"), f"std: serves {served}, expected under CARROT_HOME")
            check(not (work / "target").exists(), "std: nothing is written to the working directory")
            check_served(base, served, "std")
            status, _, body = fetch(base + "deque/struct.Deque.html")
            check(status == 200 and b'id="method.push_back"' in body, f"std: the Deque page is served: {status}")
        finally:
            stop(process)
    for label, args in [
        ("a target", ["src"]),
        ("an unknown option", ["--private"]),
        ("a bad port", ["--port", "x"]),
    ]:
        result = harness.run([carrot, "std", *args], cwd=work, env=env)
        err = harness.text(result.stderr)
        check(result.returncode == 2 and "usage: carrot std" in err, f"std cli: {label}: {result.returncode} {err.strip()[:300]}")

print(f"Checked {checks} items.")
if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")
