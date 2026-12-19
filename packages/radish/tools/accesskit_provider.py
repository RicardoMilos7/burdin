#!/usr/bin/env python3
"""Provision pinned AccessKit from audited local inputs, without running code.

  accesskit_provider.py INPUT.json NEW_DIRECTORY
  accesskit_provider.py --verify DIRECTORY [--sha256 TRUSTED_MANIFEST_DIGEST]

No network, build hook, package manager or native library load is performed.
Input SHA-256 values must come from the caller's trusted build/release record;
matching a caller-supplied digest is integrity evidence, not origin attestation.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile

import stage

VERSION = "0.24.0"
SOURCE = "ce2ce6f463609c61b96f4b35bb7d85b609c15f1c"
UPSTREAM = "https://github.com/AccessKit/accesskit-c/tree/" + SOURCE
LICENSE_SHA256 = "23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3"
MAX_LIBRARY = 256 * 1024 * 1024
MAX_LICENSE = 1024 * 1024
MAX_MANIFEST = 64 * 1024


def read_json(path):
    with path.open("rb") as source:
        payload = source.read(MAX_MANIFEST + 1)
    stage.require(len(payload) <= MAX_MANIFEST, "provider manifest exceeds 64 KiB")
    return json.loads(payload.decode("utf-8"), object_pairs_hook=stage.unique)


def metadata(data):
    stage.fields(data, "provider manifest", ("format", "provider", "version", "source_commit", "target", "library", "license"))
    stage.require(type(data["format"]) is int and data["format"] == 1, "expected provider format 1")
    stage.require(data["provider"] == "accesskit-c", "expected the accesskit-c provider")
    stage.require(data["version"] == VERSION, f"AccessKit C requires version {VERSION}")
    stage.require(data["source_commit"] == SOURCE, f"AccessKit C requires declared upstream commit {SOURCE}")
    stage.require(isinstance(data["target"], str), "expected a target string")
    system, _, arch = data["target"].partition("-")
    stage.require(system in stage.MACHINES and arch in stage.MACHINES[system], "unsupported AccessKit target")
    stage.require(stage.PINS["accesskit"] == VERSION, "AccessKit provider/staging pin mismatch")
    for key in ("library", "license"):
        stage.fields(data[key], key, ("file", "sha256"))
        stage.text(data[key]["file"], key + ".file")
        stage.valid_digest(data[key]["sha256"], key + ".sha256")
    stage.require(data["license"]["sha256"].lower() == LICENSE_SHA256, "expected the pinned upstream MIT license digest")
    return system, arch, stage.PROVIDERS[system]["accesskit"]


def copy_verified(source, output, digest, limit):
    stage.require(0 < source.stat().st_size <= limit, f"input size outside 1..{limit}: {source}")
    actual = hashlib.sha256()
    count = 0
    with source.open("rb") as src, output.open("xb") as dst:
        for block in iter(lambda: src.read(1024 * 1024), b""):
            count += len(block)
            stage.require(count <= limit, f"input grew beyond its size limit: {source}")
            dst.write(block)
            actual.update(block)
    stage.require(count > 0 and actual.hexdigest() == digest.lower(), f"SHA-256 mismatch: {source}")
    output.chmod(0o644)


def provision(manifest, output):
    manifest = manifest.resolve(strict=True)
    data = read_json(manifest)
    system, arch, filename = metadata(data)
    base = manifest.parent
    library = stage.local_file(base, data["library"]["file"], "library.file")
    license_file = stage.local_file(base, data["license"]["file"], "license.file")
    stage.require(not os.path.lexists(output), f"refusing to overwrite {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".accesskit-", dir=output.parent) as temp:
        root = Path(temp)
        copy_verified(library, root / filename, data["library"]["sha256"], MAX_LIBRARY)
        copy_verified(license_file, root / "LICENSE.accesskit", LICENSE_SHA256, MAX_LICENSE)
        stage.check_binary(root / filename, system, arch, True)
        report = {**data, "library": {"file": filename, "sha256": data["library"]["sha256"].lower()},
                  "license": {"file": "LICENSE.accesskit", "sha256": LICENSE_SHA256}}
        (root / "provider.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        root.chmod(0o755)
        stage.require(not os.path.lexists(output), f"refusing to overwrite {output}")
        root.rename(output)
    return report


def verify(directory, trusted_digest=None):
    files, directories = stage.inventory(directory)
    stage.require(not directories and "provider.json" in files, "expected one flat provisioned provider directory")
    manifest = files["provider.json"]
    stage.require(manifest.stat().st_size <= MAX_MANIFEST, "provider manifest exceeds 64 KiB")
    if trusted_digest is not None:
        digest = stage.valid_digest(trusted_digest, "trusted manifest digest")
        stage.require(hashlib.sha256(manifest.read_bytes()).hexdigest() == digest, "provider.json SHA-256 mismatch")
    data = read_json(manifest)
    system, arch, filename = metadata(data)
    stage.require(data["library"]["file"] == filename and data["license"]["file"] == "LICENSE.accesskit", "incorrect provider output names")
    stage.require(files.keys() == {"provider.json", filename, "LICENSE.accesskit"}, "unexpected or missing provider file")
    for key, limit in (("library", MAX_LIBRARY), ("license", MAX_LICENSE)):
        source = files[data[key]["file"]]
        stage.require(0 < source.stat().st_size <= limit, f"invalid {key} size")
        actual = hashlib.sha256()
        count = 0
        with source.open("rb") as src:
            for block in iter(lambda: src.read(1024 * 1024), b""):
                count += len(block)
                stage.require(count <= limit, f"{key} grew beyond its size limit")
                actual.update(block)
        stage.require(actual.hexdigest() == data[key]["sha256"].lower(), f"SHA-256 mismatch: {key}")
    stage.check_binary(files[filename], system, arch, True)
    return data


def stage_entry(directory):
    data = verify(directory)
    directory = directory.resolve(strict=True)
    # Exactly the existing JSON/TOML stage schema. No load or implicit install.
    return {"file": str(directory / data["library"]["file"]), "version": VERSION,
            "license": str(directory / data["license"]["file"])}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", action="store_true", help="verify integrity/type only, without loading the provider")
    parser.add_argument("--sha256", help="independently trusted provider.json digest for --verify")
    parser.add_argument("source", type=Path)
    parser.add_argument("output", nargs="?", type=Path)
    args = parser.parse_args()
    try:
        if args.verify:
            stage.require(args.output is None, "--verify takes one directory")
            output = args.source
            report = verify(output, args.sha256)
        else:
            stage.require(args.output is not None and args.sha256 is None, "expected INPUT.json NEW_DIRECTORY")
            output = args.output
            report = provision(args.source, output)
        print(f"AccessKit C {VERSION}: {report['target']} integrity and file type verified; native loading not tested")
        print("Declared upstream:", UPSTREAM)
        print("provider.json SHA-256:", hashlib.sha256((output / "provider.json").read_bytes()).hexdigest())
        print("Stage providers.accesskit entry:")
        print(json.dumps(stage_entry(output), indent=2))
        print("Digest/source declarations are not origin, ABI or screen-reader attestation.")
    except (OSError, ValueError, RuntimeError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
