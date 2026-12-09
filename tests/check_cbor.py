#!/usr/bin/env python3
"""Checks the `cbor` official package (stage 3, issue #538).

Runs:
  * `burdin test packages/cbor` (debug and --release)
  * RFC 8949 Appendix A known-answer fixtures (`tests/cbor/rfc8949_appendix_a.txt`)
    and malformed CBOR vectors (`tests/cbor/bad_vectors.txt`) using `use cbor`
    (verifying implicit official-package resolution and `burdin.lock` pinning
    with `source = "official"`).
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "cbor"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = """\
use cbor

struct Item: Serialize, Deserialize, Eq, Debug {
    name: String,
    count: u16,
    active: bool,
}

fn hex_nibble(b: u8): u8 {
    if b >= 48 && b <= 57 {
        b - 48
    } else if b >= 97 && b <= 102 {
        b - 97 + 10
    } else if b >= 65 && b <= 70 {
        b - 65 + 10
    } else {
        0
    }
}

fn parse_hex(text: str): List<u8> {
    let raw = text.as_bytes()
    let mut cleaned = List<u8>.new()
    let mut i: usize = 0
    while i < raw.len() {
        let b = raw[i]
        if (b >= 48 && b <= 57) || (b >= 97 && b <= 102) || (b >= 65 && b <= 70) {
            cleaned.push(b)
        }
        i = i + 1
    }
    let mut out = List<u8>.new()
    let mut j: usize = 0
    while j + 1 < cleaned.len() {
        let hi = hex_nibble(cleaned[j])
        let lo = hex_nibble(cleaned[j + 1])
        out.push((hi << 4) | lo)
        j = j + 2
    }
    out
}

fn to_hex(bytes: [u8]): String {
    let mut out = String.new()
    let mut i: usize = 0
    while i < bytes.len() {
        out.push_str(format("{:02x}", bytes[i]).as_str())
        i = i + 1
    }
    out
}

fn main() {
    let args = env.args()
    let mode = args[1]
    if mode.as_str() == "rfc" {
        let bytes = parse_hex(args[2].as_str())
        match cbor.decode_value(bytes.as_slice()) {
            Result.Ok(val) => {
                let re = cbor.encode_value_deterministic(&val).unwrap()
                println("ok {}", to_hex(re.as_slice()))
            }
            Result.Err(e) => println("err {}", e.to_string()),
        }
    } else if mode.as_str() == "bad" {
        let bytes = parse_hex(args[2].as_str())
        match cbor.decode_value(bytes.as_slice()) {
            Result.Ok(_) => println("unexpected_ok"),
            Result.Err(e) => println("err {}", e.to_string()),
        }
    } else if mode.as_str() == "struct_err" {
        // Map {"name": "x", "count": "not_an_int", "active": true}
        let bytes = parse_hex("a3646e616d65617865636f756e746362616466616374697665f5")
        match cbor.from_bytes<Item>(bytes.as_slice()) {
            Result.Ok(_) => println("unexpected_ok"),
            Result.Err(e) => println("err {}", e.to_string()),
        }
    }
}
"""


def load_lines(path: Path) -> list[str]:
    out = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        out.append(line)
    return out


def main() -> int:
    burdin = str(harness.require_burdin())
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Source tests in debug and release
    for extra in ([], ["--release"]):
        res = subprocess.run([burdin, "test", *extra, str(PACKAGES / "cbor")], env=env, text=True, capture_output=True)
        check(res.returncode == 0, f"burdin test {' '.join(extra)} packages/cbor failed:\n{res.stdout}\n{res.stderr}")

    # 2. Fixture-driven conformance package using `use cbor`
    with tempfile.TemporaryDirectory(prefix="burdin_cbor_check_") as tmp:
        pkg_dir = Path(tmp) / "cborcheck"
        (pkg_dir / "src").mkdir(parents=True)
        (pkg_dir / "burdin.toml").write_text('[package]\nname = "cborcheck"\nversion = "0.1.0"\n', encoding="utf-8")
        (pkg_dir / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        build = subprocess.run([burdin, "build", str(pkg_dir)], cwd=str(pkg_dir), env=env, text=True, capture_output=True)
        check(build.returncode == 0, f"build fixture driver failed:\n{build.stdout}\n{build.stderr}")

        lock_path = pkg_dir / "burdin.lock"
        check(lock_path.is_file(), "burdin.lock was not created")
        if lock_path.is_file():
            lock_text = lock_path.read_text(encoding="utf-8")
            check('name = "cbor"' in lock_text and 'source = "official"' in lock_text,
                  f"burdin.lock did not pin official cbor:\n{lock_text}")

        if build.returncode == 0:
            # RFC 8949 Appendix A known-answer vectors
            for line in load_lines(FIXTURES / "rfc8949_appendix_a.txt"):
                inp, expected_hex = line.split()
                run = subprocess.run(
                    [burdin, "run", str(pkg_dir), "--", "rfc", inp],
                    cwd=str(pkg_dir),
                    env=env,
                    text=True,
                    capture_output=True,
                )
                check(run.returncode == 0, f"rfc {inp}: non-zero exit {run.returncode}: {run.stderr}")
                check(run.stdout.strip() == f"ok {expected_hex}",
                      f"rfc {inp}: expected 'ok {expected_hex}', got '{run.stdout.strip()}'")

            # Malformed vectors
            for inp in load_lines(FIXTURES / "bad_vectors.txt"):
                run = subprocess.run(
                    [burdin, "run", str(pkg_dir), "--", "bad", inp],
                    cwd=str(pkg_dir),
                    env=env,
                    text=True,
                    capture_output=True,
                )
                check(run.returncode == 0, f"bad {inp}: non-zero exit {run.returncode}: {run.stderr}")
                check(run.stdout.startswith("err byte offset "),
                      f"bad {inp}: expected 'err byte offset ...', got '{run.stdout.strip()}'")

            # Struct error with field path and byte offset
            run = subprocess.run(
                [burdin, "run", str(pkg_dir), "--", "struct_err"],
                cwd=str(pkg_dir),
                env=env,
                text=True,
                capture_output=True,
            )
            check(run.returncode == 0, f"struct_err: non-zero exit {run.returncode}: {run.stderr}")
            check("count" in run.stdout and "byte offset" in run.stdout,
                  f"struct_err: expected field path 'count' and 'byte offset', got '{run.stdout.strip()}'")

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        return 1
    print(f"check_cbor: {checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
