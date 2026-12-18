#!/usr/bin/env python3
"""Prepare, assemble and verify Radish v1 release manifests offline.

No private keys are accepted. An independent signer signs the exact payload
from prepare; assemble and verify use a caller-pinned Ed25519 public key and
an existing local OpenSSL 3 executable. Artifacts are only read and hashed.
"""
import argparse
import base64
import binascii
from contextlib import contextmanager
import hashlib
from hmac import compare_digest
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile

import stage

SCHEMA = "radish.update.v1"
MAX_MANIFEST = 8 * 1024
MAX_ARTIFACT = 4 * 1024**3
BLOCK_SIZE = 1024 * 1024
# RFC 8410 Ed25519 SPKI: OID 1.3.101.112, no parameters, 32-byte BIT STRING.
ED25519_SPKI = bytes.fromhex("302a300506032b6570032100")
SIGNATURE_BYTES = 64
APP_ID = r"[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*(?:\.[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*)+"
VERSION_PART = r"(?:0|[1-9][0-9]{0,8})"
VERSION = rf"{VERSION_PART}(?:\.{VERSION_PART}){{0,2}}"
CHANNEL = r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*"
ARTIFACT = r"[A-Za-z0-9][A-Za-z0-9._-]{0,254}"
SUFFIXES = {"windows": (".zip",), "macos": (".tar.gz",), "linux": (".tar.gz", ".deb")}
PAYLOAD_FIELDS = {"app_id", "artifact", "channel", "schema", "sha256", "size", "target", "version"}
require = stage.require


def _local(path):
    path = Path(path)
    require(not os.fspath(path).replace("\\", "/").startswith("//"),
            "choose a local filesystem path, not a network or device path")
    return path


def _regular(info):
    return (stat.S_ISREG(info.st_mode)
            and not (getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT))


def _stamp(info):
    return info.st_mtime_ns, info.st_ctime_ns, info.st_size


@contextmanager
def _read_local(path, label):
    path = _local(path)
    before = path.lstat()
    require(_regular(before), f"{label}: expected a regular local file, not a link")
    # Unix O_NOFOLLOW guards the final component; O_NONBLOCK avoids waiting
    # on a FIFO if a regular entry disappears between lstat and open.
    flags = getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    with open(path, "rb", opener=lambda name, mode: os.open(name, mode | flags)) as stream:
        info = os.fstat(stream.fileno())
        require(_regular(info) and os.path.samestat(before, info), f"{label}: file changed before opening")
        yield stream, info
        after = os.fstat(stream.fileno())
        end = path.lstat()
        require(_regular(end) and os.path.samestat(info, end)
                and _stamp(after) == _stamp(info) and _stamp(end) == _stamp(info),
                f"{label}: file changed while reading")


def _bounded(path, limit, label):
    with _read_local(path, label) as (stream, info):
        require(0 < info.st_size <= limit, f"{label}: file is empty or exceeds its size limit")
        data = stream.read(info.st_size + 1)
        require(len(data) == info.st_size, f"{label}: size changed while reading")
    return data


def _artifact_name(name, target):
    require(isinstance(name, str) and re.fullmatch(ARTIFACT, name), "unsafe artifact filename")
    stage.portable(name)
    system, _, _ = target.partition("-")
    require(name.endswith(SUFFIXES[system]), "artifact extension does not match this target")


def _artifact_digest(path, size=None):
    with _read_local(path, "artifact") as (stream, info):
        remaining = info.st_size
        require(0 < remaining <= MAX_ARTIFACT, "artifact must contain 1 byte to 4 GiB")
        require(size is None or remaining == size, "artifact size mismatch")
        digest = hashlib.sha256()
        while remaining:
            block = stream.read(min(remaining, BLOCK_SIZE))
            require(block, "artifact ended before declared size")
            digest.update(block)
            remaining -= len(block)
        require(not stream.read(1), "artifact grew while reading")
    return info.st_size, digest.hexdigest()


def _canonical(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False) + "\n").encode("ascii")


def _unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate manifest field")
        result[key] = value
    return result


def _parse_int(text):
    require(len(text) <= len(str(MAX_ARTIFACT)), "manifest integer exceeds its size limit")
    return int(text)


def _reject_number(_text):
    raise ValueError("manifest numbers must be bounded integers")


def _decode(data):
    require(0 < len(data) <= MAX_MANIFEST and data.isascii(), "expected bounded ASCII manifest JSON")
    try:
        value = json.loads(data, object_pairs_hook=_unique, parse_int=_parse_int,
                           parse_float=_reject_number, parse_constant=_reject_number)
        is_canonical = _canonical(value) == data
    except (json.JSONDecodeError, RecursionError) as exc:
        raise ValueError("invalid manifest JSON") from exc
    require(is_canonical, "manifest JSON is not in its canonical byte form")
    return value


