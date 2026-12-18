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

To exercise the installed executable without running an app or provider:

```sh
sh packages/radish-cli/tests/check_verify.sh "$root/bin/radish"
sh packages/radish-cli/tests/check_verify.sh "$root/bin/radish" --archive
```
