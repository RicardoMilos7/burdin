#!/usr/bin/env python3
"""Stage a Radish desktop application using only explicitly named local files.

Usage: python packages/radish/tools/stage.py app.json NEW_DIRECTORY
       python packages/radish/tools/stage.py carrot.toml NEW_DIRECTORY --target TARGET --build
       python packages/radish/tools/stage.py carrot.toml NEW_DIRECTORY --target TARGET --executable LOCAL_FILE
       python packages/radish/tools/stage.py --dist archive carrot.toml OUTPUT_DIRECTORY --target TARGET --executable LOCAL_FILE
       python packages/radish/tools/stage.py --dist deb carrot.toml OUTPUT_DIRECTORY --target TARGET --executable LOCAL_FILE --maintainer 'Name <email>'
       python packages/radish/tools/stage.py --verify DIRECTORY [--sha256 DIGEST]
       python packages/radish/tools/stage.py --archive DIRECTORY OUTPUT_DIRECTORY [--sha256 DIGEST]
       python packages/radish/tools/stage.py --deb DIRECTORY OUTPUT_DIRECTORY --maintainer 'Name <email>'
       python packages/radish/tools/stage.py --macos-pkg DIRECTORY OUTPUT_DIRECTORY [--sha256 DIGEST]
       python packages/radish/tools/stage.py --windows-msi DIRECTORY OUTPUT_DIRECTORY --wix LOCAL_WIX_EXE --manufacturer NAME
Project TOML mode needs Python 3.11+. Building is explicit, offline, and for trusted projects only.
See spec/ui-platform.md for the manifest, supported targets and limitations.
"""

import argparse
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import unicodedata
import uuid
import xml.etree.ElementTree as ET
import zipfile
import zlib


# Names are the lookup contract of carrot_ui.c, carrot_gpu.c and the
# AccessKit adapter. Never let a transitive dependency shadow a provider.
PROVIDERS = {
    "linux": {"sdl3": "libSDL3.so.0", "wgpu": "libwgpu_native.so", "accesskit": "libaccesskit-0.24.0.so",
              "harfbuzz": "libharfbuzz.so.0", "freetype": "libfreetype.so.6"},
    "macos": {"sdl3": "libSDL3.dylib", "wgpu": "libwgpu_native.dylib", "accesskit": "libaccesskit-0.24.0.dylib",
              "harfbuzz": "libharfbuzz.0.dylib", "freetype": "libfreetype.6.dylib"},
    "windows": {"sdl3": "SDL3.dll", "wgpu": "wgpu_native.dll", "accesskit": "accesskit-0.24.0.dll",
                "harfbuzz": "harfbuzz.dll", "freetype": "freetype.dll"},
}
PINS = {"wgpu": "29.0.1.1", "accesskit": "0.24.0"}
FONT_PROVIDERS = {"harfbuzz", "freetype"}
WINDOWS_FONT_NAMES = {"harfbuzz": {"harfbuzz.dll", "libharfbuzz-0.dll"},
                      "freetype": {"freetype.dll", "libfreetype-6.dll"}}
OVERRIDES = {"wgpu": "CARROT_WGPU_LIBRARY", "accesskit": "CARROT_ACCESSKIT_LIBRARY",
             "harfbuzz": "CARROT_HARFBUZZ_LIBRARY", "freetype": "CARROT_FREETYPE_LIBRARY"}
MACHINES = {
    "linux": {"x86_64": 62, "aarch64": 183},
    "macos": {"x86_64": 0x01000007, "aarch64": 0x0100000C},
    "windows": {"x86_64": 0x8664, "aarch64": 0xAA64},
}


