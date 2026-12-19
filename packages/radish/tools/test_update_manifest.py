#!/usr/bin/env python3
"""Offline release manifest checks; any private keys are temporary test fixtures."""
import base64
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import stage
import update_manifest as update

IDENTITY = {"app_id": "org.example.field", "version": "1.2.3", "channel": "stable", "target": "linux-x86_64"}


class Fixture(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="radish-update-test-")
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.artifact = self.root / "Field-1.2.3-linux-x86_64.tar.gz"
        self.artifact.write_bytes(b"fixture artifact\n")
        self.draft = self.root / "draft.json"
        self.sig = self.root / "fixture.sig"
        self.sig.write_bytes(b"s" * 64)
        self.manifest = self.root / "update.json"
        self.public = self.root / "fixture.der"
        self.public.write_bytes(update.ED25519_SPKI + bytes(range(32)))
        self.key = {"public_key": self.public, "key_sha256": update.key_id(self.public),
                    "openssl": Path(sys.executable).resolve()}


class ManifestTests(Fixture):
    def test_prepare_is_deterministic_and_matches_supported_staging_formats(self):
        suffixes = {"windows": (".zip",), "macos": (".tar.gz",), "linux": (".tar.gz", ".deb")}
        for target in stage.TARGET_TRIPLES:
            for ext in suffixes[target.split("-")[0]]:
                with self.subTest(target=target, extension=ext):
                    artifact = self.root / ("Field-" + target + ext)
                    artifact.write_bytes(b"content")
                    first = artifact.with_name(artifact.name + ".a.json")
                    second = artifact.with_name(artifact.name + ".b.json")
                    args = {**IDENTITY, "target": target}
                    payload = update.prepare(artifact, first, **args)
                    self.assertEqual(update.prepare(artifact, second, **args), payload)
                    self.assertEqual(first.read_bytes(), second.read_bytes())
                    self.assertEqual(payload["artifact"], artifact.name)
                    self.assertEqual(payload["size"], 7)
                    self.assertEqual(payload["sha256"], hashlib.sha256(b"content").hexdigest())
                    self.assertNotIn(str(self.root).encode(), first.read_bytes())

    def test_bounds_strict_shape_unsafe_artifact_and_output_no_clobber(self):
        for data in (b'{"a":1,"a":2}\n', b'{"a":1.0}\n', b'{"a":NaN}\n', b'{"a":12345678901}\n',
                     b'{"a": true}\n', b'\xff', b'{' * 1500, b'x' * (update.MAX_MANIFEST + 1)):
            with self.subTest(data=data[:40]):
                with self.assertRaises(ValueError):
                    update._decode(data)
        payload = update.prepare(self.artifact, self.draft, **IDENTITY)
        for change in ({"schema": "v2"}, {"size": True}, {"size": update.MAX_ARTIFACT + 1}, {"future": 1},
                       {"artifact": "subdir/file.tar.gz"}, {"artifact": "CON.tar.gz"}, {"artifact": "a.zip"},
                       {"sha256": payload["sha256"].upper()}, {"channel": "-stable"}, {"version": "01.2.3"}):
            with self.subTest(change=change):
                with self.assertRaises(ValueError):
                    update._payload({**payload, **change})
        original = self.draft.read_bytes()
        with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
            update.prepare(self.artifact, self.draft, **IDENTITY)
        self.assertEqual(self.draft.read_bytes(), original)

    def test_non_regular_and_changed_input(self):
        folder = self.root / "empty.tar.gz"
        folder.mkdir()
        with self.assertRaisesRegex(ValueError, "regular local file"):
            update.prepare(folder, self.draft, **IDENTITY)
        with self.assertRaisesRegex(ValueError, "changed while reading"):
            with update._read_local(self.artifact, "artifact") as (stream, _):
                self.assertEqual(stream.read(), b"fixture artifact\n")
                self.artifact.write_bytes(b"changed size\n")
        linked = self.root / "linked.tar.gz"
        try:
            linked.symlink_to(self.artifact)
        except (OSError, NotImplementedError):
            return  # symlink creation can require Windows privileges
        with self.assertRaisesRegex(ValueError, "not a link"):
            update.prepare(linked, self.draft, **IDENTITY)

    def test_pinned_der_matches_pem_but_rejects_other_algorithms(self):
        der = self.public.read_bytes()
        pem = self.public.with_suffix(".pem")
        pem.write_bytes(b"-----BEGIN PUBLIC KEY-----\r\n" + base64.b64encode(der) + b"\r\n-----END PUBLIC KEY-----\r\n")
        self.assertEqual(update.key_id(pem), update.key_id(self.public))
        with self.assertRaisesRegex(ValueError, "pin mismatch"):
            update._pinned_key(pem, "0" * 64)
        self.public.write_bytes(der[:8] + bytes([0x6e]) + der[9:])  # X25519, not Ed25519
        with self.assertRaisesRegex(ValueError, "expected an Ed25519"):
            update.key_id(self.public)

    def test_verifier_only_passes_fixed_public_inputs_and_no_shell(self):
        pub = self.public.read_bytes()

        def inspect(command, **kwargs):
            self.assertEqual(command[:8], [str(self.key["openssl"]), "pkeyutl", "-verify", "-rawin",
                                          "-pubin", "-keyform", "DER", "-inkey"])
            self.assertEqual(Path(command[8]).read_bytes(), pub)
            self.assertEqual(command[9], "-in")
            self.assertEqual(Path(command[10]).read_bytes(), b"fixture payload\n")
            self.assertEqual(command[11], "-sigfile")
            self.assertEqual(Path(command[12]).read_bytes(), b"s" * 64)
            self.assertEqual(command[13:], ["-provider", "default"])
            self.assertFalse(kwargs["shell"])
            self.assertEqual(kwargs["stdin"], subprocess.DEVNULL)
            self.assertEqual(kwargs["timeout"], 15)
            self.assertEqual(Path(kwargs["env"]["OPENSSL_CONF"]).read_bytes(), b"")
            self.assertNotIn("OPENSSL_MODULES", kwargs["env"])
            self.assertNotIn("LD_PRELOAD", kwargs["env"])
            self.assertNotIn("DYLD_LIBRARY_PATH", kwargs["env"])
            self.assertNotIn("RADISH_TEST_SECRET", kwargs["env"])
            return subprocess.CompletedProcess(command, 0)

        with mock.patch.dict(os.environ, {"OPENSSL_CONF": "ignored.cnf", "OPENSSL_MODULES": "ignored",
                                         "LD_PRELOAD": "ignored", "DYLD_LIBRARY_PATH": "ignored",
                                         "RADISH_TEST_SECRET": "not for child processes"}):
            with mock.patch.object(update.subprocess, "run", side_effect=inspect) as openssl:
                update._verify_signature(b"fixture payload\n", b"s" * 64, pub, self.key["openssl"])
                openssl.assert_called_once()
        with self.assertRaisesRegex(ValueError, "absolute path"):
            update._openssl_executable(Path("openssl"))

    def test_authenticated_metadata_is_checked_before_artifact_io(self):
        payload = update.prepare(self.artifact, self.draft, **IDENTITY)
        with mock.patch.object(update, "_verify_signature", return_value=None) as check:
            different = self.artifact.with_name("unrelated.tar.gz")
            with self.assertRaisesRegex(ValueError, "signed name"):
                update.assemble(self.draft, self.sig, different, self.manifest, **self.key)
            self.assertFalse(self.manifest.exists())
            self.assertEqual(update.assemble(self.draft, self.sig, self.artifact, self.manifest, **self.key), payload)
            self.assertEqual(check.call_args.args[0], self.draft.read_bytes())
        with mock.patch.object(update, "_artifact_digest") as digest:
            for key, value in (("app_id", "org.example.other"), ("version", "1.2.2"), ("channel", "beta"),
                               ("target", "windows-x86_64")):
                with self.subTest(key=key):
                    with self.assertRaisesRegex(ValueError, "expected " + key):
                        update.verify(self.manifest, self.artifact, **{**IDENTITY, key: value}, **self.key)
            with mock.patch.object(update, "_verify_signature", side_effect=ValueError("bad signature")):
                with self.assertRaisesRegex(ValueError, "bad signature"):
                    update.verify(self.manifest, self.artifact, **IDENTITY, **self.key)
            digest.assert_not_called()


