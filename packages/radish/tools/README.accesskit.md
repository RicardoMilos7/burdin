# Offline AccessKit C provider provisioning

`accesskit_provider.py` copies **audited local files**, verifies caller-trusted
SHA-256 digests and thin target headers, preserves the pinned upstream MIT
license, and emits the existing `stage.py` `file/version/license` entry. It never
downloads, installs a system package, builds code, loads a native library or opens
a window. Missing accessibility remains optional and does not disable rendering.

## Obtain the matching input deliberately

The C ABI is pinned to [AccessKit C 0.24.0, commit
`ce2ce6f463609c61b96f4b35bb7d85b609c15f1c`](https://github.com/AccessKit/accesskit-c/tree/ce2ce6f463609c61b96f4b35bb7d85b609c15f1c).
Do not confuse the C release with its separately versioned Rust platform crates.
Use an audited artifact from that source or build the trusted checkout yourself
with `cargo build --release --locked --offline` and already cached/vendored Rust
dependencies. Obtain the library digest from your trusted build/release record.
The helper does not run that build or invent a trusted checksum for you.

A declared version/commit plus a matching checksum is **not proof** of the
binary's origin, ABI or source provenance. The binary header check only detects
a wrong architecture/file type. Review platform dependencies and include their
required additional notices through staging's `notices` map.

## Provision

Create a manifest beside the audited inputs. This example's library digest is
intentionally a placeholder, not a purported official release checksum:

```json
{
  "format": 1,
  "provider": "accesskit-c",
  "version": "0.24.0",
  "source_commit": "ce2ce6f463609c61b96f4b35bb7d85b609c15f1c",
  "target": "linux-x86_64",
  "library": {
    "file": "libaccesskit.so",
    "sha256": "REPLACE_WITH_YOUR_INDEPENDENTLY_TRUSTED_64_HEX_DIGEST"
  },
  "license": {
    "file": "LICENSE-MIT",
    "sha256": "23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3"
  }
}
```

```sh
python3 packages/radish/tools/accesskit_provider.py input.json target/accesskit
python3 packages/radish/tools/accesskit_provider.py --verify target/accesskit
```

Six thin `linux`, `macos`, `windows` targets with `x86_64` or `aarch64` use the
same names and pins as Radish staging. The output must not already exist. A
failed copy, digest or header check leaves no partial output. Library size is
bounded to 256 MiB, the exact MIT license to 1 MiB and metadata to 64 KiB.
Verification rejects extra files, links and modified content. Preserve the
printed `provider.json` digest independently if you need to detect metadata
replacement too:

```sh
python3 packages/radish/tools/accesskit_provider.py --verify target/accesskit --sha256 TRUSTED_MANIFEST_DIGEST
```

## Stage deliberately

Copy the printed three-field object into JSON `providers.accesskit` or the
matching TOML `[tool.radish.targets.linux-x86_64.providers.accesskit]`. Its absolute
paths point to the provisioned library/license. Staging copies them into the
bundle, records their digests and points `CARROT_ACCESSKIT_LIBRARY` at that
bundle's file. Existing app manifests and the provider schema are unchanged.
Other GPU/font providers remain separate deliberate entries.

`stage.py --verify` and this helper do not run the executable or load providers.
They do not certify UI Automation, VoiceOver or AT-SPI announcements. Real native
adapter activation, naming/actions, focus, bounds and screen-reader behavior
remain per-platform verification steps.

## Explicit discovery diagnostics

`accesskit_provider_status()` inspects the last discovery result without
loading a provider. `probe_accesskit_provider()` explicitly attempts the
audited local library and checks the bridge's pinned symbol set, without
opening a window or creating an accessibility adapter. Its owned result separates
`NotProbed`, `InvalidPath`, `LoadFailed`, `MissingSymbol` and `Available`.
Failures can be retried after correcting the input. A loaded provider stays
resident for live-adapter safety; restart the process to change it.

```sh
carrot run packages/radish/examples/doctor.ct -- --accesskit
```

This command loads native code, so review the provider before running it.
Exit 0 means the required symbols loaded; it does not certify the binary's
version/origin, an attached adapter, assistive-client activation or spoken
output. With a live `Desktop`, `accessibility_diagnostics(host)` combines
provider discovery with that window's adapter state. `NativeRunner` exposes
the corresponding `accessibility_diagnostics()` method.

`python tests/check_accesskit_provider.py` runs offline integrity fixtures
and, on supported Linux hosts, a controlled mock's loader/retirement smoke.
It also verifies that the standard staged launcher selects the bundle's
mock provider over an inherited path. These tests never use a window, a real
AccessKit build, an OS accessibility service or a screen reader.