TARGET_TRIPLES = {
    f"{system}-{arch}": f"{arch}-{suffix}"
    for system, suffix in (("linux", "unknown-linux-gnu"), ("macos", "apple-darwin"), ("windows", "pc-windows-msvc"))
    for arch in MACHINES[system]
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def provider_filename(system, key, runtime):
    default = PROVIDERS[system][key]
    if key not in FONT_PROVIDERS:
        return default
    require(isinstance(runtime, dict), f"{key} must be an object")
    name = runtime.get("loader_name", default)
    allowed = WINDOWS_FONT_NAMES[key] if system == "windows" else {default}
    require(isinstance(name, str) and name in allowed, f"invalid {key}.loader_name")
    return name


def reserved_providers(system):
    names = set(PROVIDERS[system].values())
    if system == "windows":
        names.update(name for aliases in WINDOWS_FONT_NAMES.values() for name in aliases)
    return {name.casefold() for name in names}


def unique(pairs):
    data = {}
    for key, value in pairs:
        require(key not in data, f"duplicate key: {key}")
        data[key] = value
    return data


def fields(obj, context, required=(), optional=()):
    require(isinstance(obj, dict), f"{context} must be an object")
    missing = set(required) - obj.keys()
    unexpected = obj.keys() - set(required) - set(optional)
    require(not missing, f"{context}: missing {', '.join(sorted(missing))}")
    require(not unexpected, f"{context}: unknown {', '.join(sorted(unexpected))}")


def text(value, field):
    require(isinstance(value, str) and value.strip() and "\0" not in value, f"invalid {field}")
    return value


def local_file(base, value, field):
    raw = text(value, field)
    require(not raw.replace("\\", "/").startswith("//"), f"{field}: expected a local file")
    path = Path(raw)
    # Relative paths are confined to the manifest tree, even through links.
    # An absolute path names a specific file, not a search directory.
    try:
        root = path.parent.resolve(strict=True) if path.is_absolute() else base
        resolved = (base / path).resolve(strict=True)
    except FileNotFoundError as error:
        raise ValueError(f"{field}: missing local file: {raw}") from error
    require(resolved.is_relative_to(root), f"{field}: input escapes {root}: {raw}")
    require(resolved.is_file(), f"{field}: not a regular file: {raw}")
    return resolved


def portable(path):
    # Apply the same restrictions on the staging host as on the target.
    for part in path.split("/"):
        require(part and not part.endswith((".", " "))
                and not re.search(r'[<>:"\\|?*\x00-\x1f]', part)
                and not re.fullmatch(r"CON|CONIN\$|CONOUT\$|PRN|AUX|NUL|COM[1-9¹²³]|LPT[1-9¹²³]",
                                     part.split(".")[0].rstrip(), re.I),
                f"unsafe destination: {path!r}")


def reserve(paths, dest):
    """Check file and parent names using the same rules when staging and verifying."""
    portable(dest)
    parts = dest.split("/")
    for index in range(1, len(parts) + 1):
        part = "/".join(parts[:index])
        folded = unicodedata.normalize("NFD", part.casefold())
        directory = index < len(parts)
        if folded in paths:
            require(directory and paths[folded] == (part, True), f"conflicting destination: {dest}")
        paths[folded] = (part, directory)


def check_binary(path, system, arch, library):
    """Check target and file type without loading or running foreign code."""
    machine = MACHINES[system][arch]
    with path.open("rb") as source:
        header = source.read(64)
        if system == "linux":
            # A position-independent executable and an ordinary shared
            # object are both ET_DYN. Require an entry point for the app,
            # and a non-runnable object for the bundled libraries.
            kind = int.from_bytes(header[16:18], "little")
            entry = int.from_bytes(header[24:32], "little")
            shared = kind == 3 and entry == 0
            program = kind in (2, 3) and entry != 0
            ok = (len(header) == 64 and header.startswith(b"\x7fELF\x02\x01\x01")
                  and int.from_bytes(header[18:20], "little") == machine
                  and (shared if library else program))
        elif system == "macos":
            ok = (len(header) >= 32 and header.startswith(b"\xcf\xfa\xed\xfe")
                  and int.from_bytes(header[4:8], "little") == machine
                  and int.from_bytes(header[12:16], "little") == (6 if library else 2))
        else:
            offset = int.from_bytes(header[60:64], "little")
            source.seek(offset)
            pe = source.read(26)
            ok = (header.startswith(b"MZ") and offset >= 64 and len(pe) == 26 and pe.startswith(b"PE\0\0")
                  and int.from_bytes(pe[4:6], "little") == machine and pe[24:26] == b"\x0b\x02"
                  and pe[22] & 0x02 and bool(pe[23] & 0x20) == library)
    kind = "shared library" if library else "executable"
    require(ok, f"expected a thin {system}-{arch} {kind}: {path}")


def launcher(system, name, providers):
    if system == "windows":
        lines = [
            "@echo off", "setlocal DisableDelayedExpansion",
            'set "RADISH_RESOURCES=%~dp0resources"',
            'set "RADISH_BUNDLE_MANIFEST=%~dp0bundle.json"',
            'if not exist "%~dp0SDL3.dll" (echo Missing SDL3.dll 1>&2 & exit /b 1)',
        ]
        for key, env in OVERRIDES.items():
            value = "%~dp0" + provider_filename(system, key, providers[key]) if key in providers else ""
            lines.append(f'set "{env}={value}"')
        lines.extend([f'"%~dp0{name}.exe" %*', "exit /b %errorlevel%"])
        return ("\r\n".join(lines) + "\r\n").encode()

    mac = system == "macos"
    prefix = "../" if mac else "./"
    libraries = "Frameworks" if mac else "lib"
    resources = "Resources" if mac else "resources"
    binary = "MacOS" if mac else "bin"
    search = "DYLD_LIBRARY_PATH" if mac else "LD_LIBRARY_PATH"
    manifest = "../../bundle.json" if mac else "bundle.json"
    sdl = PROVIDERS[system]["sdl3"]
    lines = [
        "#!/bin/sh", "set -eu",
        'case "$0" in */*) here=${0%/*} ;; *) here=. ;; esac',
        f'root=$(CDPATH= cd -P -- "$here/{prefix}" && pwd -P)',
        '''case "$root" in *:*|*';'*) echo 'Invalid loader path' >&2; exit 1 ;; esac''',
        f'lib="$root/{libraries}"',
        f'''[ -f "$lib/{sdl}" ] || {{ echo 'Missing {sdl}' >&2; exit 1; }}''',
        f'export {search}="$lib" RADISH_RESOURCES="$root/{resources}"',
        f'export RADISH_BUNDLE_MANIFEST="$root/{manifest}"',
    ]
    for key, env in OVERRIDES.items():
        filename = provider_filename(system, key, providers[key]) if key in providers else ""
        lines.append(f'export {env}="$lib/{filename}"' if filename else f"unset {env}")
    lines.append(f'exec "$root/{binary}/{name}" "$@"')
    return ("\n".join(lines) + "\n").encode()


def layout(data):
    name = text(data["name"], "name")
    require(re.fullmatch(r"[A-Za-z][A-Za-z0-9_-]{0,62}", name), "name must be a portable app slug")
    portable(name)
    identifier = text(data["identifier"], "identifier")
    require(re.fullmatch(r"[a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)+", identifier), "invalid bundle identifier")
    version = text(data["version"], "version")
    require(re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", version), "expected a numeric app version")
    system, _, arch = text(data["target"], "target").partition("-")
    require(system in MACHINES and arch in MACHINES[system], f"unsupported target: {data['target']}")
    providers = data["providers"]
    fields(providers, "providers", ("sdl3",), PROVIDERS[system].keys() - {"sdl3"})
    if system == "macos":
        contents = f"{name}.app/Contents"
        binary, lib, resources = f"{contents}/MacOS/{name}", f"{contents}/Frameworks", f"{contents}/Resources"
        entry = f"{contents}/MacOS/run"
        require(name.casefold() != "run", "conflicting destination: macOS launcher is named run")
    elif system == "windows":
        binary, lib, resources, entry = f"{name}.exe", "", "resources", "run.cmd"
    else:
        binary, lib, resources, entry = f"bin/{name}", "lib", "resources", "run"

    return system, arch, binary, lib, resources, entry


def runtimes(data, system, lib, resources):
    def metadata(group, key, filename, runtime):
        font_provider = group == "providers" and key in FONT_PROVIDERS
        fields(runtime, key, ("file", "version", "license"), ("loader_name",) if font_provider else ())
        declared = text(runtime["version"], f"{key}.version")
        if group == "providers":
            if key == "sdl3":
                require(re.fullmatch(r"3\.[0-9]+\.[0-9]+", declared) and int(declared.split(".")[1]) >= 2,
                        "sdl3 requires 3.2.0 or newer in 3.x")
            elif key in PINS:
                require(declared == PINS[key], f"{key} requires version {PINS[key]}")
            elif key == "freetype":
                require(re.fullmatch(r"2\.[0-9]+(?:\.[0-9]+)?", declared), "freetype requires a declared 2.x version")
            else:
                require(re.fullmatch(r"[0-9]+\.[0-9]+(?:\.[0-9]+)?", declared),
                        "harfbuzz requires a declared numeric version")
        path = f"{lib}/{filename}" if lib else filename
        license_path = f"{resources}/licenses/{key}.txt"
        result = {"version": declared, "file": path, "license": license_path}
        if font_provider:
            result["loader_name"] = filename
        return group, key, result

    for key, runtime in data["providers"].items():
        yield metadata("providers", key, provider_filename(system, key, runtime), runtime)
    libraries = data.get("libraries", {})
    require(isinstance(libraries, dict), "libraries must be an object")
    suffix = {"linux": r"\.so(?:\.[0-9]+)*", "macos": r"\.dylib", "windows": r"\.dll"}[system]
    for filename, runtime in libraries.items():
        require(re.fullmatch(r"[a-zA-Z0-9_.+-]+" + suffix, filename, flags=re.I), f"invalid library: {filename}")
        require(filename.casefold() not in reserved_providers(system),
                f"{filename} is reserved for providers")
        yield metadata("libraries", filename, filename, runtime)


def validate_title(value):
    title = text(value, "title")
    require(len(title) <= 128 and not any(unicodedata.category(char) == "Cc" for char in title),
            "title must be at most 128 characters and contain no control characters")
    return title


def _macos_info_plist(name, identifier, version, title=None):
    info = {
        "CFBundleName": name, "CFBundleExecutable": "run", "CFBundleIdentifier": identifier,
        "CFBundlePackageType": "APPL", "CFBundleVersion": version, "CFBundleShortVersionString": version,
    }
    if title is not None:
        info["CFBundleDisplayName"] = title
    return plistlib.dumps(info)


def plan(manifest):
    """Legacy JSON continues to use the same local-only staging plan."""
    manifest = manifest.resolve(strict=True)
    data = json.loads(manifest.read_text(encoding="utf-8"), object_pairs_hook=unique)
    return plan_data(data, manifest.parent)


def plan_data(data, base, *, has_executable=True):
    fields(data, "manifest", ("name", "identifier", "version", "target", "executable", "providers"),
           ("assets", "notices", "libraries", "title", "icon"))
    system, arch, binary, lib, resources, entry = layout(data)
    name = data["name"]
    files = {}
    paths = {}

    def add(dest, source, executable=False):
        reserve(paths, dest)
        files[dest] = (source, executable)

    title = validate_title(data["title"]) if "title" in data else None
    if system == "macos":
        add(f"{name}.app/Contents/Info.plist", _macos_info_plist(name, data["identifier"], data["version"], title))
    if has_executable:
        exe = local_file(base, data["executable"], "executable")
        check_binary(exe, system, arch, False)
        add(binary, exe, True)
    else:
        # The production build uses the same collision checks before running a compiler.
        reserve(paths, binary)
    add(entry, launcher(system, name, data["providers"]), True)
    report = {key: data[key] for key in ("name", "version", "identifier", "target")}
    report.update(entrypoint=entry, resources=resources, providers={}, libraries={}, files={})
    if title is not None:
        report["title"] = title

    for group, key, metadata in runtimes(data, system, lib, resources):
        runtime = data[group][key]
        source = local_file(base, runtime["file"], f"{key}.file")
        check_binary(source, system, arch, True)
        notice = local_file(base, runtime["license"], f"{key}.license")
        require(notice.stat().st_size, f"empty license for {key}")
        add(metadata["file"], source)
        add(metadata["license"], notice)
        report[group][key] = metadata

    for group, dest in (("assets", "assets"), ("notices", "licenses")):
        inputs = data.get(group, {})
        require(isinstance(inputs, dict), f"{group} must be an object")
        for relative, value in inputs.items():
            source = local_file(base, value, relative)
            if group == "notices":
                require(source.stat().st_size, f"empty notice for {relative}")
            add(f"{resources}/{dest}/{relative}", source)
    if "icon" in data:
        icon = f"{resources}/assets/{text(data['icon'], 'icon')}"
        require(icon in files, "icon must name a destination declared in assets")
        report["icon"] = icon
    return report, files


def project_data(manifest, target, executable):
    """Read package metadata and explicit target providers without invoking a compiler."""
    require(target in TARGET_TRIPLES, f"unsupported target {target!r}; use one of {', '.join(TARGET_TRIPLES)}")
    try:
        import tomllib
    except ImportError as error:
        raise ValueError("staging carrot.toml requires Python 3.11 or newer; JSON works with Python 3.9+") from error
    require(manifest.is_file(), f"expected a local project manifest: {manifest}")
    with manifest.open("rb") as source:
        doc = tomllib.load(source)
    package = doc.get("package")
    require(isinstance(package, dict), "carrot.toml requires a [package] table")
    tool = doc.get("tool", {})
    require(isinstance(tool, dict), "expected a [tool.radish] table")
    radish = tool.get("radish")
    require(isinstance(radish, dict), "carrot.toml requires [tool.radish] metadata")
    fields(radish, "tool.radish", ("identifier",), ("name", "version", "title", "icon", "assets", "notices", "targets"))
    targets = radish.get("targets", {})
    require(isinstance(targets, dict), "tool.radish.targets must be a table")
    require(not targets.keys() - TARGET_TRIPLES.keys(),
            f"tool.radish.targets contains unknown targets: {', '.join(sorted(targets.keys() - TARGET_TRIPLES.keys()))}")
    context = f"tool.radish.targets.{target}"
    require(target in targets, f"missing [{context}.providers.sdl3]; declare a local SDL library, version, and license")
    selected = targets[target]
    fields(selected, context, ("providers",), ("libraries",))
    name = radish.get("name", package.get("name"))
    version = radish.get("version", package.get("version"))
    require(isinstance(version, str) and re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", version),
            "set a numeric [tool.radish] version if [package] version is missing, inherited, or pre-release")
    data = {"name": name, "version": version, "identifier": radish["identifier"], "target": target,
            "executable": str(executable), "providers": selected["providers"], "libraries": selected.get("libraries", {})}
    data.update({key: radish[key] for key in ("title", "icon", "assets", "notices") if key in radish})
    return data


def stage_project(manifest, output, target, *, executable=None, build=False, carrot=None):
    """Stage a project's existing executable, or explicitly invoke a trusted offline release build."""
    require((executable is not None) != build, "choose exactly one of --executable and --build")
    require(carrot is None or build, "--carrot requires --build")
    require(not os.path.lexists(output), f"refusing to overwrite {output}")
    manifest = manifest.resolve(strict=True)
    if not build:
        data = project_data(manifest, target, executable.absolute())
        return stage_plan(plan_data(data, manifest.parent), output)

    require(manifest.name == "carrot.toml", "--build expects the package's carrot.toml")
    data = project_data(manifest, target, "not-built-yet")
    plan_data(data, manifest.parent, has_executable=False)
    requested = carrot or os.environ.get("CARROT") or "carrot"
    compiler = shutil.which(requested)
    require(compiler is not None, f"Carrot compiler not found: {requested}; use --carrot with a local executable")
    compiler = str(Path(compiler).absolute())
    with tempfile.TemporaryDirectory(prefix="radish-build-") as temp:
        artifact = Path(temp).resolve() / ("app.exe" if target.startswith("windows-") else "app")
        command = [compiler, "build", ".", "--release", "--offline", "--target", TARGET_TRIPLES[target],
                   "-o", str(artifact)]
        offline = dict(os.environ, CARROT_OFFLINE="1", CARGO_NET_OFFLINE="true")
        result = subprocess.run(command, cwd=manifest.parent, env=offline, check=False)
        require(result.returncode == 0, f"offline Carrot build failed (exit {result.returncode}); see compiler output")
        data["executable"] = str(artifact)
        return stage_plan(plan_data(data, manifest.parent), output)


def stage(manifest, output):
    return stage_plan(plan(manifest), output)


def stage_plan(planned, output):
    report, files = planned
    require(not os.path.lexists(output), f"refusing to overwrite {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".radish-", dir=output.parent) as temp:
        root = Path(temp)
        for dest, (source, executable) in sorted(files.items()):
            path = root / dest
            path.parent.mkdir(parents=True, exist_ok=True)
            digest = hashlib.sha256()
            with (source.open("rb") if isinstance(source, Path) else io.BytesIO(source)) as src, path.open("xb") as out:
                for block in iter(lambda: src.read(1024 * 1024), b""):
                    out.write(block)
                    digest.update(block)
            path.chmod(0o755 if executable else 0o644)
            report["files"][dest] = digest.hexdigest()
        (root / "bundle.json").write_bytes((json.dumps(report, indent=2, sort_keys=True) + "\n").encode())
        root.chmod(0o755)
        require(not os.path.lexists(output), f"refusing to overwrite {output}")
        root.rename(output)
    return report


def inventory(root):
    """Walk physical entries, never paths supplied by the bundle manifest."""
    files, directories = {}, set()
    pending = [root]
    while pending:
        path = pending.pop()
        info = path.lstat()
        relative = path.relative_to(root).as_posix()
        require(not stat.S_ISLNK(info.st_mode)
                and not (getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT),
                f"link or reparse point: {relative}")
        if stat.S_ISDIR(info.st_mode):
            if path != root:
                directories.add(relative)
            pending.extend(path.iterdir())
        else:
            require(path != root, "expected a staged directory")
            require(stat.S_ISREG(info.st_mode), f"not a regular file: {relative}")
            require(info.st_nlink == 1, f"hard link: {relative}")
            files[relative] = path
    return files, directories


def valid_digest(value, label):
    require(isinstance(value, str) and re.fullmatch(r"[0-9A-Fa-f]{64}", value), f"invalid SHA-256: {label}")
    return value.lower()


def _verified_tree(root, expected_sha256=None, *, limits=None):
    """Return the verified manifest snapshot and physical tree for packaging."""
    files, directories = inventory(root)
    require("bundle.json" in files, "missing bundle.json")
    remaining = None
    if limits is not None:
        max_entries, remaining, max_manifest = limits
        require(len(files) + len(directories) <= max_entries, "too many staged entries for the artifact")
        require(sum(path.stat().st_size for path in files.values()) <= remaining,
                "staged files exceed the artifact size limit")
        with open(files.pop("bundle.json"), "rb", opener=_archive_open) as source:
            info = os.fstat(source.fileno())
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "bundle.json is not an owned regular file")
            raw = source.read(max_manifest + 1)
        require(len(raw) <= max_manifest and len(raw) <= remaining, "bundle.json exceeds the artifact size limit")
        remaining -= len(raw)
    else:
        raw = files.pop("bundle.json").read_bytes()
    if expected_sha256 is not None:
        require(hashlib.sha256(raw).hexdigest() == valid_digest(expected_sha256, "bundle.json"),
                "bundle.json SHA-256 mismatch")
    report = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
    fields(report, "bundle.json", ("name", "identifier", "version", "target", "providers", "libraries",
                                  "entrypoint", "resources", "files"), ("title", "icon"))
    if "title" in report:
        validate_title(report["title"])
    system, arch, binary, lib, resources, entry = layout(report)
    require(report["entrypoint"] == entry and report["resources"] == resources, "incorrect bundle layout")
    require(isinstance(report["files"], dict), "files must be an object")
    paths, digests = {}, {}
    for dest, digest in report["files"].items():
        reserve(paths, dest)
        digests[dest] = valid_digest(digest, dest)
    required = {binary, entry}
    if "icon" in report:
        icon = text(report["icon"], "icon")
        require(icon.startswith(f"{resources}/assets/") and icon in digests, "icon must name a listed asset")
        required.add(icon)
    if system == "macos":
        required.add(f"{report['name']}.app/Contents/Info.plist")
    libraries = set()
    for group, key, metadata in runtimes(report, system, lib, resources):
        require(report[group][key] == metadata, f"incorrect file or license path: {key}")
        libraries.add(metadata["file"])
        required.update((metadata["file"], metadata["license"]))
    for dest in sorted(required | digests.keys() | files.keys()):
        require(dest in digests, f"unlisted file: {dest}")
        require(dest in files, f"missing file: {dest}")
        require(dest in required or dest.startswith((f"{resources}/assets/", f"{resources}/licenses/")),
                f"unexpected file: {dest}")
    expected_dirs = {name for name, directory in paths.values() if directory}
    require(directories == expected_dirs, f"unexpected directories: {sorted(directories - expected_dirs)}")
    for dest, path in files.items():
        digest = hashlib.sha256()
        with path.open("rb") as src:
            for block in iter(lambda: src.read(1024 * 1024), b""):
                if remaining is not None:
                    require(len(block) <= remaining, "staged files exceed the artifact size limit")
                    remaining -= len(block)
                digest.update(block)
        require(digest.hexdigest() == digests[dest], f"SHA-256 mismatch: {dest}")
        if dest == binary or dest in libraries:
            check_binary(path, system, arch, dest in libraries)
        if dest.startswith(f"{resources}/licenses/"):
            require(path.stat().st_size, f"empty license or notice: {dest}")
        if os.name != "nt" and system != "windows" and dest in (binary, entry):
            require(path.stat().st_mode & stat.S_IXUSR, f"not executable: {dest}")
    return report, raw, files, directories


def verify(root, expected_sha256=None):
    """Check an immutable staged tree. Only an independent digest pins the manifest."""
    report, _, _, _ = _verified_tree(root, expected_sha256)
    return report


class _ArchiveReader:
    """Hash the actual bytes copied by the ZIP or tar writer."""

    def __init__(self, source, size):
        self.source = source
        self.size = size
        self.digest = hashlib.sha256()
        self.copied = 0

    def read(self, size):
        block = self.source.read(min(size, self.size - self.copied))
        self.digest.update(block)
        self.copied += len(block)
        return block

    def verify(self, expected, relative):
        require(self.copied == self.size and not self.source.read(1)
                and self.digest.hexdigest() == expected, f"file changed while archiving: {relative}")


def _archive_open(path, flags):
    # A staged tree must stay immutable. On Unix also reject swapped final
    # symlinks and avoid blocking if a regular file is replaced with a FIFO.
    return os.open(path, flags | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0))


def _zip_entry(name, mode, directory, size=0):
    info = zipfile.ZipInfo(name + ("/" if directory else ""), (1980, 1, 1, 0, 0, 0))
    info.create_system = 3  # consistently record Unix mode bits, including on Windows
    info.external_attr = ((stat.S_IFDIR if directory else stat.S_IFREG) | mode) << 16
    if directory:
        info.external_attr |= 0x10  # DOS directory flag for Windows extractors
    info.compress_type = zipfile.ZIP_STORED if directory else zipfile.ZIP_DEFLATED
    info.file_size = size
    return info


def _write_archive_entries(writer, is_zip, prefix, files, directories, raw, digests, executables, *, limit=None):
    order = ["", *sorted(directories | files.keys() | {"bundle.json"})]
    for relative in order:
        name = f"{prefix}/{relative}" if relative else prefix
        directory = not relative or relative in directories
        mode = 0o755 if directory or relative in executables else 0o644
        if directory:
            if is_zip:
                writer.writestr(_zip_entry(name, mode, True), b"")
            else:
                info = tarfile.TarInfo(name)
                info.type = tarfile.DIRTYPE
                info.mode = mode
                writer.addfile(info)
            continue

        source = io.BytesIO(raw) if relative == "bundle.json" else open(files[relative], "rb", opener=_archive_open)
        with source:
            if relative == "bundle.json":
                size = len(raw)
            else:
                info = os.fstat(source.fileno())
                require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, f"not an owned file: {relative}")
                size = info.st_size
            if limit is not None:
                require(size <= limit, "staged files exceed the artifact size limit")
                limit -= size
            checked = _ArchiveReader(source, size)
            if is_zip:
                info = _zip_entry(name, mode, False, size)
                with writer.open(info, "w") as member:
                    shutil.copyfileobj(checked, member, length=1024 * 1024)
            else:
                info = tarfile.TarInfo(name)
                info.mode = mode
                info.size = size
                writer.addfile(info, checked)
            checked.verify(digests[relative], relative)


