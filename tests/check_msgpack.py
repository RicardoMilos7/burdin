#!/usr/bin/env python3
"""Checks the `msgpack` official package (stage 3, issue #537).

Runs:
  * `burdin test packages/msgpack` (debug and --release)
  * fixture-driven round-trip and malformed-input tests in `tests/msgpack/`
    using `use msgpack` (verifying implicit official-package resolution and
    `burdin.lock` pinning with `source = "official"`).
"""

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKAGES = ROOT / "packages"
FIXTURES = ROOT / "tests" / "msgpack"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


def find_burdin() -> str:
    env_bin = os.environ.get("BURDIN")
    if env_bin:
        return env_bin
    for candidate in [
        ROOT / "target" / "release" / "burdin",
        ROOT / "target" / "debug" / "burdin",
        ROOT / "target" / "release" / "burdin.exe",
        ROOT / "target" / "debug" / "burdin.exe",
    ]:
        if candidate.is_file():
            return str(candidate)
    return "burdin"


PROGRAM = """\
use msgpack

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
    let text = read_to_string(args[2].as_str()).unwrap()
    let bytes = parse_hex(text.as_str())
    if mode.as_str() == "struct" {
        match msgpack.from_bytes<Item>(bytes.as_slice()) {
            Result.Ok(item) => {
                let re = msgpack.to_bytes(&item).unwrap()
                println("ok {} {} {}", item.name, item.count, item.active)
                println("hex {}", to_hex(re.as_slice()))
            }
            Result.Err(e) => println("err {}", e.to_string()),
        }
    } else {
        match msgpack.decode_value(bytes.as_slice()) {
            Result.Ok(val) => {
                let re = msgpack.encode_value(&val).unwrap()
                println("hex {}", to_hex(re.as_slice()))
            }
            Result.Err(e) => println("err {}", e.to_string()),
        }
    }
}
"""


def main() -> int:
    burdin = find_burdin()
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Source tests in debug and release
    for extra in ([], ["--release"]):
        res = subprocess.run([burdin, "test", *extra, str(PACKAGES / "msgpack")], env=env, text=True, capture_output=True)
        check(res.returncode == 0, f"burdin test {' '.join(extra)} packages/msgpack failed:\n{res.stdout}\n{res.stderr}")

    # 2. Fixture-driven conformance package using `use msgpack`
    with tempfile.TemporaryDirectory(prefix="burdin_msgpack_check_") as tmp:
        pkg_dir = Path(tmp) / "msgpackcheck"
        (pkg_dir / "src").mkdir(parents=True)
        (pkg_dir / "burdin.toml").write_text('[package]\nname = "msgpackcheck"\nversion = "0.1.0"\n', encoding="utf-8")
        (pkg_dir / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        build = subprocess.run([burdin, "build", str(pkg_dir)], env=env, text=True, capture_output=True)
        check(build.returncode == 0, f"build fixture driver failed:\n{build.stdout}\n{build.stderr}")

        lock_path = pkg_dir / "burdin.lock"
        check(lock_path.is_file(), "burdin.lock was not created")
        if lock_path.is_file():
            lock_text = lock_path.read_text(encoding="utf-8")
            check('name = "msgpack"' in lock_text and 'source = "official"' in lock_text,
                  f"burdin.lock did not pin official msgpack:\n{lock_text}")

        if build.returncode == 0:
            for subdir, mode in (("roundtrip_struct", "struct"), ("roundtrip_value", "value"), ("bad_struct", "struct"), ("bad_value", "value")):
                folder = FIXTURES / subdir
                if not folder.is_dir():
                    continue
                for hex_file in sorted(folder.glob("*.hex")):
                    expected_file = hex_file.with_suffix(".expected")
                    expected = expected_file.read_text(encoding="utf-8")
                    run = subprocess.run(
                        [burdin, "run", str(pkg_dir), "--", mode, str(hex_file)],
                        env=env,
                        text=True,
                        capture_output=True,
                    )
                    check(run.returncode == 0, f"{hex_file.name}: non-zero exit {run.returncode}: {run.stderr}")
                    check(run.stdout == expected, f"{hex_file.name}: output mismatch\nexpected:\n{expected}\ngot:\n{run.stdout}")

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        return 1
    print(f"check_msgpack: {checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