class OpenSSLFixtures(Fixture):
    """Only the real crypto fixture below needs the local OpenSSL 3 install."""

    def test_ephemeral_signatures_and_tamper_rejection(self):
        executable = shutil.which("openssl")
        if not executable:
            self.skipTest("OpenSSL 3 is not on the test host's PATH")
        executable = Path(executable).resolve()
        config = self.root / "fixture.cnf"
        config.write_bytes(b"")
        env = update._openssl_env(config)

        def openssl(*args):
            return subprocess.run([str(executable), *map(str, args)], cwd=self.root, env=env, check=True, timeout=15,
                                  stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE).stdout

        if not openssl("version").startswith(b"OpenSSL 3."):
            self.skipTest("OpenSSL 3 is required for the real crypto fixture")

        private = self.root / "ephemeral.pem"
        openssl("genpkey", "-algorithm", "Ed25519", "-out", private, "-provider", "default")
        openssl("pkey", "-in", private, "-pubout", "-outform", "DER", "-out", self.public)
        key = {"public_key": self.public, "key_sha256": update.key_id(self.public), "openssl": executable}
        payload = update.prepare(self.artifact, self.draft, **IDENTITY)
        # The independent signer consumes exactly the emitted payload bytes.
        # Remove the mock signature so only this temporary key can create it.
        self.sig.unlink()
        openssl("pkeyutl", "-sign", "-rawin", "-inkey", private, "-in", self.draft, "-out", self.sig)
        self.assertEqual(update.assemble(self.draft, self.sig, self.artifact, self.manifest, **key), payload)
        self.assertEqual(update.verify(self.manifest, self.artifact, **IDENTITY, **key), payload)
        result = subprocess.run(
            [sys.executable, update.__file__, "verify", str(self.manifest), str(self.artifact),
             "--app-id", IDENTITY["app_id"], "--version", IDENTITY["version"], "--channel", IDENTITY["channel"],
             "--target", IDENTITY["target"], "--public-key", str(self.public), "--key-sha256", key["key_sha256"],
             "--openssl", str(executable)], check=True, timeout=15, capture_output=True, text=True,
        )
        self.assertIn("Verified: org.example.field 1.2.3 stable linux-x86_64", result.stdout)
        original = self.manifest.read_bytes()
        second = self.root / "again.json"
        update.assemble(self.draft, self.sig, self.artifact, second, **key)
        self.assertEqual(second.read_bytes(), original)

        key["key_sha256"] = "a" * 64
        with self.assertRaisesRegex(ValueError, "pin mismatch"):
            update.verify(self.manifest, self.artifact, **IDENTITY, **key)
        key["key_sha256"] = update.key_id(self.public)
        old_signature = self.sig.read_bytes()
        self.sig.write_bytes(bytes([old_signature[0] ^ 1]) + old_signature[1:])
        with self.assertRaisesRegex(ValueError, "signature verification failed"):
            update.assemble(self.draft, self.sig, self.artifact, self.root / "rejected.json", **key)
        self.assertFalse((self.root / "rejected.json").exists())
        other_private, other_public = self.root / "another-fixture.pem", self.root / "another-fixture.der"
        openssl("genpkey", "-algorithm", "Ed25519", "-out", other_private)
        openssl("pkey", "-in", other_private, "-pubout", "-outform", "DER", "-out", other_public)
        with self.assertRaisesRegex(ValueError, "signature verification failed"):
            update.verify(self.manifest, self.artifact, **IDENTITY, public_key=other_public,
                          key_sha256=update.key_id(other_public), openssl=executable)

        changed = update._decode(original)
        changed["payload"]["version"] = "1.2.4"
        self.manifest.write_bytes(update._canonical(changed))
        with self.assertRaisesRegex(ValueError, "signature verification failed"):
            update.verify(self.manifest, self.artifact, **{**IDENTITY, "version": "1.2.4"}, **key)
        self.manifest.write_bytes(original)
        content = self.artifact.read_bytes()
        self.artifact.write_bytes(b"X" + content[1:])
        with self.assertRaisesRegex(ValueError, "artifact SHA-256 mismatch"):
            update.verify(self.manifest, self.artifact, **IDENTITY, **key)
        self.artifact.write_bytes(content[:-1])
        with self.assertRaisesRegex(ValueError, "artifact size mismatch"):
            update.verify(self.manifest, self.artifact, **IDENTITY, **key)


if __name__ == "__main__":
    unittest.main()