def _artifact_directory(output_directory):
    output_info = output_directory.lstat()
    require(stat.S_ISDIR(output_info.st_mode)
            and not (getattr(output_info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT),
            "expected an existing archive output directory, not a link")
    return output_directory.resolve(strict=True)


def _artifact_path(root, output_directory, filename):
    output_directory = _artifact_directory(output_directory)
    require(not output_directory.is_relative_to(root.resolve(strict=True)),
            "archive output directory must be outside the staged bundle")
    output = output_directory / filename
    require(not os.path.lexists(output), f"refusing to overwrite {output}")
    return output


def _publish_artifact(temporary, output):
    digest = hashlib.sha256()
    with temporary.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    try:
        if os.name == "nt":
            # Windows rename fails when the destination already exists.
            temporary.rename(output)
        else:
            # POSIX rename can overwrite an existing destination; a hard
            # link is atomic and fails even if the name appeared meanwhile.
            os.link(temporary, output)
    except FileExistsError as error:
        raise ValueError(f"refusing to overwrite {output}") from error
    except OSError as error:
        raise ValueError(f"cannot publish archive in {output.parent} without overwriting: {error}") from error
    return digest.hexdigest()


def archive(root, output_directory, expected_sha256=None):
    """Revalidate a staged app and publish a new, unsigned portable archive."""
    report, raw, files, directories = _verified_tree(root, expected_sha256)
    system, _, binary, _, _, entry = layout(report)
    prefix = f"{report['name']}-{report['version']}-{report['target']}"
    is_zip = system == "windows"
    filename = prefix + (".zip" if is_zip else ".tar.gz")
    require(len(filename) <= 255, "archive filename is too long; shorten the app version")
    portable(filename)

    output = _artifact_path(root, output_directory, filename)
    output_directory = output.parent

    manifest_sha256 = hashlib.sha256(raw).hexdigest()
    digests = {name: digest.lower() for name, digest in report["files"].items()}
    digests["bundle.json"] = manifest_sha256
    with tempfile.TemporaryDirectory(prefix=".radish-archive-", dir=output_directory) as work:
        temporary = Path(work) / filename
        if is_zip:
            with zipfile.ZipFile(temporary, "x") as writer:
                _write_archive_entries(writer, True, prefix, files, directories, raw, digests, (binary, entry))
        else:
            with temporary.open("xb") as stream, gzip.GzipFile(filename="", mode="wb", fileobj=stream, mtime=0) as zipped:
                with tarfile.open(fileobj=zipped, mode="w|", format=tarfile.PAX_FORMAT) as writer:
                    _write_archive_entries(writer, False, prefix, files, directories, raw, digests, (binary, entry))

        digest = _publish_artifact(temporary, output)
    return output, digest, manifest_sha256


# Debian binary package v2 (deb(5)). Bounds apply only to installer artifacts.
_DEB_ARCH = {"x86_64": "amd64", "aarch64": "arm64"}
_DEB_LIMITS = (32768, 4 * 1024**3, 8 * 1024**2)
_INSTALLER_ID = r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*(?:\.[a-z][a-z0-9]*(?:-[a-z0-9]+)*)+"
_DEB_DEPENDENCY = r"[a-z0-9][a-z0-9+.-]+(?: \((?:<<|<=|=|>=|>>) (?:[0-9]+:)?[0-9][A-Za-z0-9.+~-]*\))?"
_PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
_DEB_ICON_LIMIT = 2 * 1024**2


def _metadata_line(value, field, max_bytes):
    value = text(value, field)
    require(len(value.encode("utf-8")) <= max_bytes
            and not any(unicodedata.category(char) in {"Cc", "Cf", "Zl", "Zp"} for char in value),
            f"invalid {field}: expected bounded single-line text without controls")
    return value.strip()


def _debian_control(package, arch, version, title, maintainer, depends):
    maintainer = _metadata_line(maintainer, "maintainer", 240)
    require(re.fullmatch(r"[^<>]+ <[A-Za-z0-9][A-Za-z0-9.!_+%-]*@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+>", maintainer),
            "maintainer must be Name <email>")
    require(len(depends) <= 64, "too many Debian dependencies")
    for relation in depends:
        require(isinstance(relation, str) and len(relation) <= 128 and re.fullmatch(_DEB_DEPENDENCY, relation),
                "invalid Debian dependency; use a package name or name (relation version)")
    lines = [f"Package: {package}", f"Version: {version}", f"Architecture: {arch}",
             f"Maintainer: {maintainer}", "Section: x11", "Priority: optional"]
    if depends:
        lines.append("Depends: " + ", ".join(sorted(set(depends))))
    lines.extend((f"Description: {title}", " Desktop application packaged from a Radish stage."))
    return ("\n".join(lines) + "\n").encode("utf-8")


def _png_chunk(kind, payload):
    body = kind + payload
    return len(payload).to_bytes(4, "big") + body + zlib.crc32(body).to_bytes(4, "big")


def _static_icon_png(data):
    """Validate and repack a small static truecolor PNG, discarding ancillary metadata."""
    require(len(data) <= _DEB_ICON_LIMIT and data.startswith(_PNG_MAGIC),
            "Debian icon must be a PNG no larger than 2 MiB")
    cursor = len(_PNG_MAGIC)
    header = None
    compressed = bytearray()
    seen_idat = False
    after_idat = False
    for _ in range(1024):
        require(cursor + 12 <= len(data), "truncated Debian icon PNG")
        length = int.from_bytes(data[cursor:cursor + 4], "big")
        stop = cursor + 8 + length
        require(stop + 4 <= len(data), "truncated Debian icon PNG chunk")
        kind = data[cursor + 4:cursor + 8]
        chunk = data[cursor + 8:stop]
        require(re.fullmatch(rb"[A-Za-z]{4}", kind) and not (kind[2] & 32)
                and zlib.crc32(kind + chunk) == int.from_bytes(data[stop:stop + 4], "big"),
                "invalid Debian icon PNG chunk or checksum")
        if header is None:
            require(kind == b"IHDR" and length == 13, "Debian icon PNG requires an IHDR header")
            width = int.from_bytes(chunk[:4], "big")
            height = int.from_bytes(chunk[4:8], "big")
            depth, color, compression, filtering, interlace = chunk[8:]
            require(1 <= width <= 512 and 1 <= height <= 512 and depth == 8 and color in (2, 6)
                    and compression == filtering == interlace == 0,
                    "Debian icon must be non-interlaced 8-bit RGB or RGBA PNG, at most 512x512")
            row_bytes = 1 + width * (3 if color == 2 else 4)
            header = chunk
        elif kind == b"IDAT":
            require(not after_idat, "nonconsecutive Debian icon PNG data chunks")
            seen_idat = True
            compressed.extend(chunk)
        elif kind == b"IEND":
            require(length == 0 and stop + 4 == len(data) and compressed, "invalid Debian icon PNG ending")
            break
        else:
            # Omit metadata, but don't silently change animation or transparency.
            require(kind[0] & 32 and kind not in {b"acTL", b"fcTL", b"fdAT", b"tRNS"},
                    "Debian icon PNG needs static truecolor pixels with any alpha stored in RGBA")
            if seen_idat:
                after_idat = True
        cursor = stop + 4
    else:
        raise ValueError("too many Debian icon PNG chunks")
    expected = row_bytes * height
    inflater = zlib.decompressobj()
    try:
        scanlines = inflater.decompress(compressed, expected + 1)
    except zlib.error as error:
        raise ValueError("invalid compressed Debian icon PNG") from error
    require(len(scanlines) == expected and inflater.eof and not inflater.unused_data and not inflater.unconsumed_tail
            and all(value <= 4 for value in scanlines[::row_bytes]), "invalid Debian icon PNG scanlines")
    return (_PNG_MAGIC + _png_chunk(b"IHDR", header) + _png_chunk(b"IDAT", zlib.compress(scanlines, 9))
            + _png_chunk(b"IEND", b""))


def _debian_icon(files, report):
    relative = report["icon"]
    require(Path(relative).suffix.lower() == ".png", "use a staged .png asset for a Debian icon")
    with open(files[relative], "rb", opener=_archive_open) as source:
        info = os.fstat(source.fileno())
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "Debian icon is not an owned regular file")
        data = source.read(_DEB_ICON_LIMIT + 1)
    require(len(data) <= _DEB_ICON_LIMIT, "Debian icon PNG exceeds 2 MiB")
    require(hashlib.sha256(data).hexdigest() == report["files"][relative].lower(), "staged icon changed while packaging")
    return _static_icon_png(data)


