#!/usr/bin/env python3
"""Checks the `archive` official package (stage 3, issue #265; spec/archive.md).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * the manifest, the module files, and the README of `packages/archive`;
  * `burdin test` on the package passes: its documentation examples and its `test` items;
  * the fixtures under `tests/archive` are the ones `tests/archive/regenerate.py` describes (`--check`);
  * every archive written by a reference tool (Info-ZIP, 7-Zip, Python's `zipfile` and `tarfile`, GNU tar, pyppmd,
    and RAR 4 and 5, with encrypted entries and headers and multi-volume sets), through the runner in
    `tests/archive/runner`: unpacking it (with its password, from its first volume) gives exactly the files
    `expected.txt` lists, byte for byte, and its listing names each regular file with its size and, except for RAR 4
    (which stores the local time of the machine that wrote it), the fixed modification time; each damaged, refused,
    or encrypted archive opened without its password or with a wrong one fails with the expected message, and the
    unsafe ones write nothing outside the destination;
  * what `ZipWriter`, `TarWriter`, and `RarWriter` write is read back by the package itself, by Python's `zipfile`
    and `tarfile`, and, for RAR, by `rar`, `unrar`, or `unar` and by `rarfile` when they are installed (the readers
    found are printed);
  * `use archive` loads the package with no manifest entry, and `burdin.lock` pins it and `compress` and `crypto`,
    which it uses, with `source = "official"` and the PKG7 checksum of their files; `--locked` rejects a changed
    package by name.

The package's `test` items also run under tests/check_source_tests.py (in debug and release), and its conformance case (`tests/s3_archive`)
under tests/run_tests.py, not here.
"""

import hashlib
import os
import re
import shutil
import sys
import tarfile
import zipfile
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

FIXTURES = harness.TESTS / "archive"
ARCHIVES = FIXTURES / "archives"
RUNNER = FIXTURES / "runner"
PACKAGES = harness.ROOT / "packages"
PACKAGE = PACKAGES / "archive"
MODULES = ["archive.bd", "errors.bd", "paths.bd", "times.bd", "tar.bd", "zip.bd", "rar.bd", "rar5.bd", "rar29.bd",
           "ppmd7.bd", "ppmd8.bd", "hist.bd", "blake2.bd", "rarcrypt.bd", "rar_writer.bd"]
MANIFEST = '[package]\nname = "arckat"\nversion = "0.1.0"\n'
MTIME = 1700000000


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


