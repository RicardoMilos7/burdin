"""Offline provider integrity/stage tests. Foreign fixtures are never loaded."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import accesskit_provider as provider
import stage
from test_stage import header


class Provider(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.manifest = self.root / "input.json"
        self.out = self.root / "provider with spaces"
        self.library = self.root / "audited-library"
        self.license = self.root / "audited-license"
        self.license.write_bytes((Path(provider.__file__).resolve().parent.parent / "native/LICENSE.accesskit").read_bytes())
        self.fixture("linux-x86_64")

    def fixture(self, target):
        system, arch = target.split("-")
        self.library.write_bytes(header(system, arch == "aarch64", True) + b"not executable fixture")
        self.data = {"format": 1, "provider": "accesskit-c", "version": provider.VERSION,
                     "source_commit": provider.SOURCE, "target": target,
                     "library": {"file": self.library.name, "sha256": hashlib.sha256(self.library.read_bytes()).hexdigest()},
                     "license": {"file": self.license.name, "sha256": provider.LICENSE_SHA256}}

    def install(self, out=None):
        self.manifest.write_text(json.dumps(self.data), encoding="utf-8")
        return provider.provision(self.manifest, out or self.out)

    def rejected(self, expression):
        with self.assertRaisesRegex((OSError, ValueError), expression):
            self.install()
        self.assertFalse(self.out.exists())
        self.assertEqual(list(self.root.glob(".accesskit-*")), [])

    def test_six_thin_targets_and_stage_contract(self):
        for system in ("linux", "windows", "macos"):
            for arch in ("x86_64", "aarch64"):
                target = f"{system}-{arch}"
                with self.subTest(target=target):
                    self.fixture(target)
                    out = self.root / target
                    data = self.install(out)
                    self.assertEqual(provider.verify(out), data)
                    entry = provider.stage_entry(out)
                    self.assertEqual(entry["version"], stage.PINS["accesskit"])
                    self.assertEqual(Path(entry["file"]).name, stage.PROVIDERS[system]["accesskit"])
                    self.assertEqual(Path(entry["license"]).read_bytes(), self.license.read_bytes())
                    self.assertEqual(set(entry), {"file", "version", "license"})

    def test_integrity_is_not_self_authenticated(self):
        data = self.install()
        manifest = self.out / "provider.json"
        trusted = hashlib.sha256(manifest.read_bytes()).hexdigest()
        self.assertEqual(provider.verify(self.out, trusted.upper()), data)
        data["library"]["sha256"] = "0" * 64
        manifest.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "provider.json SHA-256 mismatch"):
            provider.verify(self.out, trusted)
        with self.assertRaisesRegex(ValueError, "SHA-256 mismatch: library"):
            provider.verify(self.out)

    def test_pins_formats_and_digests_are_strict(self):
        for key, value in (("version", "0.23.0"), ("source_commit", "0" * 40), ("format", True),
                           ("provider", "other"), ("target", "linux-armv7")):
            self.fixture("linux-x86_64")
            self.data[key] = value
            self.rejected("expected|requires|unsupported")
        self.fixture("linux-x86_64")
        self.data["library"]["sha256"] = "not a digest"
        self.rejected("digest|SHA-256")
        self.fixture("linux-x86_64")
        self.data["license"]["sha256"] = "0" * 64
        self.rejected("pinned upstream MIT")

    def test_wrong_bytes_architecture_and_license_rejected(self):
        self.library.write_bytes(b"not a library")
        self.rejected("SHA-256 mismatch")
        self.fixture("linux-x86_64")
        self.data["target"] = "linux-aarch64"
        self.rejected("expected a thin")
        self.fixture("linux-x86_64")
        self.license.write_text("wrong terms")
        self.rejected("SHA-256 mismatch")

    def test_empty_oversize_and_unknown_inputs_rejected(self):
        self.library.write_bytes(b"")
        self.rejected("input size")
        self.fixture("linux-x86_64")
        with mock.patch.object(provider, "MAX_LIBRARY", 64):
            self.rejected("input size")
        self.fixture("linux-x86_64")
        self.data["extra"] = True
        self.rejected("unknown")

    def test_paths_and_extra_files_are_not_silently_trusted(self):
        outside = self.root.parent / "outside-accesskit"
        self.data["library"]["file"] = "../" + outside.name
        # Traversal is never an acquisition/search fallback, even if absent.
        self.rejected("missing local file|escapes")
        self.fixture("linux-x86_64")
        self.data["library"]["file"] = "//server/share/library"
        self.rejected("local file")
        self.fixture("linux-x86_64")
        self.install()
        (self.out / "unlisted").write_text("no")
        with self.assertRaisesRegex(ValueError, "unexpected or missing"):
            provider.verify(self.out)

    def test_duplicate_and_oversized_manifest_rejected(self):
        self.manifest.write_text('{"format":1,"format":1}')
        with self.assertRaisesRegex(ValueError, "duplicate key"):
            provider.provision(self.manifest, self.out)
        self.manifest.write_bytes(b" " * (provider.MAX_MANIFEST + 1))
        with self.assertRaisesRegex(ValueError, "64 KiB"):
            provider.provision(self.manifest, self.out)
        self.install()
        (self.out / "provider.json").write_bytes(b" " * (provider.MAX_MANIFEST + 1))
        with self.assertRaisesRegex(ValueError, "64 KiB"):
            provider.verify(self.out, "0" * 64)

    def test_existing_directory_and_links_are_never_overwritten(self):
        self.out.mkdir()
        (self.out / "keep").write_text("important")
        with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
            self.install()
        self.assertEqual((self.out / "keep").read_text(), "important")
        if os.name != "nt":
            dest = self.root / "link"
            dest.symlink_to(self.out, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                self.install(dest)

    def test_verified_output_rejects_symlinks_and_hardlinks(self):
        self.install()
        path = self.out / stage.PROVIDERS["linux"]["accesskit"]
        if os.name != "nt":
            path.unlink()
            path.symlink_to(self.library)
            with self.assertRaisesRegex(ValueError, "link"):
                provider.verify(self.out)
            path.unlink()
            os.link(self.library, path)
            with self.assertRaisesRegex(ValueError, "hard link"):
                provider.verify(self.out)

    def test_cli_is_offline_and_reports_non_claims(self):
        self.manifest.write_text(json.dumps(self.data))
        result = subprocess.run([sys.executable, provider.__file__, self.manifest, self.out],
                                capture_output=True, text=True, check=True)
        self.assertIn("native loading not tested", result.stdout)
        self.assertIn("not origin, ABI or screen-reader attestation", result.stdout)
        result = subprocess.run([sys.executable, provider.__file__, "--verify", self.out],
                                capture_output=True, text=True, check=True)
        self.assertIn("providers.accesskit", result.stdout)
        result = subprocess.run([sys.executable, provider.__file__, "--verify", self.out, "--sha256", "0" * 64],
                                capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("SHA-256 mismatch", result.stderr)
        self.assertNotIn("Traceback", result.stderr)


if __name__ == "__main__":
    unittest.main()