def _deb_tar_entry(writer, name, payload=None):
    entry = tarfile.TarInfo(name)
    if payload is None:
        entry.type = tarfile.DIRTYPE
        entry.mode = 0o755
        writer.addfile(entry)
    else:
        entry.mode = 0o644
        entry.size = len(payload)
        writer.addfile(entry, io.BytesIO(payload))


def _deb_ar_member(stream, name, source, size):
    require(len(name) <= 15 and 0 <= size <= 9999999999, "Debian ar member is too large")
    stream.write(f"{name + '/':<16}{0:<12}{0:<6}{0:<6}{'100644':<8}{size:<10}`\n".encode("ascii"))
    shutil.copyfileobj(source, stream, length=1024 * 1024)
    if size % 2:
        stream.write(b"\n")


def deb(root, output_directory, expected_sha256=None, *, maintainer, depends=()):
    """Package a trusted immutable Linux stage. No installs, hooks or executables are run."""
    report, raw, files, directories = _verified_tree(root, expected_sha256, limits=_DEB_LIMITS)
    system, arch, binary, _, _, entry = layout(report)
    require(system == "linux", "Debian packages require a Linux stage")
    arch = _DEB_ARCH[arch]
    package = report["identifier"]
    require(len(package) <= 128 and re.fullmatch(_INSTALLER_ID, package),
            "Debian packages need a lowercase reverse-DNS bundle identifier")
    version = report["version"]
    require(len(version) <= 64, "Debian package version is too long")
    title = _metadata_line(report.get("title", report["name"]), "desktop title", 512)
    control = _debian_control(package, arch, version, title, maintainer, depends)
    prefix = f"opt/{package}"
    filename = f"{package}_{version}_{arch}.deb"
    portable(filename)
    output = _artifact_path(root, output_directory, filename)
    # Desktop execution can only target the existing, exactly generated launcher.
    # None of the display title, icon path, dependency values or input paths enter Exec.
    expected_launcher = hashlib.sha256(launcher(system, report["name"], report["providers"])).hexdigest()
    manifest_sha256 = hashlib.sha256(raw).hexdigest()
    digests = {name: digest.lower() for name, digest in report["files"].items()}
    digests["bundle.json"] = manifest_sha256
    require(digests[entry] == expected_launcher, "Debian packaging requires Radish's generated launcher; stage the app again")
    escaped_title = title.replace("\\", "\\\\")
    desktop = ["[Desktop Entry]", "Type=Application", f"Name={escaped_title}", f"Exec=/{prefix}/{entry}", "Terminal=false"]
    icon = _debian_icon(files, report) if "icon" in report else None
    icon_path = f"usr/share/pixmaps/{package}.png"
    if icon is not None:
        desktop.append(f"Icon=/{icon_path}")
    with tempfile.TemporaryDirectory(prefix=".radish-deb-", dir=output.parent) as work:
        control_gz = io.BytesIO()
        with gzip.GzipFile(filename="", mode="wb", fileobj=control_gz, mtime=0) as zipped:
            with tarfile.open(fileobj=zipped, mode="w|", format=tarfile.GNU_FORMAT, encoding="utf-8") as writer:
                _deb_tar_entry(writer, "./control", control)
        data_gz = Path(work) / "data.tar.gz"
        with data_gz.open("xb") as stream, gzip.GzipFile(filename="", mode="wb", fileobj=stream, mtime=0) as zipped:
            with tarfile.open(fileobj=zipped, mode="w|", format=tarfile.GNU_FORMAT, encoding="utf-8") as writer:
                _deb_tar_entry(writer, "opt")
                _write_archive_entries(writer, False, prefix, files, directories, raw, digests, (binary, entry),
                                       limit=_DEB_LIMITS[1])
                for folder in ("usr", "usr/share", "usr/share/applications"):
                    _deb_tar_entry(writer, folder)
                _deb_tar_entry(writer, f"usr/share/applications/{package}.desktop",
                               ("\n".join(desktop) + "\n").encode("utf-8"))
                if icon is not None:
                    _deb_tar_entry(writer, "usr/share/pixmaps")
                    _deb_tar_entry(writer, icon_path, icon)
        temporary = Path(work) / filename
        with temporary.open("xb") as stream, data_gz.open("rb") as data:
            stream.write(b"!<arch>\n")
            _deb_ar_member(stream, "debian-binary", io.BytesIO(b"2.0\n"), 4)
            control_size = control_gz.tell()
            control_gz.seek(0)
            _deb_ar_member(stream, "control.tar.gz", control_gz, control_size)
            _deb_ar_member(stream, "data.tar.gz", data, os.fstat(data.fileno()).st_size)
        digest = _publish_artifact(temporary, output)
    return output, digest, manifest_sha256


