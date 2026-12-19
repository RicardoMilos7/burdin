# Desktop host and renderer selection (#668)

**Decision.** The application, event dispatch, retained tree, accessibility
semantics, layout and display list live in Carrot. The host is a transport,
not another widget toolkit. A normal app uses `radish.run`; an embedding that
already has a frame loop can open individual `radish.Desktop` windows:

```carrot
use radish.Desktop

fn main() {
    let host = Desktop.open("Carrot", 640, 480).unwrap()
    let metrics = host.metrics().unwrap()
    assert(metrics.scale > 0.0)
}
```

- **Window.** Use `window`'s native backends (Win32, Cocoa, Wayland, X11, and
  headless) through the private C11 bridge in
  `packages/radish/native/carrot_ui.c`. Consume `window`'s IDs, event vocabulary
  and raw surface handles (#623). The host supplies real HWND, Xlib or
  Wayland handles, or a host-owned CAMetalLayer. Synthetic handles are
  never passed to a graphics driver. No extra GUI event loop (GTK, Qt,
  GLFW) or native widget hierarchy. One process main thread owns windows
  and pumps events for *all* of them. Convert window coordinates to
  device pixels using pixel density and then to layout units using the
  display scale. The two factors need not agree.
- **Painting.** Prefer `gpu` (#625) with reusable device, target and surface;
  present directly without readback when the host has a compatible surface.
  If a GPU device works but there is no surface, `GpuReadback` instead
  transfers the rendered texture to the window. If the device or provider fails,
  Auto mode rasterizes the same display list in software and retries the
  GPU only on future dirty frames, with a bounded backoff.
  Software presentation wraps the RGBA buffer without taking ownership;
  the host blits to the window's native format. Use `graphics` (#619) for path
  layers and source-over, not a second Skia runtime. Headless rendering
  must not open a window or require a GPU or a display server.
  Explicit GPU-only requests must report failure, not silently benchmark
  the software path. Drop GPU resources before destroying their window.
- **Text.** Use `fonts` (#621) and `unicode` rather than independently
  linking a shaping stack into the UI package. Keep deterministic headless
  glyphs available where host fonts are missing.
- **Accessibility.** Build a platform-independent semantic tree with
  stable identities. Use AccessKit's C ABI (#249) for UI Automation,
  NSAccessibility and AT-SPI instead of three implementations of widget
  semantics. A missing adapter does not disable keyboard navigation or
  headless validation.
- **Distribution.** Ship the Carrot sources and the narrow C bridge with
  the official package (#536). The bridge uses private function tables:
  callbacks, borrowed pointer lifetimes and C unions stay on the C side.
  Do not require per-app bindgen, download dependencies at build time or
  link optional runtimes into headless applications. Windowing uses only
  libraries that the operating system or desktop session supplies, so an app
  ships no window runtime.
  The GPU provider, text libraries and accessibility adapter have
  independent availability. Use the GPU package's pinned provider, not an
  arbitrary WebGPU library with a potentially incompatible C ABI.

## Runtime bundle identity (#1689, metadata slice)

Staged launchers replace any inherited `RADISH_BUNDLE_MANIFEST` with the
absolute path to their own `bundle.json` on Linux, macOS and Windows. The
macOS report remains at the outer staged directory, not inside `Contents`.
`bundle_metadata()` returns `None` when this variable is unset, without
searching the working directory. `read_bundle_metadata(path)` is the explicit
alternative; it requires an absolute path ending in `bundle.json`.

The reader accepts at most 1 MiB of UTF-8 staging-report JSON and retains
only `name`, `identifier`, `version`, `target` and optional `title`.
`BundleMetadata.display_name()` falls back from the title to the app slug.
The current report's files/providers/libraries are decoded, but none of
their declared paths or programs are opened or executed. Invalid, missing,
non-file, oversized, malformed or unsupported-schema reports are errors.

Identity data is **not authentication**: this API does not verify the file
hashes, a trusted digest, signatures or source origin. Do not treat metadata
as an authorization decision. `stage.py --verify` remains a separate bundle
verification operation. Single-instance IPC and OS deep-link/file-open
delivery are not implemented by this metadata slice.

### App-supplied startup data (#1689)

`RunOptions.launch_activation` accepts explicit `LaunchActivation.Arguments`,
`Files` or `Url` data from the app, and a one-shot mapper into its ordinary
message type. Values stay ordered and are not reclassified, decoded or
resolved. Startup accepts at most 64 entries, 4096 UTF-8 bytes per item and
32 KiB overall. It rejects NULs, empty file lists, empty file entries and
empty URL text. Empty arguments are valid.

The desktop startup builder and its headless facade invoke the mapper only
after successful setup and initial work submission and before the first
frame, not before `App.init_effect` or initial view construction. An earlier
close or quit request is preserved and prevents the mapper from running.
This opt-in does not read process arguments, open links/files, log data,
register associations, forward launches, select a window or activate it.
OS delivery and single-instance IPC are separate work.

## Window-management contract (#1658)

`Desktop.control` and its typed convenience methods address only its own live main-thread
window. `Runner.desktop` exposes the same controls; `WindowSet` can route a request by stable
application key. Unsupported operations and missing/stale windows are distinguishable from
operational errors. Headless mounting, native backend opt-in, and ordinary `run` are unchanged.
An accepted request can precede the compositor's resize or state event; query `Desktop.geometry`
for live window-unit size/flags, not `metrics`' physical drawable size or saved normal rectangle.

Window state v1 remains byte-compatible. Opt-in `WindowPlacement` reads v1 and writes v2 with
an additional fullscreen flag; minimizes, cursors and OS policy are not persistent state. Wayland
geometry deliberately has no absolute desktop position and the adapter doesn't expose an
always-on-top role there. Requests cannot activate a blocked modal parent. No exclusive display
mode is selected. A cursor shape belongs to its window and is selected by mouse focus, so it doesn't leak from one
Radish window to another.

The optional square RGBA8 icon is copied before the call returns. Native
custom frame hit regions are half-open client-space rectangles, first match wins, and an empty
list detaches the native handler.
The 16-region bound and C-owned snapshot keep OS hit tests free of application
callbacks or borrowed frame data. Named `Client` regions preserve interactive input inside a
larger `Drag` rectangle. Unsupported icon/hit capabilities are not silently emulated; Wayland icon support depends on its toplevel icon protocol.

`packages/window/tests/native_transport.c` and the headless backend test API and lifetime contracts, not
actual platform window manager policies.

## Per-window themes (#1692)

Native `WindowSet` panes follow their system preferences by default.
`set_theme(key, theme)` pins the palette, high contrast and reduced motion
on one pane, and schedules its next repaint. A system theme event refreshes
only panes following the system. `follow_system_theme(key)` removes the
pin and immediately samples the attached desktop; passing `false` freezes
the current palette without changing its colors. A headless pane has no
system sample and keeps its effective theme until another is supplied.
Editing the renderer directly does not change this policy.

## Asynchronous file filters (#1597)

`choose_file_filtered(host, request, kind, filters, location)` takes a
borrowed slice of at most 32 `FileFilter` values. `location` is optional.
The empty slice follows the existing `choose_file` path and passes no
filters to the chooser. Both calls select a single path without reading or writing
the file. A filter is a chooser hint, not a file-validation policy.

`FileFilter.new(label, pattern)` accepts a nonblank, control-free label and
either `*` or semicolon-separated extensions (no leading dot or glob).
An extension may have multiple dot-separated components, each one or more
ASCII letters, digits, hyphens or underscores. Both fields are limited to
255 UTF-8 bytes, so the entire NUL-delimited native payload is at most
16 KiB. The input is validated before dispatch. The main-thread C bridge
copies this payload and the starting path into one allocation that lives
through the chooser callback, even when the window is already gone.

The result is `DesktopAction.File(request, answer)` as before. A selected
path, cancellation and failure remain distinct. The native queue uses the
window generation token; a late answer is not forwarded to another window.
Applications distinguish overlapping requests within one window by ID.
The platform's selected-filter index is deliberately not required.

## Asynchronous folder selection (#1606)

`choose_folder(host, request, location = "")` requests one folder from
the platform chooser, with multiple selection disabled. A
nonempty starting location is a platform hint; the call rejects an embedded
NUL. The request owns its copy until the same callback used by file dialogs
posts `DesktopAction.File(request, answer)`. No new action, filter type or
`FileDialog` variant is needed. Use distinct request IDs within each window
when more than one request can be pending.

If the window backend has no folder chooser, the request returns
`WindowError.UnsupportedPlatform` immediately, without affecting other
desktop services or queuing an answer. An error reported by the chooser
is still `DialogResult.Failed`. A retired window receives neither answer.
The selected path is not proof of existence, permission or suitability.

## Native file-drop batches (#1616)

The window backend frames a desktop drop with a begin event, one event per
path, and an end event. Radish emits one
`DesktopAction.Files(List<String>)` for a nonempty completed gesture, in
the order the platform provides, for the original window. Text drops, pointer motion, and
windowless drops keep their existing behavior.

Each live native host owns its accumulator. A new begin discards an
unfinished drop. Closing or destroying the host releases the old batch,
including any completed result still borrowed by the event adapter.
Platform-owned strings are copied before another event is read. The typed
adapter owns its path strings after delivery; boundaries do not use
whitespace or line delimiters.

Each framed gesture is limited to 256 paths and 1 MiB of path bytes,
including one terminator per path. Oversized or malformed gestures are
discarded through their next boundary, never delivered as a partial
list. A completed empty gesture sends no file action.

## Licences

The GPU package pins wgpu-native (MIT or
Apache-2.0) and WebGPU headers (BSD-3-Clause). AccessKit C is MIT or
Apache-2.0. The optional text stack uses HarfBuzz (MIT-style), FreeType
(FTL or GPLv2), and Fontconfig (permissive, see its COPYING) on Linux;
font licences remain with each font. The bundled glyph masks use the
Bitstream Vera/DejaVu licence; Unicode tables use Unicode License v3.
On Linux, optional native preferences use GIO/GLib (LGPL-2.1-or-later)
and notifications use libnotify (LGPL-2.1-or-later). macOS AppKit and
Windows Shell APIs are supplied by their respective operating systems.
No external shared libraries are redistributed by this package. If
redistributing providers, include their applicable notices and licences.

## Budgets and checks

Targets, not measurements: a stripped release hello-window executable
under 10 MiB excluding shared providers, first 640×480 software frame in
under 100 ms and first GPU frame in under 500 ms (median of 20 warm
process launches on a desktop, excluding build time). Report platform,
provider, driver and cold start separately. Do not equate opening a
headless window with drawing the first application frame.

The C bridge has fixtures that need no display. From `packages/radish` on Linux:

```sh
cc -std=c11 -O2 -Wall -Wextra -Werror tests/desktop_keys.c ../window/native/carrot_window.c \
  -pthread -ldl -lm -o /tmp/ui-keys
/tmp/ui-keys
CARROT_WINDOW_BACKEND=headless CARROT_UI_TEST_DESKTOP=1 carrot test .
```

The last command runs the desktop suite against the headless window backend:
independent window lifetimes, close guards, effects and software presentation.
It is **not** a test of native menus, assistive technology or GPU presentation.

### Local release diagnostics

Use [the desktop doctor](../packages/radish/examples/doctor.ct) to check a
particular runtime. Unlike a benchmark it draws one small sample, reports the
observed path and exits. The default binary checks an in-memory software
frame with built-in text. It opens no window or GPU device, writes no files,
installs nothing, and sends no telemetry or network requests. The compiler
may use its normal build cache. Native providers may use system caches when
you opt into them.

```sh
carrot run packages/radish/examples/doctor.ct
carrot run packages/radish/examples/doctor.ct -- --gpu
carrot run packages/radish/examples/doctor.ct -- --window software
carrot run packages/radish/examples/doctor.ct -- --window auto
carrot run packages/radish/examples/doctor.ct -- --window gpu
```

- **No flag** and **`--gpu`** check the size and non-uniform content of the
  offscreen RGBA frame. The latter requires a working GPU provider, device,
  render target and readback. Neither checks a window or native presentation;
  their scale of 1 is synthetic.
- Only **`--window`** opens a desktop host. It defaults to `auto`. Use
  `software` to isolate the window and the display session. Use `gpu` to
  disallow raster fallback. If `auto` succeeds with software, read the
  reported GPU failure and check the staged provider and driver. The window
  probe waits for a first presented frame, not just a device or a window;
  a closed or persistently hidden window is not a successful result.
- `GpuReadback` means GPU commands rendered a texture and the window blitted its
  pixels; `GpuSurface` means direct presentation. Neither proves physical
  hardware. A CPU adapter such as lavapipe still runs GPU commands. A
  non-CPU report can include virtual devices. The doctor queries
  `Runner.adapter_info()` on the live presenter, never an unrelated second
  device. `Presenter.adapter_info()` also works through
  `windows.presenter(key)` in multi-window apps. The owned report is absent
  before device initialization, after retirement and on software frames.
- Framebuffer dimensions and scale come from the window backend. AccessKit is optional:
  an idle adapter is installed but no assistive client is active. An
  unavailable adapter can also indicate an unsupported window backend.
  Check the loader names and pins in [offline staging](#offline-staging-1584).
- Exit codes: **0** for a successful check (including an identified Auto
  fallback) or help, **1** for runtime failure, **2** for invalid arguments.
  Output is local. Review device names and provider error paths before sharing.

### First-frame probe

From the repository root, with the Radish-enabled compiler:

```sh
carrot build --release packages/radish/examples/first_frame.ct -o /tmp/radish-first
strip -o /tmp/radish-first-stripped /tmp/radish-first
python3 packages/radish/tools/first_frame.py /tmp/radish-first-stripped --gpu
```

Omit `--gpu` if no GPU provider is installed. Add `--native` to open
actual desktop windows. Add `--require-surface` to reject GPU readback. On a
release target with a stripped binary and real desktop, use `--enforce-budgets`
to require a direct GPU surface and fail if either median or the executable size
misses its target. The script does not install or download anything.
It times one first launch, then 20 independent process launches per
backend, reporting the median and 95th percentile. A monotonic timer inside the application measures entry to
`main` through return from presentation of a 640×480 text view. The
external process measurement also includes launch and teardown. Neither
measurement includes compositor scanout. The strict GPU probe fails
rather than silently measuring a software fallback.

Reference run on Debian 13 x86-64, AMD EPYC 9V74, release build, with no
display, stripped ELF **3,005,456 bytes** excluding providers:

| Backend | First launch to frame | Median to frame | Median process |
| --- | ---: | ---: | ---: |
| Software | 31.21 ms | 26.66 ms | 29.31 ms |
| wgpu-native v29.0.1.1, Vulkan lavapipe, readback | 102.81 ms | 99.26 ms | 113.89 ms |

The first run may already have warm system and shader caches. These are
headless regression baselines, **not** a hardware-GPU or native swapchain
benchmark, and were recorded with the window host that the `window` backends
have since replaced. A headless window has no surface for direct GPU
presentation; the Vulkan path renders a texture and reads it back.
Only the `gpu-surface` result measures direct presentation.

## Scaffold and stage a Radish app (#1665)

`carrot new <name> --radish` is exclusive with `--lib` and `--bin`, and only
creates a new directory. Its runnable `src/main.ct` imports the bundled
Radish package and includes a headless `Driver` test; its `carrot.toml`
contains `[tool.radish]` metadata and assets. `.gitignore` covers generated
build and distribution output. No provider is downloaded or presumed to
exist in the scaffold.

TOML staging needs Python 3.11+. The stager reads this metadata without
changing the legacy JSON input. `[package] name` and `version` supply
defaults; `[tool.radish]` requires `identifier` and can override `name` or
numeric distribution `version`, set a `title`, and refer to an `icon` by
its destination in `[tool.radish.assets]`. The asset and notice tables map
portable destination names to local source paths. Provider and library
files are selected for the requested target, using the same metadata and
checks as the JSON format:

```toml
[tool.radish.targets.linux-x86_64.providers.wgpu]
file = "vendor/linux-x86_64/libwgpu_native.so"
version = "29.0.1.1"
license = "vendor/linux-x86_64/WGPU-LICENSE.txt"
```

Every provider is optional. An app that bundles none still declares each
target it ships, with an empty table: `[tool.radish.targets.linux-x86_64]`.

Use `python3 packages/radish/tools/stage.py APP/carrot.toml NEW_DIRECTORY
--target linux-x86_64 --executable LOCAL_FILE` to stage a prebuilt local
executable. The file passed to `--executable` is relative to the caller's
working directory; declared inputs are relative to the manifest. Use
`--build` instead of `--executable` to validate inputs then run a trusted
local `carrot build --release --offline --target <triple>` into a temporary
build directory. `--carrot` can select a local compiler. This never launches
the result or fetches providers; arbitrary project build scripts are not a
sandboxed part of the staging tool. Output is a directory that can be
verified before signing, not an installer or update mechanism.

The generated `bundle.json` records an optional display title and declared
icon path in addition to the name and version. macOS also receives the
display title in `Info.plist`. The icon is a staged asset, not a platform
resource injection, conversion, or signing step.

## Offline staging (#1584)

`python packages/radish/tools/stage.py app.json NEW_DIRECTORY` is a
distribution step for an **already built** desktop app. JSON staging requires
Python 3.9+ on the host, not on the target. This JSON mode never searches for libraries,
downloads a provider, links an executable, invokes a build script, runs
target code, signs, installs or publishes anything.

The UTF-8 JSON object has six required keys:

- `name`: a portable executable stem (ASCII letter, then letters, numbers,
  underscores or hyphens; at most 63 characters). Do not include an extension.
- `identifier`: reverse-DNS bundle identifier. `version`: one to three
  dot-separated decimal numbers. Both are strings.
- `target`: `linux`, `macos` or `windows`, a hyphen, then `x86_64` or `aarch64`.
- `executable`: path to an existing native application of that target.
- `providers`: object, possibly empty, of the optional
  `wgpu` (29.0.1.1), `accesskit` (0.24.0), `harfbuzz` (declared numeric version)
  and `freetype` (declared 2.x version). Each entry requires a local
  `file`, a declared `version` and a separate, nonempty `license` file.
  A selected but missing optional component is an error.
  Font providers may additionally set `loader_name`: on Windows, `harfbuzz.dll`
  or `libharfbuzz-0.dll`, and `freetype.dll` or `libfreetype-6.dll`. This preserves
  required import basenames instead of blindly renaming them; other platforms
  use their fixed versioned names. The normalized font-provider report records
  this loader name. All aliases are reserved even when the provider is omitted.

Optional objects:

- `assets` and `notices` map relative destination names to local source
  files. They go under `$RADISH_RESOURCES/assets` and
  `$RADISH_RESOURCES/licenses`, respectively. Each provider and additional
  library already gets its own `licenses/<key>.txt`. Place any other
  required notices here, including the application's and its assets'.
- `libraries` maps an exact target loader basename (such as
  `libsndio.so.7`) to the same three fields as a provider. Use this only
  for explicitly approved additional dependencies. These entries cannot
  override a reserved provider filename, including one not selected.

Inputs are single regular files, never globs or directory trees. A relative
source must resolve inside the manifest's directory, including across links.
For files outside that directory use an explicit absolute local path; a
linked file must stay within its named parent. Only use trusted local
manifests and immutable inputs. Loader names are fixed by the providers;
destination paths use portable, slash-separated components. Empty, absolute,
traversing, drive-qualified, reserved, duplicate and case/normalization-
colliding destinations are rejected. The tool checks the target header
of each executable and library (64-bit little-endian ELF, thin Mach-O or
PE32+). On Linux an executable must have an entry point; supply ordinary
non-runnable shared objects for providers, not dual-use executables.
Header checks do **not** authenticate an input, verify a declared
version, infer dependencies or guarantee ABI compatibility.

| Target | Launcher relative to output | Executable | Libraries | Resources |
| --- | --- | --- | --- | --- |
| Linux | `run` | `bin/NAME` | `lib/` | `resources/` |
| macOS | `NAME.app/Contents/MacOS/run` | `Contents/MacOS/NAME` in the app | `Contents/Frameworks/` | `Contents/Resources/` |
| Windows | `run.cmd` | `NAME.exe` | next to the executable | `resources/` |

The launchers preserve the working directory and supply an absolute
`RADISH_RESOURCES`. They set the packaged search path on Linux and macOS
and set absolute GPU, AccessKit, HarfBuzz and FreeType overrides for bundled providers. If a
provider is omitted the normal system lookup can still succeed. Use
`RenderMode.Software` for guaranteed software rendering. A bundle is not a
sandbox. Test from an unrelated directory on the target OS: the OS loader,
display server, system frameworks, drivers, font stack and any additional
dependencies are still relevant. In particular this is an **unsigned**
macOS staging layout, not a hardened-runtime or notarized build.

Validation precedes copying. The tool assembles a fresh sibling directory,
then renames it into place. It refuses to overwrite an existing destination.
`bundle.json` records the app, target, entry point, runtime versions,
license paths and SHA-256 of every staged file except itself. The manifest
contains no build path or timestamp. For the same inputs the file contents
are repeatable. Save the printed `bundle.json` SHA-256 separately from the
bundle if it will be copied or transported.

`python packages/radish/tools/stage.py --verify DIRECTORY [--sha256 DIGEST]`
checks a stationary, unsigned staging tree offline without executing it or
requiring the original inputs. It rechecks the layout, provider declarations,
binary headers, notices, file digests and, on POSIX hosts for non-Windows
targets, owner-execute bits on the app and launcher. Extra or missing files,
empty extra directories, portable path collisions, symbolic and hard links,
reparse points and non-regular files fail verification. Do not modify the
directory during verification.

Without a trusted digest this is an internal consistency check only: a
changed file and matching replacement manifest can agree. `--sha256` checks
the exact manifest bytes against the independently retained digest. Neither
mode signs a bundle or establishes who built it. Review notices, launch on
each target, then apply platform-specific packaging and signing to a copy.
Signing may change the digests.

`python packages/radish/tools/stage.py --archive DIRECTORY OUTPUT_DIRECTORY
[--sha256 DIGEST]` verifies an existing stage and packages its complete layout
as a ZIP for Windows or a gzip-compressed tar archive for Linux/macOS. Its
name and containing directory use the verified app name, version and target.
It normalizes metadata to fixed times, executable app/launcher files and
directories at mode 0755, and other files at 0644. The bytes written to the
archive are hashed again against the verified manifest; on failure no archive
is published. No new file is added to the stage. The destination must be
outside the stage and must not contain an archive of the same name.
The printed archive SHA-256 checks the transport artifact; the optional
independent manifest digest checks that the inputs are the intended stage.
Neither is a signature. Portable archives are not installers or notarized artifacts.

### Offline Debian artifact (#1742)

`python packages/radish/tools/stage.py --deb DIRECTORY OUTPUT_DIRECTORY
--maintainer 'Name <email>' [--sha256 DIGEST] [--depends RELATION]` wraps the
trusted Linux stage in an unsigned `.deb`. x86_64 maps to Debian `amd64`
and aarch64 to `arm64`. The lowercase reverse-DNS identifier is the package
name, independent of display title, and the output is
`IDENTIFIER_VERSION_ARCH.deb`. Reject ambiguous identifiers instead of
rewriting them. Repeat `--depends` for each explicit package relation; this
is metadata only, not dependency discovery or resolution.

The data member preserves the verified stage in `/opt/IDENTIFIER`, with
runtime files and notices in their original relative locations. The desktop
entry is `/usr/share/applications/IDENTIFIER.desktop`; it passes no metadata
or arguments to a shell, and points at the exact, checked Radish launcher.
There are no package maintainer scripts, triggers, or auto-start entries.
If a staged icon is declared, require a static noninterlaced 8-bit RGB/RGBA
PNG of at most 512×512 and 2 MiB; revalidate and repack its pixels without
ancillary metadata at `/usr/share/pixmaps/IDENTIFIER.png`. Bundled notices and
the original icon remain untouched in the verified tree.

Packaging uses deterministic ar members `debian-binary`, `control.tar.gz`
and `data.tar.gz`, normalized root ownership, times and modes, and bounded
streaming input (32,768 staged entries, 4 GiB of files, 8 MiB `bundle.json`).
It rehashes copied bytes, publishes atomically without overwriting outside
the stage, and reports artifact and manifest SHA-256. There is no compiler,
package manager, native app or provider execution, install, network,
signing, rollback mechanism or ABI verification. Inspect or extract the
artifact to a new disposable directory before testing on a clean target.
Windows and macOS installers are separate from this Linux slice.

### Single-command prebuilt distribution (#1742)

`python packages/radish/tools/stage.py --dist archive APP/carrot.toml
OUTPUT_DIRECTORY --target TARGET --executable LOCAL_FILE` composes the
same manifest-driven staging and verified archive writer in one step.
Choose `--dist deb` instead for a Linux target and pass `--maintainer` and
any explicitly declared `--depends` relations. Existing artifact formats,
names, and trusted `--sha256` manifest pinning are unchanged. The mode
accepts one target and a prebuilt executable only; it starts no tools or
app process. Its temporary stage is removed on success or failure and a
final artifact cannot replace an existing one. The separate stage and
package commands remain available, including for MSI and macOS packages.

`python packages/radish/tools/test_stage.py` exercises the six target
layouts with fake headers and checks rejected inputs, deterministic
output, archive/installer members and verification of damaged or altered
bundles. CLI fixtures compare one-step archive and Debian bytes with the
equivalent two-step results. The optional `dpkg-deb` fixture only reads installer metadata and
contents; it does not install or run the fixture.
`tests/check_radish_native.sh` additionally launches a real staged
Linux app with the headless window backend. These do not certify a native window,
physical GPU or screen-reader session on any desktop.

### Offline signed release manifests (#1743)

`packages/radish/tools/update_manifest.py` signs no files itself. It
prepares an unsigned canonical release payload, assembles a manifest with
a separately produced Ed25519 signature, and verifies the manifest against
an explicitly named local artifact. Use final archive or Debian bytes
after staging and any release-side transformations, not a live bundle
directory. v1 holds a single artifact per app, channel, version and target.

The signed payload is this exact object: `schema` = `radish.update.v1`,
`app_id` = bounded reverse-DNS identifier, `version` = one to three
numeric components with no leading zeroes, `channel` = bounded
lowercase slug, `target` = one of the six staging targets, `artifact` =
portable base filename (the appropriate .zip, .tar.gz or Linux .deb),
`size` = 1 byte through 4 GiB, `sha256` = lowercase hexadecimal digest.
Serialize sorted keys as compact ASCII JSON with one trailing LF.
The outer canonical JSON is `{"payload":{...},"signature":"..."}`;
the signature is canonical padded base64 for exactly 64 raw Ed25519
bytes over the **serialized payload**, not the envelope or a prehash.
Unknown, duplicate, noncanonical, oversized and malformed data fail.

`assemble` and `verify` require the independently trusted SHA-256 of an
Ed25519 SubjectPublicKeyInfo key in canonical DER form. A public file
can be DER or a standard PEM wrapper; it is not taken from the manifest
or the staged app. A caller-selected absolute path to local OpenSSL 3
verifies the signature using bounded public scratch files and a blank
config. No URL, key discovery, private key input, network or runtime
process is derived from the untrusted manifest. Only after successful
signature verification is the named artifact streamed and checked for
exact basename, size and SHA-256; verification never unpacks or executes it.
`verify` also requires exact app ID, version, channel and target from the
caller. Inputs must stay unchanged during the check; it does not bind a
later operation on the same path. Publishing refuses to overwrite.

This is offline authentication of bytes against a pinned publisher key
and caller-selected release identity. It does not prove architecture,
source provenance, platform code signing, notarization or entitlement.
Version selection, rollback protection over time, revocation/rotation
policy, online discovery/downloading, installation, restart/rollback,
OS signing and store submission are separate work.

## Native-window migration (#1639)

`window.NativeEventLoop` is the explicit, real-native transport.
`Runner` and `WindowSet` run on the same backends through the C bridge. Headless
rendering remains dependency-free. Native windows, raw handles and software
submission can be tested independently with `packages/window/examples/native.ct`.
The transport's capability bits describe implemented services, not a production
certification. Each platform's event, IME, dialog, accessibility and GPU
behavior still needs its own verification. In particular, a
successful native software submission is not evidence of physical GPU or
compositor presentation. See [the window contract](window.md#staged-native-transport-1639).

The opt-in `NativeRunner.request_maximized` and `request_fullscreen` route
requests only to that runner's owned native window. Returning successfully
does not change the runner's cached geometry or certify the new mode;
ordinary native resize/scale events still drive layout. Fullscreen supports
borderless and windowed modes here, not exclusive display-mode switching.

## Accessibility provider diagnostics (#1734)

`accesskit_provider_status()` inspects the last loader result without loading
native code. `probe_accesskit_provider()` explicitly loads an audited local
provider and verifies the bridge's pinned AccessKit C 0.24.0 symbol set.
It does not open a window or attach a platform accessibility
adapter. `AccessProviderInfo` owns the diagnostic string and distinguishes
not-probed, invalid-override, OS-load-failure, missing-symbol and available
states. Failed discovery is retryable; a successfully loaded provider is kept
resident so existing adapters and callbacks are never invalidated by a later
probe or environment change. Provider status/probe calls serialize discovery.

`doctor --accesskit` uses that explicit path and exits nonzero when discovery
fails. `accessibility_diagnostics(host)` combines provider information with a
live window adapter's state; `NativeRunner.accessibility_diagnostics()` does the
same for the opt-in native transport. Provider availability, adapter attachment
and an active assistive client are different states. A matching symbol set is
not introspection of a runtime's exact version or origin and is not evidence
of screen-reader behavior.

`tests/check_accesskit_provider.py` runs the offline provider integrity
fixtures and, on supported Linux architectures, a staged controlled-mock
loader/adapter name/action/retirement smoke. Existing native package checks
invoke it without requiring a real provider or an accessibility service.
The provider schema remains the existing `file/version/license` staging
entry; `packages/radish/tools/README.accesskit.md` documents deliberate local
provisioning with caller-trusted digests and the pinned license/source.

## Native font diagnostics (#1725)

Native `Runner` and `WindowSet` creation probe the optional system face once per window.
Failure emits one clear bitmap-fallback/setup warning before presentation; it does not abort launch.
Direct `Font.system` retains its compatible fallback, and strict callers use `Font.system_checked`.
Default headless `Renderer`/`Driver` paths keep the embedded face and do not run this startup probe.
Provider overrides and loader/dependency rules are defined in [fonts.md](fonts.md), FONT3.
Offline staging validates headers, declared metadata and notices, not provider authenticity or an actual
font backend/window launch. Real native typography still requires validation on each shipping platform.


## Logical desktop keys and shortcuts (#1657)

The desktop host and the `WindowInput` adapter expose named function/editing/lock/context keys and distinct
keypad identities where supplied by the backend. `Input.KeyDown` and `Input.KeyUp` use the same
logical key; keyboard text and IME remain independent. Existing widget activation treats keypad
Enter as Enter if no custom handler or exact accelerator handles it. Unknown keys stay `Key.Other`.

`AppCommand` and `MenuCommand` accept typed keys and keep the printable `char` builders. The
`MenuCommand.key` field now holds `Option<Key>`; construct bindings with `.shortcut`/`.primary`,
or explicitly store `Key.Letter` for an old printable field value. Matching uses the normalized
key and exact modifier mask. The palette disallows unmodified typing chords; the platform still
controls reserved keys. An installed `MenuBar` matches its shortcuts before the focused control sees the key, once
per press. AppKit dispatches those that a native key equivalent can represent; the host matches the rest.


## Audio playback and recording (#1776)

Radish exposes an app-owned audio service in `packages/radish/src/audio_service.ct`, re-exported as
`radish.AudioService`, `AudioConfig`, `AudioDevice`, `AudioEvent`, and `AudioBus`. The service owns one background OS
thread; decoding files/bytes and every device open, play, pause, seek, record, and enumeration call run off the UI
thread. Effects are nonblocking commands submitted from `update_effect`, and worker results return as `AudioEvent`
messages through one `events(key, map)` subscription.

- **Playback effects.** `load`/`load_bytes`, `unload`, `play`/`play_on`, `pause`, `resume`, `stop`, `seek`/
  `seek_seconds`, `set_looping`, `set_volume`, and `set_bus_volume` operate on app-chosen sound keys. Several sounds
  play concurrently; `AudioBus.Sfx` and `AudioBus.Music` have independent gains. `Position` events are rate-limited
  (default 250 ms, configurable with `set_position_interval`), and an idle app receives no position events or redraws.
  `Loaded`, `Position`, `Finished`, `Stopped`, `Failed`, and `DeviceLost` report outcomes to the app.
- **Recording.** `start_recording` / `start_recording_with` and the lifecycle-bound `recording` / `recording_with`
  stream effect are the only paths that open an input device and only run from an explicit effect. Capture delivers
  `RecordingStarted`, bounded `RecordingBlock`s (whole frames, never more than 16384, with an overrun flag),
  rate-limited `RecordingLevel` updates, and `RecordingStopped`; `stop_recording` stops it, device loss stops it with
  `DeviceLost`, cancelling/dropping a `recording` effect stops it, and dropping the service/window closes all streams.
- **Devices.** `list_devices` returns outputs and inputs with capabilities (channels, rates, formats, default flag).
  `select_output`/`select_input` choose a device for subsequently opened streams; a missing device fails with a
  displayable `Failed` event instead of silently falling back. `watch_devices(true)` reports the initial snapshot and
  later `DevicesChanged` events when endpoint IDs, defaults, or capabilities change.
- **Threading and failure.** The audio callback never calls application code, allocates, or waits; the worker uses
  atomics and lock-free rings. When no audio backend is available the app keeps running and receives `Failed` (or
  `RecordingFailed`) with a clear message. `AudioConfig.headless()` selects the deterministic Null backend for CI.
- **Decision: app-level ownership.** A sound belongs to the app (`AudioService` in the model), not one window, so
  several windows share playback; recording remains app-owned. Dropping the service (including when the window/runner
  closes) sends shutdown, stops every player and recording, and joins the worker. Apps that want explicit per-window
  stop call `stop_all` or `close` from their close handling.
- **Decision: package placement.** The integration stays in `radish` so apps need one import and no extra manifest
  entry; the audio package remains usable directly from Carrot programs. Platform audio libraries are loaded at run
  time on Linux and macOS; the audio package retains its Windows `winmm`/`ole32` link table.
- **Example and tests.** `packages/radish/examples/audio_player.ct` is a music player with play/pause, seek and
  volume sliders, looping, and a microphone meter that starts only on a button click. Headless tests in
  `packages/radish/src/audio_service_tests.ct` use `AudioConfig.headless()` to cover load, play, pause, seek, loop,
  finish, two simultaneous sounds, bus volume, device loss, bounded recording, device enumeration/watch, and cleanup
  on drop.
