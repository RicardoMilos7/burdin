#!/usr/bin/env python3
"""Check that the built Carrot site retains its documentation routes and landmarks.

Run after `bun run build` in website/. This complements the internal-link and
example checks: a route that disappeared along with its links must still fail.
"""

import json
import xml.etree.ElementTree as ET
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SITE = ROOT / "website"
DOCS = SITE / "src" / "content" / "docs"
DIST = SITE / "dist"


class Landmarks(HTMLParser):
    def __init__(self):
        super().__init__()
        self.main = False
        self.heading = False
        self.links = []

    def handle_starttag(self, tag, attrs):
        self.main |= tag == "main"
        self.heading |= tag == "h1"
        if tag == "a":
            self.links.extend(value for name, value in attrs if name == "href" and value is not None)


def main():
    problems = []
    manifest = json.loads((SITE / "package.json").read_text(encoding="utf-8"))
    if any("starlight" in name.lower() for group in ("dependencies", "devDependencies") for name in manifest.get(group, {})):
        problems.append("Starlight is still a direct dependency")
    sources = [SITE / "astro.config.mjs"] + [p for p in (SITE / "src").rglob("*") if p.suffix in (".astro", ".ts", ".js", ".mjs", ".mdx")]
    for source in sources:
        if "@astrojs/starlight" in source.read_text(encoding="utf-8"):
            problems.append(f"Starlight is still referenced by {source.relative_to(SITE)}")
    paths = [p for p in DOCS.rglob("*") if p.suffix in (".md", ".mdx")]
    if not paths:
        problems.append("No documentation sources found")
    for source in paths:
        route = source.relative_to(DOCS).with_suffix("")
        if route.name == "index":
            route = route.parent
        output = DIST / route / "index.html"
        if not output.is_file():
            problems.append(f"Missing documentation route for {source.relative_to(SITE)}: {output.relative_to(SITE)}")
            continue
        page = Landmarks()
        page.feed(output.read_text(encoding="utf-8"))
        if not page.main or not page.heading:
            problems.append(f"{output.relative_to(SITE)} lacks a main landmark or page heading")
    tui = DIST / "tui" / "index.html"
    if not tui.is_file():
        problems.append("Missing the dedicated TUI page: tui/index.html")
    else:
        page = Landmarks()
        page.feed(tui.read_text(encoding="utf-8"))
        if not page.main or not page.heading:
            problems.append("TUI page lacks a main landmark or page heading")
        for guide in DOCS.glob("guide/tui*.md"):
            target = f"/guide/{guide.stem}/"
            if not any(link.split("#", 1)[0].rstrip("/").endswith(target.rstrip("/")) for link in page.links):
                problems.append(f"TUI page does not link to {guide.stem}")
    for route in ("index.html", "logo.svg", "social.png", "api/index.html"):
        if not (DIST / route).is_file():
            problems.append(f"Missing website asset or page: {route}")
    logo = DIST / "logo.svg"
    shared_logo = ROOT / "assets" / "logo.svg"
    if logo.is_file() and shared_logo.is_file() and logo.read_bytes() != shared_logo.read_bytes():
        problems.append("The built favicon does not match the shared Carrot logo")
    def geometry(path):
        svg = ET.parse(path).getroot()
        return svg.get("viewBox"), [node.get("d") for node in svg.findall("{*}path")]

    shared = geometry(shared_logo)
    if len(shared[1]) != 6:
        problems.append("Expected three leaves and three root segments in the Carrot logo")
    for icon in ("vscode/icons/carrot-dark.svg", "vscode/icons/carrot-light.svg", "zed/icons/carrot.svg"):
        if geometry(ROOT / "editors" / icon) != shared:
            problems.append(f"Editor icon does not match the shared logo geometry: {icon}")
    if problems:
        print("Website problems:")
        for problem in problems:
            print(f"  {problem}")
        return 1
    print(f"Checked {len(paths)} documentation routes, landmarks, and website assets")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