def _identity(app_id, version, channel, target):
    require(isinstance(app_id, str) and len(app_id) <= 128 and re.fullmatch(APP_ID, app_id),
            "invalid app ID; expected a bounded reverse-DNS identifier")
    require(isinstance(version, str) and re.fullmatch(VERSION, version), "invalid numeric release version")
    require(isinstance(channel, str) and len(channel) <= 32 and re.fullmatch(CHANNEL, channel),
            "invalid lowercase release channel")
    require(isinstance(target, str) and target in stage.TARGET_TRIPLES, "unknown desktop release target")
    return {"app_id": app_id, "version": version, "channel": channel, "target": target}


def _payload(data):
    require(isinstance(data, dict) and set(data) == PAYLOAD_FIELDS, "invalid release payload fields")
    require(data["schema"] == SCHEMA, "unsupported release payload schema")
    _identity(data["app_id"], data["version"], data["channel"], data["target"])
    _artifact_name(data["artifact"], data["target"])
    require(type(data["size"]) is int and 0 < data["size"] <= MAX_ARTIFACT, "invalid artifact size")
    require(stage.valid_digest(data["sha256"], "artifact") == data["sha256"], "expected lowercase artifact SHA-256")
    return data


def _b64_decode(raw, label):
    try:
        value = base64.b64decode(raw, validate=True)
    except (binascii.Error, ValueError) as exc:
        raise ValueError(f"{label}: invalid base64") from exc
    require(base64.b64encode(value) == raw, f"{label}: noncanonical base64")
    return value


def _public_der(path):
    data = _bounded(path, 256, "Ed25519 public key")
    if not data.startswith(ED25519_SPKI):
        match = re.fullmatch(br"-----BEGIN PUBLIC KEY-----\r?\n([A-Za-z0-9+/=]{60})\r?\n"
                             br"-----END PUBLIC KEY-----(?:\r?\n)?", data)
        require(match is not None, "expected an Ed25519 SubjectPublicKeyInfo DER or PEM public key")
        data = _b64_decode(match[1], "public key")
    require(len(data) == len(ED25519_SPKI) + 32 and data.startswith(ED25519_SPKI),
            "expected an Ed25519 public key, not another key type or certificate")
    return data


def key_id(path):
    """Fingerprint the canonical public SPKI (same value for PEM and DER)."""
    return hashlib.sha256(_public_der(path)).hexdigest()


def _pinned_key(path, key_sha256):
    der = _public_der(path)
    require(compare_digest(hashlib.sha256(der).hexdigest(), stage.valid_digest(key_sha256, "public key pin")),
            "Ed25519 public key pin mismatch")
    return der


def _openssl_executable(executable):
    path = _local(executable)
    require(path.is_absolute(), "provide the absolute path to a trusted local OpenSSL 3 executable")
    path = _local(path.resolve(strict=True))
    require(path.is_file() and (os.name != "nt" or path.suffix.lower() == ".exe"),
            "expected a trusted local OpenSSL executable")
    return path


def _openssl_env(config):
    # Do not let ambient loader paths or OpenSSL overrides replace the
    # trusted absolute verifier or its built-in default provider. Windows
    # child processes still need the OS installation path.
    env = {key: value for key, value in os.environ.items() if key.upper() in {"SYSTEMROOT", "WINDIR"}}
    env["OPENSSL_CONF"] = os.fspath(config)
    return env


