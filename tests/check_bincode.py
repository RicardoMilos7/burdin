#!/usr/bin/env python3
"""Check the `bincode` official package: fixtures, wire vectors, limits, implicit `use bincode`, and docs."""

import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "bincode"


def check(cond: bool, msg: str) -> None:
    if not cond:
        print(f"FAIL: {msg}", file=sys.stderr)
        sys.exit(1)


def run(cmd: list[str], cwd: Path | None = None, env: dict[str, str] | None = None) -> subprocess.CompletedProcess:
    proc = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True)
    if proc.returncode != 0:
        print(f"FAIL: command failed ({proc.returncode}): {' '.join(cmd)}", file=sys.stderr)
        if proc.stdout:
            print(proc.stdout, file=sys.stderr)
        if proc.stderr:
            print(proc.stderr, file=sys.stderr)
        sys.exit(1)
    return proc


def main() -> None:
    burdin = harness.require_burdin()
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Manifest, source, README, and benchmark presence
    manifest_text = harness.read_text(PACKAGES / "bincode" / "burdin.toml")
    check(re.search(r'^name = "bincode"$', manifest_text, re.M) is not None, 'packages/bincode must declare `name = "bincode"`')
    check((PACKAGES / "bincode" / "src" / "bincode.bd").is_file(), "packages/bincode has no src/bincode.bd")
    readme_text = harness.read_text(PACKAGES / "bincode" / "README.md")
    check("## Benchmarks" in readme_text, "packages/bincode/README.md must include a ## Benchmarks section")
    check((PACKAGES / "bincode" / "benches" / "bench.bd").is_file(), "packages/bincode has no benches/bench.bd")

    # 2. Package unit tests & doc tests
    run([str(burdin), "test", str(PACKAGES / "bincode")], env=env)

    # 3. Fixture-driven wire-format & round-trip test via implicit `use bincode`
    vectors_path = FIXTURES / "vectors.txt"
    check(vectors_path.is_file(), "tests/bincode/vectors.txt missing")

    program = r"""
use bincode
use std.fs
use std.serialize.DeError

struct Point: Copy, Clone, Eq, Debug, Serialize, Deserialize {
    x: i32,
    y: i32,
}

fn hex_of(bytes: [u8]): String {
    let digits = "0123456789abcdef".as_bytes()
    let mut out: List<u8> = List.with_capacity(bytes.len() * 2)
    let mut i: usize = 0
    while i < bytes.len() {
        let b = bytes[i]
        out.push(digits[(b >> 4) as usize])
        out.push(digits[(b & 0x0F) as usize])
        i = i + 1
    }
    std.encoding.from_utf8(out.as_slice()).unwrap()
}

fn from_hex(s: str): List<u8> {
    let raw = s.as_bytes()
    let mut out: List<u8> = List.with_capacity(raw.len() / 2)
    let mut i: usize = 0
    while i + 1 < raw.len() {
        let hi = hex_nibble(raw[i])
        let lo = hex_nibble(raw[i + 1])
        out.push((hi << 4) | lo)
        i = i + 2
    }
    out
}

fn hex_nibble(b: u8): u8 {
    if b >= 48 && b <= 57 {
        b - 48
    } else if b >= 97 && b <= 102 {
        b - 87
    } else {
        panic("bad hex")
    }
}

fn cfg_by_name(name: str): bincode.Config {
    if name == "standard" {
        bincode.Config.standard()
    } else if name == "legacy" {
        bincode.Config.legacy()
    } else if name == "legacy_be" {
        bincode.Config.legacy().with_big_endian()
    } else {
        panic("unknown config")
    }
}

fn main() {
    let raw_vec = fs.read("__VECTORS__").unwrap()
    let text = std.encoding.from_utf8(raw_vec.as_slice()).unwrap()
    for line in text.split("\n") {
        let t = line.trim()
        if t.len() == 0 || t.starts_with("#") {
            continue
        }
        let parts: List<String> = t.split(" ").map(|s: str| s.to_string()).to_list()
        let kind = parts[0].as_str()
        let cfg = cfg_by_name(parts[1].as_str())
        let expected_hex = parts[2].as_str()

        if kind == "varint_u64_0" {
            let v: u64 = 0
            let b = bincode.to_bytes_with(&v, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<u64>(b.as_slice(), cfg).unwrap() == v)
        } else if kind == "varint_u64_250" {
            let v: u64 = 250
            let b = bincode.to_bytes_with(&v, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<u64>(b.as_slice(), cfg).unwrap() == v)
        } else if kind == "varint_u64_251" {
            let v: u64 = 251
            let b = bincode.to_bytes_with(&v, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<u64>(b.as_slice(), cfg).unwrap() == v)
        } else if kind == "varint_u64_65535" {
            let v: u64 = 65535
            let b = bincode.to_bytes_with(&v, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<u64>(b.as_slice(), cfg).unwrap() == v)
        } else if kind == "varint_u64_65536" {
            let v: u64 = 65536
            let b = bincode.to_bytes_with(&v, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<u64>(b.as_slice(), cfg).unwrap() == v)
        } else if kind == "fixint_u32_le" || kind == "fixint_u32_be" {
            let v: u32 = 0x12345678
            let b = bincode.to_bytes_with(&v, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<u32>(b.as_slice(), cfg).unwrap() == v)
        } else if kind == "bool_false" {
            let b = bincode.to_bytes_with(&false, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<bool>(b.as_slice(), cfg).unwrap() == false)
        } else if kind == "bool_true" {
            let b = bincode.to_bytes_with(&true, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<bool>(b.as_slice(), cfg).unwrap() == true)
        } else if kind == "point_varint" {
            let p = Point { x: 1, y: -2 }
            let b = bincode.to_bytes_with(&p, cfg).unwrap()
            assert(hex_of(b.as_slice()).as_str() == expected_hex)
            assert(bincode.from_bytes_with<Point>(b.as_slice(), cfg).unwrap() == p)
        } else if kind == "bad_bool" {
            let raw = from_hex(expected_hex)
            let r: Result<bool, DeError> = bincode.from_bytes_with<bool>(raw.as_slice(), cfg)
            assert(r.is_err())
        } else if kind == "bad_varint_tag" {
            let raw = from_hex(expected_hex)
            let r: Result<u64, DeError> = bincode.from_bytes_with<u64>(raw.as_slice(), cfg)
            assert(r.is_err())
        } else if kind == "bad_utf8" {
            let raw = from_hex(expected_hex)
            let r: Result<String, DeError> = bincode.from_bytes_with<String>(raw.as_slice(), cfg)
            assert(r.is_err())
        } else {
            panic("unhandled vector")
        }
    }
    println("ok")
}
""".replace("__VECTORS__", str(vectors_path).replace("\\", "/"))

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        prog = tmp_path / "main.bd"
        prog.write_text(program, encoding="utf-8")
        proc = run([str(burdin), "run", str(prog)], env=env)
        check(proc.stdout.strip() == "ok", f"expected 'ok', got {proc.stdout!r}")
        proc_rel = run([str(burdin), "run", "--release", str(prog)], env=env)
        check(proc_rel.stdout.strip() == "ok", f"release expected 'ok', got {proc_rel.stdout!r}")

        # 4. Doc generation includes the Benchmarks section from README.md
        doc_out = tmp_path / "doc"
        run([str(burdin), "doc", str(PACKAGES / "bincode"), "-o", str(doc_out)], env=env)
        index_html = harness.read_text(doc_out / "index.html")
        check("Benchmarks" in index_html, "generated docs index.html does not include Benchmarks section from README.md")

    print("check_bincode: OK")


if __name__ == "__main__":
    main()
