#!/usr/bin/env python3
"""Checks the `images` official package (stage 3, issues #267, #325, #326, #327, #617).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.
"""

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
PACKAGES = harness.ROOT / "packages"
PACKAGE = PACKAGES / "images"

MODULES = [
    "images.bd",
    "errors.bd",
    "color.bd",
    "image.bd",
    "ops.bd",
    "zlib.bd",
    "png.bd",
    "jpeg.bd",
    "qoi.bd",
    "pnm.bd",
    "bmp.bd",
    "ico.bd",
    "tiff.bd",
    "gif.bd",
    "webp.bd",
    "tests.bd",
]
EXAMPLES = ["basic_processing", "format_converter", "gif_animation"]

manifest_text = harness.read_text(PACKAGE / "burdin.toml")
check(re.search(r'^name = "images"$', manifest_text, re.M) is not None, 'packages/images does not declare `name = "images"`')
check(re.search(r'^version = "\d+\.\d+\.\d+"$', manifest_text, re.M) is not None, "packages/images has no version")
for module in MODULES:
    check((PACKAGE / "src" / module).is_file(), f"packages/images has no src/{module}")
readme = PACKAGE / "README.md"
check(readme.is_file() and "use images" in harness.read_text(readme), "packages/images/README.md is missing or does not show `use images`")

with harness.temporary_dir("burdin-images-") as work:
    env = dict(os.environ)
    env["BURDIN_HOME"] = str(work / "home")
    official = work / "packages"
    shutil.copytree(PACKAGES, official)
    env["BURDIN_PACKAGES"] = str(official)

    # 1. Run `burdin test` on packages/images
    test_res = harness.run([burdin, "test", str(official / "images")], cwd=work, env=env)
    check(test_res.returncode == 0, f"burdin test packages/images failed:\n{harness.text(test_res.stdout)}\n{harness.text(test_res.stderr)}")

    # 2. Run every example package in packages/images/examples/
    for ex in EXAMPLES:
        ex_dir = official / "images" / "examples" / ex
        check((ex_dir / "burdin.toml").is_file(), f"missing example manifest {ex}")
        res = harness.run([burdin, "run", str(ex_dir)], cwd=work, env=env)
        check(res.returncode == 0, f"example {ex} failed:\n{harness.text(res.stdout)}\n{harness.text(res.stderr)}")

    # 3. Verify implicit `use images` loads and pins in burdin.lock
    app = work / "app"
    (app / "src").mkdir(parents=True)
    harness.write_text(app / "burdin.toml", '[package]\nname = "imgapp"\nversion = "0.1.0"\nedition = "2027"\n')
    harness.write_text(
        app / "src" / "main.bd",
        'use images\nuse images.{Format, Image, Rgba}\nfn main() {\n    let img = Image.filled(4, 4, Rgba.rgb(10, 20, 30)).unwrap()\n    let bytes = images.encode(&img, Format.Png).unwrap()\n    let back = images.decode(bytes.as_slice()).unwrap()\n    println("{}x{}", back.width(), back.height())\n}\n',
    )
    run_res = harness.run([burdin, "run", "."], cwd=app, env=env)
    check(run_res.returncode == 0 and harness.text(run_res.stdout).strip() == "4x4", f"implicit use images failed: {harness.text(run_res.stdout)} {harness.text(run_res.stderr)}")
    lock_path = app / "burdin.lock"
    check(lock_path.is_file() and 'name = "images"' in harness.read_text(lock_path) and 'source = "official"' in harness.read_text(lock_path), "burdin.lock did not pin official package `images`")

if problems:
    for p in problems:
        print(f"FAIL: {p}", file=sys.stderr)
    sys.exit(1)

print(f"check_images: {checks} checks passed")
