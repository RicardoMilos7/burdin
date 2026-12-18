"""Offline cross-target fixture checks. No target code, compiler or providers required."""

import hashlib
import json
import os
from pathlib import Path
import plistlib
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import stage


def header(system, arm=False, library=False):
    """Minimum identifying fields, not launchable code."""
    data = bytearray(128)
    if system == "linux":
        data[:7] = b"\x7fELF\x02\x01\x01"
        struct.pack_into("<HH", data, 16, 3, 183 if arm else 62)
        struct.pack_into("<Q", data, 24, 0 if library else 0x1234)
    elif system == "macos":
        struct.pack_into("<IIII", data, 0, 0xFEEDFACF, 0x0100000C if arm else 0x01000007,
                         0, 6 if library else 2)
    else:
        data[:2] = b"MZ"
        struct.pack_into("<I4sH", data, 60, 64, b"PE\0\0", 0xAA64 if arm else 0x8664)
        struct.pack_into("<HH", data, 86, 0x2002 if library else 2, 0x020B)
    return data


class Staging(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.app = self.root / "app"
        self.app.mkdir()
        self.manifest = self.app / "application.json"
        self.out = self.root / "distribution with spaces"
        self.fixture("linux")

    def fixture(self, system, arm=False):
        self.data = {
            "name": "Field", "identifier": "org.example.field", "version": "1.2.3",
            "target": system + ("-aarch64" if arm else "-x86_64"), "executable": "built",
            "assets": {"icons/greeting.txt": "greeting"},
            "notices": {"art.txt": "art-license"}, "providers": {},
        }
        (self.app / "built").write_bytes(header(system, arm))
        (self.app / "greeting").write_bytes(b"hello")
        (self.app / "art-license").write_bytes(b"art license")
        (self.app / "unrelated").write_bytes(b"never copy")
        for key, version in (("sdl3", "3.2.10"), ("accesskit", "0.24.0"), ("wgpu", "29.0.1.1")):
            (self.app / key).write_bytes(header(system, arm, True) + key.encode())
            (self.app / (key + ".notice")).write_bytes(key.encode() + b" terms")
            self.data["providers"][key] = {"file": key, "version": version, "license": key + ".notice"}

    def build(self, output=None):
        self.manifest.write_text(json.dumps(self.data), encoding="utf-8")
        return stage.stage(self.manifest, output or self.out)

    def rejected(self, pattern):
        with self.assertRaisesRegex((ValueError, OSError), pattern):
            self.build()
        self.assertFalse(self.out.exists())
        self.assertEqual(list(self.root.glob(".radish-*")), [])

    def test_six_targets_and_reproducibility(self):
        for system, entry, binary, sdl in (
            ("windows", "run.cmd", "Field.exe", "SDL3.dll"),
            ("linux", "run", "bin/Field", "lib/libSDL3.so.0"),
            ("macos", "Field.app/Contents/MacOS/run", "Field.app/Contents/MacOS/Field",
             "Field.app/Contents/Frameworks/libSDL3.dylib"),
        ):
            for arm in (False, True):
                with self.subTest(system=system, arm=arm):
                    self.fixture(system, arm)
                    dest = self.root / self.data["target"]
                    report = self.build(dest)
                    self.assertEqual(report["entrypoint"], entry)
                    self.assertEqual((dest / binary).read_bytes(), (self.app / "built").read_bytes())
                    self.assertEqual(report["providers"]["sdl3"]["file"], sdl)
                    resources = dest / report["resources"]
                    self.assertEqual((resources / "assets/icons/greeting.txt").read_bytes(), b"hello")
                    self.assertEqual((resources / "licenses/art.txt").read_bytes(), b"art license")
                    for key, metadata in report["providers"].items():
                        self.assertEqual((dest / metadata["license"]).read_bytes(), key.encode() + b" terms")
                        self.assertEqual((dest / metadata["file"]).read_bytes(), (self.app / key).read_bytes())
                    if system == "macos":
                        info = plistlib.loads((dest / "Field.app/Contents/Info.plist").read_bytes())
                        self.assertEqual(info["CFBundleExecutable"], "run")
                        self.assertEqual(info["CFBundleIdentifier"], self.data["identifier"])
                    if os.name != "nt":
                        self.assertTrue(os.access(dest / entry, os.X_OK))
                        self.assertTrue(os.access(dest / binary, os.X_OK))
                    first = (dest / "bundle.json").read_bytes()
                    self.assertNotIn(str(self.root).encode(), first)
                    self.assertEqual(json.loads(first), report)
                    self.assertNotIn("unrelated", str(report))
                    files = {f.relative_to(dest).as_posix(): hashlib.sha256(f.read_bytes()).hexdigest()
                             for f in dest.rglob("*") if f.is_file() and f.name != "bundle.json"}
                    self.assertEqual(files, report["files"])
                    again = self.root / ("copy-" + self.data["target"])
                    self.build(again)
                    self.assertEqual(first, (again / "bundle.json").read_bytes())
                    self.assertEqual(stage.verify(again, hashlib.sha256(first).hexdigest()), report)

    def test_font_providers_in_all_six_layouts_and_launchers(self):
        for system in ("linux", "macos", "windows"):
            for arm in (False, True):
                with self.subTest(system=system, arm=arm):
                    self.fixture(system, arm)
                    for key, version in (("harfbuzz", "10.2.0"), ("freetype", "2.13.3")):
                        (self.app / key).write_bytes(header(system, arm, True) + key.encode())
                        (self.app / (key + ".notice")).write_bytes(key.encode() + b" terms")
                        self.data["providers"][key] = {
                            "file": key, "version": version, "license": key + ".notice",
                        }
                    dest = self.root / self.data["target"]
                    report = self.build(dest)
                    launcher = (dest / report["entrypoint"]).read_text(encoding="utf-8")
                    for key, env in (("harfbuzz", "CARROT_HARFBUZZ_LIBRARY"),
                                     ("freetype", "CARROT_FREETYPE_LIBRARY")):
                        provider = report["providers"][key]
                        self.assertEqual((dest / provider["file"]).read_bytes(), (self.app / key).read_bytes())
                        self.assertEqual((dest / provider["license"]).read_bytes(), key.encode() + b" terms")
                        basename = stage.PROVIDERS[system][key]
                        expected = (f'set "{env}=%~dp0{basename}"' if system == "windows"
                                    else f'export {env}="$lib/{basename}"')
                        self.assertIn(expected, launcher)
                    self.assertEqual(stage.verify(dest), report)

    def test_windows_font_loader_aliases_preserve_import_names(self):
        self.fixture("windows")
        for key, version, name in (("harfbuzz", "10.2.0", "libharfbuzz-0.dll"),
                                   ("freetype", "2.13.3", "libfreetype-6.dll")):
            (self.app / key).write_bytes(header("windows", library=True))
            (self.app / (key + ".notice")).write_text(key + " terms", encoding="utf-8")
            self.data["providers"][key] = {
                "file": key, "version": version, "license": key + ".notice", "loader_name": name,
            }
        report = self.build()
        launcher = (self.out / "run.cmd").read_text(encoding="utf-8")
        self.assertIn('set "CARROT_HARFBUZZ_LIBRARY=%~dp0libharfbuzz-0.dll"', launcher)
        self.assertIn('set "CARROT_FREETYPE_LIBRARY=%~dp0libfreetype-6.dll"', launcher)
        self.assertEqual(report["providers"]["freetype"]["file"], "libfreetype-6.dll")
        self.assertEqual(stage.verify(self.out), report)
        self.data["providers"]["freetype"]["loader_name"] = "../untrusted.dll"
        self.out = self.root / "invalid-alias"
        self.rejected("invalid freetype.loader_name")

    def test_font_providers_are_optional_and_reserved_even_when_omitted(self):
        self.data["libraries"] = {"libfreetype.so.6": self.data["providers"]["sdl3"]}
        self.rejected("reserved")
        del self.data["libraries"]
        report = self.build()
        launcher = (self.out / report["entrypoint"]).read_text(encoding="utf-8")
        self.assertIn("unset CARROT_HARFBUZZ_LIBRARY", launcher)
        self.assertIn("unset CARROT_FREETYPE_LIBRARY", launcher)

    def test_relative_paths_symlink_escape_and_existing_output(self):
        outside = self.root / "private"
        outside.write_bytes(b"not bundled")
        self.data["assets"] = {"x": "../private"}
        self.rejected("escapes")
        try:
            (self.app / "through").symlink_to(self.root, target_is_directory=True)
            (self.app / "linked").symlink_to(outside)
        except OSError as error:
            self.skipTest(f"host cannot create symlinks: {error}")
        for path in ("through/private", "linked", str(self.app / "linked")):
            self.data["assets"] = {"x": path}
            self.rejected("escapes")
        self.data["assets"] = {"x": "greeting"}
        self.out.symlink_to(self.root / "missing", target_is_directory=True)
        self.rejected("overwrite")
        self.assertTrue(self.out.is_symlink())

    def test_collision_and_escape_attempts(self):
        for path in ("../escape", "/absolute", "C:/file", "x\\..\\y", "file:stream", "a//b",
                     ".", "a/..", "name.", "nul.txt", "LPT1", "x/COM².ext", "x/ /file", "CONOUT$", ""):
            with self.subTest(path=path):
                self.data["assets"] = {path: "greeting"}
                self.rejected("unsafe destination")
        for x, y in (("a", "a/b"), ("a/b", "A"), ("Readme", "README"), ("café", "cafe\u0301")):
            self.data["assets"] = {x: "greeting", y: "greeting"}
            self.rejected("conflicting destination")
        self.data["assets"] = {}
        self.data["notices"] = {"SDL3.txt": "greeting"}
        self.rejected("conflicting destination")
        self.fixture("macos")
        self.data["name"] = "RUN"
        self.rejected("macOS launcher")

    def test_required_and_optional_providers(self):
        providers = self.data["providers"]
        missing = providers.pop("sdl3")
        self.rejected("missing sdl3")
        self.data["providers"] = {"sdl3": missing}
        self.data["libraries"] = {"libwgpu_native.so": missing}
        self.rejected("reserved")
        self.data["libraries"] = {"libaux.so.3": {"file": str(self.app / "sdl3"), "version": "3.1",
                                                "license": "art-license"}}
        report = self.build()
        self.assertEqual(list(report["providers"]), ["sdl3"])
        self.assertEqual(report["libraries"]["libaux.so.3"]["file"], "lib/libaux.so.3")
        self.assertTrue((self.out / "resources/licenses/libaux.so.3.txt").exists())
        self.assertEqual(stage.verify(self.out), report)

    def test_verify_changed_missing_extra_and_empty_directories(self):
        report = self.build()
        asset = self.out / "resources/assets/icons/greeting.txt"
        asset.write_bytes(b"HELLO")
        with self.assertRaisesRegex(ValueError, "SHA-256 mismatch: .*greeting"):
            stage.verify(self.out)
        asset.unlink()
        with self.assertRaisesRegex(ValueError, "missing file: .*greeting"):
            stage.verify(self.out)
        asset.write_bytes(b"hello")
        extra = self.out / "unexpected"
        extra.write_bytes(b"extra")
        with self.assertRaisesRegex(ValueError, "unlisted file: unexpected"):
            stage.verify(self.out)
        extra.unlink()
        extra.mkdir()
        with self.assertRaisesRegex(ValueError, "unexpected directories"):
            stage.verify(self.out)
        extra.rmdir()
        self.assertEqual(stage.verify(self.out), report)
        (self.out / "bundle.json").unlink()
        with self.assertRaisesRegex(ValueError, "missing bundle.json"):
            stage.verify(self.out)

    def test_verify_manifest_structure_and_portable_aliases(self):
        report = self.build()
        manifest = self.out / "bundle.json"

        def reject(pattern, **changes):
            manifest.write_text(json.dumps({**report, **changes}), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, pattern):
                stage.verify(self.out)

        reject("incorrect bundle layout", entrypoint="../run")
        reject("incorrect bundle layout", resources="bin")
        reject("unknown extra", extra=True)
        reject("files must be an object", files=[])
        reject("invalid SHA-256", files={**report["files"], "run": "not-a-digest"})
        sdl = report["providers"]["sdl3"]
        reject("incorrect file or license path", providers={"sdl3": {**sdl, "file": "../outside"}})
        reject("requires", providers={"sdl3": {**sdl, "version": "3.1.0"}})
        for key in ("bin/Field", "run", sdl["file"], sdl["license"]):
            reject("unlisted file", files={path: digest for path, digest in report["files"].items() if path != key})
        for key in ("../outside", "/outside", "C:/outside", "resources/assets/x\\y"):
            reject("unsafe destination", files={**report["files"], key: "0" * 64})
        for left, right in (("foo", "FOO"), ("icons/other", "Icons/first"), ("café", "cafe\u0301"), ("x", "x/y")):
            reject("conflicting destination", files={**report["files"], "resources/assets/" + left: "0" * 64,
                                                    "resources/assets/" + right: "0" * 64})
        manifest.write_text('{"name":"First","name":"Second"}', encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "duplicate key"):
            stage.verify(self.out)

    def test_verify_rechecks_target_and_allowed_locations(self):
        report = self.build()
        manifest = self.out / "bundle.json"

        def replace(name, data, pattern):
            path = self.out / name
            old = path.read_bytes() if path.exists() else None
            path.write_bytes(data)
            report["files"][name] = hashlib.sha256(data).hexdigest()
            manifest.write_text(json.dumps(report), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, pattern):
                stage.verify(self.out)
            if old is not None:
                path.write_bytes(old)
                report["files"][name] = hashlib.sha256(old).hexdigest()

        replace("bin/Field", header("linux", arm=True), "expected a thin")
        replace("lib/libSDL3.so.0", header("linux"), "expected a thin")
        replace("resources/licenses/sdl3.txt", b"", "empty license")
        replace("lib/extra.so", header("linux", library=True), "unexpected file")

    def test_verify_rejects_links_including_the_manifest_and_root(self):
        self.build()
        alias = self.root / "alias"
        try:
            alias.symlink_to(self.out, target_is_directory=True)
        except OSError as error:
            self.skipTest(f"host cannot create symlinks: {error}")
        with self.assertRaisesRegex(ValueError, "link or reparse point"):
            stage.verify(alias)
        for name in ("resources/assets", "bin/Field", "bundle.json"):
            path = self.out / name
            original = self.root / "moved"
            path.rename(original)
            path.symlink_to(original, target_is_directory=original.is_dir())
            with self.assertRaisesRegex(ValueError, "link or reparse point"):
                stage.verify(self.out)
            path.unlink()
            original.rename(path)

    def test_verify_rejects_hard_links(self):
        self.build()
        try:
            os.link(self.out / "bundle.json", self.root / "alias")
        except OSError as error:
            self.skipTest(f"host cannot create hard links: {error}")
        with self.assertRaisesRegex(ValueError, "hard link"):
            stage.verify(self.out)

    @unittest.skipIf(os.name == "nt", "POSIX executable bits and named pipes")
    def test_verify_rejects_lost_executable_bit_and_special_files(self):
        self.build()
        (self.out / "run").chmod(0o644)
        with self.assertRaisesRegex(ValueError, "not executable: run"):
            stage.verify(self.out)
        os.mkfifo(self.out / "pipe")
        with self.assertRaisesRegex(ValueError, "not a regular file"):
            stage.verify(self.out)

    def test_headers_mismatches_and_incomplete_inputs(self):
        executable = header("linux")
        struct.pack_into("<H", executable, 16, 2)  # ET_EXEC, not PIE
        (self.app / "built").write_bytes(executable)
        self.build(self.root / "fixed-address")
        for system in ("macos", "windows", "linux"):
            for name in ("built", "wgpu"):
                with self.subTest(system=system, file=name):
                    for invalid in (b"not a binary", header(system, arm=True, library=name == "wgpu"),
                                    header(system, library=name != "wgpu")):
                        self.fixture(system)
                        (self.app / name).write_bytes(invalid)
                        self.rejected("expected a thin")
        self.fixture("linux")
        providers = self.data["providers"]
        for key in providers:
            provider = providers[key]
            version = provider["version"]
            provider["version"] = "3.1.0"
            self.rejected("requires")
            provider["version"] = version
            license_file = provider.pop("license")
            self.rejected("missing license")
            provider["license"] = license_file
        (self.app / "sdl3.notice").write_bytes(b"")
        self.rejected("empty license")
        self.fixture("linux")
        (self.app / "wgpu").unlink()
        self.rejected("wgpu")

    def test_duplicate_keys_typos_and_invalid_names(self):
        self.manifest.write_text('{"name":"Field","name":"Other"}', encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "duplicate key"):
            stage.stage(self.manifest, self.out)
        self.data["provider"] = {}
        self.rejected("unknown provider")
        del self.data["provider"]
        self.data["name"] = "unsafe&command"
        self.rejected("portable app slug")

    def test_failed_copy_and_existing_folder(self):
        with mock.patch.object(stage.hashlib, "sha256", side_effect=OSError("disk full")):
            self.rejected("disk full")
        self.out.mkdir()
        (self.out / "keep").write_bytes(b"preserved")
        with self.assertRaisesRegex(ValueError, "overwrite"):
            self.build()
        self.assertEqual((self.out / "keep").read_bytes(), b"preserved")

    @unittest.skipIf(os.name == "nt", "POSIX shell script")
    def test_launcher_resolves_own_paths_and_preserves_arguments(self):
        for system, binary, loader in (("linux", "bin/Field", "LD_LIBRARY_PATH"),
                                       ("macos", "Field.app/Contents/MacOS/Field", "DYLD_LIBRARY_PATH")):
            self.fixture(system)
            dest = self.out / system
            report = self.build(dest)
            # Replace only the fake executable with a harmless shell fixture.
            (dest / binary).write_text(
                '#!/bin/sh\nset -eu\n'
                'test -f "$RADISH_RESOURCES/assets/icons/greeting.txt"\n'
                'test -f "$CARROT_WGPU_LIBRARY"\n'
                'test -f "$CARROT_ACCESSKIT_LIBRARY"\n'
                'printf "%s\\n" "$1" "$PWD"\n', encoding="utf-8")
            env = {"PATH": os.defpath, loader: "/wrong/developer/path", "RADISH_RESOURCES": "/wrong"}
            launch = [str(dest / report["entrypoint"]), "two words"]
            result = subprocess.run(launch, cwd=self.app, env=env, check=True, capture_output=True, text=True)
            self.assertEqual(result.stdout.splitlines(), ["two words", str(self.app)])
            (dest / report["providers"]["sdl3"]["file"]).unlink()
            result = subprocess.run(launch, cwd=self.app, env=env, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("Missing", result.stderr)

    def test_cli_errors_and_optional_diagnostics(self):
        args = [sys.executable, stage.__file__, self.manifest, self.out]
        self.manifest.write_text("{}", encoding="utf-8")
        result = subprocess.run(args, cwd=self.root, capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("missing", result.stderr)
        self.assertNotIn("Traceback", result.stderr)
        del self.data["providers"]["wgpu"]
        self.manifest.write_text(json.dumps(self.data), encoding="utf-8")
        result = subprocess.run(args, cwd=self.root, capture_output=True, text=True, check=True)
        self.assertIn("sdl3: 3.2.10", result.stdout)
        self.assertIn("wgpu: not bundled (optional)", result.stdout)
        manifest = self.out / "bundle.json"
        trusted = hashlib.sha256(manifest.read_bytes()).hexdigest()
        self.assertIn("bundle.json SHA-256: " + trusted, result.stdout)
        verify = [sys.executable, stage.__file__, "--verify", self.out, "--sha256", trusted.upper()]
        result = subprocess.run(verify, cwd=self.root, capture_output=True, text=True, check=True)
        self.assertIn("Verified linux-x86_64", result.stdout)
        # A changed manifest remains internally consistent: only the
        # independently retained digest detects the substitution.
        manifest.write_bytes(manifest.read_bytes() + b"\n")
        stage.verify(self.out)
        for cmd, error in ((verify, "bundle.json SHA-256 mismatch"),
                           (verify[:-1] + ["xyz"], "invalid SHA-256"),
                           (verify + ["extra"], "one directory"),
                           (args + ["--sha256", trusted], "expected MANIFEST")):
            result = subprocess.run(cmd, cwd=self.root, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr)
            self.assertNotIn("Traceback", result.stderr)


if __name__ == "__main__":
    unittest.main()