def write(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    harness.write_text(path, content)


# On Windows a path reaches the CRT's ANSI API as bytes (docs/platform-support.md), so the fixture's non-ASCII name is
# written under another name there and cannot be passed as an argument: the comparisons of files on disk leave the
# non-ASCII paths out on Windows. The listings, which are bytes on standard output, still compare every path.
ASCII_PATHS_ONLY = sys.platform == "win32"


def on_disk(members):
    """`members` without the paths the file system cannot be relied on to hold here."""
    if not ASCII_PATHS_ONLY:
        return members
    return {path: value for path, value in members.items() if path.isascii()}


def files_under(root: Path):
    """relative path -> (size, sha256) of every regular file under `root`."""
    out = {}
    for path in root.rglob("*"):
        if path.is_file() and not path.is_symlink():
            data = path.read_bytes()
            out[path.relative_to(root).as_posix()] = (len(data), hashlib.sha256(data).hexdigest())
    return out


def expected():
    """(archive -> {path: (size, sha256)}, archive -> password, [(archive, text, password or None)])."""
    files, passwords, errors = {}, {}, []
    for line in harness.read_text(FIXTURES / "expected.txt").splitlines():
        if not line or line.startswith("#"):
            continue
        parts = line.split("|")
        if parts[1] == "!error":
            errors.append((parts[0], parts[2], parts[3] if len(parts) > 3 else None))
        elif parts[1] == "!password":
            passwords[parts[0]] = parts[2]
        elif parts[1] == "!part":
            continue
        else:
            files.setdefault(parts[0], {})[parts[1]] = (int(parts[2]), parts[3])
    return files, passwords, errors


manifest_text = harness.read_text(PACKAGE / "burdin.toml")
check(re.search(r'^name = "archive"$', manifest_text, re.M) is not None, 'packages/archive does not declare `name = "archive"`')
check(re.search(r'^version = "\d+\.\d+\.\d+"$', manifest_text, re.M) is not None, "packages/archive has no version")
for module in MODULES:
    check((PACKAGE / "src" / module).is_file(), f"packages/archive has no src/{module}")
readme = PACKAGE / "README.md"
check(readme.is_file() and "use archive" in harness.read_text(readme), "packages/archive/README.md is missing or does not show `use archive`")

regenerated = harness.run([sys.executable, str(FIXTURES / "regenerate.py"), "--check"], cwd=harness.ROOT)
check(
    regenerated.returncode == 0,
    f"tests/archive fixtures are out of date: {harness.text(harness.normalize(regenerated.stdout)).strip()[:300]}",
)

with harness.temporary_dir("burdin-archive-") as work:
    env = dict(os.environ)
    env["BURDIN_HOME"] = str(work / "home")
    official = work / "packages"
    shutil.copytree(PACKAGES, official)
    env["BURDIN_PACKAGES"] = str(official)

    def run_in(directory, *arguments):
        return harness.run([burdin, *arguments], cwd=directory, env=env)

    def out(result):
        return harness.text(harness.normalize(result.stdout))

    def err(result):
        return harness.text(harness.normalize(result.stderr))

    # The package's documentation examples and `test` items (tests/check_source_tests.py runs only the latter).
    tested = run_in(official / "archive", "test", ".")
    summary = re.findall(r"test result: (\d+) passed, (\d+) failed", harness.text(tested.stdout))
    check(tested.returncode == 0 and bool(summary) and summary[-1][1] == "0", f"`burdin test packages/archive` failed: {harness.text(tested.stdout)[-1500:]}")
    check(bool(summary) and int(summary[-1][0]) >= 45, f"`burdin test packages/archive` ran too few tests: {summary[-1:]}")

    app = work / "app"
    write(app / "burdin.toml", MANIFEST)
    write(app / "src" / "main.bd", harness.read_text(RUNNER / "src" / "main.bd"))
    built = run_in(app, "build", ".", "--release")
    check(built.returncode == 0, f"the archive package or its runner did not build: {err(built)[:800]}")
    binary = harness.executable_in(app, "arckat")
    check(binary.is_file(), "`burdin build . --release` did not produce the runner")

    if binary.is_file():
        def runner(*arguments):
            return harness.run([binary, *[str(a) for a in arguments]], cwd=work, env=env)

        files, passwords, errors = expected()
        for name, members in sorted(files.items()):
            target = work / "unpacked" / name
            password = [passwords[name]] if name in passwords else []
            result = runner("x", ARCHIVES / name, target, *password)
            check(result.returncode == 0 and out(result).strip() == "ok", f"{name}: unpacking failed: {out(result).strip()[:300]} {err(result)[:200]}")
            got = on_disk(files_under(target))
            want = on_disk(members)
            check(got == want, f"{name}: unpacked files differ: {sorted(set(got) ^ set(want))[:5] or [p for p in got if got[p] != want.get(p)][:5]}")
            if name.endswith(".tar.gz"):
                continue
            listing = runner("l", ARCHIVES / name, *password)
            check(listing.returncode == 0, f"{name}: listing failed: {out(listing)[:300]}")
            rows = [line.split("|") for line in out(listing).splitlines() if line]
            listed = {row[0]: int(row[1]) for row in rows}
            # A hard link is not a regular file in the listing; unpacking copies its target.
            want = {path: size for path, (size, _) in members.items() if path != "tree/readme-again.txt"}
            check(listed == want, f"{name}: the listing differs: {sorted(set(listed) ^ set(want))[:5]}")
            # Every format here stores the exact time (tar, RAR 5, Info-ZIP's extended timestamp, 7-Zip's NTFS field,
            # and the UTC DOS dates of Python and the PPMd fixture) except RAR 4, which stores the DOS local time of
            # the machine that wrote it; the hand-encoded ARM archive stores none.
            if not name.startswith("rar4") and name != "rar5-arm.rar":
                times = {int(row[2]) for row in rows}
                check(times == {MTIME}, f"{name}: modification times {sorted(times)[:3]}, want {MTIME}")

        for k, (name, text, password) in enumerate(errors):
            target = work / "refused" / f"{k}-{name}"
            result = runner("x", ARCHIVES / name, target, *([password] if password else []))
            message = out(result).strip()
            check(result.returncode == 1, f"{name}: a refused archive unpacked (status {result.returncode}, password {password})")
            check(text in message, f"{name}: the error does not mention `{text}`: {message[:300]}")
        check(not (work / "refused" / "evil.txt").exists() and not (work / "evil.txt").exists(), "an unsafe path was written outside its destination")

        found = runner("zipread", ARCHIVES / "py-zip64.zip", "tree/readme.txt")
        check(out(found).strip() == str(files["py-zip64.zip"]["tree/readme.txt"][0]), f"zipread did not find the entry by name: {out(found)[:200]}")
        missing = runner("zipread", ARCHIVES / "py-zip64.zip", "tree/nothing.txt")
        check(missing.returncode == 1 and "no entry named" in out(missing), "zipread of a missing name was not NotFound")

        # The writers: Python reads what they write, and so does the package.
        source = work / "unpacked" / "py-deflate.zip"
        members = on_disk(files["py-deflate.zip"])
        paths = sorted(members)
        methods = ["stored", "deflate", "bzip2"] + (["zstd"] if hasattr(zipfile, "ZIP_ZSTANDARD") else [])
        for method in methods:
            written = work / f"written-{method}.zip"
            result = runner("zipc", written, method, 6, source, *paths)
            check(result.returncode == 0, f"ZipWriter ({method}) failed: {out(result)[:300]}")
            if result.returncode != 0:
                continue
            with zipfile.ZipFile(written) as z:
                check(z.testzip() is None, f"zipfile finds a bad CRC in the {method} archive")
                check(z.comment == b"written by the archive package", f"zipfile reads the {method} archive's comment as {z.comment!r}")
                got = {i.filename: (i.file_size, hashlib.sha256(z.read(i)).hexdigest()) for i in z.infolist() if not i.is_dir()}
                dirs = [i.filename for i in z.infolist() if i.is_dir()]
            check(got == members, f"zipfile reads the {method} archive differently: {sorted(set(got) ^ set(members))[:5]}")
            check(dirs == ["tree/"], f"the {method} archive's directories are {dirs}")
            back = runner("x", written, work / "back" / method)
            check(back.returncode == 0 and files_under(work / "back" / method) == members, f"the package does not read back its {method} archive")
        tarred = work / "written.tar"
        result = runner("tarc", tarred, source, *paths)
        check(result.returncode == 0, f"TarWriter failed: {out(result)[:300]}")
        if result.returncode == 0:
            with tarfile.open(tarred) as t:
                got = {m.name: (m.size, hashlib.sha256(t.extractfile(m).read()).hexdigest()) for m in t.getmembers() if m.isfile()}
            check(got == members, f"tarfile reads the written tar differently: {sorted(set(got) ^ set(members))[:5]}")
            back = runner("x", tarred, work / "back" / "tar")
            check(back.returncode == 0 and files_under(work / "back" / "tar") == members, "the package does not read back its tar archive")

        # RarWriter: stored RAR 5 entries, with CRC-32s or BLAKE2sp hashes, read back by the package and by the RAR
        # readers installed here.
        rar_readers = []
        for hash_name in ["crc32", "blake2"]:
            written = work / f"written-{hash_name}.rar"
            result = runner("rarc", written, hash_name, source, *paths)
            check(result.returncode == 0, f"RarWriter ({hash_name}) failed: {out(result)[:300]}")
            if result.returncode != 0:
                continue
            back = runner("x", written, work / "back" / f"rar-{hash_name}")
            got = files_under(work / "back" / f"rar-{hash_name}")
            check(back.returncode == 0 and got == members, f"the package does not read back its {hash_name} RAR archive")
            listing = runner("l", written)
            times = {int(line.split("|")[2]) for line in out(listing).splitlines() if line}
            check(times == {MTIME}, f"the written {hash_name} RAR archive lists the times {sorted(times)[:3]}")
            for tool in ["rar", "unrar"]:
                found = shutil.which(tool)
                if found:
                    tested = harness.run([found, "t", "-idq", str(written)], cwd=work, env=env)
                    check(tested.returncode == 0, f"`{tool} t` rejects the {hash_name} archive: {out(tested)[:300]}")
                    rar_readers.append(tool)
            if shutil.which("unar"):
                into = work / f"unar-{hash_name}"
                unpacked = harness.run(["unar", "-q", "-o", str(into), str(written)], cwd=work, env=env)
                check(unpacked.returncode == 0, f"unar rejects the {hash_name} archive: {err(unpacked)[:300]}")
                inner = into / written.stem
                got = {p: v for p, v in files_under(inner if inner.is_dir() else into).items() if not p.endswith("/")}
                check(got == members, f"unar reads the {hash_name} archive differently: {sorted(set(got) ^ set(members))[:5]}")
                rar_readers.append("unar")
            try:
                import rarfile

                with rarfile.RarFile(written) as r:
                    got = {i.filename: (i.file_size, hashlib.sha256(r.read(i)).hexdigest()) for i in r.infolist() if not i.is_dir()}
                check(got == members, f"rarfile reads the {hash_name} archive differently: {sorted(set(got) ^ set(members))[:5]}")
                rar_readers.append("rarfile")
            except ImportError:
                pass
        print(f"RAR readers of RarWriter's archives here: {', '.join(sorted(set(rar_readers))) or 'only the package'}")

    # The lockfile pins the package and `charset`, `compress`, and `crypto`, which it uses, with the official source (PKG15, PKG17).
    lock = harness.read_text(app / "burdin.lock")
    for name in ("archive", "charset", "compress", "crypto"):
        check(f'checksum = "{tree_checksum(official / name)}"' in lock, f"burdin.lock does not pin the {name} package's files")
    check(lock.count('source = "official"') == 4, "burdin.lock does not record archive, charset, compress, and crypto as official")
    locked = run_in(app, "build", ".", "--release", "--locked")
    check(locked.returncode == 0, f"`--locked` rejected the fresh lockfile: {err(locked)[:300]}")
    module = official / "archive" / "src" / "archive.bd"
    write(module, harness.read_text(module) + "\n// changed\n")
    changed = run_in(app, "build", ".", "--release", "--locked")
    check(changed.returncode == 1, f"`--locked` accepted a changed archive package (status {changed.returncode})")
    check(
        "`archive` is an official package whose files are not the ones burdin.lock pinned" in err(changed),
        f"`--locked` did not name the changed package: {err(changed)[:400]}",
    )

print(f"Checked the archive package ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")
