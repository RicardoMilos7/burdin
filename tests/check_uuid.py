#!/usr/bin/env python3
"""Checks the `uuid` official package (stage 3, issue #573).

Runs:
  * `burdin test packages/uuid` and `burdin test --doc packages/uuid` in debug and --release: the unit tests and
    every example in the doc comments (each is compiled and run);
  * a conformance driver that uses `use uuid` and `use json` from an external package (verifying the implicit
    official-package load and the `burdin.lock` pin with `source = "official"`), reads the fixtures in tests/uuid/,
    and compares every row with the expected value: RFC 9562 and ULID known-answer vectors (parse, generate, ULID),
    and the serialization of UUIDs and ULIDs as text and as bytes, with a JSON round trip.

The fixtures come from tests/uuid/regenerate.py, which computes each expected value independently of the package.
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "uuid"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use std.encoding.from_utf8
use json
use uuid.{Ulid, UlidBytes, UlidError, Uuid, UuidBytes, UuidError, UuidFormat, UuidGen, Variant}

fn uuid_error_name(e: UuidError): String {
    match e {
        UuidError.InvalidLength { len: _ } => String.from("InvalidLength"),
        UuidError.InvalidCharacter { index: _, found: _ } => String.from("InvalidCharacter"),
        UuidError.InvalidHyphen { index: _ } => String.from("InvalidHyphen"),
        UuidError.InvalidFormat { detail: _ } => String.from("InvalidFormat"),
        UuidError.InvalidByteLength { len: _ } => String.from("InvalidByteLength"),
    }
}

fn ulid_error_name(e: UlidError): String {
    match e {
        UlidError.InvalidLength { len: _ } => String.from("InvalidLength"),
        UlidError.InvalidCharacter { index: _, found: _ } => String.from("InvalidCharacter"),
        UlidError.Overflow => String.from("Overflow"),
        UlidError.TimestampOverflow { millis: _ } => String.from("TimestampOverflow"),
        UlidError.RandomOverflow => String.from("RandomOverflow"),
        UlidError.InvalidByteLength { len: _ } => String.from("InvalidByteLength"),
    }
}

fn namespace(name: str): Uuid {
    if name == "dns" {
        Uuid.namespace_dns()
    } else if name == "url" {
        Uuid.namespace_url()
    } else if name == "oid" {
        Uuid.namespace_oid()
    } else {
        Uuid.namespace_x500()
    }
}

fn columns(line: str): List<String> {
    let mut out = List<String>.new()
    for part in line.split("\t") {
        out.push(String.from(part))
    }
    out
}

fn run_row(cols: [String]): String {
    let op = cols[0].as_str()
    let a = cols[1].as_str()
    let b = cols[2].as_str()
    let c = cols[3].as_str()
    if op == "parse" {
        return match Uuid.parse(a) {
            Result.Ok(id) => id.to_hyphenated(),
            Result.Err(e) => format("ERR {}", uuid_error_name(e)),
        }
    }
    if op == "v1" {
        return Uuid.v1_from_parts(u64.parse(a).unwrap(), u16.parse(b).unwrap(), u64.parse(c).unwrap()).to_hyphenated()
    }
    if op == "v6" {
        return Uuid.v6_from_parts(u64.parse(a).unwrap(), u16.parse(b).unwrap(), u64.parse(c).unwrap()).to_hyphenated()
    }
    if op == "v7" {
        return Uuid.v7_from_parts(u64.parse(a).unwrap(), u16.parse(b).unwrap(), u64.parse(c).unwrap()).to_hyphenated()
    }
    if op == "v3" {
        return Uuid.v3(namespace(a), b.as_bytes()).to_hyphenated()
    }
    if op == "v5" {
        return Uuid.v5(namespace(a), b.as_bytes()).to_hyphenated()
    }
    if op == "v4" {
        return Uuid.v4_from_parts(u64.parse(a).unwrap(), u64.parse(b).unwrap()).to_hyphenated()
    }
    if op == "v8" {
        return Uuid.v8_from_parts(u64.parse(a).unwrap(), u64.parse(b).unwrap()).to_hyphenated()
    }
    if op == "ns" {
        return namespace(a).to_hyphenated()
    }
    if op == "encode" {
        return match Ulid.from_parts(u64.parse(a).unwrap(), u16.parse(b).unwrap(), u64.parse(c).unwrap()) {
            Result.Ok(id) => id.to_string(),
            Result.Err(e) => format("ERR {}", ulid_error_name(e)),
        }
    }
    if op == "decode" {
        return match Ulid.parse(a) {
            Result.Ok(id) => {
                let r = id.random()
                format("{} {} {}", id.unix_millis(), be(r.as_slice(), 0, 2), be(r.as_slice(), 2, 8))
            }
            Result.Err(e) => format("ERR {}", ulid_error_name(e)),
        }
    }
    if op == "json_uuid" {
        return json.to_string(&Uuid.parse(a).unwrap()).unwrap()
    }
    if op == "json_uuid_bytes" {
        return json.to_string(&UuidBytes { value: Uuid.parse(a).unwrap() }).unwrap()
    }
    if op == "json_ulid" {
        return json.to_string(&Ulid.parse(a).unwrap()).unwrap()
    }
    if op == "json_ulid_bytes" {
        return json.to_string(&UlidBytes { value: Ulid.parse(a).unwrap() }).unwrap()
    }
    if op == "roundtrip_uuid" {
        let text = json.to_string(&Uuid.parse(a).unwrap()).unwrap()
        let back = json.from_str<Uuid>(text.as_str()).unwrap()
        return back.to_hyphenated()
    }
    if op == "roundtrip_ulid" {
        let text = json.to_string(&Ulid.parse(a).unwrap()).unwrap()
        let back = json.from_str<Ulid>(text.as_str()).unwrap()
        return back.to_string()
    }
    format("unknown op {}", op)
}

/// The big-endian value of `count` bytes of `bytes` starting at `from`.
fn be(bytes: [u8], from: usize, count: usize): u64 {
    let mut v: u64 = 0
    let mut i: usize = 0
    while i < count {
        v = (v << 8) | (bytes[from + i] as u64)
        i += 1
    }
    v
}

fn main() {
    let args = env.args()
    let path = args[1].as_str()
    let bytes = fs.read(path).unwrap()
    let text = from_utf8(bytes.as_slice()).unwrap()
    for line in text.split("\n") {
        if line.len() == 0 || line.starts_with("#") {
            continue
        }
        let cols = columns(line)
        println("{}", run_row(cols.as_slice()))
    }
}
"""


