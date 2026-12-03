#!/usr/bin/env python3
"""Checks the `x509` official package (stage 3, issue #559; spec/x509.md).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * every fixture under `tests/x509` against the package, through the runner in `tests/x509/runner`: the DER reader
    and writer (der.kat), keys in every supported form (keys.kat: PKCS#1, PKCS#8, encrypted PKCS#8, SEC1, SPKI, PEM
    and DER, with a signature made by OpenSSL to verify and one of the package's own), certificates (certs.kat),
    CRLs (crl.kat), CSRs (csr.kat), PKCS#12 files (p12.kat), and RFC 5280 path validation (verify.kat). Every fixture
    was made by OpenSSL, and `tests/x509/regenerate.py` checked each expected value against OpenSSL's own reading,
    including the verdict of `openssl verify` for every path case. Every fixture file is used by some case;
  * the runner itself notices a wrong expectation (a changed line must report a failure);
  * what the package generates (a chain under an Ed25519 root, RSA and RSA-PSS certificates, a self-signed
    certificate, a CSR, a CRL, and plain, encrypted, and SEC1 keys) is accepted by OpenSSL when the `openssl`
    command line is installed (the step says so when it is skipped);
  * `use x509` loads the package with no manifest entry, and `burdin.lock` pins it with `source = "official"` and the
    PKG7 checksum of its files; `--locked` accepts the pin.

The package's own `test` items (the RFC 6979 vectors, the PKCS#12 key derivation, and the end-to-end "usage" test)
run in tests/check_source_tests.py.
"""

import hashlib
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

FIXTURES = harness.TESTS / "x509"
RUNNER = FIXTURES / "runner"
PACKAGES = harness.ROOT / "packages"

# fixture file -> (runner mode, the folder of the files it names, the fewest lines it must hold)
KNOWN_ANSWERS = {
    "der.kat": ("der", None, 40),
    "keys.kat": ("key", "keys", 40),
    "certs.kat": ("cert", "certs", 20),
    "crl.kat": ("crl", "crl", 4),
    "csr.kat": ("csr", "csr", 4),
    "p12.kat": ("p12", "p12", 8),
    "verify.kat": ("verify", "certs", 25),
}
MANIFEST = '[package]\nname = "x509kat"\nversion = "0.1.0"\n'
# 2030-01-01T00:00:00Z, the time the generated chain is verified at
VERIFY_TIME = "1893456000"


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


def kat_lines(relative: str):
    return [line for line in harness.read_text(FIXTURES / relative).splitlines() if line.strip()]


manifest_text = harness.read_text(PACKAGES / "x509" / "burdin.toml")
check(re.search(r'^name = "x509"$', manifest_text, re.M) is not None, "packages/x509 does not declare `name = \"x509\"`")
check(re.search(r'^version = "\d+\.\d+\.\d+"$', manifest_text, re.M) is not None, "packages/x509 has no version")
check((PACKAGES / "x509" / "src" / "x509.bd").is_file(), "packages/x509 has no src/x509.bd")
readme = PACKAGES / "x509" / "README.md"
readme_text = harness.read_text(readme) if readme.is_file() else ""
check("use x509" in readme_text, "packages/x509/README.md is missing or does not show `use x509`")
check(
    "experiment" in readme_text.lower() and "constant time" in readme_text.lower(),
    "packages/x509/README.md does not say that the package is an experiment and not constant time",
)

# Every fixture on disk is accounted for: each .kat file is known here, and each file under the fixture folders is
# named by some line, so a new one cannot be forgotten.
on_disk = {path.name for path in FIXTURES.glob("*.kat")}
check(on_disk == set(KNOWN_ANSWERS), f"tests/x509 fixtures and this script disagree: only on disk {sorted(on_disk - set(KNOWN_ANSWERS))}, only here {sorted(set(KNOWN_ANSWERS) - on_disk)}")
named = set()
for relative in KNOWN_ANSWERS:
    for line in kat_lines(relative):
        named.update(field for field in line.split("|")[1:] if field)
for folder in ("keys", "certs", "crl", "csr", "p12"):
    for path in sorted((FIXTURES / folder).iterdir()):
        stem = path.name.rsplit(".", 1)[0]
        check(path.name in named or stem in named, f"tests/x509/{folder}/{path.name} is not used by any fixture line")

