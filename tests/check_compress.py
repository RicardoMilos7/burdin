#!/usr/bin/env python3
"""Checks the `compress` official package (stage 3, issue #265; spec/compress.md).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * the manifest, the module files, and the README of `packages/compress`;
  * `burdin test` on the package passes: its documentation examples and its `test` items;
  * the fixtures under `tests/compress` are the ones `tests/compress/regenerate.py` describes (`--check`);
  * every known-answer vector, through the runner in `tests/compress/runner`: each vector made by a reference encoder
    (gzip, zlib, raw deflate, Deflate64 from 7-Zip, zstd, LZ4 frame and block, Snappy raw and framed, Brotli, xz,
    lzma, bzip2, and compress's LZW) decodes to its input, whole and through the streaming reader at two read
    sizes, and each damaged vector is rejected; every checksum answer (CRC-32, CRC-32C, Adler-32, CRC-64, xxHash32,
    xxHash64) matches;
  * every encoder round-trips every input, whole and through its streaming writer, and what it writes is read by the
    reference decoders: Python's `gzip`, `zlib`, and `bz2` always, and zstd, LZ4, Snappy, and LZW when Python has
    `compression.zstd` or `zstandard`, `lz4`, `snappy` (python-snappy), and `ncompress` (the count read is printed);
  * the runner notices a wrong answer: a damaged copy of a vector and a wrong checksum must be reported;
  * `use compress` loads the package with no manifest entry, and `burdin.lock` pins it with `source = "official"` and
    the PKG7 checksum of its files; `--locked` accepts the pin and rejects a changed package by name.

The package's `test` items also run under tests/check_source_tests.py (in debug and release), and its conformance case (`tests/s3_compress`)
under tests/run_tests.py, not here.
"""

import bz2
import gzip
import hashlib
import os
import re
import shutil
import sys
import zlib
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

FIXTURES = harness.TESTS / "compress"
RUNNER = FIXTURES / "runner"
PACKAGES = harness.ROOT / "packages"
PACKAGE = PACKAGES / "compress"
MODULES = [
    "compress.bd", "errors.bd", "stream.bd", "checksum.bd", "inflate.bd", "deflater.bd", "deflate.bd", "deflate64.bd",
    "zlib.bd", "gzip.bd", "zstd.bd", "zstd_dec.bd", "zstd_enc.bd", "lz4.bd", "snappy.bd", "brotli.bd", "lzma.bd", "lzma_dec.bd",
    "xz.bd", "bcj.bd", "bzip2.bd", "bzip2_dec.bd", "bzip2_enc.bd", "lzw.bd",
]
MANIFEST = '[package]\nname = "cmpkat"\nversion = "0.1.0"\n'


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


def reference_decoders():
    """codec -> a function that decodes with a reference implementation, for the codecs this Python can read."""
    decoders = {
        "gzip": gzip.decompress,
        "zlib": zlib.decompress,
        "deflate": lambda data: zlib.decompress(data, -15),
        "bzip2": bz2.decompress,
    }
    try:
        from compression import zstd as zstd_module  # Python 3.14 and later

        decoders["zstd"] = zstd_module.decompress
    except ImportError:
        try:
            import zstandard

            decoders["zstd"] = lambda data: zstandard.ZstdDecompressor().decompressobj().decompress(data)
        except ImportError:
            pass
    try:
        import lz4.frame

        decoders["lz4"] = lz4.frame.decompress
    except ImportError:
        pass
    try:
        import snappy

        decoders["snappy"] = snappy.decompress
        decoders["snappyframed"] = lambda data: snappy.StreamDecompressor().decompress(data)
    except ImportError:
        pass
    try:
        import ncompress

        decoders["lzw"] = ncompress.decompress
    except ImportError:
        pass
    return decoders


def report_of(result):
    return harness.text(harness.normalize(result.stdout)).strip().splitlines()


manifest_text = harness.read_text(PACKAGE / "burdin.toml")
check(re.search(r'^name = "compress"$', manifest_text, re.M) is not None, 'packages/compress does not declare `name = "compress"`')
check(re.search(r'^version = "\d+\.\d+\.\d+"$', manifest_text, re.M) is not None, "packages/compress has no version")
for module in MODULES:
    check((PACKAGE / "src" / module).is_file(), f"packages/compress has no src/{module}")
readme = PACKAGE / "README.md"
check(readme.is_file() and "use compress" in harness.read_text(readme), "packages/compress/README.md is missing or does not show `use compress`")

regenerated = harness.run([sys.executable, str(FIXTURES / "regenerate.py"), "--check"], cwd=harness.ROOT)
check(
    regenerated.returncode == 0,
    f"tests/compress fixtures are out of date: {harness.text(harness.normalize(regenerated.stdout)).strip()[:300]}",
)