def fixture_rows(name: str):
    rows = []
    for line in (FIXTURES / name).read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        cols = line.split("\t")
        if len(cols) != 5:
            problems.append(f"tests/uuid/{name}: a row does not have 5 columns: {line!r}")
            continue
        rows.append(cols)
    return rows


def main() -> int:
    burdin = harness.require_burdin()
    env = dict(os.environ)
    env.setdefault("BURDIN_PACKAGES", str(PACKAGES))

    # 1. The package's unit tests and doc tests, in debug and release.
    for extra in ([], ["--release"]):
        label = "release" if extra else "debug"
        proc = subprocess.run(
            [str(burdin), "test", str(PACKAGES / "uuid"), *extra],
            cwd=ROOT,
            capture_output=True,
            text=True,
            env=env,
        )
        check(proc.returncode == 0, f"burdin test packages/uuid ({label}) failed:\n{proc.stdout}{proc.stderr}")
    doc = subprocess.run(
        [str(burdin), "test", "--doc", str(PACKAGES / "uuid")],
        cwd=ROOT,
        capture_output=True,
        text=True,
        env=env,
    )
    check(doc.returncode == 0, f"burdin test --doc packages/uuid failed:\n{doc.stdout}{doc.stderr}")

    # 2. An external package that uses `use uuid` and `use json` (implicit official packages).
    with tempfile.TemporaryDirectory(prefix="burdin_uuid_check_") as tmp:
        pkg = Path(tmp) / "app"
        (pkg / "src").mkdir(parents=True)
        (pkg / "burdin.toml").write_text(
            '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2027"\n', encoding="utf-8"
        )
        (pkg / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")
        out_bin = pkg / ("app.exe" if sys.platform == "win32" else "app")
        build = subprocess.run(
            [str(burdin), "build", str(pkg), "-o", str(out_bin)],
            cwd=ROOT,
            capture_output=True,
            text=True,
            env=env,
        )
        check(build.returncode == 0, f"burdin build with `use uuid` failed:\n{build.stdout}{build.stderr}")
        if build.returncode != 0:
            return finish()

        lock_path = pkg / "burdin.lock"
        check(lock_path.exists(), "burdin.lock was not written")
        if lock_path.exists():
            lock_text = lock_path.read_text(encoding="utf-8")
            check('name = "uuid"' in lock_text, 'burdin.lock missing `name = "uuid"`')
            check('source = "official"' in lock_text, 'burdin.lock missing `source = "official"`')

        # 3. Fixture rows: each file's expected column against the program's output for the same row.
        for name in ["parse.txt", "generate.txt", "ulid.txt", "serialize.txt"]:
            rows = fixture_rows(name)
            if not rows:
                check(False, f"tests/uuid/{name} has no rows")
                continue
            # The program reads the fixture file itself and prints one line per row.
            proc = subprocess.run(
                [str(out_bin), str(FIXTURES / name)],
                cwd=ROOT,
                capture_output=True,
                text=True,
            )
            if proc.returncode != 0:
                check(False, f"program failed on tests/uuid/{name}:\n{proc.stdout}{proc.stderr}")
                continue
            actual = proc.stdout.splitlines()
            expected = [row[4] for row in rows]
            check(
                len(actual) == len(expected),
                f"tests/uuid/{name}: {len(actual)} output rows for {len(expected)} fixture rows",
            )
            for index, (row, want, got) in enumerate(zip(rows, expected, actual), start=1):
                check(
                    want == got,
                    f"tests/uuid/{name} row {index} ({row[0]} {row[1]}): expected {want!r}, got {got!r}",
                )

    return finish()


def finish() -> int:
    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"{len(problems)} failure(s) out of {checks} checks.", file=sys.stderr)
        return 1
    print(f"uuid check passed ({checks} checks).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