with harness.temporary_dir("burdin-x509-") as work:
    env = dict(os.environ)
    env["BURDIN_HOME"] = str(work / "home")
    official = work / "packages"
    shutil.copytree(PACKAGES, official, ignore=shutil.ignore_patterns("target", "burdin.lock"))
    env["BURDIN_PACKAGES"] = str(official)

    def run_in(directory, *arguments):
        return harness.run([burdin, *arguments], cwd=directory, env=env)

    def out(result):
        return harness.text(harness.normalize(result.stdout))

    def err(result):
        return harness.text(harness.normalize(result.stderr))

    app = work / "app"
    write(app / "burdin.toml", MANIFEST)
    write(app / "src" / "main.bd", harness.read_text(RUNNER / "src" / "main.bd"))
    built = run_in(app, "build", ".")
    check(built.returncode == 0, f"the x509 package or its runner did not build: {err(built)[:600]}")
    binary = harness.executable_in(app, "x509kat")
    check(binary.is_file(), "`burdin build .` did not produce the runner")

    if binary.is_file():
        total = 0
        for relative, (mode, _, minimum) in sorted(KNOWN_ANSWERS.items()):
            lines = kat_lines(relative)
            check(len(lines) >= minimum, f"tests/x509/{relative} has too few cases ({len(lines)}, want at least {minimum})")
            result = harness.run([binary, mode, (FIXTURES / relative).as_posix()], cwd=app, env=env)
            check(result.returncode == 0, f"{relative} ended with status {result.returncode}: {err(result)[:300]}")
            report = out(result).strip().splitlines()
            check(bool(report) and re.fullmatch(r"cases=\d+ failures=0", report[-1]) is not None, f"{relative}: {[l for l in report if 'FAIL' in l][:3] or report[-1:]}")
            passed = {line.split(": ")[0] for line in report if line.endswith(": ok")}
            for line in lines:
                name = line.split("|")[0]
                check(name in passed, f"{relative}: case `{name}` did not pass")
            total += len(lines)
        check(total >= 150, f"only {total} fixture cases in all")

        # The runner must notice a wrong expectation: a decoded value, a path verdict, and a key description.
        for relative, old, new in (
            ("der.kat", "|0101ff|ok:true", "|0101ff|ok:false"),
            ("verify.kat", "|ok:3", "|ok:2"),
            ("keys.kat", "|RSA 2048|", "|RSA 4096|"),
        ):
            mode, folder, _ = KNOWN_ANSWERS[relative]
            line = next(l for l in kat_lines(relative) if old in l)
            wrong = work / "wrong" / relative
            if folder is not None:
                target = wrong.parent / folder
                if not target.exists():
                    shutil.copytree(FIXTURES / folder, target)
            write(wrong, line.replace(old, new, 1) + "\n")
            broken = harness.run([binary, mode, wrong.as_posix()], cwd=app, env=env)
            check("FAIL" in out(broken) and "failures=0" not in out(broken), f"the runner did not report a wrong {relative} line")

        # What the package makes, read back by OpenSSL.
        generated = work / "generated"
        generated.mkdir()
        made = harness.run([binary, "generate", generated.as_posix(), (FIXTURES / "keys" / "rsa2048.pem").as_posix()], cwd=app, env=env)
        check(made.returncode == 0, f"`x509kat generate` failed: {err(made)[:400]}")
        check("generated: chain true revoked Revoked" in out(made), f"the package did not accept its own chain or see its own CRL: {out(made)[:300]}")
        if shutil.which("openssl") is None:
            print("openssl command-line tool not found: skipping the check of generated objects against OpenSSL")
        else:

            def openssl(*arguments):
                return harness.run(["openssl", *arguments], cwd=generated, env=env)

            chain = ["-attime", VERIFY_TIME, "-CAfile", "root.pem", "-untrusted", "inter.pem"]
            accepted = openssl("verify", *chain, "-purpose", "sslserver", "-verify_hostname", "generated.example.test", "-verify_ip", "192.0.2.77", "leaf.pem")
            check(accepted.returncode == 0, f"OpenSSL rejected the generated chain: {out(accepted)}{err(accepted)}")
            revoked = openssl("verify", *chain, "-crl_check", "-CRLfile", "crl.pem", "leaf.pem")
            check(revoked.returncode != 0 and "certificate revoked" in out(revoked) + err(revoked), f"OpenSSL did not see the leaf revoked by the generated CRL: {out(revoked)}{err(revoked)}")
            for name, when in (("rsa_root.pem", ["-attime", VERIFY_TIME]), ("pss.pem", ["-attime", VERIFY_TIME]), ("self_signed.pem", [])):
                # the self-signed certificate is valid for 30 days from now
                result = openssl("verify", *when, "-CAfile", name, name)
                check(result.returncode == 0, f"OpenSSL rejected the generated {name}: {out(result)}{err(result)}")
            local = openssl("x509", "-in", "self_signed.pem", "-noout", "-checkhost", "localhost", "-checkip", "::1")
            check("does match certificate" in out(local) and "NOT" not in out(local), f"OpenSSL did not match the self-signed certificate's names: {out(local)}")
            csr = openssl("req", "-in", "csr.pem", "-verify", "-noout")
            check(csr.returncode == 0, f"OpenSSL rejected the generated CSR: {err(csr)}")
            for name, extra in (
                ("leaf.key", []),
                ("leaf_encrypted.key", ["-passin", "pass:generated"]),
                ("ed25519.key", []),
                ("p384.key", []),
                ("p384_sec1.key", []),
                ("rsa_generated.key", []),
            ):
                key = openssl("pkey", "-in", name, *extra, "-check", "-noout")
                check(key.returncode == 0, f"OpenSSL rejected the generated {name}: {err(key)}")
            wrong_password = openssl("pkey", "-in", "leaf_encrypted.key", "-passin", "pass:other", "-noout")
            check(wrong_password.returncode != 0, "OpenSSL opened the generated encrypted key with the wrong password")
            p12_ok = openssl("pkcs12", "-in", "bundle.p12", "-info", "-noout", "-passin", "pass:generated")
            check(p12_ok.returncode == 0, f"OpenSSL rejected the generated bundle.p12: {err(p12_ok)}")
            p12_bad = openssl("pkcs12", "-in", "bundle.p12", "-info", "-noout", "-passin", "pass:other")
            check(p12_bad.returncode != 0, "OpenSSL opened the generated bundle.p12 with the wrong password")

    # The lockfile pins the package's files with the official source (PKG15, PKG17).
    lock = harness.read_text(app / "burdin.lock")
    check(re.search(r'name = "x509"\nversion = "[^"]+"\nsource = "official"', lock) is not None, "burdin.lock does not record x509's official source")
    check(f'checksum = "{tree_checksum(official / "x509")}"' in lock, "burdin.lock does not pin the x509 package's files")
    locked = run_in(app, "build", ".", "--locked")
    check(locked.returncode == 0, f"`--locked` rejected the fresh lockfile: {err(locked)[:300]}")

print(f"Checked the x509 package ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")