def dist_project(manifest, output_directory, target, *, executable, artifact_format,
                 expected_sha256=None, maintainer=None, depends=()):
    """Package one explicitly named prebuilt project without invoking any tools."""
    require(manifest.name == "carrot.toml", "--dist expects the package's carrot.toml")
    require(executable is not None, "--dist requires --executable")
    require(artifact_format in ("archive", "deb"), "--dist supports archive or deb")
    if artifact_format == "deb":
        require(target.startswith("linux-"), "--dist deb requires a Linux target")
        require(maintainer is not None, "--dist deb requires --maintainer 'Name <email>'")
    else:
        require(maintainer is None and not depends, "--maintainer and --depends are only for Debian packaging")
    if expected_sha256 is not None:
        expected_sha256 = valid_digest(expected_sha256, "bundle.json")

    # Fail before staging for an unavailable output directory. The existing
    # writers recheck the destination and exclusively publish the final file.
    output_directory = _artifact_directory(output_directory)
    with tempfile.TemporaryDirectory(prefix="radish-dist-") as work:
        staged = Path(work) / "stage"
        stage_project(manifest, staged, target, executable=executable, build=False)
        if artifact_format == "deb":
            return deb(staged, output_directory, expected_sha256, maintainer=maintainer, depends=depends)
        return archive(staged, output_directory, expected_sha256)


