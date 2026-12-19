# Radish CLI

A standalone distribution command written in Carrot. From a checkout with
a matching Carrot compiler and the official packages, install it offline
from the local source. This example uses its own install root and leaves
your shell configuration alone:

```sh
root="$PWD/.radish-cli"
CARROT_PACKAGES="$PWD/packages" carrot install --path packages/radish-cli \
  --offline --root "$root" --no-modify-path
"$root/bin/radish" --help
```

On Windows the installed binary is `bin/radish.exe`. The package does not
require Python to build or to run. The repository's existing Python staging
and installer commands remain available.

## Verify a staged app

```sh
"$root/bin/radish" verify dist/field_notes
"$root/bin/radish" verify dist/field_notes --sha256 DIGEST
```

`verify` reads a local directory containing `bundle.json`, checks the
declared app layout, and streams SHA-256 over every listed file. It fails
on missing, extra, changed, non-regular or non-portably named entries and
prints the manifest's SHA-256. To pin the exact manifest, replace `DIGEST`
with its independently saved 64 hexadecimal digits. Without that pin,
matching file and manifest edits are not detectable. An ordinary error
returns status 1; invalid command usage returns 2.

Use a caller-owned stage that stays unchanged throughout the operation.
The native verifier reads no manifest-supplied external paths, launches
no app, opens no provider, and writes nothing. It accepts at most 4,096
physical entries, 4 GiB of bytes and a 512 KiB manifest. A regular-file
status check is not protection against concurrent directory changes.
This is not a full replacement for the staging tool's binary-header,
permissions, hard-link and runtime-version checks, nor does it establish
authenticity, ABI compatibility or code-signing status.

## Archive a verified stage

```sh
mkdir -p packages-out
"$root/bin/radish" archive dist/field_notes packages-out
```

Give the command the same `--sha256 DIGEST` option to pin the manifest.
It rechecks the bytes it copies and writes a deterministic ZIP for Windows
or gzip-compressed tar for Linux and macOS. The output directory must exist
outside the stage. An existing artifact is never overwritten, and a failed
package does not leave a partial artifact at its final path. The command
prints both SHA-256 digests.

Archiving accepts up to 4,096 entries and 512 MiB of staged input. ZIP keeps
one member in memory at a time, capped at 64 MiB per file. The result is a
portable archive, not an installer; this command does not create a stage,
sign the app, or run it. Keep the local stage unchanged while it is read.

## Stage or package a prebuilt app from Linux

On a Linux host, read the settings and local providers from a project's
`carrot.toml` and stage its prebuilt application:

```sh
mkdir -p dist packages-out
"$root/bin/radish" stage field_notes/carrot.toml dist/field_notes \
  --target linux-x86_64 --executable /path/to/field_notes
"$root/bin/radish" dist field_notes/carrot.toml packages-out \
  --target linux-x86_64 --executable /path/to/field_notes
```

`stage` creates a new directory. `dist` stages privately and publishes a
portable archive in an existing output directory. Both support x86-64
and ARM64 prebuilts for Linux, Windows, and macOS. Windows targets
produce a ZIP; macOS targets build the staged `.app` layout and produce
a tar.gz, as do Linux targets. `dist` also accepts an
independently obtained `--sha256 DIGEST` pin for the generated manifest.
Use your own stable local source files and a trusted output directory.
Neither command builds, loads, or runs the executable or providers.
Project staging from a Windows or macOS host still uses the existing tooling.

## Pack an unsigned Debian package

```sh
"$root/bin/radish" deb dist/field_notes packages-out \
  --maintainer 'Field Notes Team <packaging@example.org>' --depends 'libc6'
```

Give `deb` an existing verified Linux stage. It creates an unsigned
`.deb` for amd64 or arm64, checks the launcher and ELF headers, and never
replaces an existing package. `--depends` accepts a literal dependency or
one version relation; repeat it for more dependencies. `--sha256 DIGEST`
can pin the staged manifest. An optional desktop icon must be a static
8-bit RGB or RGBA PNG, up to 512×512 and 2 MiB. The writer checks it,
strips ancillary metadata from the desktop icon, and preserves the
original asset in the app. Payload paths must fit portable ASCII ustar
names; use the existing Python Debian writer for other supported paths.
This command does not install or launch the app.

On Linux, use `dist --format deb` to take a prebuilt project straight to a
`.deb` without leaving a staging directory:

```sh
"$root/bin/radish" dist field_notes/carrot.toml packages-out \
  --target linux-x86_64 --executable /path/to/field_notes --format deb \
  --maintainer 'Field Notes Team <packaging@example.org>' --depends libc6
```

Without `--format deb`, `dist` still creates a portable archive.

To exercise the installed executable without running an app or provider:

```sh
sh packages/radish-cli/tests/check_verify.sh "$root/bin/radish"
sh packages/radish-cli/tests/check_verify.sh "$root/bin/radish" --archive
sh packages/radish-cli/tests/check_project_stage.sh "$root/bin/radish"
sh packages/radish-cli/tests/check_project_stage.sh "$root/bin/radish" --deb
sh packages/radish-cli/tests/check_windows_target.sh "$root/bin/radish"
sh packages/radish-cli/tests/check_macos_target.sh "$root/bin/radish"
```