with harness.temporary_dir("burdin-compress-") as work:
    env = dict(os.environ)
    env["BURDIN_HOME"] = str(work / "home")
    official = work / "packages"
    shutil.copytree(PACKAGES, official)
    env["BURDIN_PACKAGES"] = str(official)

    def run_in(directory, *arguments):
        return harness.run([burdin, *arguments], cwd=directory, env=env)

    def err(result):
        return harness.text(harness.normalize(result.stderr))

    # The package's documentation examples and `test` items (tests/check_source_tests.py runs only the latter).
    tested = run_in(official / "compress", "test", ".")
    summary = re.findall(r"test result: (\d+) passed, (\d+) failed", harness.text(tested.stdout))
    check(tested.returncode == 0 and bool(summary) and summary[-1][1] == "0", f"`burdin test packages/compress` failed: {harness.text(tested.stdout)[-1500:]}")
    check(bool(summary) and int(summary[-1][0]) >= 90, f"`burdin test packages/compress` ran too few tests: {summary[-1:]}")

    app = work / "app"
    write(app / "burdin.toml", MANIFEST)
    write(app / "src" / "main.bd", harness.read_text(RUNNER / "src" / "main.bd"))
    built = run_in(app, "build", ".", "--release")
    check(built.returncode == 0, f"the compress package or its runner did not build: {err(built)[:800]}")
    binary = harness.executable_in(app, "cmpkat")
    if not binary.is_file():
        binary = harness.executable_in(app / "target" / "release", "cmpkat")
    check(binary.is_file(), "`burdin build . --release` did not produce the runner")

    if binary.is_file():
        def run_mode(mode, minimum, *extra):
            result = harness.run([binary, mode, str(FIXTURES), *extra], cwd=app, env=env)
            report = report_of(result)
            check(result.returncode == 0, f"`cmpkat {mode}` ended with status {result.returncode}: {err(result)[:300]}")
            last = report[-1] if report else ""
            match = re.fullmatch(r"cases=(\d+) failures=0", last)
            check(match is not None, f"cmpkat {mode}: {[l for l in report if 'FAIL' in l][:8] or report[-1:]}")
            if match:
                check(int(match.group(1)) >= minimum, f"cmpkat {mode} ran only {match.group(1)} cases (want at least {minimum})")
            return {line[: -len(": ok")] for line in report if line.endswith(": ok")}

        passed = run_mode("kat", 500)
        for line in harness.read_text(FIXTURES / "vectors.txt").splitlines():
            if line and not line.startswith("#"):
                name = line.split("|")[0]
                check(name in passed, f"vector `{name}` did not pass")
        passed = run_mode("checksums", 50)
        for line in harness.read_text(FIXTURES / "checksums.kat").splitlines():
            if line:
                check(line.split("|")[0] in passed, f"checksum `{line.split('|')[0]}` did not pass")

        written = work / "written"
        written.mkdir()
        run_mode("roundtrip", 300, str(written))
        decoders = reference_decoders()
        read = 0
        unread_codecs = set()
        for path in sorted(written.iterdir()):
            stem, rest = path.name.split(".", 1)
            codec = rest.split("-")[0]
            data = harness.read_bytes(FIXTURES / "inputs" / f"{stem}.bin")
            packed = path.read_bytes()
            if codec == "lz4block":
                try:
                    import lz4.block

                    got = lz4.block.decompress(packed, uncompressed_size=len(data)) if data else b""
                except ImportError:
                    unread_codecs.add(codec)
                    continue
                except Exception as failure:
                    got = failure
            elif codec in decoders:
                try:
                    got = decoders[codec](packed)
                except Exception as failure:
                    got = failure
            else:
                unread_codecs.add(codec)
                continue
            read += 1
            check(got == data, f"the reference {codec} decoder does not read {path.name} back to the input ({str(got)[:100]})")
        check(read >= 150, f"the reference decoders read only {read} of the encoders' outputs")
        print(f"reference decoders read {read} outputs; no reference decoder here for: {', '.join(sorted(unread_codecs)) or 'none'}")

        # A damaged copy of a good vector must be refused, and a wrong checksum answer reported.
        good = (FIXTURES / "vectors" / "text.gz9").read_bytes()
        damaged = bytearray(good)
        damaged[-6] ^= 0x01
        (work / "damaged.gz").write_bytes(bytes(damaged))
        refused = harness.run([binary, "decode", "gzip", str(work / "damaged.gz"), str(work / "out.bin")], cwd=app, env=env)
        check(refused.returncode == 1 and "checksum" in "\n".join(report_of(refused)), "a gzip file with a wrong CRC-32 was not refused")
        wrong = work / "wrong"
        shutil.copytree(FIXTURES, wrong, ignore=shutil.ignore_patterns("runner", "vectors"))
        kat = harness.read_text(wrong / "checksums.kat").splitlines()
        name, algorithm, input_name, answer = kat[0].split("|")
        kat[0] = f"{name}|{algorithm}|{input_name}|{'0' if answer[0] != '0' else '1'}{answer[1:]}"
        write(wrong / "checksums.kat", "\n".join(kat) + "\n")
        noticed = harness.run([binary, "checksums", str(wrong)], cwd=app, env=env)
        check(any("FAIL" in line for line in report_of(noticed)), "the runner did not report a wrong checksum")

    # The lockfile pins the package's files with the official source (PKG15, PKG17), and `--locked` holds to it.
    lock = harness.read_text(app / "burdin.lock")
    check('source = "official"' in lock, "burdin.lock does not record the official source")
    check(f'checksum = "{tree_checksum(official / "compress")}"' in lock, "burdin.lock does not pin the compress package's files")
    locked = run_in(app, "build", ".", "--release", "--locked")
    check(locked.returncode == 0, f"`--locked` rejected the fresh lockfile: {err(locked)[:300]}")
    module = official / "compress" / "src" / "compress.bd"
    write(module, harness.read_text(module) + "\n// changed\n")
    changed = run_in(app, "build", ".", "--release", "--locked")
    check(changed.returncode == 1, f"`--locked` accepted a changed compress package (status {changed.returncode})")
    check(
        "`compress` is an official package whose files are not the ones burdin.lock pinned" in err(changed),
        f"`--locked` did not name the changed package: {err(changed)[:400]}",
    )

print(f"Checked the compress package ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")
