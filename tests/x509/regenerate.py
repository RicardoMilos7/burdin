#!/usr/bin/env python3
"""Regenerates the fixtures under tests/x509/ (stage 3, issue #559; spec/x509.md).

Not part of CI: the fixtures are committed, and keys and ECDSA signatures are random, so a second run writes
different bytes. It exists so every fixture has a stated origin. It needs the `openssl` command line, OpenSSL 3.4 or
later (for `x509 -not_before`/`-not_after`); OPENSSL selects the binary.

Every fixture is made by OpenSSL. The expected values in the `.kat` files come from what this script asked OpenSSL
to make, and each one is checked against OpenSSL's own reading of the file before anything is written: the subject
and dates of a certificate, the public key of a key file, the verdict of `openssl verify` for every path case (mapped
to this package's error names), and the MAC of every PKCS#12 file. A fixture line is `name|field|...`; `-` is empty,
lists are joined with `;`.

Run it from the repository root: python3 tests/x509/regenerate.py
"""

import calendar
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
OPENSSL = os.environ.get("OPENSSL", "openssl")
MESSAGE = b"burdin x509 fixture message\n"
PASSWORD = "burdin-fixture"

# The verification time of every path case: 2030-01-01T00:00:00Z.
VERIFY_TIME = calendar.timegm((2030, 1, 1, 0, 0, 0))
DEFAULT_VALIDITY = ("20250101000000Z", "21250101000000Z")

work = Path(tempfile.mkdtemp(prefix="x509-fixtures-"))


def run(*args, input=None, check=True) -> subprocess.CompletedProcess:
    result = subprocess.run([OPENSSL, *[str(a) for a in args]], input=input, capture_output=True, cwd=work)
    if check and result.returncode != 0:
        sys.exit(f"openssl {' '.join(str(a) for a in args)} failed:\n{result.stderr.decode()}")
    return result


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def pem_der(path: Path) -> bytes:
    """The bytes of the first PEM block in a file."""
    import base64

    text = path.read_text()
    body = re.search(r"-----BEGIN [^-]+-----\n(.*?)-----END", text, re.S).group(1)
    return base64.b64decode("".join(l for l in body.splitlines() if ":" not in l))


def iso(stamp: str) -> str:
    """20250101000000Z -> 2025-01-01T00:00:00Z"""
    return f"{stamp[0:4]}-{stamp[4:6]}-{stamp[6:8]}T{stamp[8:10]}:{stamp[10:12]}:{stamp[12:14]}Z"


# ----- keys --------------------------------------------------------------------------------------------------------

keys = {}  # name -> private key path in work


def genkey(name: str, *opts) -> Path:
    path = work / f"{name}.key"
    run("genpkey", *opts, "-out", path)
    keys[name] = path
    return path