# pkgbuild consumes a local payload directory. Preserve the full outer
# stage: moving only the .app loses the launcher's sibling bundle.json.
_MACOS_PKGBUILD = Path("/usr/bin/pkgbuild")
_MACOS_PKG_LIMITS = (32768, 4 * 1024**3, 1024**2)
_MACOS_PKG_VERSION = r"(0|[1-9][0-9]{0,8})(\.(0|[1-9][0-9]{0,8})){2}"


def _require_pkgbuild():
    require(sys.platform == "darwin", "--macos-pkg requires macOS with preinstalled /usr/bin/pkgbuild")
    try:
        info = _MACOS_PKGBUILD.lstat()
    except OSError as error:
        raise ValueError("missing trusted /usr/bin/pkgbuild; use a Mac with Apple's packaging tool") from error
    require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and not (info.st_mode & 0o022)
            and os.access(_MACOS_PKGBUILD, os.X_OK), "expected Apple's executable /usr/bin/pkgbuild")


def _copy_installer_payload(payload, files, directories, raw, digests, executables, *, max_bytes):
    remaining = max_bytes - len(raw)
    payload.mkdir()
    payload.chmod(0o755)
    for relative in sorted(directories):
        directory = payload / relative
        directory.mkdir()
        directory.chmod(0o755)
    for relative, path in sorted(files.items()):
        target = payload / relative
        with open(path, "rb", opener=_archive_open) as source, target.open("xb") as out:
            info = os.fstat(source.fileno())
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, f"not an owned file: {relative}")
            require(info.st_size <= remaining, "staged files exceed the installer size limit")
            remaining -= info.st_size
            checked = _ArchiveReader(source, info.st_size)
            shutil.copyfileobj(checked, out, length=1024 * 1024)
            checked.verify(digests[relative], relative)
        target.chmod(0o755 if relative in executables else 0o644)
    manifest = payload / "bundle.json"
    manifest.write_bytes(raw)
    manifest.chmod(0o644)


def macos_pkg(root, output_directory, expected_sha256=None, *, runner=None):
    """Create an unsigned macOS component package from a trusted immutable stage.

    The injected runner is for fixture tests only. CLI execution always uses
    Apple's preinstalled absolute tool, never a PATH lookup or installer.
    """
    _require_pkgbuild()
    report, raw, files, directories = _verified_tree(root, expected_sha256, limits=_MACOS_PKG_LIMITS)
    system, _, binary, _, _, entry = layout(report)
    require(system == "macos", "macOS packages require a macOS stage")
    name, identifier, version = (report[key] for key in ("name", "identifier", "version"))
    require(len(identifier) <= 128 and re.fullmatch(_INSTALLER_ID, identifier),
            "macOS packages need a lowercase reverse-DNS bundle identifier")
    require(re.fullmatch(_MACOS_PKG_VERSION, version), "macOS packages need a three-part numeric version (e.g. 1.2.3)")
    app = f"{name}.app"
    filename = f"{name}-{version}-{report['target']}.pkg"
    portable(filename)
    output = _artifact_path(root, output_directory, filename)
    digests = {relative: digest.lower() for relative, digest in report["files"].items()}
    expected_launcher = hashlib.sha256(launcher(system, name, report["providers"])).hexdigest()
    expected_plist = hashlib.sha256(_macos_info_plist(name, identifier, version, report.get("title"))).hexdigest()
    require(digests[entry] == expected_launcher and digests[f"{app}/Contents/Info.plist"] == expected_plist,
            "macOS packaging requires Radish's generated launcher and Info.plist; stage the app again")
    run = subprocess.run if runner is None else runner
    manifest_digest = hashlib.sha256(raw).hexdigest()
    with tempfile.TemporaryDirectory(prefix=".radish-pkg-", dir=output.parent) as work_dir:
        work = Path(work_dir)
        payload = work / "payload"
        _copy_installer_payload(payload, files, directories, raw, digests, (binary, entry),
                                max_bytes=_MACOS_PKG_LIMITS[1])
        components = work / "components.plist"
        # A relocated app could otherwise lose its sibling manifest while an
        # existing installation is updated. Do not supply any script keys.
        components.write_bytes(plistlib.dumps([{
            "RootRelativeBundlePath": app,
            "BundleIsRelocatable": False,
            "BundleHasStrictIdentifier": True,
            "BundleOverwriteAction": "upgrade",
        }]))
        temporary = work / filename
        argv = [
            _MACOS_PKGBUILD.as_posix(), "--root", str(payload), "--component-plist", str(components),
            "--identifier", f"{identifier}.pkg", "--version", version,
            "--install-location", f"/Applications/{identifier}",
            # Override pkgbuild's implicit exclusions without filtering any
            # portable staged path. An actual .. component cannot reach here.
            "--filter", r"(^|/)\.\.(/|$)",
            str(temporary),
        ]
        environment = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": str(work), "TMPDIR": str(work),
                       "LC_ALL": "en_US.UTF-8"}
        try:
            run(argv, check=True, cwd=work, env=environment, stdin=subprocess.DEVNULL, timeout=600)
        except subprocess.CalledProcessError as error:
            raise ValueError(f"Apple pkgbuild failed (exit {error.returncode}); no artifact published") from error
        except subprocess.TimeoutExpired as error:
            raise ValueError("Apple pkgbuild timed out; no artifact published") from error
        require(os.path.lexists(temporary), "Apple pkgbuild produced no package")
        with open(temporary, "rb", opener=_archive_open) as package:
            info = os.fstat(package.fileno())
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
                    and 28 <= info.st_size <= _MACOS_PKG_LIMITS[1] + 64 * 1024**2
                    and package.read(4) == b"xar!", "Apple pkgbuild did not produce a bounded flat package")
        checksum = _publish_artifact(temporary, output)
    return output, checksum, manifest_digest


_MSI_ARCH = {"x86_64": "x64", "aarch64": "arm64"}
_MSI_LIMITS = (8192, 512 * 1024**2, 1024**2)
_MSI_VERSION = r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}"
_MSI_WIX_VERSION = r"4\.[0-9]+\.[0-9]+(?:\+[A-Za-z0-9.-]+)?"
_MSI_NAME = r"[A-Za-z0-9_][A-Za-z0-9 _.+-]{0,119}"
_MSI_LABEL = r"[A-Za-z0-9][A-Za-z0-9 &'()._+,-]{0,79}"
_MSI_NAMESPACE = uuid.UUID("9fe1a6a9-0fed-4f68-970c-0aa9da62ab6a")
_MSI_XMLNS = "http://wixtoolset.org/schemas/v4/wxs"
_MSI_CFB_HEADER = bytes.fromhex("d0cf11e0a1b11ae1")


