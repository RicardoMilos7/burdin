#!/usr/bin/env python3
"""Stage a Radish desktop application using only explicitly named local files.

Usage: python packages/radish/tools/stage.py app.json NEW_DIRECTORY
       python packages/radish/tools/stage.py --verify DIRECTORY [--sha256 DIGEST]
See spec/ui-platform.md for the manifest, supported targets and limitations.
"""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import plistlib
import re
import stat
import tempfile
import unicodedata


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
    root = path.parent.resolve(strict=True) if path.is_absolute() else base
    resolved = (base / path).resolve(strict=True)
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
    sdl = PROVIDERS[system]["sdl3"]
    lines = [
        "#!/bin/sh", "set -eu",
        'case "$0" in */*) here=${0%/*} ;; *) here=. ;; esac',
        f'root=$(CDPATH= cd -P -- "$here/{prefix}" && pwd -P)',
        '''case "$root" in *:*|*';'*) echo 'Invalid loader path' >&2; exit 1 ;; esac''',
        f'lib="$root/{libraries}"',
        f'''[ -f "$lib/{sdl}" ] || {{ echo 'Missing {sdl}' >&2; exit 1; }}''',
        f'export {search}="$lib" RADISH_RESOURCES="$root/{resources}"',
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


def plan(manifest):
    manifest = manifest.resolve(strict=True)
    base = manifest.parent
    data = json.loads(manifest.read_text(encoding="utf-8"), object_pairs_hook=unique)
    fields(data, "manifest", ("name", "identifier", "version", "target", "executable", "providers"),
           ("assets", "notices", "libraries"))
    system, arch, binary, lib, resources, entry = layout(data)
    name = data["name"]
    files = {}
    paths = {}

    def add(dest, source, executable=False):
        reserve(paths, dest)
        files[dest] = (source, executable)

    if system == "macos":
        add(f"{name}.app/Contents/Info.plist", plistlib.dumps({
            "CFBundleName": name, "CFBundleExecutable": "run", "CFBundleIdentifier": data["identifier"],
            "CFBundlePackageType": "APPL", "CFBundleVersion": data["version"], "CFBundleShortVersionString": data["version"],
        }))
    exe = local_file(base, data["executable"], "executable")
    check_binary(exe, system, arch, False)
    add(binary, exe, True)
    add(entry, launcher(system, name, data["providers"]), True)
    report = {key: data[key] for key in ("name", "version", "identifier", "target")}
    report.update(entrypoint=entry, resources=resources, providers={}, libraries={}, files={})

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
    return report, files


def stage(manifest, output):
    report, files = plan(manifest)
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


def verify(root, expected_sha256=None):
    """Check an immutable staged tree. Only an independent digest pins the manifest."""
    files, directories = inventory(root)
    require("bundle.json" in files, "missing bundle.json")
    raw = files.pop("bundle.json").read_bytes()
    if expected_sha256 is not None:
        require(hashlib.sha256(raw).hexdigest() == valid_digest(expected_sha256, "bundle.json"),
                "bundle.json SHA-256 mismatch")
    report = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
    fields(report, "bundle.json", ("name", "identifier", "version", "target", "providers", "libraries",
                                  "entrypoint", "resources", "files"))
    system, arch, binary, lib, resources, entry = layout(report)
    require(report["entrypoint"] == entry and report["resources"] == resources, "incorrect bundle layout")
    require(isinstance(report["files"], dict), "files must be an object")
    paths, digests = {}, {}
    for dest, digest in report["files"].items():
        reserve(paths, dest)
        digests[dest] = valid_digest(digest, dest)
    required = {binary, entry}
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
                digest.update(block)
        require(digest.hexdigest() == digests[dest], f"SHA-256 mismatch: {dest}")
        if dest == binary or dest in libraries:
            check_binary(path, system, arch, dest in libraries)
        if dest.startswith(f"{resources}/licenses/"):
            require(path.stat().st_size, f"empty license or notice: {dest}")
        if os.name != "nt" and system != "windows" and dest in (binary, entry):
            require(path.stat().st_mode & stat.S_IXUSR, f"not executable: {dest}")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", action="store_true", help="check a staged directory without running it")
    parser.add_argument("--sha256", help="trusted digest of bundle.json for --verify")
    parser.add_argument("source", type=Path, help="input manifest, or staged directory for --verify")
    parser.add_argument("output", nargs="?", type=Path, help="new directory when staging")
    args, unknown = parser.parse_known_args()
    if unknown:
        parser.error("--verify takes one directory" if args.verify else "expected MANIFEST NEW_DIRECTORY")
    try:
        if args.verify:
            require(args.output is None, "--verify takes one directory")
            result = verify(args.source, args.sha256)
            print(f"Verified {result['target']}: {len(result['files'])} files")
        else:
            require(args.output is not None and args.sha256 is None, "expected MANIFEST NEW_DIRECTORY")
            result = stage(args.source, args.output)
            print(f"Staged {result['target']}: {args.output / result['entrypoint']}")
            print("bundle.json SHA-256:", hashlib.sha256((args.output / "bundle.json").read_bytes()).hexdigest())
    except (OSError, ValueError, RuntimeError) as error:
        parser.error(str(error))
    for key in ("sdl3", "wgpu", "accesskit", "harfbuzz", "freetype"):
        runtime = result["providers"].get(key)
        print(f"{key}: " + (runtime["version"] if runtime else "not bundled (optional)"))
