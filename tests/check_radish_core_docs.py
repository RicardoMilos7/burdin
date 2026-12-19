#!/usr/bin/env python3
"""Check prose and example fences for Radish's core API pages.

Generate the input with `carrot doc packages/radish --output-format json`.
Run the corresponding Carrot doctests separately to compile the examples.
This roster protects covered public types without failing on legacy gaps
elsewhere in the API.
"""
import argparse
import json
from pathlib import Path
import re
import sys


CORE = {
    "App": "app.App",
    "Effect": "app.Effect",
    "Program": "app.Program",
    "Driver": "driver.Driver",
    "Poll": "app.Poll",
    "Source": "app.Source",
    "Subscription": "app.Subscription",
    "Timer": "app.Timer",
    "WindowRequest": "app.WindowRequest",
    "WindowInputRoutes": "platform_events.WindowInputRoutes",
    "FileSelectionResult": "platform_events.FileSelectionResult",
    "Derived": "app.Derived",
    "Input": "events.Input",
    "Key": "events.Key",
    "Modifiers": "events.Modifiers",
    "DateChange": "calendar.DateChange",
    "DateEvent": "calendar.DateEvent",
    "DatePickerError": "calendar.DatePickerError",
    "CalendarDay": "calendar.CalendarDay",
    "ClosePhase": "close_guard.ClosePhase",
    "NoticeEvent": "notices.NoticeEvent",
    "NoticeLevel": "notices.NoticeLevel",
    "NoticeAction": "notices.NoticeAction",
}
FENCE = re.compile(r"^\x60{3}(?:carrot)?[ \t]*\n(.+?)^\x60{3}[ \t]*$", re.MULTILINE | re.DOTALL)


def check(report):
    if report.get("package") != "radish" or report.get("private_items"):
        return ["expected the public Radish API document"]
    modules = {module["name"]: module for module in report["modules"]}
    roots = [module for module in modules.values() if module["root"]]
    if len(roots) != 1:
        return ["expected one Radish package root"]
    exports = {item["name"]: item for item in roots[0]["reexports"]}
    items = {item["path"]: item for module in modules.values() for item in module["items"]}
    failures = []
    for name, path in CORE.items():
        export = exports.get(name, {})
        item = items.get(path)
        if not item or item["private"] or (export.get("status"), export.get("target")) != ("item", path):
            failures.append(f"radish.{name}: missing public root export")
            continue
        description = item["docs"] or ""
        if not description.split("\x60\x60\x60", 1)[0].strip():
            failures.append(f"radish.{name}: missing description")
        if not any(block.strip() for block in FENCE.findall(description)):
            failures.append(f"radish.{name}: missing code example")
    inspector = modules.get("inspect_overlay", {})
    exported = exports.get("inspect_overlay", {})
    if not inspector.get("listed", True) or exported.get("status") != "module":
        failures.append("inspect_overlay: missing public module export")
    if not (inspector.get("docs") or "").strip():
        failures.append("inspect_overlay: missing module description")
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("api", type=Path, help="path to generated public Radish JSON")
    args = parser.parse_args()
    failures = check(json.loads(args.api.read_text(encoding="utf-8")))
    if failures:
        for failure in failures:
            print(failure, file=sys.stderr)
        return 1
    print(f"Radish core docs: {len(CORE)} public type pages and inspector module checked.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