def _msi_host(root, output, executable):
    """Accept an explicitly trusted, local WiX tool and non-reparse paths."""
    require(sys.platform == "win32", "--windows-msi requires a Windows host with a preinstalled WiX v4 tool")
    require(sys.version_info >= (3, 13), "--windows-msi requires Python 3.13+ for a private Windows work directory")
    import ctypes
    from ctypes import wintypes

    kernel32 = ctypes.WinDLL("kernel32.dll", winmode=0x00000800)  # LOAD_LIBRARY_SEARCH_SYSTEM32
    windows_dir = kernel32.GetSystemWindowsDirectoryW
    windows_dir.argtypes = [wintypes.LPWSTR, wintypes.UINT]
    windows_dir.restype = wintypes.UINT
    drive_type = kernel32.GetDriveTypeW
    drive_type.argtypes = [wintypes.LPCWSTR]
    drive_type.restype = wintypes.UINT

    def local_path(path, label, *, file=False):
        require(path.is_absolute() and re.fullmatch(r"[A-Za-z]:\\", path.anchor)
                and ".." not in path.parts and drive_type(path.anchor) == 3,  # DRIVE_FIXED
                f"{label} must be on an absolute local fixed-drive path")
        for parent in reversed(path.parents):
            info = parent.lstat()
            require(stat.S_ISDIR(info.st_mode) and not (info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT),
                    f"{label} has a link or reparse-point ancestor")
        info = path.lstat()
        require(not (info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)
                and (stat.S_ISREG(info.st_mode) if file else stat.S_ISDIR(info.st_mode)),
                f"{label} must be an existing {'file' if file else 'directory'}, not a link")
        return path

    require(executable.name.casefold() == "wix.exe", "choose a trusted, preinstalled absolute path to wix.exe")
    tool = local_path(executable, "WiX tool", file=True)
    buffer = ctypes.create_unicode_buffer(32768)
    length = windows_dir(buffer, len(buffer))
    require(0 < length < len(buffer), "cannot obtain the Windows system directory")
    system = local_path(Path(buffer.value), "Windows directory")
    source = local_path(root.absolute(), "staged directory")
    destination = local_path(output.absolute(), "output directory")
    volume_information = kernel32.GetVolumeInformationW
    volume_information.argtypes = [wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.DWORD, wintypes.LPDWORD,
                                   wintypes.LPDWORD, wintypes.LPDWORD, wintypes.LPWSTR, wintypes.DWORD]
    volume_information.restype = wintypes.BOOL
    flags = wintypes.DWORD()
    ok = volume_information(destination.anchor, None, 0, None, None, ctypes.byref(flags), None, 0)
    require(ok and (flags.value & 0x00000008), "MSI output volume must support Windows file ACLs")
    return source, destination, tool, system


def _msi_text(value, label):
    require(isinstance(value, str) and re.fullmatch(_MSI_LABEL, value) and not value.endswith((" ", ".")),
            f"{label} must be a plain ASCII label of at most 80 characters for MSI packaging")
    return value


def _msi_authoring(report, directories, files, manufacturer):
    """Make v4 authoring from the validated stage; never accept external WiX XML."""
    system, cpu, _, _, _, entry = layout(report)
    require(system == "windows", "MSI packages require a Windows stage")
    arch = _MSI_ARCH[cpu]
    identifier, version = report["identifier"], report["version"]
    require(len(identifier) <= 96 and re.fullmatch(_INSTALLER_ID, identifier),
            "MSI packages need a lowercase reverse-DNS bundle identifier of at most 96 characters")
    require(re.fullmatch(_MSI_VERSION, version), "MSI packages need a three-part numeric version (e.g. 1.2.3)")
    require(all(int(part) <= limit for part, limit in zip(version.split("."), (255, 255, 65535))),
            "MSI version parts must not exceed 255.255.65535")
    manufacturer = _msi_text(manufacturer, "manufacturer")
    title = _msi_text(report.get("title", report["name"]), "product title")
    portable(title + ".lnk")
    for relative in (*files, *directories):
        # WiX preprocessor, binder, and Windows Installer formatting are
        # separate from XML escaping. Do not pass their sigils or ambiguous
        # paths through authoring; the portable ZIP accepts more asset names.
        require(len(relative) <= 180 and all(re.fullmatch(_MSI_NAME, part) for part in relative.split("/")),
                f"path not supported by MSI packaging: {relative!r}; rename the asset or use --archive")

    def add(parent, element, **attrs):
        return ET.SubElement(parent, element, attrs)

    def guid(value):
        return "{" + str(value).upper() + "}"

    # An install location, registry view and item key path all belong to one
    # app/architecture/scope family. Keep GUIDs stable as bytes and versions
    # change; moving a file changes that component's identity.
    family = uuid.uuid5(_MSI_NAMESPACE, f"radish-msi-per-user-v1|{identifier}|{arch}")
    product = uuid.uuid5(family, f"product|{version}")
    directory_name = f"{identifier}-radish-{arch}"
    registry_key = rf"Software\Radish\Installer\{directory_name}"
    wix = ET.Element("Wix", {"xmlns": _MSI_XMLNS})
    package = add(wix, "Package", Name=f"{title} ({arch})", Manufacturer=manufacturer,
                  Language="1033", Version=version, Scope="perUser", Compressed="yes",
                  UpgradeCode=guid(family), ProductCode=guid(product))
    add(package, "MajorUpgrade", Schedule="afterInstallInitialize",
        DowngradeErrorMessage="A newer version of this app is already installed.")
    add(package, "Media", Id="1", Cabinet="radish.cab", EmbedCab="yes")
    local = add(package, "StandardDirectory", Id="LocalAppDataFolder")
    app = add(local, "Directory", Id="AppFiles", Name=directory_name)
    tree = {"": app}
    for relative in sorted(directories):
        parent, _, name = relative.rpartition("/")
        node_id = "D_" + uuid.uuid5(family, f"directory|{relative.casefold()}").hex
        tree[relative] = add(tree[parent], "Directory", Id=node_id, Name=name)
    menu = add(package, "StandardDirectory", Id="ProgramMenuFolder")
    shortcuts = add(menu, "Directory", Id="AppMenu", Name=directory_name)
    component_ids = []

    def component(parent, identity):
        value = uuid.uuid5(family, identity)
        component_id = "C_" + value.hex
        result = add(parent, "Component", Id=component_id, Guid=guid(value))
        # A profile folder component needs an HKCU registry key path, even
        # when the component installs a data file. These are installer-owned
        # markers, not user settings or application configuration.
        add(result, "RegistryValue", Root="HKCU", Key=registry_key, Name="r_" + value.hex,
            Type="integer", Value="1", KeyPath="yes")
        component_ids.append(component_id)
        return result

    for relative in sorted(files):
        parent, _, name = relative.rpartition("/")
        identity = f"file|{relative.casefold()}"
        item = component(tree[parent], identity)
        file_id = "RadishRun" if relative == entry else "F_" + uuid.uuid5(family, identity).hex
        source = "payload\\" + relative.replace("/", "\\")
        add(item, "File", Id=file_id, Name=name, Source=source)
    # Remove empty managed folders only. Leave unrelated files and user
    # settings alone. Application files themselves are removed via MSI.
    for relative, folder in reversed(list(tree.items())):
        item = component(folder, f"cleanup|{relative.casefold()}")
        add(item, "RemoveFolder", Id="Remove_" + folder.attrib["Id"], On="uninstall")
    shortcut = component(shortcuts, f"start-menu|{title.casefold()}")
    add(shortcut, "Shortcut", Id="RadishStart", Name=title, Target="[#RadishRun]",
        Advertise="no", WorkingDirectory="AppFiles")
    add(shortcut, "RemoveFolder", Id="RemoveAppMenu", On="uninstall")
    feature = add(package, "Feature", Id="App", Title=title, Level="1")
    for component_id in component_ids:
        add(feature, "ComponentRef", Id=component_id)
    return arch, ET.tostring(wix, encoding="utf-8", xml_declaration=True)