def _verify_signature(data, signature, key, openssl):
    require(len(signature) == SIGNATURE_BYTES, "expected a detached 64-byte Ed25519 signature")
    executable = _openssl_executable(openssl)
    # Ed25519 in OpenSSL requires a regular message with a known length.
    # The subprocess sees only bounded public inputs and a blank config,
    # never a private key, user-provided config, engine or URI.
    with tempfile.TemporaryDirectory(prefix="radish-update-verify-") as scratch:
        work = Path(scratch).resolve()
        message, sigfile, pubfile, config = (work / name for name in ("payload", "signature", "public.der", "openssl.cnf"))
        message.write_bytes(data)
        sigfile.write_bytes(signature)
        pubfile.write_bytes(key)
        config.write_bytes(b"")
        command = [os.fspath(executable), "pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER",
                   "-inkey", os.fspath(pubfile), "-in", os.fspath(message), "-sigfile", os.fspath(sigfile),
                   "-provider", "default"]
        try:
            result = subprocess.run(command, shell=False, cwd=work, env=_openssl_env(config), timeout=15,
                                    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        except subprocess.TimeoutExpired as exc:
            raise ValueError("local OpenSSL verification timed out") from exc
        require(result.returncode == 0, "Ed25519 signature verification failed (check signature and OpenSSL 3)")


def _publish(output, data):
    output = _local(output)
    require(not os.path.lexists(output), "refusing to overwrite manifest output")
    root = output.parent.resolve(strict=True)
    require(root.is_dir(), "manifest output needs an existing directory")
    output = root / output.name
    with tempfile.TemporaryDirectory(prefix=".radish-update-", dir=root) as scratch:
        staged = Path(scratch) / "manifest"
        staged.write_bytes(data)
        try:
            if os.name == "nt":
                staged.rename(output)  # Windows rename refuses an existing destination.
            else:
                os.link(staged, output)  # Atomically no-clobber on POSIX.
        except FileExistsError as exc:
            raise ValueError("refusing to overwrite manifest output") from exc


def prepare(artifact, output, *, app_id, version, channel, target):
    """Hash an explicitly named artifact and write a canonical unsigned payload."""
    identity = _identity(app_id, version, channel, target)
    artifact = _local(artifact)
    _artifact_name(artifact.name, target)
    size, sha256 = _artifact_digest(artifact)
    payload = _payload({**identity, "schema": SCHEMA, "artifact": artifact.name, "size": size, "sha256": sha256})
    _publish(output, _canonical(payload))
    return payload


def _verify_artifact(path, payload):
    path = _local(path)
    require(path.name == payload["artifact"], "artifact filename differs from the signed name")
    _, digest = _artifact_digest(path, payload["size"])
    require(compare_digest(digest, payload["sha256"]), "artifact SHA-256 mismatch")


def assemble(draft, signature, artifact, output, *, public_key, key_sha256, openssl):
    """Verify a detached signature and artifact before publishing an envelope."""
    data = _bounded(draft, MAX_MANIFEST, "unsigned release payload")
    payload = _payload(_decode(data))
    signature = _bounded(signature, SIGNATURE_BYTES, "detached signature")
    key = _pinned_key(public_key, key_sha256)
    _verify_signature(data, signature, key, openssl)
    _verify_artifact(artifact, payload)
    _publish(output, _canonical({"payload": payload, "signature": base64.b64encode(signature).decode("ascii")}))
    return payload


def verify(manifest, artifact, *, app_id, version, channel, target, public_key, key_sha256, openssl):
    """Check an exact, expected local release without downloading or launching it."""
    expected = _identity(app_id, version, channel, target)
    envelope = _decode(_bounded(manifest, MAX_MANIFEST, "signed manifest"))
    require(isinstance(envelope, dict) and set(envelope) == {"payload", "signature"}, "invalid manifest envelope fields")
    payload = _payload(envelope["payload"])
    for field, value in expected.items():
        require(payload[field] == value, f"manifest does not match expected {field}")
    encoded = envelope["signature"]
    require(isinstance(encoded, str) and len(encoded) == 88 and encoded.isascii(), "invalid signature encoding")
    signature = _b64_decode(encoded.encode("ascii"), "signature")
    key = _pinned_key(public_key, key_sha256)
    _verify_signature(_canonical(payload), signature, key, openssl)
    _verify_artifact(artifact, payload)
    return payload


def _identity_args(command):
    command.add_argument("--app-id", required=True, help="expected reverse-DNS app ID")
    command.add_argument("--version", required=True, help="exact numeric version, e.g. 1.2.3")
    command.add_argument("--channel", required=True, help="exact channel, e.g. stable")
    command.add_argument("--target", required=True, choices=stage.TARGET_TRIPLES)


def _key_args(command):
    command.add_argument("--public-key", type=Path, required=True, help="caller-trusted Ed25519 public SPKI")
    command.add_argument("--key-sha256", required=True, help="independently trusted canonical public SPKI SHA-256")
    command.add_argument("--openssl", type=Path, required=True, help="absolute path to a trusted local OpenSSL 3 executable")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest="operation", required=True)
    fingerprint = commands.add_parser("key-id", allow_abbrev=False, help="print the canonical public SPKI SHA-256")
    fingerprint.add_argument("public_key", type=Path)
    draft = commands.add_parser("prepare", allow_abbrev=False, help="hash one local artifact and prepare the exact payload to sign")
    draft.add_argument("artifact", type=Path)
    draft.add_argument("output", type=Path)
    _identity_args(draft)
    envelope = commands.add_parser("assemble", allow_abbrev=False, help="verify a detached signature and publish a new manifest")
    envelope.add_argument("draft", type=Path)
    envelope.add_argument("signature", type=Path)
    envelope.add_argument("artifact", type=Path)
    envelope.add_argument("output", type=Path)
    _key_args(envelope)
    check = commands.add_parser("verify", allow_abbrev=False, help="verify a signed manifest and match a local artifact")
    check.add_argument("manifest", type=Path)
    check.add_argument("artifact", type=Path)
    _identity_args(check)
    _key_args(check)
    args = vars(parser.parse_args())
    operation = args.pop("operation")
    actions = {"prepare": prepare, "assemble": assemble, "verify": verify}
    try:
        if operation == "key-id":
            print(key_id(args["public_key"]))
        else:
            data = actions[operation](**args)
            state = {"prepare": "Unsigned payload prepared", "assemble": "Signed manifest assembled", "verify": "Verified"}
            print(f"{state[operation]}: {data['app_id']} {data['version']} {data['channel']} {data['target']}")
            print(f"{data['artifact']}: {data['size']} bytes, SHA-256 {data['sha256']}")
    except (OSError, RuntimeError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
