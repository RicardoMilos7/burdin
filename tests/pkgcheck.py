"""Helpers shared by the checks of the official packages that are driven by fixtures (html, markdown, template).

`PackageCheck` copies `packages/` into a scratch folder (so nothing touches an installed compiler), builds a small
driver program that uses the package with an implicit `use <name>`, runs `burdin test` on the package in debug and
release, compares fixture outputs with their `.expected` goldens, and checks that `burdin.lock` pins the package as
official (PKG15, PKG17), including `--locked`.
"""

from __future__ import annotations

import hashlib
import os
import re
import shutil
import sys
from pathlib import Path

import harness


def tree_checksum(directory: Path) -> str:
    """PKG7: `sha256:` and the SHA-256 of every file's path, a NUL, its length, a NUL, and its bytes, by path."""
    files = []
    for path in directory.rglob("*"):
        relative = path.relative_to(directory).as_posix()
        if path.is_file() and relative.split("/")[0] not in (".git", "target"):
            files.append((relative, path))
    digest = hashlib.sha256()
    for relative, path in sorted(files):
        data = path.read_bytes()
        digest.update(relative.encode() + b"\0" + str(len(data)).encode() + b"\0" + data)
    return "sha256:" + digest.hexdigest()


class PackageCheck:
    def __init__(self, name: str, program: str, extra_manifest: str = "") -> None:
        self.name = name
        self.program = program
        self.manifest = f'[package]\nname = "{name}check"\nversion = "0.1.0"\nedition = "2027"\n{extra_manifest}'
        self.problems: list[str] = []
        self.checks = 0
        self.burdin = harness.require_burdin()
        self.packages = harness.ROOT / "packages"
        self.work = None
        self.env: dict = {}
        self.app: Path | None = None
        self.binary: Path | None = None

    def check(self, condition: bool, message: str) -> None:
        self.checks += 1
        if not condition:
            self.problems.append(message)

    # -- the package itself ----------------------------------------------------------------------------------------

    def check_files(self) -> None:
        package = self.packages / self.name
        manifest = harness.read_text(package / "burdin.toml")
        self.check(re.search(rf'^name = "{self.name}"$', manifest, re.M) is not None, f"packages/{self.name} does not declare its name")
        self.check(re.search(r'^version = "\d+\.\d+\.\d+"$', manifest, re.M) is not None, f"packages/{self.name} has no version")
        self.check((package / "src" / f"{self.name}.bd").is_file(), f"packages/{self.name} has no src/{self.name}.bd")
        readme = package / "README.md"
        self.check(
            readme.is_file() and f"use {self.name}" in harness.read_text(readme),
            f"packages/{self.name}/README.md is missing or does not show `use {self.name}`",
        )

    def run_package_tests(self) -> None:
        runs = [[], ["--release"]]
        if (self.packages / self.name / "fuzz" / "corpus").is_dir():
            runs.append(["--fuzz-replay"])
        for flags in runs:
            label = flags[0].lstrip("-") if flags else "debug"
            env = dict(os.environ)
            env["BURDIN_PACKAGES"] = str(self.packages)
            result = harness.run([self.burdin, "test", str(self.packages / self.name), *flags], cwd=harness.ROOT, env=env)
            self.check(
                result.returncode == 0,
                f"burdin test packages/{self.name} ({label}) failed:\n{self.text(result.stdout)}\n{self.text(result.stderr)}",
            )

    # -- the driver ------------------------------------------------------------------------------------------------

    @staticmethod
    def text(data) -> str:
        return harness.text(harness.normalize(data))

    def run_in(self, directory, *arguments):
        return harness.run([self.burdin, *arguments], cwd=directory, env=self.env)

    def build_driver(self, work: Path) -> bool:
        self.work = work
        self.env = dict(os.environ)
        self.env["BURDIN_HOME"] = str(work / "home")
        self.official = work / "packages"
        shutil.copytree(self.packages, self.official)
        self.env["BURDIN_PACKAGES"] = str(self.official)
        self.app = work / "app"
        self.write(self.app / "burdin.toml", self.manifest)
        self.write(self.app / "src" / "main.bd", self.program)
        built = self.run_in(self.app, "build", ".")
        self.check(built.returncode == 0, f"the {self.name} driver did not build: {self.text(built.stderr)[:600]}")
        self.binary = harness.executable_in(self.app, f"{self.name}check")
        self.check(self.binary.is_file(), "`burdin build .` did not produce the driver")
        return self.binary.is_file()

    @staticmethod
    def write(path: Path, content: str) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        harness.write_text(path, content)

    def run_driver(self, *arguments):
        return harness.run([self.binary, *[str(a) for a in arguments]], cwd=self.app, env=self.env)

    def compare_fixtures(self, mode: str, folder: Path, suffix: str, minimum: int, label: str) -> None:
        fixtures = sorted(folder.glob(f"*{suffix}"))
        self.check(len(fixtures) >= minimum, f"{label} has too few fixtures ({len(fixtures)}, wanted {minimum})")
        for fixture in fixtures:
            expected = fixture.with_suffix(".expected")
            self.check(expected.is_file(), f"{label}/{fixture.name} has no .expected file")
            if not expected.is_file():
                continue
            result = self.run_driver(mode, fixture)
            actual = harness.normalize(result.stdout)
            wanted = harness.normalize(harness.read_bytes(expected))
            self.check(result.returncode == 0, f"{label}/{fixture.name} ended with status {result.returncode}: {self.text(result.stderr)[:300]}")
            self.check(actual == wanted, f"{label}/{fixture.name} printed {actual!r}, expected {wanted!r}")

    # -- the lockfile ----------------------------------------------------------------------------------------------

    def check_lock(self, pinned: tuple = ()) -> None:
        names = (self.name, *pinned)
        lock = harness.read_text(self.app / "burdin.lock")
        self.check('source = "official"' in lock, "burdin.lock does not record the official source")
        for name in names:
            self.check(f'name = "{name}"' in lock, f"burdin.lock does not pin `{name}`")
            self.check(f'checksum = "{tree_checksum(self.official / name)}"' in lock, f"burdin.lock does not pin the {name} package's files")
        locked = self.run_in(self.app, "build", ".", "--locked")
        self.check(locked.returncode == 0, f"`--locked` rejected the fresh lockfile: {self.text(locked.stderr)[:300]}")
        source = self.official / self.name / "src" / f"{self.name}.bd"
        self.write(source, harness.read_text(source) + "\n// changed\n")
        changed = self.run_in(self.app, "build", ".", "--locked")
        self.check(changed.returncode == 1, f"`--locked` accepted a changed {self.name} package (status {changed.returncode})")
        self.check(
            f"`{self.name}` is an official package whose files are not the ones burdin.lock pinned" in self.text(changed.stderr),
            f"`--locked` did not name the changed package: {self.text(changed.stderr)[:400]}",
        )
        repinned = self.run_in(self.app, "build", ".")
        self.check(repinned.returncode == 0, f"a plain build did not re-pin the changed package: {self.text(repinned.stderr)[:300]}")

    def finish(self, title: str) -> int:
        print(f"Checked the {title} ({self.checks} checks)")
        if harness.report_problems(self.problems):
            return 1
        print("No problems.")
        return 0