def windows_msi(root, output_directory, expected_sha256=None, *, wix, manufacturer, runner=None):
    """Generate an unsigned per-user MSI with a trusted preinstalled WiX v4."""
    root, output_directory, executable, system_directory = _msi_host(root, output_directory, wix)
    report, raw, files, directories = _verified_tree(root, expected_sha256, limits=_MSI_LIMITS)
    arch, authoring = _msi_authoring(report, directories, (*files, "bundle.json"), manufacturer)
    _, _, _, _, _, entry = layout(report)
    digests = {relative: digest.lower() for relative, digest in report["files"].items()}
    expected_launcher = hashlib.sha256(launcher("windows", report["name"], report["providers"])).hexdigest()
    require(digests[entry] == expected_launcher, "MSI packaging requires Radish's generated launcher; stage the app again")
    filename = f"{report['name']}-{report['version']}-{report['target']}.msi"
    portable(filename)
    output = _artifact_path(root, output_directory, filename)
    run = subprocess.run if runner is None else runner
    manifest_digest = hashlib.sha256(raw).hexdigest()
    with tempfile.TemporaryDirectory(prefix=".radish-msi-", dir=output.parent) as work_dir:
        work = Path(work_dir)
        environment = {
            "SystemRoot": str(system_directory), "WINDIR": str(system_directory),
            "PATH": str(system_directory / "System32"),
            "TEMP": str(work), "TMP": str(work), "USERPROFILE": str(work),
            "APPDATA": str(work), "LOCALAPPDATA": str(work), "DOTNET_CLI_HOME": str(work),
            "DOTNET_CLI_TELEMETRY_OPTOUT": "1", "DOTNET_NOLOGO": "1",
        }
        options = {"check": True, "cwd": work, "env": environment, "stdin": subprocess.DEVNULL}
        try:
            result = run([str(executable), "--version"], stdout=subprocess.PIPE, text=True, timeout=15, **options)
            require(re.fullmatch(_MSI_WIX_VERSION, result.stdout.strip()), "MSI packaging requires stable WiX v4")
            _copy_installer_payload(work / "payload", files, directories, raw, digests, (), max_bytes=_MSI_LIMITS[1])
            (work / "package.wxs").write_bytes(authoring)
            # No project/MSBuild restore, extensions, scripts, or additional
            # command-line options are accepted from the stage or CLI.
            run([str(executable), "build", "-arch", arch, "-pdbtype", "none", "-intermediateFolder", "obj",
                 "-o", filename, "package.wxs"], timeout=600, **options)
        except subprocess.CalledProcessError as error:
            raise ValueError(f"WiX failed (exit {error.returncode}); no MSI published") from error
        except subprocess.TimeoutExpired as error:
            raise ValueError("WiX timed out; no MSI published") from error
        temporary = work / filename
        require(os.path.lexists(temporary), "WiX produced no MSI")
        with open(temporary, "rb", opener=_archive_open) as stream:
            info = os.fstat(stream.fileno())
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
                    and not (getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)
                    and 512 <= info.st_size <= _MSI_LIMITS[1] + 64 * 1024**2
                    and stream.read(8) == _MSI_CFB_HEADER, "WiX did not produce a bounded MSI compound file")
        checksum = _publish_artifact(temporary, output)
    return output, checksum, manifest_digest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--dist", choices=("archive", "deb"), help="package a prebuilt carrot.toml project in one step")
    mode.add_argument("--verify", action="store_true", help="check a staged directory without running it")
    mode.add_argument("--archive", action="store_true", help="package a verified stage into a new portable archive")
    mode.add_argument("--deb", action="store_true", help="package a verified Linux stage into an unsigned .deb")
    mode.add_argument("--macos-pkg", action="store_true", help="build an unsigned .pkg from a verified macOS stage")
    mode.add_argument("--windows-msi", action="store_true", help="build an unsigned per-user MSI from a Windows stage")
    parser.add_argument("--wix", type=Path, help="explicit trusted absolute path to preinstalled wix.exe for MSI packaging")
    parser.add_argument("--manufacturer", help="manufacturer display label (required for --windows-msi)")
    parser.add_argument("--sha256", help="trusted digest of bundle.json for verification or packaging")
    parser.add_argument("--maintainer", help="Debian control contact, Name <email> (required for Debian packaging)")
    parser.add_argument("--depends", action="append", default=[], help="a literal Debian dependency (repeatable)")
    parser.add_argument("--target", choices=TARGET_TRIPLES, help="target used for carrot.toml staging")
    parser.add_argument("--build", action="store_true", help="build a trusted carrot.toml project offline in release mode")
    parser.add_argument("--executable", type=Path, help="prebuilt target executable for carrot.toml staging")
    parser.add_argument("--carrot", help="path to the local compiler for --build (default: CARROT or carrot on PATH)")
    parser.add_argument("source", type=Path, help="input manifest or already staged directory")
    parser.add_argument("output", nargs="?", type=Path, help="new staging directory or existing archive output directory")
    args, unknown = parser.parse_known_args()
    if unknown:
        parser.error("--dist expects CARROT_TOML OUTPUT_DIRECTORY" if args.dist else
                     "--verify takes one directory" if args.verify else
                     "--archive expects STAGED_DIRECTORY OUTPUT_DIRECTORY" if args.archive else
                     "--deb expects STAGED_DIRECTORY OUTPUT_DIRECTORY" if args.deb else
                     "--macos-pkg expects STAGED_DIRECTORY OUTPUT_DIRECTORY" if args.macos_pkg else
                     "--windows-msi expects STAGED_DIRECTORY OUTPUT_DIRECTORY" if args.windows_msi else
                     "expected MANIFEST NEW_DIRECTORY")
    try:
        require(args.deb or args.dist == "deb" or (args.maintainer is None and not args.depends),
                "--maintainer and --depends are for --deb or --dist deb")
        require(args.windows_msi or (args.wix is None and args.manufacturer is None),
                "--wix and --manufacturer are for --windows-msi")
        if args.dist:
            require(args.output is not None, "--dist expects CARROT_TOML OUTPUT_DIRECTORY")
            require(not args.build and args.carrot is None, "--dist does not take --build or --carrot")
            require(args.target is not None and args.executable is not None, "--dist requires --target and --executable")
            artifact, checksum, manifest_checksum = dist_project(
                args.source, args.output, args.target, executable=args.executable, artifact_format=args.dist,
                expected_sha256=args.sha256, maintainer=args.maintainer, depends=args.depends)
            print(f"Packaged: {artifact}")
            print(f"{'Archive' if args.dist == 'archive' else 'Debian package'} SHA-256: {checksum}")
            print(f"bundle.json SHA-256: {manifest_checksum}")
            sys.exit(0)
        elif args.windows_msi:
            require(args.output is not None, "--windows-msi expects STAGED_DIRECTORY OUTPUT_DIRECTORY")
            require(not (args.target or args.build or args.executable or args.carrot), "--windows-msi does not take build options")
            require(args.wix is not None and args.manufacturer is not None, "--windows-msi requires --wix and --manufacturer")
            artifact, checksum, manifest_checksum = windows_msi(args.source, args.output, args.sha256,
                                                               wix=args.wix, manufacturer=args.manufacturer)
            print(f"Packaged: {artifact}")
            print(f"Windows MSI SHA-256: {checksum}")
            print(f"bundle.json SHA-256: {manifest_checksum}")
            sys.exit(0)
        elif args.macos_pkg:
            require(args.output is not None, "--macos-pkg expects STAGED_DIRECTORY OUTPUT_DIRECTORY")
            require(not (args.target or args.build or args.executable or args.carrot), "--macos-pkg does not take build options")
            artifact, checksum, manifest_checksum = macos_pkg(args.source, args.output, args.sha256)
            print(f"Packaged: {artifact}")
            print(f"macOS package SHA-256: {checksum}")
            print(f"bundle.json SHA-256: {manifest_checksum}")
            sys.exit(0)
        elif args.deb:
            require(args.output is not None, "--deb expects STAGED_DIRECTORY OUTPUT_DIRECTORY")
            require(not (args.target or args.build or args.executable or args.carrot), "--deb does not take build options")
            require(args.maintainer is not None, "--deb requires --maintainer 'Name <email>'")
            artifact, checksum, manifest_checksum = deb(args.source, args.output, args.sha256,
                                                      maintainer=args.maintainer, depends=args.depends)
            print(f"Packaged: {artifact}")
            print(f"Debian package SHA-256: {checksum}")
            print(f"bundle.json SHA-256: {manifest_checksum}")
            sys.exit(0)
        elif args.archive:
            require(args.output is not None, "--archive expects STAGED_DIRECTORY OUTPUT_DIRECTORY")
            require(not (args.target or args.build or args.executable or args.carrot), "--archive does not take build options")
            artifact, checksum, manifest_checksum = archive(args.source, args.output, args.sha256)
            print(f"Archived: {artifact}")
            print(f"Archive SHA-256: {checksum}")
            print(f"bundle.json SHA-256: {manifest_checksum}")
            sys.exit(0)
        elif args.verify:
            require(args.output is None, "--verify takes one directory")
            require(not (args.target or args.build or args.executable or args.carrot), "--verify does not take build options")
            result = verify(args.source, args.sha256)
            print(f"Verified {result['target']}: {len(result['files'])} files")
        else:
            require(args.output is not None and args.sha256 is None, "expected MANIFEST NEW_DIRECTORY")
            if args.source.suffix.lower() == ".toml":
                require(args.target is not None, "carrot.toml staging requires --target")
                result = stage_project(args.source, args.output, args.target, executable=args.executable,
                                       build=args.build, carrot=args.carrot)
            else:
                require(not (args.target or args.build or args.executable or args.carrot),
                        "--target, --build, --executable and --carrot are for carrot.toml")
                result = stage(args.source, args.output)
            print(f"Staged {result['target']}: {args.output / result['entrypoint']}")
            print("bundle.json SHA-256:", hashlib.sha256((args.output / "bundle.json").read_bytes()).hexdigest())
    except (OSError, ValueError, RuntimeError) as error:
        parser.error(str(error))
    for key in ("sdl3", "wgpu", "accesskit", "harfbuzz", "freetype"):
        runtime = result["providers"].get(key)
        print(f"{key}: " + (runtime["version"] if runtime else "not bundled (optional)"))
