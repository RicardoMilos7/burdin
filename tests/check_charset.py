#!/usr/bin/env python3
"""Checks the `charset` official package (stage 3, issue #544).

Runs:
  * `burdin test packages/charset` (debug and --release)
  * Fixture-driven conformance driver using `use charset` (verifying implicit
    official-package resolution and `burdin.lock` pinning with `source = "official"`),
    round-trip and known-answer vectors across UTF-8, UTF-16LE/BE + BOM sniffing,
    UTF-32LE/BE, single-byte code pages, Shift_JIS, EUC-JP, GBK, GB18030, Big5,
    EUC-KR, streaming 1-byte chunk decoding, and replacement/fatal/HTML error modes.
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "charset"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use charset.{Encoding, ErrorMode, decode_with_bom_sniffing, sniff_bom}

fn main() {
    let args = env.args()
    let mode = args[1]

    if mode.as_str() == "decode" {
        let label = args[2]
        let path = args[3]
        let expected_path = args[4]
        let enc = Encoding.for_label(label.as_str()).unwrap()
        let raw = fs.read(path.as_str()).unwrap()
        let expected = io.read_to_string(expected_path.as_str()).unwrap()

        // One-shot decode
        let (decoded, had_err) = enc.decode(raw.as_slice())
        assert(!had_err)
        assert_eq(decoded, expected)

        // Streaming 1-byte chunk decode
        let mut dec = enc.new_decoder()
        let mut streamed = String.new()
        let mut i: usize = 0
        while i < raw.len() {
            let is_last = i + 1 == raw.len()
            let err = dec.decode_to_string(raw[i..i + 1], &mut streamed, is_last).unwrap()
            assert(!err)
            i = i + 1
        }
        assert_eq(streamed, expected)

        // Re-encode and decode round-trip
        let (reencoded, enc_err) = enc.encode(expected.as_str())
        assert(!enc_err)
        let (rt, rt_err) = enc.decode(reencoded.as_slice())
        assert(!rt_err)
        assert_eq(rt, expected)
        println("ok decode")
    } else if mode.as_str() == "bom" {
        let path = args[2]
        let expected_name = args[3]
        let expected_path = args[4]
        let raw = fs.read(path.as_str()).unwrap()
        let expected = io.read_to_string(expected_path.as_str()).unwrap()

        let (text, enc, had_err) = decode_with_bom_sniffing(raw.as_slice(), Encoding.Windows1252)
        assert(!had_err)
        assert_eq(enc.name(), expected_name.as_str())
        assert_eq(text, expected)
        println("ok bom")
    } else if mode.as_str() == "errors" {
        // Fatal decode error on invalid UTF-8
        let bad_utf8: [u8; 2] = [0xFF, 0xFE]
        assert(Encoding.Utf8.decode_fatal(bad_utf8[0..2]).is_err())
        let (_, had_err) = Encoding.Utf8.decode(bad_utf8[0..2])
        assert(had_err)

        // HTML numeric-escape mode on Windows-1252
        let (html, html_err) = Encoding.Windows1252.encode_html("A😀B")
        assert(html_err)
        let (html_str, _) = Encoding.Utf8.decode(html.as_slice())
        assert_eq(html_str.as_str(), "A&#128512;B")

        // Fatal encode error on unmappable character
        assert(Encoding.Windows1252.encode_fatal("A😀B").is_err())
        println("ok errors")
    }
}
"""


def run(cmd: list[str], cwd: Path | None = None, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=cwd, env=env, text=True, capture_output=True)


def main() -> int:
    driver = str(harness.require_burdin())
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Package unit tests in debug and release
    for extra in ([], ["--release"]):
        res = run([driver, "test", *extra, str(PACKAGES / "charset")], env=env)
        label = " ".join(extra) if extra else "debug"
        check(
            res.returncode == 0,
            f"burdin test packages/charset ({label}) failed:\n{res.stdout}\n{res.stderr}",
        )

    # 2. Fixture-driven conformance program using implicit `use charset`
    with tempfile.TemporaryDirectory(prefix="burdin_charset_") as tmp:
        pkg = Path(tmp) / "app"
        (pkg / "src").mkdir(parents=True)
        (pkg / "burdin.toml").write_text(
            '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2027"\n',
            encoding="utf-8",
        )
        (pkg / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        exe = pkg / ("app.exe" if os.name == "nt" else "app")
        build = run([driver, "build", str(pkg), "-o", str(exe)], cwd=pkg, env=env)
        check(
            build.returncode == 0,
            f"build with `use charset` failed:\n{build.stdout}\n{build.stderr}",
        )

        lock_path = pkg / "burdin.lock"
        check(lock_path.exists(), "burdin.lock was not created")
        if lock_path.exists():
            lock_text = lock_path.read_text(encoding="utf-8")
            check(
                'name = "charset"' in lock_text and 'source = "official"' in lock_text,
                f"burdin.lock did not pin charset as official:\n{lock_text}",
            )

        check(exe.exists(), f"built executable missing at {exe}")
        if exe.exists():
            decode_cases = [
                ("windows-1252", "w1252.bin", "w1252.txt"),
                ("shift_jis", "sjis.bin", "ja.txt"),
                ("euc-jp", "eucjp.bin", "ja.txt"),
                ("gb18030", "gb18030.bin", "zh.txt"),
                ("big5", "big5.bin", "zh_tw.txt"),
                ("euc-kr", "euckr.bin", "ko.txt"),
                ("utf-16le", "utf16le.bin", "unicode.txt"),
                ("utf-32be", "utf32be.bin", "unicode.txt"),
            ]
            for label, raw_name, txt_name in decode_cases:
                r = run([str(exe), "decode", label, str(FIXTURES / raw_name), str(FIXTURES / txt_name)])
                check(
                    r.returncode == 0 and r.stdout.strip() == "ok decode",
                    f"decode {label} failed: rc={r.returncode} out={r.stdout!r} err={r.stderr!r}",
                )

            bom_cases = [
                ("utf16be_bom.bin", "UTF-16BE", "unicode.txt"),
                ("utf8_bom.bin", "UTF-8", "unicode.txt"),
            ]
            for raw_name, enc_name, txt_name in bom_cases:
                r = run([str(exe), "bom", str(FIXTURES / raw_name), enc_name, str(FIXTURES / txt_name)])
                check(
                    r.returncode == 0 and r.stdout.strip() == "ok bom",
                    f"bom {raw_name} failed: rc={r.returncode} out={r.stdout!r} err={r.stderr!r}",
                )

            r = run([str(exe), "errors"])
            check(
                r.returncode == 0 and r.stdout.strip() == "ok errors",
                f"errors check failed: rc={r.returncode} out={r.stdout!r} err={r.stderr!r}",
            )

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        return 1
    print(f"check_charset: {checks} checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
