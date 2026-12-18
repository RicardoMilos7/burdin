"""Offline cross-target fixture checks. No target code, compiler or providers required."""

import hashlib
import io
import json
import os
from pathlib import Path
import plistlib
import shutil
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest import mock
import xml.etree.ElementTree as ET
import zipfile
import zlib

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


_DEB_CONTACT = "Example Packaging <packager@example.invalid>"


def fixture_png(metadata=True):
    def chunk(kind, payload):
        return (struct.pack(">I", len(payload)) + kind + payload
                + struct.pack(">I", zlib.crc32(kind + payload)))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0))
            + (chunk(b"tEXt", b"Title\0Fixture") if metadata else b"")
            + chunk(b"IDAT", zlib.compress(b"\x00\x33\x44\xff\xff")) + chunk(b"IEND", b""))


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
        for key, version in (("accesskit", "0.24.0"), ("wgpu", "29.0.1.1")):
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
        for system, entry, binary, gpu in (
            ("windows", "run.cmd", "Field.exe", "wgpu_native.dll"),
            ("linux", "run", "bin/Field", "lib/libwgpu_native.so"),
            ("macos", "Field.app/Contents/MacOS/run", "Field.app/Contents/MacOS/Field",
             "Field.app/Contents/Frameworks/libwgpu_native.dylib"),
        ):
            for arm in (False, True):
                with self.subTest(system=system, arm=arm):
                    self.fixture(system, arm)
                    dest = self.root / self.data["target"]
                    report = self.build(dest)
                    self.assertEqual(report["entrypoint"], entry)
                    self.assertEqual((dest / binary).read_bytes(), (self.app / "built").read_bytes())
                    self.assertEqual(report["providers"]["wgpu"]["file"], gpu)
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
                    launcher = (dest / entry).read_text(encoding="utf-8")
                    if system == "windows":
                        self.assertIn('set "RADISH_BUNDLE_MANIFEST=%~dp0bundle.json"', launcher)
                    else:
                        suffix = "../../bundle.json" if system == "macos" else "bundle.json"
                        self.assertIn(f'export RADISH_BUNDLE_MANIFEST="$root/{suffix}"', launcher)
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

    def test_portable_archives_preserve_all_six_target_layouts_and_are_reproducible(self):
        releases, again = self.root / "releases", self.root / "another folder"
        releases.mkdir()
        again.mkdir()
        for system in ("windows", "linux", "macos"):
            for arm in (False, True):
                with self.subTest(system=system, arm=arm):
                    self.fixture(system, arm)
                    self.data["assets"]["notes/雪.txt"] = "greeting"
                    self.data["icon"] = "icons/greeting.txt"
                    target = self.data["target"]
                    source, copy = self.root / f"stage-{target}", self.root / f"second-{target}"
                    report = self.build(source)
                    self.build(copy)
                    for path in copy.rglob("*"):
                        os.utime(path, (1400000000, 1400000000))
                    raw_manifest = (source / "bundle.json").read_bytes()
                    manifest_sha256 = hashlib.sha256(raw_manifest).hexdigest()
                    artifact, digest, manifest = stage.archive(source, releases, manifest_sha256.upper())
                    artifact2, digest2, manifest2 = stage.archive(copy, again)
                    is_zip = system == "windows"
                    root = f"Field-1.2.3-{target}"
                    self.assertEqual(artifact.name, root + (".zip" if is_zip else ".tar.gz"))
                    self.assertEqual(manifest, manifest_sha256)
                    self.assertEqual((digest, manifest), (digest2, manifest2))
                    self.assertEqual(digest, hashlib.sha256(artifact.read_bytes()).hexdigest())
                    self.assertEqual(artifact.read_bytes(), artifact2.read_bytes())
                    expected = {f"{root}/{name}" for name in report["files"]} | {f"{root}/bundle.json"}
                    binary = stage.layout(report)[2]
                    modes = {f"{root}/{binary}": 0o755, f"{root}/{report['entrypoint']}": 0o755}
                    if is_zip:
                        with zipfile.ZipFile(artifact) as packaged:
                            self.assertIsNone(packaged.testzip())
                            contents = {}
                            for member in packaged.infolist():
                                self.assertEqual(member.date_time, (1980, 1, 1, 0, 0, 0))
                                if member.is_dir():
                                    self.assertEqual(stat.S_IMODE(member.external_attr >> 16), 0o755)
                                else:
                                    contents[member.filename] = packaged.read(member)
                                    self.assertEqual(stat.S_IMODE(member.external_attr >> 16),
                                                     modes.get(member.filename, 0o644))
                    else:
                        with tarfile.open(artifact, "r:gz") as packaged:
                            contents = {}
                            for member in packaged.getmembers():
                                self.assertEqual((member.uid, member.gid, member.mtime), (0, 0, 0))
                                if member.isdir():
                                    self.assertEqual(member.mode, 0o755)
                                else:
                                    self.assertTrue(member.isfile())
                                    with packaged.extractfile(member) as content:
                                        contents[member.name] = content.read()
                                    self.assertEqual(member.mode, modes.get(member.name, 0o644))
                    self.assertEqual(set(contents), expected)
                    self.assertEqual(contents.pop(f"{root}/bundle.json"), raw_manifest)
                    for name, value in contents.items():
                        relative = name[len(root) + 1:]
                        self.assertEqual(value, (source / relative).read_bytes())
                        self.assertEqual(hashlib.sha256(value).hexdigest(), report["files"][relative])
                    self.assertEqual(contents[f"{root}/{report['resources']}/licenses/art.txt"], b"art license")
                    if system == "macos":
                        plist = plistlib.loads(contents[f"{root}/Field.app/Contents/Info.plist"])
                        self.assertEqual(plist["CFBundleExecutable"], "run")
                    with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                        stage.archive(source, releases)
                    self.assertEqual(digest, hashlib.sha256(artifact.read_bytes()).hexdigest())

    def test_portable_archive_refuses_unverified_or_nested_output(self):
        report = self.build()
        releases = self.root / "releases"
        releases.mkdir()
        with self.assertRaisesRegex(ValueError, "outside the staged bundle"):
            stage.archive(self.out, self.out / report["resources"])
        with self.assertRaisesRegex(ValueError, "bundle.json SHA-256 mismatch"):
            stage.archive(self.out, releases, "0" * 64)
        extra = self.out / "not in manifest"
        extra.write_bytes(b"not to distribute")
        with self.assertRaisesRegex(ValueError, "unlisted file"):
            stage.archive(self.out, releases)
        extra.unlink()
        self.assertEqual(list(releases.iterdir()), [])

        verify_tree = stage._verified_tree
        asset = self.out / report["resources"] / "assets/icons/greeting.txt"

        def change_after_check(*args):
            result = verify_tree(*args)
            asset.write_bytes(b"other")
            return result

        with mock.patch.object(stage, "_verified_tree", side_effect=change_after_check):
            with self.assertRaisesRegex(ValueError, "changed while archiving"):
                stage.archive(self.out, releases)
        self.assertEqual(list(releases.iterdir()), [])

    def test_portable_archive_cli_reports_hashes_and_does_not_build(self):
        result = self.build()
        releases = self.root / "cli releases"
        releases.mkdir()
        command = [sys.executable, stage.__file__, "--archive", self.out, releases]
        invalid = subprocess.run([*command, "--build"], text=True, capture_output=True)
        self.assertNotEqual(invalid.returncode, 0)
        self.assertIn("--archive does not take build options", invalid.stderr)
        self.assertEqual(list(releases.iterdir()), [])
        valid = subprocess.run(command, text=True, capture_output=True, check=True)
        artifact = releases / f"Field-1.2.3-{result['target']}.tar.gz"
        archive_sha256 = hashlib.sha256(artifact.read_bytes()).hexdigest()
        manifest_sha256 = hashlib.sha256((self.out / "bundle.json").read_bytes()).hexdigest()
        self.assertIn(f"Archive SHA-256: {archive_sha256}", valid.stdout)
        self.assertIn(f"bundle.json SHA-256: {manifest_sha256}", valid.stdout)

    def deb_members(self, artifact):
        members = {}
        with artifact.open("rb") as source:
            self.assertEqual(source.read(8), b"!<arch>\n")
            while header := source.read(60):
                self.assertEqual(len(header), 60)
                self.assertEqual(header[-2:], b"`\n")
                name = header[:16].decode("ascii").rstrip().removesuffix("/")
                self.assertNotIn(name, members)
                self.assertEqual(tuple(int(header[a:b]) for a, b in ((16, 28), (28, 34), (34, 40))), (0, 0, 0))
                self.assertEqual(int(header[40:48], 8), 0o100644)
                size = int(header[48:58])
                data = source.read(size)
                self.assertEqual(len(data), size)
                if size % 2:
                    self.assertEqual(source.read(1), b"\n")
                members[name] = data
        self.assertEqual(list(members), ["debian-binary", "control.tar.gz", "data.tar.gz"])
        self.assertEqual(members["debian-binary"], b"2.0\n")
        return members

    def test_debian_offline_layout_and_reproducibility(self):
        releases, again = self.root / "release one", self.root / "release two"
        releases.mkdir()
        again.mkdir()
        for arm, arch in ((False, "amd64"), (True, "arm64")):
            with self.subTest(arch=arch):
                self.fixture("linux", arm)
                self.data["title"] = "Field \\ Notes Æ"
                self.data["icon"] = "icons/large icon.png"
                self.data["assets"][self.data["icon"]] = "icon.png"
                self.data["assets"][f"notes/{'a' * 96}/雪.txt"] = "greeting"
                (self.app / "icon.png").write_bytes(fixture_png())
                staged = self.root / f"stage-{arch}"
                report = self.build(staged)
                raw_manifest = (staged / "bundle.json").read_bytes()
                sha256 = hashlib.sha256(raw_manifest).hexdigest()
                dependencies = ("libc6", "libstdc++6 (>= 13)")
                bundle, digest, manifest = stage.deb(staged, releases, sha256.upper(), maintainer=_DEB_CONTACT,
                                                    depends=dependencies)
                for path in staged.rglob("*"):
                    os.utime(path, (1400000000, 1400000000))
                second, second_digest, second_manifest = stage.deb(staged, again, maintainer=_DEB_CONTACT,
                                                                   depends=tuple(reversed(dependencies)))
                self.assertEqual(bundle.name, f"org.example.field_1.2.3_{arch}.deb")
                self.assertEqual((digest, manifest), (second_digest, second_manifest))
                self.assertEqual(manifest, sha256)
                self.assertEqual(bundle.read_bytes(), second.read_bytes())
                self.assertEqual(digest, hashlib.sha256(bundle.read_bytes()).hexdigest())
                members = self.deb_members(bundle)
                with tarfile.open(fileobj=io.BytesIO(members["control.tar.gz"]), mode="r:gz") as control:
                    self.assertEqual(control.getnames(), ["./control"])
                    metadata = control.extractfile("./control").read().decode()
                    self.assertIn("Package: org.example.field\n", metadata)
                    self.assertIn(f"Architecture: {arch}\n", metadata)
                    self.assertIn(f"Maintainer: {_DEB_CONTACT}\n", metadata)
                    self.assertIn("Depends: libc6, libstdc++6 (>= 13)\n", metadata)
                with tarfile.open(fileobj=io.BytesIO(members["data.tar.gz"]), mode="r:gz") as data:
                    contents = {}
                    for member in data.getmembers():
                        self.assertEqual((member.uid, member.gid, member.mtime), (0, 0, 0))
                        self.assertFalse(member.name.startswith("/"))
                        self.assertNotIn("..", member.name.split("/"))
                        if member.isdir():
                            self.assertEqual(member.mode, 0o755)
                        else:
                            self.assertTrue(member.isfile())
                            self.assertEqual(member.mode, 0o755 if member.name in {
                                "opt/org.example.field/run", "opt/org.example.field/bin/Field",
                            } else 0o644)
                            contents[member.name] = data.extractfile(member).read()
                prefix = "opt/org.example.field/"
                self.assertEqual(contents.pop(prefix + "bundle.json"), raw_manifest)
                for relative, expected in report["files"].items():
                    payload = contents.pop(prefix + relative)
                    self.assertEqual(payload, (staged / relative).read_bytes())
                    self.assertEqual(hashlib.sha256(payload).hexdigest(), expected)
                desktop = contents.pop("usr/share/applications/org.example.field.desktop").decode()
                self.assertEqual(desktop.splitlines(), ["[Desktop Entry]", "Type=Application",
                    "Name=Field \\\\ Notes Æ", "Exec=/opt/org.example.field/run", "Terminal=false",
                    "Icon=/usr/share/pixmaps/org.example.field.png"])
                icon = contents.pop("usr/share/pixmaps/org.example.field.png")
                self.assertEqual(stage._static_icon_png(icon), icon)
                self.assertNotIn(b"tEXt", icon)
                self.assertEqual(contents, {})
                with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                    stage.deb(staged, releases, maintainer=_DEB_CONTACT)
                self.assertEqual(digest, hashlib.sha256(bundle.read_bytes()).hexdigest())

    def test_debian_rejects_ambiguous_metadata_modified_launcher_and_icon(self):
        releases = self.root / "releases"
        releases.mkdir()
        report = self.build()

        def reject(pattern, *, source=self.out, digest=None, **options):
            options.setdefault("maintainer", _DEB_CONTACT)
            with self.assertRaisesRegex(ValueError, pattern):
                stage.deb(source, releases, digest, **options)
            self.assertEqual(list(releases.iterdir()), [])

        reject("maintainer", maintainer="Example Team\nRelease <packager@example.invalid>")
        reject("Debian dependency", depends=("missing relation",))
        reject("bundle.json SHA-256 mismatch", digest="0" * 64)
        with mock.patch.object(stage, "_DEB_LIMITS", (32768, 16, 8)):
            reject("artifact size limit")
        launcher = self.out / report["entrypoint"]
        changed = launcher.read_bytes() + b"# locally edited\n"
        launcher.write_bytes(changed)
        report["files"][report["entrypoint"]] = hashlib.sha256(changed).hexdigest()
        (self.out / "bundle.json").write_text(json.dumps(report), encoding="utf-8")
        stage.verify(self.out)
        reject("generated launcher")

        self.data["identifier"] = "Org.Example.Field"
        reject("lowercase reverse-DNS", source=self.build_then_path("bad-id"))
        self.fixture("windows")
        reject("Linux stage", source=self.build_then_path("windows"))
        self.fixture("linux")
        self.data["icon"] = "icons/bad.png"
        self.data["assets"][self.data["icon"]] = "bad.png"
        (self.app / "bad.png").write_bytes(fixture_png()[:-4])
        reject("icon PNG", source=self.build_then_path("bad-icon"))

    def build_then_path(self, name):
        path = self.root / name
        self.build(path)
        return path

    def test_debian_cli_reports_hashes_and_rejects_build_options(self):
        self.build()
        releases = self.root / "Debian releases"
        releases.mkdir()
        args = [sys.executable, stage.__file__, "--deb", self.out, releases]
        for flags, message in (([], "requires --maintainer"),
                               (["--maintainer", _DEB_CONTACT, "--build"], "does not take build options")):
            result = subprocess.run([*args, *flags], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(message, result.stderr)
            self.assertEqual(list(releases.iterdir()), [])
        result = subprocess.run([*args, "--maintainer", _DEB_CONTACT, "--depends", "libc6"],
                                check=True, capture_output=True, text=True)
        package = releases / "org.example.field_1.2.3_amd64.deb"
        self.assertIn(hashlib.sha256(package.read_bytes()).hexdigest(), result.stdout)
        self.assertIn(hashlib.sha256((self.out / "bundle.json").read_bytes()).hexdigest(), result.stdout)

    @unittest.skipUnless(shutil.which("dpkg-deb"), "optional Debian package reader is not installed")
    def test_debian_optional_dpkg_inspects_without_installing(self):
        self.build()
        package, _, _ = stage.deb(self.out, self.root, maintainer=_DEB_CONTACT)
        info = subprocess.run(["dpkg-deb", "--info", package], check=True, capture_output=True, text=True, timeout=10)
        listing = subprocess.run(["dpkg-deb", "--contents", package], check=True, capture_output=True, text=True, timeout=10)
        self.assertIn("Package: org.example.field", info.stdout)
        self.assertIn("Architecture: amd64", info.stdout)
        self.assertIn("opt/org.example.field/resources/licenses/wgpu.txt", listing.stdout)
        self.assertIn("usr/share/applications/org.example.field.desktop", listing.stdout)
        self.assertNotIn("usr/share/pixmaps", listing.stdout)

    def test_macos_package_copies_verified_private_payload_with_metadata_on_both_targets(self):
        for arm in (False, True):
            with self.subTest(arm=arm):
                self.fixture("macos", arm)
                self.data["title"] = "Field & Notes"
                self.data["icon"] = "icons/greeting.txt"
                staged = self.root / self.data["target"]
                report = self.build(staged)
                manifest = (staged / "bundle.json").read_bytes()
                expected = hashlib.sha256(manifest).hexdigest()
                data = b"xar!" + bytes(28)  # runner fixture token, not a real package

                def fake(argv, *, check, cwd, env, stdin, timeout):
                    self.assertEqual(argv[0], "/usr/bin/pkgbuild")
                    self.assertTrue(check)
                    self.assertEqual(stdin, subprocess.DEVNULL)
                    self.assertEqual(timeout, 600)
                    self.assertEqual(set(env), {"PATH", "HOME", "TMPDIR", "LC_ALL"})
                    self.assertEqual(env["HOME"], str(cwd))
                    self.assertEqual(cwd.parent, self.root)
                    payload = Path(argv[argv.index("--root") + 1])
                    self.assertEqual(payload.parent, cwd)
                    self.assertNotEqual(payload, staged)
                    self.assertEqual(stage.verify(payload, expected), report)
                    self.assertEqual((payload / "bundle.json").read_bytes(), manifest)
                    self.assertEqual((payload / report["icon"]).read_bytes(), b"hello")
                    gpu = report["providers"]["wgpu"]
                    self.assertEqual((payload / gpu["license"]).read_bytes(), b"wgpu terms")
                    self.assertEqual((payload / gpu["file"]).read_bytes(), (staged / gpu["file"]).read_bytes())
                    self.assertEqual((payload / report["resources"] / "licenses/art.txt").read_bytes(), b"art license")
                    if os.name != "nt":
                        self.assertEqual(stat.S_IMODE((payload / report["entrypoint"]).stat().st_mode), 0o755)
                    info = plistlib.loads((payload / "Field.app/Contents/Info.plist").read_bytes())
                    self.assertEqual(info["CFBundleDisplayName"], "Field & Notes")
                    self.assertEqual(info["CFBundleIdentifier"], "org.example.field")
                    self.assertEqual(info["CFBundleVersion"], "1.2.3")
                    component = Path(argv[argv.index("--component-plist") + 1])
                    self.assertEqual(component.parent, cwd)
                    self.assertEqual(plistlib.loads(component.read_bytes()), [{
                        "RootRelativeBundlePath": "Field.app",
                        "BundleIsRelocatable": False,
                        "BundleHasStrictIdentifier": True,
                        "BundleOverwriteAction": "upgrade",
                    }])
                    self.assertEqual(argv[argv.index("--identifier") + 1], "org.example.field.pkg")
                    self.assertEqual(argv[argv.index("--version") + 1], "1.2.3")
                    self.assertEqual(argv[argv.index("--install-location") + 1], "/Applications/org.example.field")
                    for flag in ("--sign", "--scripts", "--timestamp", "--keychain"):
                        self.assertNotIn(flag, argv)
                    Path(argv[-1]).write_bytes(data)

                with mock.patch.object(stage, "_require_pkgbuild"):
                    artifact, checksum, source_sha = stage.macos_pkg(staged, self.root, expected, runner=fake)
                self.assertEqual(artifact.name, f"Field-1.2.3-{self.data['target']}.pkg")
                self.assertEqual(artifact.read_bytes(), data)
                self.assertEqual(checksum, hashlib.sha256(data).hexdigest())
                self.assertEqual(source_sha, expected)
                self.assertEqual(stage.verify(staged, expected), report)
                self.assertEqual(list(self.root.glob(".radish-pkg-*")), [])

    def test_macos_package_requires_trusted_tool_and_verified_stage_metadata(self):
        self.fixture("macos")
        report = self.build()
        runner = mock.Mock()
        with mock.patch.object(stage.sys, "platform", "linux"):
            with self.assertRaisesRegex(ValueError, "requires macOS"):
                stage.macos_pkg(self.out, self.root, runner=runner)
        with mock.patch.object(stage.sys, "platform", "darwin"), \
                mock.patch.object(stage, "_MACOS_PKGBUILD", self.root / "not-installed"):
            with self.assertRaisesRegex(ValueError, "missing trusted /usr/bin/pkgbuild"):
                stage.macos_pkg(self.out, self.root, runner=runner)
        linux = self.root / "linux-input"
        self.fixture("linux")
        self.build(linux)
        manifest = self.out / "bundle.json"
        with mock.patch.object(stage, "_require_pkgbuild"):
            with self.assertRaisesRegex(ValueError, "requires? a macOS stage"):
                stage.macos_pkg(linux, self.root, runner=runner)
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                stage.macos_pkg(self.out, self.root, "0" * 64, runner=runner)
            with self.assertRaisesRegex(ValueError, "outside the staged bundle"):
                stage.macos_pkg(self.out, self.out, runner=runner)
            for relative in ("Field.app/Contents/Info.plist", report["entrypoint"]):
                with self.subTest(relative=relative):
                    path = self.out / relative
                    original, raw = path.read_bytes(), manifest.read_bytes()
                    changed = original + b"\n"
                    path.write_bytes(changed)
                    updated = json.loads(raw)
                    updated["files"][relative] = hashlib.sha256(changed).hexdigest()
                    manifest.write_text(json.dumps(updated), encoding="utf-8")
                    try:
                        with self.assertRaisesRegex(ValueError, "generated launcher and Info.plist"):
                            stage.macos_pkg(self.out, self.root, runner=runner)
                    finally:
                        path.write_bytes(original)
                        manifest.write_bytes(raw)
        runner.assert_not_called()
        self.assertEqual(list(self.root.glob(".radish-pkg-*")), [])

    def test_macos_package_never_publishes_partial_or_replaces_existing_artifact(self):
        self.fixture("macos")
        self.build()
        expected = self.root / "Field-1.2.3-macos-x86_64.pkg"

        def interrupted(argv, **_):
            Path(argv[-1]).write_bytes(b"incomplete")
            raise subprocess.CalledProcessError(3, argv)

        def invalid(argv, **_):
            Path(argv[-1]).write_bytes(b"not a flat package")

        def output_race(argv, **_):
            Path(argv[-1]).write_bytes(b"xar!" + bytes(28))
            expected.write_bytes(b"keep the existing file")

        with mock.patch.object(stage, "_require_pkgbuild"):
            for runner, message in ((interrupted, "failed"), (invalid, "bounded flat package"),
                                    (mock.Mock(), "produced no package")):
                with self.subTest(message=message), self.assertRaisesRegex(ValueError, message):
                    stage.macos_pkg(self.out, self.root, runner=runner)
                self.assertFalse(expected.exists())
            with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                stage.macos_pkg(self.out, self.root, runner=output_race)
            self.assertEqual(expected.read_bytes(), b"keep the existing file")
            called = mock.Mock()
            with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                stage.macos_pkg(self.out, self.root, runner=called)
            called.assert_not_called()
        self.assertEqual(list(self.root.glob(".radish-pkg-*")), [])

    def test_macos_package_cli_does_not_accept_build_options(self):
        self.fixture("macos")
        self.build()
        command = [sys.executable, str(Path(stage.__file__).resolve()), "--macos-pkg", str(self.out), str(self.root)]
        result = subprocess.run([*command, "--build"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn("--macos-pkg does not take build options", result.stderr)
        self.assertEqual(list(self.root.glob("*.pkg")), [])

    def test_windows_msi_fixture_joins_each_verified_file_with_a_stable_component(self):
        namespace = {"w": stage._MSI_XMLNS}
        result_ids = {}
        for arm in (False, True):
            with self.subTest(arm=arm):
                self.fixture("windows", arm)
                self.data["title"] = "Field & Notes"
                target = self.data["target"]
                staged = self.root / target
                report = self.build(staged)
                digest = hashlib.sha256((staged / "bundle.json").read_bytes()).hexdigest()
                wix = self.root / "explicit tools" / "wix.exe"
                windows = self.root / "System"
                visited = []
                artifact_bytes = stage._MSI_CFB_HEADER + bytes(504)  # not a real MSI

                def fake(argv, **options):
                    visited.append(argv)
                    work = options["cwd"]
                    self.assertEqual(argv[0], str(wix))
                    self.assertTrue(options["check"])
                    self.assertEqual(options["stdin"], subprocess.DEVNULL)
                    self.assertEqual(work.parent, self.root)
                    self.assertEqual(options["env"]["PATH"], str(windows / "System32"))
                    self.assertEqual(options["env"]["USERPROFILE"], str(work))
                    self.assertEqual(options["env"]["DOTNET_CLI_TELEMETRY_OPTOUT"], "1")
                    self.assertNotIn("CARROT_WGPU_LIBRARY", options["env"])
                    if argv[1:] == ["--version"]:
                        return subprocess.CompletedProcess(argv, 0, stdout="4.0.6+test\n")
                    arch = "arm64" if arm else "x64"
                    self.assertEqual(argv[1:], [
                        "build", "-arch", arch, "-pdbtype", "none", "-intermediateFolder", "obj",
                        "-o", f"Field-1.2.3-{target}.msi", "package.wxs",
                    ])
                    payload = work / "payload"
                    self.assertEqual(stage.verify(payload, digest), report)
                    self.assertEqual((payload / report["entrypoint"]).read_bytes(),
                                     (staged / report["entrypoint"]).read_bytes())
                    self.assertEqual((payload / "resources/licenses/art.txt").read_bytes(), b"art license")
                    xml = ET.fromstring((work / "package.wxs").read_bytes())
                    package = xml.find("w:Package", namespace)
                    result_ids[arch] = package.attrib
                    self.assertEqual(package.attrib["Scope"], "perUser")
                    self.assertEqual(package.attrib["Version"], "1.2.3")
                    self.assertEqual(package.attrib["Manufacturer"], "Example Packaging")
                    self.assertEqual(package.attrib["Name"], f"Field & Notes ({arch})")
                    self.assertEqual(package.find("w:Media", namespace).attrib["EmbedCab"], "yes")
                    actual = {item.attrib["Source"].removeprefix("payload\\").replace("\\", "/")
                              for item in package.findall(".//w:File", namespace)}
                    self.assertEqual(actual, set(report["files"]) | {"bundle.json"})
                    file_ids = {item.attrib["Id"]: item.attrib["Name"] for item in package.findall(".//w:File", namespace)}
                    self.assertEqual(file_ids["RadishRun"], "run.cmd")
                    components = package.findall(".//w:Component", namespace)
                    markers = [item.find("w:RegistryValue", namespace).attrib for item in components]
                    self.assertEqual(len({item.attrib["Guid"] for item in components}), len(components))
                    self.assertTrue(all(marker["Root"] == "HKCU" and marker["KeyPath"] == "yes" for marker in markers))
                    refs = package.findall(".//w:ComponentRef", namespace)
                    self.assertEqual({item.attrib["Id"] for item in components}, {item.attrib["Id"] for item in refs})
                    shortcut = package.find(".//w:Shortcut", namespace).attrib
                    self.assertEqual(shortcut["Target"], "[#RadishRun]")
                    self.assertEqual(shortcut["WorkingDirectory"], "AppFiles")
                    self.assertEqual(shortcut["Advertise"], "no")
                    self.assertNotIn("Arguments", shortcut)
                    self.assertEqual(package.findall(".//w:CustomAction", namespace), [])
                    self.assertTrue(all(item.attrib["On"] == "uninstall"
                                        for item in package.findall(".//w:RemoveFolder", namespace)))
                    self.assertEqual(len(package.findall(".//w:RemoveFolder", namespace)),
                                     len(package.findall(".//w:Directory", namespace)))
                    (work / argv[-2]).write_bytes(artifact_bytes)

                with mock.patch.object(stage, "_msi_host", return_value=(staged, self.root, wix, windows)):
                    artifact, checksum, manifest_digest = stage.windows_msi(
                        staged, self.root, digest, wix=wix, manufacturer="Example Packaging", runner=fake,
                    )
                self.assertEqual(len(visited), 2)
                self.assertEqual(artifact.name, f"Field-1.2.3-{target}.msi")
                self.assertEqual(checksum, hashlib.sha256(artifact_bytes).hexdigest())
                self.assertEqual(manifest_digest, digest)
                self.assertEqual(stage.verify(staged), report)
                self.assertEqual(list(self.root.glob(".radish-msi-*")), [])
        self.assertNotEqual(result_ids["x64"]["ProductCode"], result_ids["arm64"]["ProductCode"])
        self.assertNotEqual(result_ids["x64"]["UpgradeCode"], result_ids["arm64"]["UpgradeCode"])

    def test_windows_msi_components_keep_identity_between_versions_and_reject_invalid_version(self):
        self.fixture("windows")
        report = self.build()
        files, directories = stage.inventory(self.out)
        ns = {"w": stage._MSI_XMLNS}

        def source(record):
            _, xml = stage._msi_authoring(record, directories, files, "Example Packaging")
            package = ET.fromstring(xml).find("w:Package", ns)
            components = {node.attrib["Id"]: node.attrib["Guid"] for node in package.findall(".//w:Component", ns)}
            return package.attrib, components

        old, old_components = source(report)
        new, new_components = source({**report, "version": "2.0.0"})
        self.assertEqual(old_components, new_components)
        self.assertEqual(old["UpgradeCode"], new["UpgradeCode"])
        self.assertNotEqual(old["ProductCode"], new["ProductCode"])
        with self.assertRaisesRegex(ValueError, "255.255.65535"):
            source({**report, "version": "256.0.0"})
        with self.assertRaisesRegex(ValueError, "three-part"):
            source({**report, "version": "1.2"})
        with self.assertRaisesRegex(ValueError, "plain ASCII label"):
            source({**report, "title": "Field 🌱"})
        with self.assertRaisesRegex(ValueError, "path not supported"):
            stage._msi_authoring(report, directories, [*files, "resources/assets/index [copy].txt"], "Example Packaging")

    def test_windows_msi_preflight_and_failed_or_raced_build_publish_nothing(self):
        self.fixture("windows")
        self.build()
        wix = self.root / "wix.exe"
        expected = self.root / "Field-1.2.3-windows-x86_64.msi"
        args = {"wix": wix, "manufacturer": "Example Packaging"}
        with mock.patch.object(stage.sys, "platform", "linux"):
            runner = mock.Mock()
            with self.assertRaisesRegex(ValueError, "requires a Windows host"):
                stage.windows_msi(self.out, self.root, runner=runner, **args)
            runner.assert_not_called()
        with mock.patch.object(stage, "_msi_host", return_value=(self.out, self.root, wix, self.root)):
            bad_version = mock.Mock(return_value=subprocess.CompletedProcess([], 0, stdout="5.0.0\n"))
            with self.assertRaisesRegex(ValueError, "requires stable WiX v4"):
                stage.windows_msi(self.out, self.root, runner=bad_version, **args)
            bad_version.assert_called_once()

            def interrupted(argv, **options):
                if argv[1] == "--version":
                    return subprocess.CompletedProcess(argv, 0, stdout="4.0.6\n")
                (options["cwd"] / expected.name).write_bytes(b"partial")
                raise subprocess.CalledProcessError(3, argv)

            def race(argv, **options):
                if argv[1] == "--version":
                    return subprocess.CompletedProcess(argv, 0, stdout="4.0.6\n")
                (options["cwd"] / expected.name).write_bytes(stage._MSI_CFB_HEADER + bytes(504))
                expected.write_bytes(b"keep")

            with self.assertRaisesRegex(ValueError, "WiX failed"):
                stage.windows_msi(self.out, self.root, runner=interrupted, **args)
            self.assertFalse(expected.exists())
            with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                stage.windows_msi(self.out, self.root, runner=race, **args)
            self.assertEqual(expected.read_bytes(), b"keep")
        self.assertEqual(list(self.root.glob(".radish-msi-*")), [])

    def test_windows_msi_cli_does_not_accept_app_build_options(self):
        self.fixture("windows")
        self.build()
        command = [sys.executable, str(Path(stage.__file__).resolve()), "--windows-msi",
                   str(self.out), str(self.root), "--build"]
        result = subprocess.run(command, capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn("--windows-msi does not take build options", result.stderr)
        self.assertEqual(list(self.root.glob("*.msi")), [])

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
        self.data["libraries"] = {"libfreetype.so.6": self.data["providers"]["wgpu"]}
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
        self.data["notices"] = {"WGPU.txt": "greeting"}
        self.rejected("conflicting destination")
        self.fixture("macos")
        self.data["name"] = "RUN"
        self.rejected("macOS launcher")

    def test_every_provider_is_optional_and_reserved(self):
        self.data["libraries"] = {"libwgpu_native.so": self.data["providers"].pop("wgpu")}
        self.rejected("reserved")
        self.data["libraries"] = {"libaux.so.3": {"file": str(self.app / "wgpu"), "version": "3.1",
                                                "license": "art-license"}}
        report = self.build()
        self.assertEqual(list(report["providers"]), ["accesskit"])
        self.assertEqual(report["libraries"]["libaux.so.3"]["file"], "lib/libaux.so.3")
        self.assertTrue((self.out / "resources/licenses/libaux.so.3.txt").exists())
        self.assertEqual(stage.verify(self.out), report)
        # The native window host needs no bundled library at all.
        self.data["providers"] = {}
        del self.data["libraries"]
        bare = self.root / "without providers"
        report = self.build(bare)
        self.assertEqual((report["providers"], report["libraries"]), ({}, {}))
        self.assertFalse((bare / "lib").exists())
        self.assertEqual(stage.verify(bare), report)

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
        gpu = report["providers"]["wgpu"]
        reject("incorrect file or license path", providers={"wgpu": {**gpu, "file": "../outside"}})
        reject("requires", providers={"wgpu": {**gpu, "version": "3.1.0"}})
        for key in ("bin/Field", "run", gpu["file"], gpu["license"]):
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
        replace("lib/libwgpu_native.so", header("linux"), "expected a thin")
        replace("resources/licenses/wgpu.txt", b"", "empty license")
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
        (self.app / "wgpu.notice").write_bytes(b"")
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
                'test -f "$RADISH_BUNDLE_MANIFEST"\n'
                'printf "%s\\n" "$1" "$PWD" "$RADISH_BUNDLE_MANIFEST"\n', encoding="utf-8")
            env = {"PATH": os.defpath, loader: "/wrong/developer/path", "RADISH_RESOURCES": "/wrong",
                   "RADISH_BUNDLE_MANIFEST": "/wrong/bundle.json"}
            launch = [str(dest / report["entrypoint"]), "two words"]
            result = subprocess.run(launch, cwd=self.app, env=env, check=True, capture_output=True, text=True)
            lines = result.stdout.splitlines()
            self.assertEqual(lines[:2], ["two words", str(self.app)])
            self.assertEqual(Path(lines[2]).resolve(), dest / "bundle.json")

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
        self.assertIn("accesskit: 0.24.0", result.stdout)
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


@unittest.skipIf(sys.version_info < (3, 11), "project staging uses tomllib")
class ProjectStaging(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.project = self.root / "my app"
        self.project.mkdir()
        self.manifest = self.project / "carrot.toml"
        self.output = self.root / "distribution with spaces"
        self.artifact = self.root / "prebuilt"
        self.target = "linux-x86_64"
        self.fixture()

    def fixture(self, system="linux", arch="x86_64"):
        self.target = f"{system}-{arch}"
        self.artifact.write_bytes(header(system, arch == "aarch64"))
        (self.project / "local-gpu").write_bytes(header(system, arch == "aarch64", True))
        (self.project / "GPU-LICENSE.txt").write_bytes(b"fixture GPU terms")
        (self.project / "icon.svg").write_bytes(b'<svg xmlns="http://www.w3.org/2000/svg"/>')
        self.text = f'''[package]
name = "field_notes"
version = "1.2.3"
edition = "2027"

[tool.radish]
identifier = "org.example.field-notes"
title = "Field Notes"
icon = "brand/app.svg"

[tool.radish.assets]
"brand/app.svg" = "icon.svg"

[tool.radish.targets.{self.target}.providers.wgpu]
file = "local-gpu"
version = "29.0.1.1"
license = "GPU-LICENSE.txt"
'''
        self.manifest.write_text(self.text, encoding="utf-8")

    def test_project_uses_package_metadata_assets_and_selected_provider(self):
        self.fixture("macos", "aarch64")
        report = stage.stage_project(self.manifest, self.output, self.target, executable=self.artifact)
        self.assertEqual(report["name"], "field_notes")
        self.assertEqual(report["version"], "1.2.3")
        self.assertEqual(report["identifier"], "org.example.field-notes")
        self.assertEqual(report["title"], "Field Notes")
        self.assertEqual(report["icon"], "field_notes.app/Contents/Resources/assets/brand/app.svg")
        self.assertEqual((self.output / report["icon"]).read_bytes(), (self.project / "icon.svg").read_bytes())
        self.assertEqual(set(report["providers"]), {"wgpu"})
        license_file = self.output / report["providers"]["wgpu"]["license"]
        self.assertEqual(license_file.read_bytes(), b"fixture GPU terms")
        info = plistlib.loads((self.output / "field_notes.app/Contents/Info.plist").read_bytes())
        self.assertEqual(info["CFBundleDisplayName"], "Field Notes")
        self.assertEqual(stage.verify(self.output), report)
        self.assertNotIn(str(self.root), (self.output / "bundle.json").read_text(encoding="utf-8"))
        self.assertFalse((self.project / "app.json").exists())

    def test_cli_packages_a_prebuilt_project_without_a_compiler(self):
        cmd = [sys.executable, stage.__file__, str(self.manifest), str(self.output), "--target", self.target,
               "--executable", str(self.artifact)]
        result = subprocess.run(cmd, check=True, capture_output=True, text=True, timeout=30)
        self.assertIn("Staged linux-x86_64:", result.stdout)
        self.assertEqual(stage.verify(self.output)["target"], self.target)

    def dist_cli(self, kind, *flags):
        scratch = self.root / "dist temporary files"
        scratch.mkdir(exist_ok=True)
        env = dict(os.environ, TMPDIR=str(scratch), TEMP=str(scratch), TMP=str(scratch))
        command = [sys.executable, stage.__file__, "--dist", kind, self.manifest, self.output,
                   "--target", self.target, "--executable", self.artifact, *flags]
        result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=30)
        self.assertEqual(list(scratch.iterdir()), [])
        self.assertEqual(list(self.output.glob(".radish-*")), [])
        return result

    def test_dist_archive_cli_matches_explicit_staging_for_all_targets(self):
        explicit = self.root / "explicit archives"
        explicit.mkdir()
        self.output.mkdir()
        for system in ("windows", "linux", "macos"):
            for arch in ("x86_64", "aarch64"):
                with self.subTest(system=system, arch=arch):
                    self.fixture(system, arch)
                    stage_path = self.root / self.target
                    stage.stage_project(self.manifest, stage_path, self.target, executable=self.artifact)
                    expected, checksum, manifest_digest = stage.archive(stage_path, explicit)
                    result = self.dist_cli("archive", "--sha256", manifest_digest)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn(f"Archive SHA-256: {checksum}", result.stdout)
                    self.assertIn(f"bundle.json SHA-256: {manifest_digest}", result.stdout)
                    artifact = self.output / expected.name
                    self.assertEqual(artifact.read_bytes(), expected.read_bytes())
        self.assertEqual(len(list(self.output.iterdir())), 6)

    def test_dist_deb_cli_matches_explicit_staging_for_both_linux_architectures(self):
        explicit = self.root / "explicit packages"
        explicit.mkdir()
        self.output.mkdir()
        for arch in ("x86_64", "aarch64"):
            with self.subTest(arch=arch):
                self.fixture("linux", arch)
                (self.project / "icon.png").write_bytes(fixture_png())
                self.manifest.write_text(self.text.replace("app.svg", "app.png").replace("icon.svg", "icon.png"),
                                         encoding="utf-8")
                stage_path = self.root / self.target
                stage.stage_project(self.manifest, stage_path, self.target, executable=self.artifact)
                expected, checksum, manifest_digest = stage.deb(stage_path, explicit, maintainer=_DEB_CONTACT,
                                                                depends=("libc6",))
                result = self.dist_cli("deb", "--sha256", manifest_digest, "--maintainer", _DEB_CONTACT,
                                       "--depends", "libc6")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"Debian package SHA-256: {checksum}", result.stdout)
                self.assertIn(f"bundle.json SHA-256: {manifest_digest}", result.stdout)
                artifact = self.output / expected.name
                self.assertEqual(artifact.read_bytes(), expected.read_bytes())
        self.assertEqual(len(list(self.output.iterdir())), 2)

    def test_dist_cli_rejects_wrong_target_pin_and_mode_and_never_overwrites(self):
        self.output.mkdir()
        for kind, flags, error in (
            ("archive", ("--sha256", "0" * 64), "bundle.json SHA-256 mismatch"),
            ("archive", ("--build",), "does not take --build or --carrot"),
            ("archive", ("--carrot", "unused"), "does not take --build or --carrot"),
            ("archive", ("--maintainer", _DEB_CONTACT), "are for --deb"),
            ("archive", ("--archive",), "not allowed with argument"),
            ("deb", (), "requires --maintainer"),
            ("deb", ("--maintainer", _DEB_CONTACT), "use a staged .png asset"),
        ):
            with self.subTest(kind=kind, flags=flags):
                result = self.dist_cli(kind, *flags)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(error, result.stderr)
                self.assertEqual(list(self.output.iterdir()), [])
        self.fixture("windows")
        result = self.dist_cli("deb", "--maintainer", _DEB_CONTACT)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("requires a Linux target", result.stderr)
        self.fixture()
        self.artifact.write_bytes(header("windows"))
        result = self.dist_cli("archive")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("expected a thin linux-x86_64 executable", result.stderr)
        self.assertEqual(list(self.output.iterdir()), [])

        self.fixture()
        result = self.dist_cli("archive")
        self.assertEqual(result.returncode, 0, result.stderr)
        artifact = self.output / "field_notes-1.2.3-linux-x86_64.tar.gz"
        previous = artifact.read_bytes()
        result = self.dist_cli("archive")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("refusing to overwrite", result.stderr)
        self.assertEqual(artifact.read_bytes(), previous)
        self.assertEqual(list(self.output.iterdir()), [artifact])

    def test_dist_does_not_clobber_an_artifact_created_after_the_name_check(self):
        self.output.mkdir()
        scratch = self.root / "dist temporary files"
        scratch.mkdir()
        publish = stage._publish_artifact
        for kind in ("archive", "deb"):
            with self.subTest(kind=kind):
                # No icon is required; this test targets the shared publisher.
                self.manifest.write_text(self.text.replace('icon = "brand/app.svg"\n', ""), encoding="utf-8")
                created = []

                def competing_publish(temporary, output):
                    with output.open("xb") as existing:
                        existing.write(b"published by another process")
                    created.append(output)
                    return publish(temporary, output)

                contact = _DEB_CONTACT if kind == "deb" else None
                with mock.patch.object(stage.tempfile, "tempdir", str(scratch)), \
                        mock.patch.object(stage, "_publish_artifact", side_effect=competing_publish):
                    with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                        stage.dist_project(self.manifest, self.output, self.target, executable=self.artifact,
                                           artifact_format=kind, maintainer=contact)
                self.assertEqual(len(created), 1)
                self.assertEqual(created[0].read_bytes(), b"published by another process")
                created[0].unlink()
                self.assertEqual(list(scratch.iterdir()), [])
                self.assertEqual(list(self.output.iterdir()), [])

    def test_dist_project_never_starts_a_subprocess_or_searches_for_a_tool(self):
        self.output.mkdir()
        with mock.patch.object(stage.subprocess, "Popen", side_effect=AssertionError("dist launched a tool")), \
                mock.patch.object(stage.shutil, "which", side_effect=AssertionError("dist searched for a tool")):
            artifact, digest, _ = stage.dist_project(self.manifest, self.output, self.target,
                                                     executable=self.artifact, artifact_format="archive")
        self.assertEqual(hashlib.sha256(artifact.read_bytes()).hexdigest(), digest)

    def test_explicit_build_uses_offline_release_and_stages_only_its_output(self):
        compiler = self.project / "local compiler"

        def compile_fixture(command, *, cwd, env, check):
            self.assertEqual(cwd, self.project)
            self.assertEqual(env["CARROT_OFFLINE"], "1")
            self.assertEqual(env["CARGO_NET_OFFLINE"], "true")
            self.assertEqual(command[:-1], [str(compiler), "build", ".", "--release", "--offline", "--target",
                                             "x86_64-unknown-linux-gnu", "-o"])
            self.assertFalse(check)
            self.assertFalse(self.output.exists())
            target = Path(command[-1])
            self.assertFalse(target.exists())
            target.write_bytes(header("linux"))
            self.built = target
            return subprocess.CompletedProcess(command, 0)

        with mock.patch.object(stage.shutil, "which", return_value=str(compiler)), \
                mock.patch.object(stage.subprocess, "run", side_effect=compile_fixture) as run:
            report = stage.stage_project(self.manifest, self.output, self.target, build=True, carrot=str(compiler))
            run.assert_called_once()
        self.assertFalse(self.built.exists())
        self.assertEqual((self.output / "bin/field_notes").read_bytes(), header("linux"))
        self.assertEqual(stage.verify(self.output), report)

    def test_invalid_project_inputs_fail_before_build_or_output_creation(self):
        for original, replacement, expected in (
            ('identifier = "org.example.field-notes"', '# missing ID', "missing identifier"),
            ('identifier = "org.example.field-notes"', 'identifier = "bad"', "invalid bundle identifier"),
            ('title = "Field Notes"', 'unexpected = "Field Notes"', "unknown unexpected"),
            ('version = "1.2.3"', 'version = "1.2.3-rc.1"', "numeric .tool.radish. version"),
            ('icon = "brand/app.svg"', 'icon = "missing.svg"', "icon must name a destination"),
            ('"brand/app.svg" = "icon.svg"', '"brand/app.svg" = "missing.svg"', "missing local file: missing.svg"),
            ('file = "local-gpu"', 'file = "missing.dll"', "wgpu.file: missing local file"),
            ('license = "GPU-LICENSE.txt"', 'license = "missing.txt"', "wgpu.license: missing local file"),
            (f"targets.{self.target}", "targets.haiku-x86_64", "unknown targets"),
        ):
            with self.subTest(expected=expected), mock.patch.object(stage.subprocess, "run") as run:
                self.manifest.write_text(self.text.replace(original, replacement), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, expected):
                    stage.stage_project(self.manifest, self.output, self.target, build=True)
                run.assert_not_called()
                self.assertFalse(self.output.exists())
        self.manifest.write_text(self.text, encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "missing .*targets.windows-x86_64"):
            stage.stage_project(self.manifest, self.output, "windows-x86_64", executable=self.artifact)
        (self.project / "local-gpu").write_bytes(header("windows", library=True))
        with mock.patch.object(stage.subprocess, "run") as run:
            with self.assertRaisesRegex(ValueError, "expected a thin linux-x86_64 shared library"):
                stage.stage_project(self.manifest, self.output, self.target, build=True)
            run.assert_not_called()
        self.assertFalse(self.output.exists())
        self.fixture()
        self.artifact.write_bytes(header("windows"))
        with self.assertRaisesRegex(ValueError, "expected a thin linux-x86_64 executable"):
            stage.stage_project(self.manifest, self.output, self.target, executable=self.artifact)
        self.assertFalse(self.output.exists())

    def test_failed_build_leaves_no_bundle_and_cleans_private_artifact(self):
        partial = []

        def build_failure(command, **_):
            artifact = Path(command[-1])
            artifact.write_bytes(b"partial build")
            partial.append(artifact)
            return subprocess.CompletedProcess(command, 7)

        with mock.patch.object(stage.shutil, "which", return_value="/local/carrot"), \
                mock.patch.object(stage.subprocess, "run", side_effect=build_failure):
            with self.assertRaisesRegex(ValueError, "offline Carrot build failed .exit 7."):
                stage.stage_project(self.manifest, self.output, self.target, build=True)
        self.assertFalse(partial[0].exists())
        self.assertFalse(self.output.exists())

    def test_verify_requires_icon_metadata_to_name_a_listed_asset(self):
        report = stage.stage_project(self.manifest, self.output, self.target, executable=self.artifact)
        report["icon"] = "resources/assets/not-listed.svg"
        (self.output / "bundle.json").write_text(json.dumps(report), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "icon must name a listed asset"):
            stage.verify(self.output)


if __name__ == "__main__":
    unittest.main()
