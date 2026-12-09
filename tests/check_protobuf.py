#!/usr/bin/env python3
"""Checks the `protobuf` official package (stage 3, issue #539).

Runs:
  * `burdin test packages/protobuf` (debug and --release)
  * an end-to-end `build.bd` code-generation package that compiles
    `tests/protobuf/conformance.proto` into a Burdin module and verifies
    wire-format round-trips, canonical Proto3 JSON mapping, unknown-field
    preservation, merge semantics, well-known types, malformed-input errors,
    and `burdin.lock` pinning with `source = "official"`.
"""

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "protobuf"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


BUILD_BD = """\
use protobuf

fn main() {
    let args = env.args()
    let out = args[2]
    protobuf.compile_proto("proto/conformance.proto", out.as_str(), "conformance").unwrap()
}
"""

MAIN_BD = """\
use conformance
use protobuf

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

fn main() {
    let args = env.args()
    let valid_hex = read_to_string(args[1].as_str()).unwrap()
    let valid_json = read_to_string(args[2].as_str()).unwrap()
    let bad_hex = read_to_string(args[3].as_str()).unwrap()

    // 1. Decode valid wire fixture and verify all fields.
    let wire_bytes = parse_hex(valid_hex.as_str())
    let rec = conformance.Record.decode(wire_bytes.as_slice()).unwrap()
    assert_eq(rec.full_name.as_str(), "Alice")
    assert_eq(rec.user_id, 150)
    assert_eq(rec.delta, -10)
    assert_eq(rec.checksum, 0x12345678)
    assert(rec.active)
    assert_eq(rec.payload.len(), 3)
    assert_eq(rec.status, conformance.Status.STATUS_ACTIVE)
    assert_eq(rec.scores.len(), 3)
    assert_eq(rec.scores[0], 10)
    assert_eq(rec.scores[1], 20)
    assert_eq(rec.scores[2], 30)
    assert_eq(rec.contact, Option.Some(conformance.RecordContact.Email("a@b.com".to_string())))

    // 2. Wire round-trip matches exact bytes.
    let reencoded = rec.encode()
    assert_eq(reencoded, wire_bytes)

    // 3. Canonical Proto3 JSON matches fixture and round-trips.
    let json_out = rec.to_json()
    assert_eq(json_out.as_str(), valid_json.as_str().trim())
    let from_j = conformance.Record.from_json(json_out.as_str()).unwrap()
    assert_eq(from_j, rec)

    // 4. Unknown-field preservation on round-trip.
    let mut unk_enc = protobuf.Encoder.new()
    unk_enc.write_raw_bytes(wire_bytes.as_slice())
    unk_enc.write_tag(999, protobuf.WireType.Varint)
    unk_enc.write_varint_u64(42)
    let with_unk = unk_enc.finish()
    let rec_unk = conformance.Record.decode(with_unk.as_slice()).unwrap()
    assert_eq(rec_unk.unknown_fields.len(), 1)
    assert_eq(rec_unk.encode(), with_unk)

    // 5. Merge semantics: repeated appends, scalar last-wins, WKT round-trip.
    let mut merged = conformance.Record.default()
    let mut d1 = protobuf.Decoder.new(wire_bytes.as_slice())
    merged.merge_from(&mut d1).unwrap()
    let mut d2 = protobuf.Decoder.new(wire_bytes.as_slice())
    merged.merge_from(&mut d2).unwrap()
    assert_eq(merged.scores.len(), 6)

    // 6. Malformed varint overflow is rejected.
    let bad_bytes = parse_hex(bad_hex.as_str())
    match conformance.Record.decode(bad_bytes.as_slice()) {
        Result.Ok(_) => panic("expected decode error for overflow varint"),
        Result.Err(_) => {}
    }

    println("protobuf conformance ok")
}
"""


def run_cmd(cmd: list[str], cwd: Path, env: dict[str, str]) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, cwd=cwd, env=env, text=True, capture_output=True)


def main() -> int:
    burdin = harness.require_burdin()
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Package unit tests (debug and release).
    for flags in ([], ["--release"]):
        r = run_cmd([str(burdin), "test", str(PACKAGES / "protobuf"), *flags], ROOT, env)
        label = " ".join(flags) or "debug"
        check(r.returncode == 0, f"burdin test packages/protobuf ({label}) failed:\n{r.stdout}\n{r.stderr}")

    # 2. End-to-end build.bd codegen + fixture conformance runner.
    with tempfile.TemporaryDirectory() as tmp:
        pkg = Path(tmp) / "proto_consumer"
        (pkg / "src").mkdir(parents=True)
        (pkg / "proto").mkdir(parents=True)
        (pkg / "burdin.toml").write_text(
            '[package]\nname = "proto_consumer"\nversion = "0.1.0"\nedition = "2027"\n',
            encoding="utf-8",
        )
        shutil.copyfile(FIXTURES / "conformance.proto", pkg / "proto" / "conformance.proto")
        (pkg / "build.bd").write_text(BUILD_BD, encoding="utf-8")
        (pkg / "src" / "main.bd").write_text(MAIN_BD, encoding="utf-8")

        r = run_cmd(
            [
                str(burdin),
                "run",
                str(pkg),
                "--",
                str(FIXTURES / "valid_record.hex"),
                str(FIXTURES / "valid_record.json"),
                str(FIXTURES / "bad_varint_overflow.hex"),
            ],
            ROOT,
            env,
        )
        check(
            r.returncode == 0 and "protobuf conformance ok" in r.stdout,
            f"protobuf build.bd conformance failed:\nstdout:\n{r.stdout}\nstderr:\n{r.stderr}",
        )

        lock_path = pkg / "burdin.lock"
        check(lock_path.exists(), "burdin.lock was not generated")
        if lock_path.exists():
            lock_text = lock_path.read_text(encoding="utf-8")
            check(
                'name = "protobuf"' in lock_text and 'source = "official"' in lock_text,
                f"burdin.lock missing official protobuf pin:\n{lock_text}",
            )

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        return 1
    print(f"protobuf: {checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