genkey("rsa2048", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048")
genkey("rsa3072", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:3072")
genkey("rsa2049", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2049")
genkey("p256", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-pkeyopt", "ec_param_enc:named_curve")
genkey("p384", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-384", "-pkeyopt", "ec_param_enc:named_curve")
genkey("ed25519", "-algorithm", "ED25519")
genkey("x25519", "-algorithm", "X25519")
genkey("p521", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-521")
genkey("rsa512", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:512")
# keys for the certificate hierarchy
for name, opts in (
    ("root_rsa", ("-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048")),
    ("inter_p384", ("-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-384")),
    ("leaf_p256", ("-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256")),
    ("client_ed25519", ("-algorithm", "ED25519",)),
    ("root_ed25519", ("-algorithm", "ED25519",)),
    ("other_p256", ("-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256")),
):
    genkey(name, *opts)


def spki_of(key: Path, public=False) -> bytes:
    args = ["pkey", "-in", key, "-pubout", "-outform", "DER"]
    if public:
        args.insert(1, "-pubin")
    return run(*args).stdout


def describe(key: Path) -> str:
    text = run("pkey", "-in", key, "-noout", "-text").stdout.decode()
    if "ED25519" in text:
        return "Ed25519"
    m = re.search(r"Private-Key: \((\d+) bit", text)
    if "NIST CURVE: P-256" in text:
        return "EC P-256"
    if "NIST CURVE: P-384" in text:
        return "EC P-384"
    return f"RSA {m.group(1)}"


key_rows = []
keydir = ROOT / "keys"


def sign_message(key: Path, alg: str) -> bytes:
    msg = work / "message.txt"
    msg.write_bytes(MESSAGE)
    if alg == "ed25519":
        return run("pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", msg).stdout
    if alg == "rsa-pss-sha256":
        return run("dgst", "-sha256", "-sigopt", "rsa_padding_mode:pss", "-sigopt", "rsa_pss_saltlen:digest", "-sign", key, msg).stdout
    digest = {"rsa-pkcs1-sha256": "-sha256", "rsa-pkcs1-sha384": "-sha384", "rsa-pkcs1-sha512": "-sha512",
              "ecdsa-sha256": "-sha256", "ecdsa-sha384": "-sha384"}[alg]
    return run("dgst", digest, "-sign", key, msg).stdout


def key_fixture(name: str, data: bytes, form: str, password: str, kind: str, spki: bytes, sigalg: str = "-", sig: bytes = b""):
    suffix = ".der" if not data.startswith(b"-----") else ".pem"
    (keydir / f"{name}{suffix}").write_bytes(data)
    key_rows.append(f"{name}|{name}{suffix}|{form}|{password}|{kind}|{sha256(spki) if spki else '-'}|{sigalg}|{sig.hex() if sig else '-'}")


def out(*args) -> bytes:
    return run(*args).stdout


def build_keys():
    keydir.mkdir(exist_ok=True)
    for name, sigalg in (("rsa2048", "rsa-pkcs1-sha256"), ("rsa3072", "rsa-pkcs1-sha384"), ("rsa2049", "rsa-pss-sha256"),
                         ("p256", "ecdsa-sha256"), ("p384", "ecdsa-sha384"), ("ed25519", "ed25519")):
        k = keys[name]
        kind = describe(k)
        spki = spki_of(k)
        sig = sign_message(k, sigalg)
        key_fixture(name, k.read_bytes(), "private", "-", kind, spki, sigalg, sig)
        key_fixture(f"{name}_der", out("pkcs8", "-topk8", "-nocrypt", "-in", k, "-outform", "DER"), "private", "-", kind, spki, sigalg, sig)
        key_fixture(f"{name}_pub", out("pkey", "-in", k, "-pubout"), "public", "-", kind, spki, sigalg, sig)
        key_fixture(f"{name}_pub_der", spki, "public", "-", kind, spki, sigalg, sig)
        if name.startswith("rsa"):
            key_fixture(f"{name}_pkcs1", out("rsa", "-in", k, "-traditional"), "private", "-", kind, spki)
            key_fixture(f"{name}_pub_pkcs1", out("rsa", "-in", k, "-RSAPublicKey_out"), "public", "-", kind, spki)
        if name.startswith("p"):
            key_fixture(f"{name}_sec1", out("ec", "-in", k), "private", "-", kind, spki)
            key_fixture(f"{name}_pub_compressed", out("ec", "-in", k, "-pubout", "-conv_form", "compressed"), "public", "-", kind, spki)
    # `openssl ecparam -genkey` writes an EC PARAMETERS block before the key
    params_key = out("ecparam", "-name", "prime256v1", "-genkey")
    (work / "ecparam.key").write_bytes(params_key)
    key_fixture("p256_with_params", params_key, "private", "-", "EC P-256", spki_of(work / "ecparam.key"))
    # encrypted PKCS#8 (PBES2)
    for name, base, cipher, prf in (
        ("rsa2048_enc_aes256_sha256", "rsa2048", "aes-256-cbc", "hmacWithSHA256"),
        ("p256_enc_aes128_sha1", "p256", "aes-128-cbc", "hmacWithSHA1"),
        ("ed25519_enc_aes192_sha512", "ed25519", "aes-192-cbc", "hmacWithSHA512"),
    ):
        k = keys[base]
        data = out("pkcs8", "-topk8", "-in", k, "-v2", cipher, "-v2prf", prf, "-iter", "2000", "-passout", f"pass:{PASSWORD}")
        key_fixture(name, data, "private", PASSWORD, describe(k), spki_of(k))
    k = keys["p384"]
    legacy = out("pkcs8", "-topk8", "-in", k, "-v1", "PBE-SHA1-3DES", "-passout", f"pass:{PASSWORD}")
    key_fixture("p384_enc_legacy", legacy, "private", PASSWORD, "error:Unsupported", b"")
    wrong = out("pkcs8", "-topk8", "-in", keys["p256"], "-v2", "aes-256-cbc", "-iter", "2000", "-passout", "pass:other")
    key_fixture("p256_enc_wrong_password", wrong, "private", PASSWORD, "error:BadPassword", b"")
    # what the package refuses
    key_fixture("x25519", keys["x25519"].read_bytes(), "private", "-", "error:Unsupported", b"")
    key_fixture("p521", keys["p521"].read_bytes(), "private", "-", "error:Unsupported", b"")
    key_fixture("p521_pub", out("pkey", "-in", keys["p521"], "-pubout"), "public", "-", "error:Unsupported", b"")
    key_fixture("rsa512", keys["rsa512"].read_bytes(), "private", "-", "error:InvalidKey", b"")


# ----- certificates ------------------------------------------------------------------------------------------------

certdir = ROOT / "certs"
certs = {}  # name -> (pem path in work, key name)
cert_rows = []

EKU_NAMES = {"serverAuth": "1.3.6.1.5.5.7.3.1", "clientAuth": "1.3.6.1.5.5.7.3.2", "codeSigning": "1.3.6.1.5.5.7.3.3"}
KU_NAMES = {"digitalSignature": "digitalSignature", "keyEncipherment": "keyEncipherment", "keyCertSign": "keyCertSign",
            "cRLSign": "cRLSign", "keyAgreement": "keyAgreement"}


def make_cert(name, key, subject, issuer=None, *, serial, ext=(), validity=DEFAULT_VALIDITY, sig=(),
              sans=(), bc="-", ku=(), eku=(), version=3, subject_text=None):
    """Makes a certificate with OpenSSL and records what it should contain."""
    csr = work / f"{name}.csr"
    run("req", "-new", "-key", keys[key], "-subj", subject, "-out", csr)
    if version == 1:
        # `req -x509v1` with a configuration that adds no extensions is the one way OpenSSL 3 still writes a v1
        conf = work / "v1.cnf"
        conf.write_text("[req]\ndistinguished_name=dn\n[dn]\n")
        args = ["req", "-config", conf, "-new", "-x509", "-x509v1", "-key", keys[key], "-subj", subject, "-set_serial", serial,
                "-not_before", validity[0], "-not_after", validity[1], "-out", work / f"{name}.pem"]
        issuer = None
        ext = ()
    else:
        args = ["x509", "-req", "-in", csr, "-set_serial", serial, "-not_before", validity[0], "-not_after", validity[1], "-out", work / f"{name}.pem"]
        if issuer is None:
            args += ["-key", keys[key]]
        else:
            args += ["-CA", certs[issuer][0], "-CAkey", keys[certs[issuer][1]]]
    if ext:
        extfile = work / f"{name}.ext"
        extfile.write_text("[sec]\n" + "\n".join(ext) + "\n")
        args += ["-extfile", extfile, "-extensions", "sec"]
    args += list(sig)
    run(*args)
    pem = work / f"{name}.pem"
    certs[name] = (pem, key)
    shutil.copy(pem, certdir / f"{name}.pem")
    der = pem_der(pem)
    text = run("x509", "-in", pem, "-noout", "-text", "-nameopt", "RFC2253").stdout.decode()
    # what OpenSSL reads back must be what was asked for
    want_subject = subject_text or ",".join(reversed(subject.strip("/").split("/")))
    issuer_text = want_subject if issuer is None else cert_subject[issuer]
    assert f"Subject: {want_subject}\n" in text, (name, want_subject, text)
    assert f"Issuer: {issuer_text}\n" in text, (name, issuer_text)
    assert f"Version: {version} " in text, (name, text)
    cert_subject[name] = want_subject
    ski = re.search(r"Subject Key Identifier: *\n *([0-9A-F:]+)", text)
    aki = re.search(r"Authority Key Identifier: *\n *(?:keyid:)?([0-9A-F:]+)", text)
    sig_name = signature_name(text)
    cert_rows.append("|".join([
        name, f"{name}.pem", str(version), serial.lower().removeprefix("0x"), want_subject, issuer_text,
        iso(validity[0]), iso(validity[1]), sig_name, describe(keys[key]),
        ";".join(sans) or "-", bc, ";".join(ku) or "-", ";".join(EKU_NAMES[e] for e in eku) or "-",
        ski.group(1).replace(":", "").lower() if ski else "-",
        aki.group(1).replace(":", "").lower() if aki else "-",
        sha256(der),
    ]))


cert_subject = {}


def signature_name(text: str) -> str:
    """OpenSSL's name of a certificate's signature algorithm, in this package's spelling."""
    alg = re.search(r"Signature Algorithm: (\S+)", text).group(1)
    if alg == "ED25519":
        return "Ed25519"
    if alg == "rsassaPss":
        hash_name = re.search(r"Hash Algorithm: sha(\d+)", text).group(1)
        salt = int(re.search(r"Salt Length: 0x([0-9A-Fa-f]+)", text).group(1), 16)
        return f"rsassa-pss(SHA-{hash_name}, salt {salt})"
    return alg

CA_EXT = ("basicConstraints=critical,CA:TRUE", "keyUsage=critical,keyCertSign,cRLSign", "subjectKeyIdentifier=hash")
ISSUED = ("subjectKeyIdentifier=hash", "authorityKeyIdentifier=keyid:always")
PSS = ("-sigopt", "rsa_padding_mode:pss", "-sigopt", "rsa_pss_saltlen:digest")


def build_certs():
    certdir.mkdir(exist_ok=True)
    make_cert("root", "root_rsa", "/O=Burdin Fixtures/CN=Burdin Root CA", serial="0x1001", ext=CA_EXT, bc="ca", ku=("keyCertSign", "cRLSign"))
    make_cert("inter", "inter_p384", "/O=Burdin Fixtures/CN=Burdin Intermediate CA", "root", serial="0x2001",
              ext=("basicConstraints=critical,CA:TRUE,pathlen:0", "keyUsage=critical,keyCertSign,cRLSign",
                   "nameConstraints=critical,permitted;DNS:example.test,permitted;IP:192.0.2.0/255.255.255.0,permitted;IP:2001:db8::/ffff:ffff::") + ISSUED, bc="ca:0", ku=("keyCertSign", "cRLSign"))
    make_cert("leaf", "leaf_p256", "/CN=www.example.test", "inter", serial="0x3001",
              ext=("basicConstraints=critical,CA:FALSE", "keyUsage=critical,digitalSignature", "extendedKeyUsage=serverAuth",
                   "subjectAltName=DNS:www.example.test,DNS:*.app.example.test,IP:192.0.2.10,IP:2001:db8::1") + ISSUED, sans=("DNS:www.example.test", "DNS:*.app.example.test", "IP:192.0.2.10", "IP:2001:db8:0:0:0:0:0:1"),
              bc="ee", ku=("digitalSignature",), eku=("serverAuth",))
    make_cert("client", "client_ed25519", "/O=Burdin Fixtures/CN=client", "root", serial="0x3002",
              ext=("keyUsage=critical,digitalSignature", "extendedKeyUsage=clientAuth", "subjectAltName=email:client@example.test") + ISSUED, sans=("email:client@example.test",), ku=("digitalSignature",), eku=("clientAuth",))
    make_cert("root_ed25519", "root_ed25519", "/CN=Burdin Ed25519 Root", serial="0x1002", ext=CA_EXT, bc="ca", ku=("keyCertSign", "cRLSign"))
    make_cert("leaf_under_ed25519", "other_p256", "/CN=ed.example.test", "root_ed25519", serial="0x3003",
              ext=("subjectAltName=DNS:ed.example.test",) + ISSUED, sans=("DNS:ed.example.test",))
    make_cert("pss", "rsa2049", "/CN=pss.example.test", "root", serial="0x3004", ext=("subjectAltName=DNS:pss.example.test",) + ISSUED,
              sig=PSS, sans=("DNS:pss.example.test",))
    make_cert("sha512", "rsa3072", "/CN=sha512.example.test", "root", serial="0x3005", ext=("subjectAltName=DNS:sha512.example.test",) + ISSUED,
              sig=("-sha512",), sans=("DNS:sha512.example.test",))
    make_cert("escaped", "p256", "/O=Example, Inc./CN=escaped.example.test", "root", serial="0x3006", ext=ISSUED, subject_text="CN=escaped.example.test,O=Example\\, Inc.")
    make_cert("v1", "p384", "/CN=Version One", serial="0x0b01", version=1)
    # faults, one per certificate
    make_cert("expired", "other_p256", "/CN=expired.example.test", "inter", serial="0x4001",
              ext=("subjectAltName=DNS:expired.example.test",) + ISSUED, validity=("20200101000000Z", "20210101000000Z"), sans=("DNS:expired.example.test",))
    make_cert("future", "other_p256", "/CN=future.example.test", "inter", serial="0x4002",
              ext=("subjectAltName=DNS:future.example.test",) + ISSUED, validity=("21200101000000Z", "21210101000000Z"), sans=("DNS:future.example.test",))
    make_cert("critical_unknown", "other_p256", "/CN=critical.example.test", "inter", serial="0x4003",
              ext=("subjectAltName=DNS:critical.example.test", "1.3.6.1.4.1.55555.1=critical,DER:0500") + ISSUED, sans=("DNS:critical.example.test",))
    make_cert("outside_constraints", "other_p256", "/CN=www.other.test", "inter", serial="0x4004",
              ext=("subjectAltName=DNS:www.other.test",) + ISSUED, sans=("DNS:www.other.test",))
    make_cert("revoked", "other_p256", "/CN=revoked.example.test", "inter", serial="0x4005",
              ext=("subjectAltName=DNS:revoked.example.test",) + ISSUED, sans=("DNS:revoked.example.test",))
    # a CA certificate below the path-length-0 intermediate, and a leaf below it
    make_cert("too_deep_ca", "p384", "/O=Burdin Fixtures/CN=Too Deep CA", "inter", serial="0x4006", ext=CA_EXT[:2] + ISSUED, bc="ca", ku=("keyCertSign", "cRLSign"))
    make_cert("too_deep_leaf", "other_p256", "/CN=deep.example.test", "too_deep_ca", serial="0x4007",
              ext=("subjectAltName=DNS:deep.example.test",) + ISSUED, sans=("DNS:deep.example.test",))
    # an issuer that is not a CA, and a leaf it signed
    make_cert("not_ca", "p256", "/CN=Not A CA", "root", serial="0x4008", ext=("basicConstraints=critical,CA:FALSE",) + ISSUED, bc="ee")
    make_cert("under_not_ca", "other_p256", "/CN=under.example.test", "not_ca", serial="0x4009",
              ext=("subjectAltName=DNS:under.example.test",) + ISSUED, sans=("DNS:under.example.test",))
    # a CA whose keyUsage does not allow certificate signing, and a leaf it signed
    make_cert("no_certsign_ca", "p256", "/O=Burdin Fixtures/CN=No CertSign CA", "root", serial="0x400a",
              ext=("basicConstraints=critical,CA:TRUE", "keyUsage=critical,digitalSignature") + ISSUED, bc="ca", ku=("digitalSignature",))
    make_cert("under_no_certsign", "other_p256", "/CN=nocertsign.example.test", "no_certsign_ca", serial="0x400b",
              ext=("subjectAltName=DNS:nocertsign.example.test",) + ISSUED, sans=("DNS:nocertsign.example.test",))
    # an intermediate re-issued with the same name and key: one copy expired, one valid
    make_cert("inter_expired_copy", "inter_p384", "/O=Burdin Fixtures/CN=Burdin Intermediate CA", "root", serial="0x2002",
              ext=("basicConstraints=critical,CA:TRUE,pathlen:0", "keyUsage=critical,keyCertSign,cRLSign",
                   "nameConstraints=critical,permitted;DNS:example.test,permitted;IP:192.0.2.0/255.255.255.0,permitted;IP:2001:db8::/ffff:ffff::") + ISSUED,
              validity=("20200101000000Z", "20210101000000Z"), bc="ca:0", ku=("keyCertSign", "cRLSign"))
    # a root nobody trusts, and a leaf it signed
    make_cert("untrusted_root", "p384", "/CN=Untrusted Root", serial="0x1003", ext=CA_EXT,
              bc="ca", ku=("keyCertSign", "cRLSign"))
    make_cert("under_untrusted", "other_p256", "/CN=untrusted.example.test", "untrusted_root", serial="0x400c",
              ext=("subjectAltName=DNS:untrusted.example.test",) + ISSUED, sans=("DNS:untrusted.example.test",))
    # a leaf with a changed signature byte
    der = bytearray(pem_der(certs["leaf"][0]))
    der[-5] ^= 0x01
    tampered = work / "tampered.der"
    tampered.write_bytes(bytes(der))
    run("x509", "-inform", "DER", "-in", tampered, "-out", work / "tampered.pem")
    shutil.copy(work / "tampered.pem", certdir / "tampered.pem")
    certs["tampered"] = (work / "tampered.pem", "leaf_p256")
    # the intermediate and the root in one PEM file, given as the intermediates of a path case
    (certdir / "chain.pem").write_text((certdir / "inter.pem").read_text() + (certdir / "root.pem").read_text())
    certs["chain"] = (certdir / "chain.pem", None)


# ----- CRLs ----------------------------------------------------------------------------------------------------------

crldir = ROOT / "crl"
crl_rows = []


def make_crl(name, ca, revoke=(), last="20250101000000Z", nxt="21250101000000Z", reason="keyCompromise", number="1000"):
    cadir = work / f"ca-{name}"
    cadir.mkdir()
    (cadir / "index.txt").write_text("")
    (cadir / "crlnumber").write_text(number + "\n")
    md = "default" if "ed25519" in ca else "sha256"
    conf = cadir / "ca.cnf"
    conf.write_text(f"""[ca]
default_ca = d
[d]
database = {cadir}/index.txt
crlnumber = {cadir}/crlnumber
default_md = {md}
crl_extensions = crlext
[crlext]
authorityKeyIdentifier = keyid:always
""")
    pem, key = certs[ca]
    for r in revoke:
        run("ca", "-config", conf, "-keyfile", keys[key], "-cert", pem, "-revoke", certs[r][0], "-crl_reason", reason)
    path = work / f"{name}.crl"
    run("ca", "-config", conf, "-keyfile", keys[key], "-cert", pem, "-gencrl", "-crl_lastupdate", last, "-crl_nextupdate", nxt, "-out", path)
    shutil.copy(path, crldir / f"{name}.pem")
    text = run("crl", "-in", path, "-noout", "-text", "-nameopt", "RFC2253").stdout.decode()
    assert f"Issuer: {cert_subject[ca]}" in text, text
    serials = []
    for r in revoke:
        serial = run("x509", "-in", certs[r][0], "-noout", "-serial").stdout.decode().strip().split("=")[1].lower()
        serials.append(f"{serial}:1")
    crl_rows.append("|".join([name, f"{name}.pem", cert_subject[ca], iso(last), iso(nxt), f"{int(number, 16):x}", ";".join(serials) or "-", f"{ca}.pem"]))
    return path


def build_crls():
    crldir.mkdir(exist_ok=True)
    make_crl("inter_revokes", "inter", revoke=("revoked",))
    make_crl("root_empty", "root", number="0a")
    make_crl("inter_expired", "inter", last="20250101000000Z", nxt="20250201000000Z", number="1001")
    make_crl("ed25519_root", "root_ed25519", revoke=("leaf_under_ed25519",), number="07")


# ----- CSRs ----------------------------------------------------------------------------------------------------------

csrdir = ROOT / "csr"
csr_rows = []


def build_csrs():
    csrdir.mkdir(exist_ok=True)
    for name, key, subject, sans in (
        ("rsa", "rsa2048", "/C=ES/O=Burdin/CN=rsa.example.test", ("DNS:rsa.example.test", "DNS:www.rsa.example.test")),
        ("p384", "p384", "/CN=p384.example.test", ("DNS:p384.example.test", "IP:198.51.100.7")),
        ("ed25519", "ed25519", "/CN=ed25519.example.test", ()),
    ):
        path = csrdir / f"{name}.pem"
        args = ["req", "-new", "-key", keys[key], "-subj", subject, "-out", path]
        if sans:
            args += ["-addext", "subjectAltName=" + ",".join(sans)]
        run(*args)
        run("req", "-in", path, "-verify", "-noout")
        subject_text = ",".join(reversed(subject.strip("/").split("/")))
        csr_rows.append("|".join([name, f"{name}.pem", subject_text, describe(keys[key]), ";".join(sans) or "-", "ok"]))
    der = bytearray(pem_der(csrdir / "p384.pem"))
    der[-3] ^= 0x01
    (work / "bad.der").write_bytes(bytes(der))
    run("req", "-inform", "DER", "-in", work / "bad.der", "-out", csrdir / "tampered.pem")
    assert run("req", "-in", csrdir / "tampered.pem", "-verify", "-noout", check=False).returncode != 0
    csr_rows.append("|".join(["tampered", "tampered.pem", "CN=p384.example.test", "EC P-384", "DNS:p384.example.test;IP:198.51.100.7", "error:BadSignature"]))


# ----- PKCS#12 -------------------------------------------------------------------------------------------------------

p12dir = ROOT / "p12"
p12_rows = []


def make_p12(name, key, cert, chain, password, *opts, expect=None):
    path = p12dir / f"{name}.p12"
    args = ["pkcs12", "-export", "-inkey", keys[key], "-in", certs[cert][0], "-passout", f"pass:{password}", "-out", path, *opts]
    if chain:
        bundle = work / f"{name}-chain.pem"
        bundle.write_text("".join(certs[c][0].read_text() for c in chain))
        args += ["-certfile", bundle]
    run(*args)
    if expect is None:
        # OpenSSL must read it back with the password
        run("pkcs12", "-in", path, "-passin", f"pass:{password}", "-noout")
        spki = sha256(spki_of(keys[key]))
        p12_rows.append(f"{name}|{name}.p12|{password}|{spki}|{sha256(pem_der(certs[cert][0]))}|{len(chain)}")
    else:
        p12_rows.append(f"{name}|{name}.p12|{password}|{expect}")


def build_p12():
    p12dir.mkdir(exist_ok=True)
    make_p12("default", "leaf_p256", "leaf", ("inter", "root"), PASSWORD)
    make_p12("aes128_sha1mac", "client_ed25519", "client", ("root",), PASSWORD, "-keypbe", "AES-128-CBC", "-certpbe", "AES-128-CBC", "-macalg", "sha1")
    make_p12("sha512mac", "rsa2049", "pss", (), PASSWORD, "-macalg", "sha512")
    make_p12("unencrypted", "leaf_p256", "leaf", ("inter",), PASSWORD, "-keypbe", "NONE", "-certpbe", "NONE")
    make_p12("nomac", "client_ed25519", "client", (), PASSWORD, "-keypbe", "NONE", "-certpbe", "NONE", "-nomac")
    make_p12("empty_password", "leaf_p256", "leaf", (), "")
    make_p12("legacy_3des", "leaf_p256", "leaf", (), PASSWORD, "-keypbe", "PBE-SHA1-3DES", "-certpbe", "PBE-SHA1-3DES", "-macalg", "sha1", expect="error:Unsupported")
    make_p12("wrong_password", "leaf_p256", "leaf", (), "not-the-password", expect="error:BadPassword")
    # wrong_password is read with PASSWORD by the runner
    p12_rows[-1] = p12_rows[-1].replace("|not-the-password|", f"|{PASSWORD}|")


# ----- path validation ---------------------------------------------------------------------------------------------

verify_rows = []

# OpenSSL's verify messages, by this package's error names
OPENSSL_ERRORS = {
    "certificate has expired": "Expired",
    "certificate is not yet valid": "NotYetValid",
    "unable to get local issuer certificate": "UnknownIssuer",
    "unable to get issuer certificate": "UnknownIssuer",
    "self-signed certificate in certificate chain": "UnknownIssuer",
    "invalid CA certificate": "NotCa",
    "key usage does not include certificate signing": "KeyUsage",
    "path length constraint exceeded": "PathLength",
    "unsupported certificate purpose": "Purpose",
    "unsuitable certificate purpose": "Purpose",
    "unhandled critical extension": "CriticalExtension",
    "permitted subtree violation": "NameConstraints",
    "excluded subtree violation": "NameConstraints",
    "certificate revoked": "Revoked",
    "certificate signature failure": "BadSignature",
    "hostname mismatch": "Hostname",
    "IP address mismatch": "Hostname",
    "CRL has expired": "CrlInvalid",
}


def verify_case(name, leaf, intermediates=(), roots=("root",), crls=(), host="-", purpose="-", expect="ok", openssl_note=None):
    args = ["verify", "-attime", VERIFY_TIME]
    roots_file = work / f"{name}-roots.pem"
    roots_file.write_text("".join(certs[r][0].read_text() for r in roots))
    args += ["-CAfile", roots_file]
    if intermediates:
        ints = work / f"{name}-ints.pem"
        ints.write_text("".join(certs[i][0].read_text() for i in intermediates))
        args += ["-untrusted", ints]
    if crls:
        crl_file = work / f"{name}-crls.pem"
        crl_file.write_text("".join((crldir / f"{c}.pem").read_text() for c in crls))
        args += ["-crl_check", "-CRLfile", crl_file]
    if host != "-":
        is_ip = re.match(r"^[0-9.]+$", host) is not None or ":" in host
        args += ["-verify_ip" if is_ip else "-verify_hostname", host]
    if purpose == "serverAuth":
        args += ["-purpose", "sslserver"]
    elif purpose == "clientAuth":
        args += ["-purpose", "sslclient"]
    args.append(certs[leaf][0])
    result = run(*args, check=False)
    output = (result.stdout + result.stderr).decode()
    # OpenSSL may report more than one error for a path; the expected one must be among them.
    if result.returncode == 0:
        got = {"ok"}
    else:
        got = {label for message, label in OPENSSL_ERRORS.items() if message in output} or {"?"}
    want = "ok" if expect.startswith("ok") else expect
    if openssl_note is None:
        assert want in got, f"{name}: OpenSSL says {got} ({output.strip()}), the fixture expects {want}"
    else:
        print(f"{name}: OpenSSL says {got}, the fixture expects {want} ({openssl_note})")
    verify_rows.append("|".join([
        name, leaf, ";".join(intermediates) or "-", ";".join(roots), ";".join(crls) or "-", str(VERIFY_TIME), host,
        EKU_NAMES.get(purpose, "-"), expect,
    ]))


def build_verify():
    verify_case("leaf_ok", "leaf", ("inter",), host="www.example.test", purpose="serverAuth", expect="ok:3")
    verify_case("leaf_wildcard", "leaf", ("inter",), host="api.app.example.test", expect="ok:3")
    verify_case("leaf_ipv4", "leaf", ("inter",), host="192.0.2.10", expect="ok:3")
    verify_case("leaf_ipv6", "leaf", ("inter",), host="2001:db8::1", expect="ok:3")
    verify_case("leaf_extra_intermediates", "leaf", ("not_ca", "inter_expired_copy", "inter", "client"), expect="ok:3")
    verify_case("leaf_bundle", "leaf", ("chain",), expect="ok:3")
    verify_case("leaf_wrong_host", "leaf", ("inter",), host="mail.example.test", expect="Hostname")
    verify_case("wildcard_two_labels", "leaf", ("inter",), host="a.b.app.example.test", expect="Hostname")
    verify_case("leaf_wrong_purpose", "leaf", ("inter",), purpose="clientAuth", expect="Purpose")
    verify_case("client_ok", "client", (), purpose="clientAuth", expect="ok:2")
    verify_case("client_as_server", "client", (), purpose="serverAuth", expect="Purpose")
    verify_case("missing_intermediate", "leaf", (), expect="UnknownIssuer")
    verify_case("untrusted_root", "under_untrusted", ("untrusted_root",), expect="UnknownIssuer")
    verify_case("ed25519_root", "leaf_under_ed25519", (), roots=("root_ed25519",), expect="ok:2")
    verify_case("pss_signature", "pss", (), expect="ok:2")
    verify_case("sha512_signature", "sha512", (), expect="ok:2")
    verify_case("expired", "expired", ("inter",), expect="Expired")
    verify_case("not_yet_valid", "future", ("inter",), expect="NotYetValid")
    verify_case("critical_extension", "critical_unknown", ("inter",), expect="CriticalExtension")
    verify_case("name_constraints", "outside_constraints", ("inter",), expect="NameConstraints")
    verify_case("path_length", "too_deep_leaf", ("too_deep_ca", "inter"), expect="PathLength")
    verify_case("issuer_not_ca", "under_not_ca", ("not_ca",), expect="NotCa")
    verify_case("issuer_without_certsign", "under_no_certsign", ("no_certsign_ca",), expect="KeyUsage")
    verify_case("bad_signature", "tampered", ("inter",), expect="BadSignature")
    verify_case("revoked", "revoked", ("inter",), crls=("inter_revokes", "root_empty"), expect="Revoked")
    verify_case("not_revoked", "leaf", ("inter",), crls=("inter_revokes", "root_empty"), expect="ok:3")
    verify_case("crl_expired", "leaf", ("inter",), crls=("inter_expired", "root_empty"), expect="CrlInvalid")
    verify_case("only_expired_copy", "leaf", ("inter_expired_copy",), expect="Expired")
    verify_case("self_signed_trusted", "root_ed25519", (), roots=("root_ed25519",), expect="ok:1")
    verify_case("v1_root_trusted", "v1", (), roots=("v1",), expect="ok:1")


# ----- DER strictness ----------------------------------------------------------------------------------------------

# name|kind|hex|expected: `ok:<value>` or `error:<text the message contains>`
DER_CASES = [
    "bool_true|bool|0101ff|ok:true",
    "bool_false|bool|010100|ok:false",
    "bool_not_der|bool|010101|error:BOOLEAN must be 0x00 or 0xff",
    "int_zero|integer|020100|ok:0",
    "int_minus_one|integer|0201ff|ok:-1",
    "int_128|integer|02020080|ok:128",
    "int_not_minimal|integer|02020001|error:INTEGER is not minimal",
    "int_negative_not_minimal|integer|0202ff80|error:INTEGER is not minimal",
    "int_empty|integer|0200|error:INTEGER has no content",
    "oid_rsa|oid|06092a864886f70d010101|ok:1.2.840.113549.1.1.1",
    "oid_large_arc|oid|0603883703|ok:2.999.3",
    "oid_padded_arc|oid|0604 2a80 8648|error:leading zero byte",
    "oid_truncated|oid|06022a86|error:ends inside an arc",
    "utc_time|time|170d3235303130313030303030305a|ok:2025-01-01T00:00:00Z",
    "utc_time_1950|time|170d3530303130313030303030305a|ok:1950-01-01T00:00:00Z",
    "generalized_time|time|180f32313235303130313030303030305a|ok:2125-01-01T00:00:00Z",
    "time_without_seconds|time|170b323530313031303030305a|error:time is not in the form",
    "time_with_offset|time|17113235303130313030303030302b30313030|error:time is not in the form",
    "time_bad_month|time|170d3235313330313030303030305a|error:time is out of range",
    "time_feb_29_2023|time|170d3233303232393030303030305a|error:time is out of range",
    "time_feb_29_2024|time|170d3234303232393030303030305a|ok:2024-02-29T00:00:00Z",
    "bits_ok|bits|03020780|ok:1/7",
    "bits_unused_set|bits|03020781|error:unused bits that are not zero",
    "bits_unused_too_many|bits|03020800|error:bad unused-bits count",
    "bits_empty_with_unused|bits|030101|error:bad unused-bits count",
    "printable|string|13024142|ok:AB",
    "printable_bad_char|string|13012a|error:is not allowed",
    "utf8|string|0c03e282ac|ok:€",
    "utf8_bad|string|0c02c328|error:not UTF-8",
    "bmp|string|1e0400410042|ok:AB",
    "ia5_high_bit|string|160180|error:is not allowed",
    "seq_roundtrip|tree|3009020101300404020000|ok:roundtrip",
    "long_length|tree|048180" + "00" * 128 + "|ok:roundtrip",
    "indefinite_length|tree|30800201010000|error:indefinite length is not DER",
    "length_not_minimal|tree|04810100|error:length is not minimal",
    "length_leading_zero|tree|0482000100|error:length is not minimal",
    "length_past_end|tree|040500|error:runs past the end",
    "trailing_data|bool|0101ff 0500|error:unexpected data after the last element",
    "zero_tag_without_length|tree|050000|error:element has no length",
    "high_tag|tree|1f2200|error:tag numbers above 30",
    "truncated_header|tree|30|error:element has no length",
    "five_byte_length|tree|0485010000000000|error:length is too long",
]


def main():
    for d in ("keys", "certs", "crl", "csr", "p12"):
        shutil.rmtree(ROOT / d, ignore_errors=True)
    build_keys()
    build_certs()
    build_crls()
    build_csrs()
    build_p12()
    build_verify()
    (ROOT / "keys.kat").write_text("\n".join(key_rows) + "\n")
    (ROOT / "certs.kat").write_text("\n".join(cert_rows) + "\n")
    (ROOT / "crl.kat").write_text("\n".join(crl_rows) + "\n")
    (ROOT / "csr.kat").write_text("\n".join(csr_rows) + "\n")
    (ROOT / "p12.kat").write_text("\n".join(p12_rows) + "\n")
    (ROOT / "verify.kat").write_text("\n".join(verify_rows) + "\n")
    der_rows = []
    for case in DER_CASES:
        parts = case.split("|")
        parts[2] = parts[2].replace(" ", "")
        der_rows.append("|".join(parts))
    (ROOT / "der.kat").write_text("\n".join(der_rows) + "\n")
    shutil.rmtree(work)
    print(f"wrote {len(key_rows)} keys, {len(cert_rows)} certificates, {len(crl_rows)} CRLs, {len(csr_rows)} CSRs, "
          f"{len(p12_rows)} PKCS#12 files, {len(verify_rows)} path cases, {len(DER_CASES)} DER cases")


if __name__ == "__main__":
    main()
