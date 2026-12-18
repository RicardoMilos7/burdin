---
title: Run on the desktop
description: Set up native windowing, choose a renderer, and verify Radish on the platforms you ship.
---

The Radish package separates the model and layout from the native window.
`radish.run` opens a window and drives a `Program`; the same view can run
headlessly without SDL3 or a GPU provider.

This guide covers the desktop side: choosing a renderer, installing or bundling
SDL3, setting up a GPU provider, diagnosing launch failures, handling native
file and drag-and-drop flows, and staging an app for distribution. Desktop use
needs a compatible SDL3 runtime.

> **Headless passes are not desktop sign-off.** A test that passes headlessly
> doesn't establish that system clipboard, IME, native menus, or a screen reader
> works on your desktop. Verify those on the platforms and scales you ship.

## Choose a backend

The window-opening snippet below is compiled but not executed by the offline
website checker (`no-run`); launching it requires a desktop and SDL runtime.

| Mode | When to use it | What happens when GPU is unavailable |
| --- | --- | --- |
| `RenderMode.Auto` | Development and normal desktop use | The runner uses software and can retry the GPU on a future frame. |
| `RenderMode.Gpu` | Tests and deployments that require GPU | A missing provider or failure is reported rather than silently falling back. |
| `RenderMode.Software` | Deterministic output or diagnosing a rendering difference | No GPU provider is loaded for drawing. The desktop window still needs SDL3. |

The default is automatic. This one-window example uses explicit software; use
the same signature with `RenderMode.Gpu` for a strict test.

```carrot no-run
use radish.{App, Element, RenderMode, button, run}

struct Board { taps: i32 }

Board : App<i32> {
    fn view(&self): Element<i32> {
        button("Clicked {self.taps}").on_press(1)
    }

    fn update(&mut self, step: i32) {
        self.taps += step
    }
}

fn main(): Result<()> {
    run<Board, i32>(Board { taps: 0 }, "Radish", 400, 260, mode: RenderMode.Software)
}
```

### Configure startup without a custom event loop

Use `RunOptions` and `run_with` when defaults aren't enough. `run` stays the
same short entry point and still uses `App.initial_assets` when the app provides it.

```carrot no-run
use radish.{App, Element, RenderMode, RunOptions, Theme, run_with, text}

struct Board {}

Board : App<i32> {
    fn view(&self): Element<i32> { text<i32>("Configured before the first frame") }
}

fn main(): Result<()> {
    let options = RunOptions<Board, i32>.new("Workspace")
        .logical_size(600, 360)
        .render_mode(RenderMode.Software)
        .theme(Theme.dark())
        .system_fonts(false)
    run_with<Board, i32>(Board {}, options)
}
```

- **Window:** `logical_size` uses layout units; `physical_size` requests an
  actual drawable pixel size. The window manager may round or apply the size
  asynchronously. Supply `restore(saved)` instead of an explicit size to restore
  pose and mode. `resizable(false)` applies at creation, and `icon(image)`
  requests a square per-window icon where the platform supports it.
- **Appearance:** `theme` pins a palette instead of following the system. The
  default uses system fonts on the desktop and embedded fonts headlessly.
  `custom_font(bytes, 16.0)` uses the first face in a local TTF/OTF buffer at
  that logical size for layout, editing, and painting at the current DPI.
  Other sizes still use the chosen system or embedded policy. Unavailable
  providers and invalid font data are returned as startup errors. To change a
  running single-window app or its headless preview, construct
  `AppFont.from_bytes(bytes, logical_size, face_index)` from a local font
  buffer, then pass `Option.Some(font)` to `Runner.set_font`,
  `NativeRunner.set_font`, or `Driver.set_font`. Pass `Option.None` to clear the
  override. In a custom renderer, use `Renderer.set_font(&mut tree, font)`
  with an `Option<AppFont>` so measurement and paint change together.
  `AppFont.embedded(size, raster_options)` requires no provider. A face
  replaces only the matching logical size, not all style sizes. Physical font
  sizes beyond the rasterizer's range, or later native raster-face initialization
  failures, keep the existing system or embedded paint fallback. This is not
  a font-family matcher, synthetic styling, or per-widget weight selection.
- **Work and services:** `assets` adds to the model's catalog, and
  `configure_renderer` runs once before paint. `on_close`, `on_service` and
  `on_drop_preview` use the same event model as `Runner`. `initial_effect`
  queues additional work without replacing the app's `init_effect`.
- **Verification:** Call `options.headless(model, scale)` to reuse the viewport,
  appearance, assets and initial work with a CPU-rendered `Driver`. Native
  window state, icon, close and service callbacks are not simulated there.
  `options.open(model)` returns a configured `Runner` for advanced hosts.

The `configured_window.ct` example includes an initial asset, a startup message,
software or strict GPU selection, and a close guard for a temporary draft.
Use `--font LOCAL.ttf` to try an app font, or capture a headless frame:

```sh
carrot run packages/radish/examples/configured_window.ct -- --capture startup.png
```

![Headless Radish startup preview showing a custom palette, image, and ready status](/radish/configured-window.png)

## Manage the window

### Update tray menu entries

After `show_tray` creates the tray, use `add_tray_item` with a stable ID to
change or remove that entry later. Stable IDs are local to the window and
distinct from the command ID delivered in `DesktopAction.Command`. Set
`checked_state` at creation to make a checkbox. The app can update its check
mark without resetting the menu or changing the emitted command ID.

```carrot no-run
use radish.{Desktop, add_tray_item, remove_tray_item, update_tray_item}

fn set_up(host: &Desktop): Result<()> {
    add_tray_item(host, 1, "Pause updates", 41, checked_state: Option.Some(false))?
    update_tray_item(host, 1, "Pause updates", checked_state: Option.Some(true))?
    remove_tray_item(host, 1)?
    Result.Ok(())
}
```

For append-only menus, `tray_item` still works. Labels must be nonblank,
and command IDs run from 1 to 65535. Recreating or hiding a tray removes
its items. To update just the image or tooltip, use `set_tray_icon` or
`set_tray_tooltip` on the desktop thread. These keep the current tray,
menu entries, check marks and commands. Missing setters return
`UnsupportedPlatform`; a successful request doesn't guarantee that the shell
shows the change. SDL's AppIndicator backend may ignore tooltip updates.
Direct clicks on the tray icon aren't app messages; the separate Windows
`notify_action` API can deliver a click on its notification.

### Request a close from the model

Return `Effect.close_window()` from your reducer to request closure of the
window that delivered the message. Return `Effect.quit()` to request closure
of all the windows in its `WindowSet`. The single-window `Runner` and
`NativeRunner` treat both as the same request. These go through the normal close guard, including its
cancel and save paths. They never force a process exit.

In a headless test, `driver.take_window_request()` returns the coalesced
request once without closing a window. A batch that requests both local
closure and quit is reported as quit.

Use `Desktop` to change window size, placement and mode without recreating the
window or GPU surface. This example opens a desktop window, so the website
checker compiles it but does not run it.

```carrot no-run
use radish.{CursorIcon, Desktop}

fn main(): Result<()> {
    let host = Desktop.open("Radish workspace", 960, 640)?
    host.set_minimum_size(480, 320)?
    host.set_size(900, 600)?
    host.set_cursor(CursorIcon.Default)?
    let geometry = host.geometry()?
    print("Window units: {geometry.width} × {geometry.height}")
    Result.Ok(())
}
```

In a `Runner`, use `runner.desktop().set_size(...)` or import
`radish.control_runner_window` to pass a typed `WindowControl`. In a
`WindowSet`, choose the application key with `windows.desktop(key)`, or
import `radish.control_window` for `windows.control_window(key, request)`.
A headless pane has no SDL window and returns `UnsupportedPlatform`; a missing
key returns `InvalidHandle`. You don't need these APIs for ordinary `radish.run`.

- **Live geometry:** `geometry()` reports the SDL client size, optional
  desktop position, and observed maximized, minimized, fullscreen, always-on-top and
  decoration flags. `metrics()` still reports physical drawable pixels and a last
  normal `WindowState`, including zero drawable size while minimized.
- **Size and mode:** request min/max limits (`0` clears the corresponding
  axis), desktop fullscreen, maximize, minimize, restore or raise. Fullscreen
  uses the desktop mode, not exclusive resolution switching. Leave fullscreen
  with `set_fullscreen(false)` before calling `restore_normal()` if needed.
- **Desktop policy:** a successful request is not a promise the window manager
  granted it. Keep pumping events and read geometry after the change. Raising
  does not bypass focus-stealing prevention. Wayland has no global window
  position or always-on-top role here. A modal child or its blocked parent cannot
  be minimized or enter fullscreen; raise the child instead of the blocked parent.
- **Pointer and frame:** `set_cursor` keeps the chosen shape local to its window;
  the SDL 3.2 host reports unsupported for grab and zoom shapes. `set_decorations`
  requests the OS border and title bar; apps can still use their own content.
- **Preferences:** `WindowState` is unchanged. For opt-in fullscreen persistence,
  use `saved_placement()`, `WindowPlacement.save/load`, and
  `Desktop.restore_placement`. This reads both existing v1 records and new v2
  records. It uses safe on-screen placement when a saved monitor has gone away,
  never restores minimized state, and never saves anything automatically.

### App icon and custom frame

`set_icon(size, rgba)` accepts a square 1–512 pixel straight RGBA8 image from
app-owned assets. Window icons are separate from bundle and launcher icons;
not every host provides per-window icons, and Wayland needs compositor support.

For an app-owned title bar, set hit regions before hiding native decorations.
Put `Client` regions for buttons or menus before a larger `Drag` region. Earlier
rectangles win, and a point outside every rectangle keeps ordinary UI input.
Edges and corners can be assigned native resize roles; SDL Cocoa does not expose
custom resize regions here, so keep its native resize frame or use drag zones only.

```carrot no-run
use radish.{Desktop, WindowHitRegion, WindowHitRole}

fn install_title_bar(host: &Desktop): Result<()> {
    let regions = [
        WindowHitRegion {x: 0, y: 0, width: 48, height: 36, role: WindowHitRole.Client},
        WindowHitRegion {x: 0, y: 0, width: 420, height: 36, role: WindowHitRole.Drag},
    ]
    host.set_hit_regions(regions[0..2])?
    host.set_decorations(false)?
    Result.Ok(())
}
```

The host copies up to 16 rectangles; it never calls into your view during an OS
hit test. Rectangles use client window units, not framebuffer pixels. Recompute
regions if layout or DPI changes and clear them with an empty slice. Native
move/resize consumes its own pointer input; keep interactive areas explicitly
client-owned. SDL 3.2 on Wayland can reuse its last hit result until the pointer
moves after a map update; clear the regions when replacing a draggable area with
interactive content under a stationary pointer. Check system title bar, resizing,
icon, DPI and focus on the actual
desktops you ship. The headless fixture only verifies the bridge contract.

## Load named images and vector icons

Keep a typed asset manifest in the app rather than passing filenames to views.
Load it before opening a window. An `App` can return its catalog from
`initial_assets`; ordinary `radish.run` then installs the images before its
first frame. The same hook works in the headless `Driver`.

```carrot no-run
use radish.{App, AssetFile, Assets, Element, Fit, icon, image, row, run}

struct Studio { assets: Assets }

Studio : App<i32> {
    fn initial_assets(&self): Option<&Assets> {
        Option.Some(&self.assets)
    }

    fn view(&self): Element<i32> {
        row([
            image<i32>("gallery/orchard", 260.0, 130.0).fit(Fit.Cover).named("Orchard sunset"),
            icon<i32>("gallery/pulse", 40.0, 40.0).named("Signal pulse"),
        ]).spacing(12.0)
    }
}

fn main(): Result<()> {
    let manifest = [
        AssetFile.png("gallery/orchard", "assets/gallery/orchard.png"),
        AssetFile.svg_icon("gallery/pulse", "assets/gallery/pulse.svg", 64, 64),
    ]
    let assets = Assets.from_bundle(manifest[0..2])?
    run<Studio, i32>(Studio { assets }, "Asset studio", 450, 266)
}
```

- **Choose paths once.** `AssetFile` maps a logical name to a local path relative
  to `RADISH_RESOURCES`. In a stage manifest, an `assets` destination named
  `gallery/orchard.png` lands at `assets/gallery/orchard.png` relative to that
  directory. Use `Assets.from_directory` with an explicit root during development.
- **Keep color or tint by theme.** `AssetFile.svg` rasterizes a self-contained SVG
  in color. `AssetFile.svg_icon` retains its alpha mask, and `icon` draws it using
  the theme foreground or `Style.foreground`. It doesn't rerasterize or replace the
  texture when the palette changes. `Fit` and clipping apply as for other images.
- **Report bad assets early.** Missing files, duplicate names, invalid paths,
  corrupt inputs and excessive sizes return `AssetError` before first paint.
  SVG rasterization does not open files referenced inside the document. Use
  `Assets.get` when you need to verify a logical name explicitly; an unknown name
  in an ordinary image view remains blank instead of panicking.
- **Replace a live resource.** Use `put_png`, `put_image` or `put_svg` on your catalog,
  then `Runner.install_assets` to update a running window without resetting the
  model. Existing `Renderer.register_image` and manual runners still work.

The [Asset studio example](../../examples/#asset-studio) uses these same
local source files for its native run and static light/dark captures. Run it
headlessly from the repository root, without a display or downloads:

```sh
carrot run packages/radish/examples/asset_gallery.ct -- \
  --assets packages/radish/examples --capture studio-light.png studio-dark.png
```

## Install or bundle the window runtime

Desktop apps use SDL 3.2 or newer in the 3.x series. Use a package from your
platform or [SDL's official releases](https://github.com/libsdl-org/SDL/releases)
that matches the architecture of the application.

| Platform | Runtime file Radish looks for |
| --- | --- |
| Linux | `libSDL3.so.0` on the system library path, or a controlled development library path |
| macOS | `libSDL3.dylib` on the app's library search path; bundled apps should set their own runtime path |
| Windows | `SDL3.dll` next to the executable or in an approved DLL search directory; the current directory is not implicitly searched |

A headless test does not need SDL. A desktop app with software rendering still
uses SDL for the window. Bundle the runtime for the architecture you ship and
verify the app without developer tools on its library path.

## Optional accessibility provider

Radish uses the pinned **AccessKit C 0.24.0** ABI. The C release number is
different from the separately versioned Rust platform crates. Rendering and
keyboard input remain usable when the optional accessibility runtime is
missing; that is not an accessibility pass.

The offline helper at `packages/radish/tools/accesskit_provider.py` accepts
audited local library/license inputs with independently trusted SHA-256
digests. It verifies the target header and copies them into a new directory,
then emits the existing `file/version/license` staging entry. It never
downloads, builds or loads a provider. Follow
[`README.accesskit.md`](https://github.com/RicardoMilos7/carrot/blob/main/packages/radish/tools/README.accesskit.md)
for the exact source pin, manifest and verification commands.

An ordinary status query doesn't load native code:

```carrot
use radish.{AccessProviderInfo, accesskit_provider_status}

fn main() {
    let report: AccessProviderInfo = accesskit_provider_status()
    println("{:?}: {}", report.state, report.detail)
}
```

To **explicitly load an audited local provider**, use
`carrot run packages/radish/examples/doctor.ct -- --accesskit`. It distinguishes
an invalid override, an OS loader failure and a missing required symbol.
It doesn't load SDL, open a window or create an adapter. Failed attempts can
be retried; an already loaded provider is retained until process exit.

`Available` means the pinned symbol set loaded, not that origin/version,
adapter attachment or screen-reader behavior was verified. For a live window,
`accessibility_diagnostics(host)` adds its adapter's state;
`NativeRunner.accessibility_diagnostics()` reports the native-runner equivalent.
Verify naming, actions, focus and announcements on each target desktop.

## Native text providers

Desktop windows request native system typography through HarfBuzz and FreeType.
These are separate from SDL3 and wgpu-native. Missing libraries or a failed
system-face lookup use the embedded bitmap fallback, with one startup warning
per native window. `Renderer.new`/`Driver.new` remain deterministic and embedded
by default. Use `fonts.Font.system_checked(16.0)` to require native availability
before opening the app; `Font.system(16.0).is_native()` reports the selected path.

Obtain trusted matching-architecture builds, dependencies and notices through
your platform package manager or the official [HarfBuzz installation guide](https://harfbuzz.github.io/install-harfbuzz.html)
and [FreeType download/build guidance](https://freetype.org/download.html).
No build, launch or staging command downloads them automatically.

| Platform | Default loader names |
| --- | --- |
| Linux | `libharfbuzz.so.0`, `libfreetype.so.6` |
| macOS | `libharfbuzz.0.dylib`, `libfreetype.6.dylib`, including standard Homebrew paths |
| Windows | `harfbuzz.dll` / `libharfbuzz-0.dll`, `freetype.dll` / `libfreetype-6.dll` |

Nonempty `CARROT_HARFBUZZ_LIBRARY` and `CARROT_FREETYPE_LIBRARY` select explicit
provider files, independently. A failed override never falls back to system
lookup. Windows uses the wide loader for override paths; ordinary lookup uses
approved DLL directories and the executable directory, not implicit current
directory or `PATH` searches. Dependencies must also be discoverable; an external
provider's parent directory is not automatically added to their search path.

The offline stager accepts optional `harfbuzz` and `freetype` entries under
`providers`, with the same `file`, `version`, and `license` fields as other
providers. It records numeric HarfBuzz versions and FreeType 2.x versions, copies
only your supplied files/notices and sets absolute packaged overrides. This is
not a download or proof of the declared runtime version/ABI. Put any additional
dependencies under `libraries` using the exact names their import tables require.
On Windows, optional `loader_name` selects `harfbuzz.dll` or `libharfbuzz-0.dll`,
and `freetype.dll` or `libfreetype-6.dll`; preserve the names your builds import
instead of arbitrarily renaming DLLs. Without that field the first name is used.
All these provider names stay reserved even when the provider is omitted.

## Bring a GPU provider

From the repository root, `packages/gpu/tools/provider.py` downloads only the
pinned wgpu-native runtime to a directory you choose and verifies its SHA-256
digest. This is an explicit setup command, not part of building or launching
your application. Native and GPU runtime loading are separate: installing
wgpu-native does not supply SDL3.

On a POSIX shell:

```shell
export CARROT_WGPU_LIBRARY="$(python3 packages/gpu/tools/provider.py target/wgpu)"
carrot run website/native-examples/radish-counter.ct
```

On Windows PowerShell:

```powershell
$env:CARROT_WGPU_LIBRARY = python packages/gpu/tools/provider.py target/wgpu
carrot run website/native-examples/radish-counter.ct
```

Set `CARROT_WGPU_LIBRARY` to an absolute provider path. See the
[GPU API guide](../../../guide/gpu/) for buffer, pipeline and adapter details.
Radish's graphics layer can select Vulkan, Metal, Direct3D 12, or an available
GL provider. Which one can present depends on the OS, driver, native surface,
and adapter.

## Diagnose a desktop launch

Run the desktop doctor from a Carrot checkout. Its default check renders
a label in memory without loading SDL or a GPU provider. Add one of the
following options to isolate the part that fails:

```shell
carrot run packages/radish/examples/doctor.ct
carrot run packages/radish/examples/doctor.ct -- --gpu
carrot run packages/radish/examples/doctor.ct -- --window auto
carrot run packages/radish/examples/doctor.ct -- --window gpu
```

| Option | What it checks |
| --- | --- |
| *(none)* | Renders a label in memory; no SDL or GPU provider needed. |
| `--gpu` | Offscreen rendering and readback. |
| `--window auto` | Opens a window and reports its presentation path, falling back if needed. |
| `--window gpu` | Opens a window and fails if it cannot use the GPU path. |
| `--window software` | Checks SDL without probing the GPU. |

Only `--window` opens a window and reports its presentation path. The doctor
identifies the adapter when either check uses one. None of these checks
downloads a provider.

> **An adapter report is not proof.** It does not establish hardware
> acceleration or that a frame reached a real display.

## Report platform behavior accurately

- Record the OS, architecture, SDL version, adapter name, renderer mode, and
  whether the run actually presented in a window.
- A software Vulkan adapter can verify GPU API and shader correctness in CI.
  It is not a measurement of physical GPU performance.
- Open a native window and test scaling, text entry, and accessibility
  separately from [headless tests](../testing/).

## Bind desktop shortcuts

Use `Key.F5`, `Key.F11`, `Key.Insert` and the other named desktop keys in
`Element.shortcut`, `MenuCommand`, or `AppCommand`. The menu and command builder
methods still accept printable characters, so `.primary('s')` remains the
platform's usual Save chord. Use `.shortcut(Key.F5, modifiers)` when the key is
not a character, or when it must distinguish a keypad key from the main row.

```carrot
use radish.{AppCommand, CommandPalette, Key, Modifiers}

fn main(): Result<()> {
    let mut commands = CommandPalette<i32>.new()
    let plain = Modifiers.none()
    let mut control = Modifiers.none()
    control.ctrl = true
    commands.register(AppCommand.new(5, "Refresh", 50).shortcut(Key.F5, plain)).unwrap()
    commands.register(AppCommand.new(6, "Hard refresh", 60).shortcut(Key.F5, control)).unwrap()
    commands.register(AppCommand.new(11, "Fullscreen", 110).shortcut(Key.F11, plain)).unwrap()
    let menu = commands.menu_bar()
    assert_eq(menu.shortcut_command(Key.F5, plain), Option.Some(5))
    assert_eq(menu.shortcut_command(Key.F5, control), Option.Some(6))
    Result.Ok(())
}
```

The palette requires Ctrl, Alt, or the platform Meta modifier for keys that
normally type text or activate an editor, but it accepts unmodified function
keys. `Key.KeypadEnter` remains distinct in `Input.KeyDown` and custom shortcuts,
while default widget activation still treats it like Enter. Text and IME
commits are independent of key identity. An unmapped key remains `Key.Other`.
The opt-in native window adapter also keeps keypad keys distinct. Available
higher function keys depend on the platform and hardware; macOS follows SDL's
historical Print Screen, Scroll Lock and Pause aliases for the shared F13–F15 keys.
Desktop-reserved chords such as Alt+F4 may go directly to the OS; binding them
does not override that policy.

## Paste into a focused editor

Scroll a text field out of view without moving keyboard focus. Ctrl+V or
Command+V still pastes the current clipboard text into that field. The page
stays where you scrolled. A missing `ime_rect()` can mean the caret is
off screen even though the field still has focus.

`Runner` and attached `WindowSet` panes skip clipboard reads during IME
composition and for read-only, disabled or covered controls. If the clipboard
is unavailable, Radish skips that paste and keeps the window responsive.

In a headless test, set `tree.clipboard` to a synthetic value before
dispatching the shortcut. This checks editing without reading the system
clipboard.

## Open and save by file type

Show the formats your app accepts in the native file picker. Call this
from the desktop loop, not from `view` or a background worker:

```carrot
use radish.{Desktop, FileDialog, FileFilter, choose_file_filtered}
use window.WindowError

fn open_image(host: &Desktop, request: u32): Result<(), WindowError> {
    let filters = List<FileFilter>.from([
        FileFilter.new("Images", "png;jpg;jpeg")?,
    ])
    choose_file_filtered(host, request, FileDialog.Open, filters.as_slice())
}
```

The function returns after starting the request. Handle an immediate
`Err` there, then use `Runner.on_service` to match a later
`DesktopAction.File(request, answer)`. Check the request ID before changing
your model. `DialogResult.Selected(path)` gives you a path, not file data.
`Cancelled` means the user backed out; `Failed(reason)` is a platform error.
Your local filter list can go out of scope immediately.

For a destination, pass `FileDialog.Save` and an optional final argument
such as `"untitled.png"`. To omit filters, pass an empty list or keep
using `choose_file`. A filter takes semicolon-separated extensions without
leading dots (`tar.gz;zip` is valid), or `*` on its own. The picker accepts
32 filters at most and 255 UTF-8 bytes per label and pattern. A platform
can let the user ignore these hints. Verify the file's actual contents
before decoding and apply your own save and overwrite policy.

For example, SDL 3.2.28's macOS backend combines all the groups instead
of showing separate choices. It treats `tar.gz` as `gz` and skips the
extension restriction if any filter is `*`. Omit the wildcard if you want
the picker to suggest just the formats your app supports.

```shell
carrot run packages/radish/examples/file_picker.ct
```

This example shows a chosen path but never reads or writes it. On each
of Windows, macOS and Linux, try Open and Save as, change the file type if
the platform offers a selector, and cancel and reopen the dialog. Check
that each completed request updates only the original window.

## Pick a workspace folder

Use `choose_folder` to open a workspace or choose an export directory. It
accepts an optional starting location, which the system picker may ignore:

```carrot
use radish.{Desktop, choose_folder}
use window.WindowError

fn pick_workspace(host: &Desktop, request: u32, previous: str): Result<(), WindowError> {
    choose_folder(host, request, previous)
}
```

Call from the desktop loop. The folder picker returns one path via
`DesktopAction.File(request, answer)`, with the same `Selected`, `Cancelled`
and `Failed` results as the file picker. Give folder and file requests
different IDs if they can overlap in the same window.

If a request returns `WindowError.UnsupportedPlatform`, the SDL library lacks
the folder picker entry point and no answer will arrive. If the native picker
reports an error after the request starts, handle `DialogResult.Failed` instead.
Your app must still check the selected directory before opening a workspace
or writing exports.

In the `file_picker.ct` example above, choose **Open folder…** to display
the selected path. On each desktop platform, try selecting a directory
with a non-ASCII name, cancelling and reopening, and closing the requesting
window while its picker is open. The example never uses the returned path
to read or write anything.

## Import a batch of dropped files

Drag several files from the desktop file manager to receive one
`DesktopAction.Files(paths)` action for the completed drop. Route the
whole list through `Runner.on_service` instead of launching an unrelated
effect per file:

```carrot
use radish.DesktopAction

fn import_paths(action: DesktopAction): Option<List<String>> {
    match action {
        DesktopAction.Files(paths) => Option.Some(paths),
        _ => Option.None,
    }
}
```

Paths are owned, retain the platform's order, and can include spaces or
newlines. A standalone file drop still gives you a list of one. A
framed gesture that exceeds 256 paths or 1 MiB of path storage is
ignored rather than sending only some files. Radish doesn't open the
files; validate and handle the batch in your app.

In the `file_picker.ct` example, try dragging multiple files at once.
Check that the count and scrollable list update together, then try
dropping onto a second window and cancelling a drag without releasing.
Test the file manager on each desktop platform separately from synthetic
SDL event tests.

### Give an external drag a visual cue

Register a separate `Runner.on_drop_preview` mapper to turn
`DropPreview.Over(x, y)` and `DropPreview.Ended` into application messages.
`WindowSet.on_drop_preview` also passes the application window key. The
coordinates are logical pixels in that window. Use them to highlight a
visible candidate region, not to accept the payload. Preview does not
change pointer focus, select files, expose their names, or negotiate the
native cursor. A text drag may produce exactly the same preview as a file
drag.

```carrot
use radish.DropPreview

fn drag_cue(event: DropPreview): bool {
    match event {
        DropPreview.Over(x, y) => x >= 0.0 && y >= 0.0,
        DropPreview.Ended => false,
    }
}

fn main() {
    assert(drag_cue(DropPreview.Over(3.25, 8.5)))
    assert(!drag_cue(DropPreview.Ended))
}
```

`Ended` clears an active cue when the backend reports drop completion or
cancellation. Radish also clears it when SDL reports a new drag beginning,
or when the window is hidden, minimized or torn down. Some backends can
reject a drag without reporting an end. In that case, the cue can remain
until a later drag event that ends or resets it, or a window lifecycle
change.

The existing `DesktopAction.Files` message still carries the whole
batch after the drop. Keep validating that batch in the app and retain an
ordinary Open button. If SDL only reports completed drops, such as
Windows' legacy `WM_DROPFILES` fallback, the app still imports files but
never shows a preview.

Run `carrot run packages/radish/examples/file_picker.ct` and move an
external drag over the window. The banner reacts when the provider
reports positions. The path list does not change until a file batch
arrives. The dummy native fixture injects SDL events; use a real file
manager to verify the behavior on each desktop.

> **Wayland tip.** Use SDL's default compositor scale policy for drag hit
> testing. With the nondefault `SDL_VIDEO_WAYLAND_SCALE_TO_DISPLAY=1`,
> SDL 3.2.28 scales ordinary pointer and drag positions differently. On a
> fractionally scaled display, the preview can be offset from the pointer.
> Leave the setting unset or set it to `0` when testing the cue. The injected
> DPI test checks Radish's coordinate conversion, not a real compositor.

## Start a Radish app

Use a compiler from this checkout that bundles the Radish package and SDL
bridge. The starter provides a window, an Elm-style counter model, a
headless `Driver` test, and local greeting and icon assets.

```shell
carrot new field_notes --radish
carrot test --offline field_notes
carrot run field_notes
```

The test does not open a window. Running the app uses your installed
SDL3 provider. `use radish` loads the official package included with
Carrot; you do not need a registry dependency. Unlike plain `carrot new`,
the Radish template uses a portable app name that can be staged on all
three desktop platforms.

## Preserve development state across a restart

A Carrot edit still starts a new AOT process. For models that are tedious to
recreate, opt in to `DevCheckpoint`: pass an absolute local filename in a
trusted directory, your app ID, and a positive model schema version. Save
selected model fields explicitly, then load or migrate them before
`Program.new`, so the first view and startup effects see the restored model.

```carrot fragment
// In the new process, before Program.new:
let model = if build.profile == Profile.Dev {
    let checkpoint = DevCheckpoint.new(path, "org.example.field-notes", 2)?
    match checkpoint.restore(|version, payload| migrate_dev_model(version, payload)) {
        Result.Ok(DevRestore.Model(restored, _)) => restored,
        Result.Ok(DevRestore.Missing) => fresh_model(),
        Result.Ok(DevRestore.Incompatible(version)) => {
            eprintln("Ignoring dev checkpoint schema {version}; starting fresh")
            fresh_model()
        }
        Result.Err(problem) => {
            eprintln("Cannot restore dev state: {problem}")
            fresh_model()
        }
    }
} else {
    fresh_model()
}
```

In a developer-only save action, call `checkpoint.save(&model, encode_dev_model)`.
The encoder and migration are app code. Return `Option.None` to decline
serialization or reject a saved model. A restore never rewrites the checkpoint.
Do not serialize secrets, active effects, native handles, or process memory.
Navigation and window placement are retained only if your app explicitly saves
and restores those fields.

With `carrot watch run`, keep the checkpoint outside watched inputs (the top
level `target/` is ignored unless you also declare it as a build input).
Save before editing: watch stops the old process before building, so it cannot
reliably save on shutdown. The helper is enabled only in Dev and Test profiles
and is off unless your app calls it. Release calls return `Disabled` without
running codecs or doing file I/O. Build errors still appear in the terminal.
There is no in-process patching or state transfer over the network. An app
that is still running can opt into the separate diagnostic panel below.

You can exercise the restart without a window. Use a new, absolute filename
in a directory you own, then run these as separate processes:

```sh
carrot run packages/radish/examples/dev_checkpoint.ct -- save /absolute/path/dev-counter.state
carrot run packages/radish/examples/dev_checkpoint.ct -- restore /absolute/path/dev-counter.state
```

The first invocation saves count 42 under schema 1; the second restores it
into the newer schema before constructing the program. With `--release`,
the same commands report that checkpoints are disabled and leave the file alone.

## Display an app-owned development diagnostic

An app that can continue running after a failed operation can create a
`DevDiagnostic` and pass it to `dev_diagnostic_overlay`. Give each report a
fresh ticket, a title, a detail, and optionally a location label like
`src/preview.ct:12`. The overlay is a normal modal with scrollable plain
text, not a compiler log viewer. It never reads a source location or
interprets links or markup.

Call the wrapper on every development frame with your same underlying
view, including when you have no diagnostic. For example, your message
type can wrap `DevDiagnosticAction` as follows:

```carrot fragment
// In an App view; active is Option<&DevDiagnostic>.
dev_diagnostic_overlay(content, active, width, height, Msg.Diagnostic)
```

In update, compare the action's ticket with the current report. Dismiss
that report on `Dismiss(ticket)`, or decide whether to try the operation
again on `Retry(ticket)`. The widget will not retry, launch anything, or
clear the report by itself. Escape and outside presses send the same
Dismiss action as the Dismiss button, which is the initial focus.

The limits are 160 UTF-8 bytes for the title, 4096 for detail, and 384 for
location. A title and detail are required. Tabs and LF line breaks are
allowed only in detail; other control characters are rejected. Pass only
what you intend to display. There is no automatic error capture, process
watcher, stack scraping, or build integration.

This is separate from `DevCheckpoint`. If compilation fails after
`carrot watch run` stops the prior process, the errors still go to the
terminal. The panel is opt-in in Dev and Test. In other profiles,
construction returns `Disabled` and the wrapper returns the original
view before constructing a panel or mapping any actions.

The headless fixture exercises both paths without opening a desktop window:

```sh
carrot run packages/radish/examples/dev_diagnostic_overlay.ct
carrot run --release packages/radish/examples/dev_diagnostic_overlay.ct
```

A second headless fixture tests the combination. It writes a synthetic
count to a new temporary checkpoint and asks the app to restore it.
When the app declines the stored schema, Dismiss leaves the bytes
untouched. After the fixture explicitly enables its known migration,
Retry restores only the count and keeps the unrelated local note.
There is no watcher, automatic retry or process restart in this test.
The new scratch directory is removed when the test exits.

```shell
carrot test --offline packages/radish "checkpoint diagnostic recovery"
```

## Install the Radish CLI

From the Carrot checkout, install the `radish` command without fetching
anything from a registry:

```shell
CARROT_PACKAGES="$PWD/packages" carrot install --offline --path packages/radish-cli --bin radish
radish --help
```

The CLI is written in Carrot and uses its `args` package for commands, flags
and help. Use a matching Carrot compiler. To install into a separate directory
without updating `PATH`, add `--root /path/to/cli --no-modify-path` and call
its `bin/radish` directly (`bin/radish.exe` on Windows). On PowerShell, set
`$env:CARROT_PACKAGES = Join-Path (Get-Location) packages` before running
`carrot install` without the shell-style environment prefix.

Pass an existing, trusted local stage. Keep the stage unchanged during the
command. The CLI does not launch the app or load its bundled providers:

```shell
radish verify dist/field_notes
```

Package the same stage without Python once you have an existing output
directory outside it:

```shell
mkdir -p packages-out
radish archive dist/field_notes packages-out
```

The CLI writes ZIP for Windows targets and tar.gz for Linux and macOS. It
won't overwrite a previous archive. Both commands accept `--sha256 DIGEST`
to pin `bundle.json` against an independently obtained digest. Matching the
stage's own digests checks consistency, not who built it or whether to
trust it.

On Linux, you can also turn a prebuilt app into a stage or portable
archive directly. The `[tool.radish]` settings and target provider files
are described in the next section.

```shell
mkdir -p dist packages-out
radish stage field_notes/carrot.toml dist/field_notes \
  --target linux-x86_64 --executable /path/to/field_notes
radish dist field_notes/carrot.toml packages-out \
  --target linux-x86_64 --executable /path/to/field_notes
```

On a Linux host, the native `stage` and `dist` commands accept x86-64 and
ARM64 prebuilts for Linux, Windows, and macOS. Neither builds or downloads
anything, launches the app, or loads a provider. `stage` publishes a new
directory, including the `.app` layout for macOS. `dist` publishes a ZIP for
Windows or a tar.gz for Linux and macOS without leaving a staging
directory. To package a verified Linux stage as an unsigned Debian installer,
run:

```shell
radish deb dist/field_notes packages-out \
  --maintainer 'Field Notes Team <packaging@example.org>' --depends libc6
```

The native Debian writer supports amd64 and arm64 and refuses existing
output. A declared desktop icon must be a static 8-bit RGB or RGBA PNG
up to 512×512 and 2 MiB. The packaged desktop icon is re-encoded without
ancillary metadata; the original resource stays in the app. For paths
outside portable ASCII ustar, see the [Python Debian writer](#prepare-a-debian-package).
The Python tools below still cover
compiler builds, staging on Windows and macOS hosts, MSI and macOS installers.

If you already have the Linux executable but have not staged it yet, use
`radish dist --format deb` with the same project arguments as above and
`--maintainer 'Field Notes Team <packaging@example.org>'`. The stage is
private and temporary, and the final unsigned package is published only
after verification.

## Build and stage from the package manifest

TOML staging needs Python 3.11 or newer. The starter already declares
its application ID, display title and assets in `carrot.toml`. Give the app
its own reverse-DNS identifier before shipping. Add your actual local SDL
library and license for each target you build, for example:

```toml
[tool.radish.targets.linux-x86_64.providers.sdl3]
file = "vendor/linux-x86_64/libSDL3.so.0"
version = "3.2.28"
license = "vendor/linux-x86_64/SDL-LICENSE.txt"
```

These paths are examples, not files that the template installs. Use
relative paths inside the project, or explicit absolute paths to specific
local files. Other providers, additional shared libraries, and notices
use the same version/license and destination rules as JSON staging below.

From the Carrot checkout, with a matching `carrot` on your `PATH`:

```shell
python3 packages/radish/tools/stage.py field_notes/carrot.toml dist/field_notes --target linux-x86_64 --build
python3 packages/radish/tools/stage.py --verify dist/field_notes
```

`--build` validates the manifest, assets, and provider files before invoking
Carrot for a release build with `--offline`. It runs the build of a trusted
local project; it does not sandbox project build scripts. The stager does
not fetch providers or launch the resulting app. Replace `--build` with
`--executable /path/to/field_notes` to stage a prebuilt executable instead,
including a matching build from another desktop platform.

The name and version default to `[package]`. Set `name` or a numeric
`version` in `[tool.radish]` if the package name isn't a portable bundle
name or its version is inherited or pre-release. `title` becomes display
metadata, and optional `icon` names a destination in `[tool.radish.assets]`.
The icon file is staged as a resource, not embedded into the executable
or converted to a platform icon. Use a new output directory; the tool
won't replace an existing bundle. Staging does not install, sign, notarize,
submit, or update the app. Package the verified stage separately below.

## Package a prebuilt project in one command

With Python 3.11 or newer, give `--dist` your own project's `carrot.toml`,
a prebuilt executable that matches the selected target, and an existing
output directory. The stager reads that target's local providers, licenses
and assets from the same manifest described above.

```shell
mkdir -p dist
python3 packages/radish/tools/stage.py --dist archive field_notes/carrot.toml dist \
  --target linux-x86_64 --executable /path/to/field_notes
```

Use `--dist archive` to make a [portable archive](#package-a-portable-archive)
for any supported thin target, or `--dist deb` on a Linux target:

```shell
python3 packages/radish/tools/stage.py --dist deb field_notes/carrot.toml dist \
  --target linux-x86_64 --executable /path/to/field_notes \
  --maintainer 'Field Notes Team <packaging@example.org>'
```

The [Debian requirements](#prepare-a-debian-package), including the PNG
icon rule if one is declared, still apply. Each invocation packages one
target. It verifies a temporary stage, removes it on success or error,
and prints the final artifact and manifest SHA-256 digests. Supply
`--sha256 DIGEST` to require a byte-identical manifest to one saved from a
separate trusted stage. The final artifact is the same as with the two
explicit steps and will not overwrite an existing one. This mode does not
build, restore dependencies, launch the app, sign or install it. Use
the separate [Windows MSI](#prepare-a-windows-msi) and
[macOS package](#prepare-a-macos-package) steps for those installer formats.

## Stage an app with its assets

The original JSON workflow still works for any already-built app. To try it,
build the small greeting app and give it one line of text. These commands
assume Linux x86-64, Python 3.9 or newer,
and an existing local SDL build. The staging step never downloads anything.

```shell
mkdir -p target/greeting
carrot build packages/radish/examples/bundled.ct -o target/greeting/greeting
printf 'Fresh Radish\n' > target/greeting/greeting.txt
```

Save this as `target/greeting/app.json`. Replace the two SDL paths and
the version with the **actual** library and license you intend to ship.

```json
{
  "name": "Greeting",
  "identifier": "org.example.greeting",
  "version": "1.0.0",
  "target": "linux-x86_64",
  "executable": "greeting",
  "assets": { "greeting.txt": "greeting.txt" },
  "providers": {
    "sdl3": {
      "file": "/opt/SDL/lib/libSDL3.so.0",
      "version": "3.2.28",
      "license": "/opt/SDL/LICENSE.txt"
    }
  }
}
```

Stage into a **new** directory, then run from somewhere else. Use
`--smoke` to print the asset and first frame's renderer and exit, or
omit it to keep the window open.

```shell
python3 packages/radish/tools/stage.py target/greeting/app.json dist/greeting
python3 packages/radish/tools/stage.py --verify dist/greeting
launcher="$PWD/dist/greeting/run"
(cd /tmp && "$launcher" --smoke)
```

The launcher sets `RADISH_RESOURCES` to an absolute path. The example
joins it with `assets/greeting.txt` instead of assuming a working directory.
Relative input files must stay inside the manifest directory, including
through symlinks. Use an explicit absolute path for another local file.

The verification step reads the staged folder without running the app. It
rejects changed, missing or extra files, links and conflicting paths. If
you copy the folder to another machine, keep the printed `bundle.json`
SHA-256 separately and add `--sha256 DIGEST` to the verification command
there, replacing `DIGEST` with that value. Otherwise a changed file and
a rewritten manifest can agree. Verify before signing, not after.

| Detail | What to know |
| --- | --- |
| **Other targets** | Choose `linux`, `windows` or `macos` followed by `-x86_64` or `-aarch64`. Supply matching native files. Use `run.cmd` on Windows or `Greeting.app/Contents/MacOS/run` on macOS. This tool stages thin binaries, not universal macOS builds. |
| **Extra runtimes** | Add `wgpu` (version `29.0.1.1`) or `accesskit` (version `0.24.0`) under `providers`, each with its own `file`, `version` and `license`. For other shared dependencies use a top-level `libraries` object keyed by loader filename with the same three fields. Omitted providers may still be available through system lookup. |
| **Before shipping** | Inspect `bundle.json` for files, SHA-256 digests and declared versions. Include any extra licenses through `notices`, a destination-to-source map like `assets`. Test each target with a clean environment. Staging checks binary headers, not provider authenticity, ABI compatibility or transitive dependencies. The result is unsigned. Use a portable archive or prepare a [Windows MSI](#prepare-a-windows-msi), [Debian package](#prepare-a-debian-package), or [macOS package](#prepare-a-macos-package); signing and store submission are separate steps. |

## Package a portable archive

Once an app is staged, package that exact directory for download. This works
with either a project's `carrot.toml` staging flow or the JSON manifest above:

```shell
python3 packages/radish/tools/stage.py --archive dist/field_notes dist
```

The output directory must already exist and be outside the staged bundle.
The target selects the format: Windows gets a ZIP; Linux and macOS get a
`.tar.gz` with executable permissions preserved. For example, an app named
`Field` at version `1.2.3` staged for Linux x86_64 becomes
`Field-1.2.3-linux-x86_64.tar.gz`. The archive contains one outer folder with
the complete staged layout, including the launchers, assets, provider
licenses, notices and `bundle.json`. On macOS keep that folder intact:
the `.app` is next to the manifest, not a replacement for the outer folder.

Packaging verifies the stage first and rechecks file digests while copying.
Keep the stage unchanged during the operation. Pass `--sha256 DIGEST` to
compare `bundle.json` with a digest you saved independently. The command
prints both the archive and manifest SHA-256. It won't overwrite an existing
archive. On POSIX, the output filesystem must support hard links so a
finished archive can be published without replacing another file.

The archive uses fixed times and portable permissions, without machine-
specific owner information or source paths. Identical staged bytes
produce the same archive with the same Python compression tools.
No compiler, SDK or network connection is needed for this step.

On each clean target, compare the archive SHA-256 with the value from your
trusted release, extract into a new directory, then run `stage.py --verify`
on the extracted outer folder. Launch with `run.cmd` on Windows, `./run` on
Linux, or open the contained `.app` on macOS. Check that the asset,
window and bundled providers work on that machine. Archives are **not**
installers: they don't register apps, sign code or notarize macOS
downloads. Unsigned downloads may be blocked by the target's normal
security policy.

## Prepare a Windows MSI

On Windows with Python 3.13 or later, use an explicitly trusted local
[WiX v4 command-line tool](https://docs.firegiant.com/wix/tools/wixexe/)
with its compatible .NET runtime already available. Package your own
verified stage; the command won't install or download these tools.

```powershell
py -3.13 packages/radish/tools/stage.py --windows-msi dist/field_notes dist `
  --wix 'C:\TrustedTools\wix.exe' --manufacturer 'Field Notes Team'
```

Use a lowercase reverse-DNS bundle ID, a three-part version in the MSI
range (up to 255.255.65535), and plain ASCII title/manufacturer labels.
MSI asset paths use a narrower ASCII filename subset than ZIP; rename
unsupported paths and restage, or use ZIP. Use local folders on fixed
drives without reparse points. Keep the output outside the stage and on
a volume with Windows file permissions such as NTFS.
The explicit WiX path must be an absolute path to your trusted, preinstalled
`wix.exe`; the tool and its runtime are prerequisites, not app inputs.

This creates one unsigned MSI with an embedded cabinet for either Windows
x64 or Arm64. For example: `Field-1.2.3-windows-x86_64.msi`. Its
per-user installation would keep the original staged files together under
`%LOCALAPPDATA%IDENTIFIER-radish-x64` (or the `-arm64` folder),
including `run.cmd`, the adjacent `bundle.json`, providers, assets,
and notices. Its Start Menu shortcut targets that installed launcher.
The uninstall entry uses Windows' normal installed-app settings.
The included artwork is not converted to a Windows shortcut icon.

The command checks digests as it creates a private payload snapshot and
won't overwrite an existing MSI. Pass `--sha256 DIGEST` to pin an
independently recorded stage manifest. It prints both SHA-256 values.
Always increment the version for changed releases; reuse of the same
version is not a release upgrade. WiX owns the final cabinet bytes,
so repeatable names do not imply a byte-for-byte identical MSI.

Packaging does not run the app or install the MSI. It does not run a
project build, restore packages, download providers, use installer
custom actions, or sign artifacts. Validate your MSI on your Windows
host before distribution. Use WiX's database inspection/validation on
the artifact you built and trust, without starting its installer:

```powershell
$wix = 'C:\TrustedTools\wix.exe'
$msi = 'dist\Field-1.2.3-windows-x86_64.msi'
Get-FileHash $msi -Algorithm SHA256
& $wix msi decompile -o 'dist\field-review.wxs' $msi
& $wix msi validate $msi
```

Check metadata, architecture, the embedded cabinet, the exact file set,
and the Start Menu and uninstall records. Resolve validation failures,
do not suppress them. Installation, opening from Start, license/resource
checks, and uninstall still need a clean Windows account per target.

## Prepare a Debian package

Package a verified Linux stage offline with Python 3.9 or later. Set a
stable lowercase reverse-DNS ID, such as `org.example.field-notes`, in
your app manifest first. The identifier, not your app's display name,
becomes the Debian package name. Set a maintainer contact for the package.

```shell
python3 packages/radish/tools/stage.py --deb dist/field_notes dist \
  --maintainer 'Field Notes Team <packaging@example.org>'
```

The target chooses `amd64` or `arm64`, and the filename is
`IDENTIFIER_VERSION_ARCH.deb`. The package would install the verified stage
at `/opt/IDENTIFIER`, including bundled runtimes, assets and licenses. The
entry in `/usr/share/applications/IDENTIFIER.desktop` launches the existing
Radish launcher. If you declare an icon, use a static, noninterlaced 8-bit
RGB or RGBA PNG (at most 512×512 and 2 MiB), or remove the icon declaration
before staging. In particular, replace the starter's SVG icon with a PNG
for this workflow. The menu icon is repacked without ancillary metadata;
the original asset remains in `/opt/IDENTIFIER`.

Use `--depends` once per audited system dependency if needed, for instance
`--depends libc6`. The tool does not determine required library versions
or fetch them. Packaging runs no app, installer, package manager or
maintainer script. It refuses an existing output name and prints both
SHA-256 digests; `--sha256` can pin a separately saved `bundle.json` digest.
The artifact is unsigned. There is no signing, rollback, or automatic update
support, and this command only creates Debian packages.

To inspect trusted output without installing it, use `dpkg-deb` if available.
The example below assumes ID `org.example.field-notes`, version `0.1.0`, and
Linux x86_64. Compare the printed SHA-256 with the saved artifact digest.

```shell
package=dist/org.example.field-notes_0.1.0_amd64.deb
sha256sum "$package"
dpkg-deb --info "$package"
dpkg-deb --contents "$package"
inspect=$(mktemp -d)
dpkg-deb --extract "$package" "$inspect"
python3 packages/radish/tools/stage.py --verify "$inspect/opt/org.example.field-notes"
```

Confirm the expected architecture, desktop entry, notices and libraries.
Passing this check does not prove the application will run against a clean
distribution's installed libraries. Verify your real desktop and intended
Linux distribution separately before shipping.

## Prepare a macOS package

On a Mac with Apple's preinstalled `/usr/bin/pkgbuild`, package an already
staged `macos-x86_64` or `macos-aarch64` app:

```shell
python3 packages/radish/tools/stage.py --macos-pkg dist/field_notes dist
```

Use a lowercase reverse-DNS bundle ID and a three-part version such as
`1.2.3`. A stage named `Field` at that version becomes
`Field-1.2.3-macos-aarch64.pkg` when built for Arm. The package's
installation location is `/Applications/IDENTIFIER`. Keep the `.app` and
the adjacent `bundle.json` together there so the launcher can find its
runtime metadata. Assets, bundled providers, and licenses remain in the
same locations relative to the app. Artwork is preserved, not converted
to a Finder icon. Bundle relocation during install is disabled.

Use only your own trusted stages and locally vetted providers; the
manifest is not proof of the origin or runtime safety of any binary.
Packaged bytes are copied into a private snapshot and checked against
that manifest before calling the Apple tool. Use `--sha256 DIGEST` to pin
a manifest digest saved independently. The command won't replace an
existing artifact; the output directory must be outside the stage on a
volume that supports hard links. The command prints installer and stage
SHA-256 values. Artifact names are repeatable, but Apple's tool can produce different
package bytes on repeat builds.

This creates a local, unsigned payload-only component installer; it
does not run the app, an installer, or an install hook. It does not fetch
tools or providers, sign, notarize, upload, combine architectures, or
handle app upgrades or rollback. macOS may reject unsigned packages under
its normal policy. See [Apple's packaging guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)
for release distribution requirements.

Inspect your own package without installing it, on the Mac. In the
verification command substitute the stage digest reported when packaging:

```shell
package=dist/Field-1.2.3-macos-aarch64.pkg
shasum -a 256 "$package"
inspect=$(mktemp -d)
/usr/sbin/pkgutil --expand-full "$package" "$inspect/expanded"
python3 packages/radish/tools/stage.py --verify "$inspect/expanded/Payload" --sha256 DIGEST
```

Confirm the expected package ID, version and installation location in
`PackageInfo`, no `Scripts` member, and the full checked payload. Real
installation and launch checks belong on a clean Mac of each supported
architecture. Test only a package you trust, using the host's normal
security policy.

## Verify a signed release manifest offline

Use the finished portable archive or Debian package, not the staging
directory. The unsigned macOS and Windows installer workflows above
do not yet feed this tool. The tool records the app ID, exact numeric version, channel,
target, safe filename, bytes and SHA-256. It does not interpret the
artifact's contents.

```shell
tool=packages/radish/tools/update_manifest.py
artifact=dist/Field-1.2.3-linux-x86_64.tar.gz
public_key=trusted-release-public.pem
openssl=/usr/bin/openssl   # change to your trusted local OpenSSL 3 executable
python3 "$tool" prepare "$artifact" dist/field.payload.json \
  --app-id org.example.field --version 1.2.3 --channel stable --target linux-x86_64
```

Have your release signer sign the **exact** payload bytes with its
Ed25519 key. Do not reformat the file or sign just the artifact digest.
For example, the release signer can use
`openssl pkeyutl -sign -rawin -inkey /secure/release-key.pem -in field.payload.json -out field.sig`.
That is separate from the Radish tool, which never accepts a private key.

Obtain the trusted public key and its pinned SHA-256 separately from
the artifact and manifest. `key-id` prints the SHA-256 of the canonical
DER for a public key you already trust. Do not copy a key or fingerprint
from an unverified download and treat it as a trust decision.

```shell
pin=REPLACE_WITH_INDEPENDENTLY_TRUSTED_PUBLIC_KEY_SHA256
python3 "$tool" assemble dist/field.payload.json dist/field.sig "$artifact" dist/field.signed.json \
  --public-key "$public_key" --key-sha256 "$pin" --openssl "$openssl"
python3 "$tool" verify dist/field.signed.json "$artifact" \
  --app-id org.example.field --version 1.2.3 --channel stable --target linux-x86_64 \
  --public-key "$public_key" --key-sha256 "$pin" --openssl "$openssl"
```

Assembly verifies before publishing and refuses to replace an existing
file. Verification uses a local OpenSSL 3 program and rehashes the exact
artifact without extracting, executing or modifying it. Get the expected
release identity from your own policy, not from the manifest you're checking.
Never reuse the same app, channel, target and version for different release
bytes. The verifier does not choose a newer version, remember an installed
version, rotate keys, or prevent replay on its own. Keep artifacts immutable
after verification, including before a separate installer consumes them.

The signed manifest is not Authenticode, Developer ID signing, notarization,
a signed Linux repository or an auto-updater. It does not download or install.
See the [support status](../status/#match-the-checks-to-the-app-you-are-shipping)
before relying on it for a release.

## Keep unsaved work on close

A window can opt into a close guard. Leave it unguarded for immediate closure.
For a document, prompt only when its current revision is dirty. Use the guard's
request and save-attempt identifiers to associate an asynchronous reply with
the same window and revision. If a save fails or the document changes while
saving, keep the window open rather than discarding the newer draft. A desktop
window the OS has already destroyed cannot be reopened by the guard.

Try the [Field Notes screenshot](../../#dui-screens-title), or run the native
sample from the repository root:

```shell
carrot run packages/radish/examples/unsaved_note.ct
```

Edit the example note and request close to exercise Save, Discard, and Cancel.
The headless tests use their own temporary files.

### Wire a close guard to the runner

Keep `CloseGuard` and `ClosePrompt` in the model. `guard_window` below is the
`Runner.on_close` hook: call it before `runner.run()`. For a `WindowSet`, the
read callback also receives the application window key; return the guard for
that document, not a shared global flag.

Only a new `CloseEvent.Save` returns a `CloseTicket` from `update`. Capture one
immutable draft, start one effect, and return `Saved(ticket)` or
`Failed(ticket)` after persistence actually completes. Never mark a write as
successful just because it started. An edit during the save keeps the newer
draft open, and old tickets cannot accept a newer prompt. Cancel abandons the
close request, not an already running write.

This standalone example writes **only inside a temporary directory**. It tests
Escape/Cancel, a real asynchronous Save, Discard without a write, and a failed
write that preserves the dirty state. The headless polling helper is only for
the test; the desktop runner delivers effect completions itself.

```carrot
use std.fs
use std.io.read_to_string
use std.task
use std.time.Instant

use radish.{
    App,
    CloseEvent,
    CloseGuard,
    ClosePhase,
    ClosePrompt,
    Driver,
    Effect,
    Element,
    Key,
    Modifiers,
    Runner,
    text_area,
}
use tempfile.TempDir

enum Msg : Clone {
    Edit(String),
    Close(CloseEvent),
}
struct Note {
    path: String,
    body: String,
    close: CloseGuard,
    prompt: ClosePrompt,
}

Note : App<Msg> {
    fn view(&self): Element<Msg> {
        let editor = text_area<Msg>(self.body.as_str(), "Note").named("Note").key("note").autofocus().on_input(Msg.Edit)
        self.prompt.view<Msg>(&self.close, editor, "Unsaved note", 400.0, Msg.Close)
    }

    fn update_effect(&mut self, message: Msg): Effect<Msg> {
        match message {
            Msg.Edit(value) => {
                self.body = value
                self.close.set_dirty()
            }
            Msg.Close(event) => {
                if let Option.Some(ticket) = self.close.update(event) {
                    let path = self.path.clone()
                    let snapshot = self.body.clone()
                    return Effect<Msg>.perform(|| {
                        let result = if fs.write(path.as_str(), snapshot.as_bytes()).is_ok() {
                            CloseEvent.Saved(ticket)
                        } else {
                            CloseEvent.Failed(ticket)
                        }
                        Msg.Close(result)
                    })
                }
            }
        }
        Effect.none()
    }
}

// This is the native host hook; the test below never opens a window.
fn guard_window(runner: &mut Runner<Note, Msg>) {
    runner.on_close(|model| model.close, Msg.Close)
}

// Only the headless test polls; Runner delivers these completions itself.
fn settle(d: &mut Driver<Note, Msg>) {
    let start = Instant.now()
    while !d.program.subscriptions.is_empty() && start.elapsed().as_millis() < 5000 {
        task.yield()
        d.advance(0)
    }
    assert(d.program.subscriptions.is_empty())
}

fn main() {
    let dir = TempDir.new().unwrap()
    let path = dir.join("note.txt")
    let model = Note {
        path: path.as_str().to_string(),
        body: String.new(),
        close: CloseGuard.new(),
        prompt: ClosePrompt.new(),
    }
    let mut d = Driver<Note, Msg>.new(model, 400.0, 320.0)
    assert(d.type_text("Harvest"))
    d.program.send(Msg.Close(CloseEvent.request(1, 1)))
    let _ = d.program.frame()
    let _ = d.press(Key.Escape, Modifiers.none())
    assert_eq(d.program.model.close.phase(), ClosePhase.Idle)
    assert(d.program.model.close.dirty())
    assert(!fs.exists(path.as_str()))

    d.program.send(Msg.Close(CloseEvent.request(1, 2)))
    let _ = d.program.frame()
    assert(d.click("close-save"))
    settle(&mut d)
    assert_eq(d.program.model.close.phase(), ClosePhase.Accepted)
    let saved = read_to_string(path.as_str()).unwrap()
    assert_eq(saved.as_str(), "Harvest")

    d.program.send(Msg.Edit("Later draft".to_string()))
    d.program.send(Msg.Close(CloseEvent.request(1, 3)))
    let _ = d.program.frame()
    assert(d.click("close-discard"))
    assert_eq(d.program.model.close.phase(), ClosePhase.Accepted)
    let unchanged = read_to_string(path.as_str()).unwrap()
    assert_eq(unchanged.as_str(), "Harvest")

    d.program.model.path = dir.join("missing/note.txt").as_str().to_string()
    d.program.send(Msg.Edit("Retry me".to_string()))
    d.program.send(Msg.Close(CloseEvent.request(1, 4)))
    let _ = d.program.frame()
    assert(d.click("close-save"))
    settle(&mut d)
    assert_eq(d.program.model.close.phase(), ClosePhase.Failed)
    assert(d.program.model.close.dirty())
    assert(d.click("close-cancel"))
    assert_eq(d.program.model.close.phase(), ClosePhase.Idle)
}
```

For real documents, use your application's safe persistence policy in place
of the small test's `fs.write`. The
[complete Field Notes example](https://github.com/RicardoMilos7/carrot/blob/main/packages/radish/examples/unsaved_note.ct)
stages and syncs a temporary file before a no-clobber commit, handles errors
with the matching ticket, and tests conflicting files and late completion:

```shell
carrot test packages/radish/examples/unsaved_note.ct
```

## Remember window placement between launches

A desktop launcher, installed app, or test may start from any working
directory. Use a stable, lower-case application ID, such as
`org.example.notes`, and ask Radish for the relevant storage directory.
Change the file's format version when needed, not the application ID.

| Target | Config | Data | Cache |
| --- | --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/<id>` or `$HOME/.config/<id>` | `$XDG_DATA_HOME/<id>` or `$HOME/.local/share/<id>` | `$XDG_CACHE_HOME/<id>` or `$HOME/.cache/<id>` |
| macOS | `~/Library/Application Support/<id>` | `~/Library/Application Support/<id>/Data` | `~/Library/Caches/<id>` |
| Windows | `%APPDATA%\<id>` (roaming) | `%LOCALAPPDATA%\<id>\Data` | `%LOCALAPPDATA%\<id>\Cache` |

`preferences_dir(id)` still resolves the config directory.
`storage_dir(id, StorageKind.Data)` and `storage_dir(id, StorageKind.Cache)`
resolve the other two. Linux uses an XDG root only when it is absolute.
Resolution never creates a directory, checks permissions or falls back to
the working directory. Call `create_storage_dir(id, kind)` explicitly when
you're ready to write. Do not mix preferences with installed resources or
keep the only copy of user data in the cache.

```carrot
use radish.{StorageKind, preferences_dir, storage_dir}

fn main() {
    if let Result.Ok(dir) = preferences_dir("org.example.notes") {
        assert(dir.join("window-state.txt").is_absolute())
    }
    if let Result.Ok(cache) = storage_dir("org.example.notes", StorageKind.Cache) {
        assert(cache.is_absolute())
    }
}
```

Run the workspace settings example from the repository root:

```shell
carrot run packages/radish/examples/preferences.ct
carrot test packages/radish/examples/preferences.ct
```

Move or resize the window, click **Remember window**, and wait for **Saved**.
Reopen to restore the placement. If the file is missing or invalid, the
example opens the default window. When a saved monitor is unavailable,
`Desktop.restore` leaves positioning to the window manager. Nothing is
written just because the app opened or closed. The headless tests use owned
temporary directories and do not require SDL window access.

For your own settings, pass owned data to `Effect.perform`, not a window
handle or a borrowed model. Create the directory explicitly, then call
`save_atomic(path, bytes)` in the worker. `WindowState.save` and
`WindowPlacement.save` use this helper without changing their versioned
formats. Use one save at a time: canceling delivery of a reply does not
interrupt a worker already writing.

`save_atomic` writes a temporary file beside the destination, syncs and
closes it, then replaces the destination in one rename. A failed operation
doesn't delete or truncate the old file. The Windows path uses UTF-16
Win32 replacement and never reopens the just-replaced file as part of saving.
A window or another process may hold a file open in a way that blocks
replacement; handle the error without deleting the old file. A file sync
doesn't promise that its new directory entry survives power loss. A crash
before the rename can leave a temporary sibling without replacing the old
preferences. Use trusted app-owned directories, and don't store credentials
as settings.

### Version and validate typed settings

`load_settings_text` distinguishes missing files from unreadable, invalid
UTF-8 or oversized files. Apply application defaults in your decoder and
make migrations explicit. The JSON example below accepts only version 1
and a valid zoom range. TOML applications can use the same storage helpers
with their own decoder. Don't write defaults back automatically on a
read failure, especially when an older app encounters a newer format.

```carrot
use json
use radish.{load_settings_text, save_atomic}
use tempfile.TempDir

struct NotesSettings : Serialize, Deserialize {
    version: u8,
    zoom: u16,
}

fn read_settings(path: str): NotesSettings {
    if let Result.Ok(Option.Some(source)) = load_settings_text(path, 16384) {
        if let Result.Ok(saved) = json.from_str<NotesSettings>(source.as_str()) {
            if saved.version == 1 && saved.zoom >= 75 && saved.zoom <= 200 {
                return saved
            }
        }
    }
    NotesSettings { version: 1, zoom: 100 }
}

fn main() {
    let dir = TempDir.new().unwrap()
    let filename = dir.join("settings.json")
    let path = filename.as_str()
    assert_eq(read_settings(path).zoom, 100)
    let chosen = NotesSettings { version: 1, zoom: 125 }
    let contents = json.to_string(&chosen).unwrap()
    save_atomic(path, contents.as_bytes()).unwrap()
    assert_eq(read_settings(path).zoom, 125)

    let newer = r#"{"version":2,"zoom":125}"#
    save_atomic(path, newer.as_bytes()).unwrap()
    assert_eq(read_settings(path).zoom, 100)
    assert_eq(load_settings_text(path).unwrap().unwrap().as_str(), newer)

    let broken = "not JSON"
    save_atomic(path, broken.as_bytes()).unwrap()
    assert_eq(read_settings(path).zoom, 100)
    assert_eq(load_settings_text(path).unwrap().unwrap().as_str(), broken)
}
```

## Read the staged app's identity

Staged launchers point `RADISH_BUNDLE_MANIFEST` at their own `bundle.json`,
even when the app is launched from another working directory. Use
`bundle_metadata()` to get the app slug, identifier, version, target and
optional display title without hard-coding them again:

```carrot
use radish.bundle_metadata

fn main() {
    match bundle_metadata() {
        Result.Ok(Option.Some(app)) => {
            println("{app.display_name()} ({app.version})")
            println("Settings identifier: {app.identifier}")
        }
        Result.Ok(Option.None) => println("Development run: no staged identity"),
        Result.Err(reason) => eprintln("Bundle identity unavailable: {reason}"),
    }
}
```

An ordinary development run returns `None`; it does not search the current
directory. `read_bundle_metadata(absolute_path)` also accepts an explicit
`bundle.json`. Both paths are read-only, cap input at 1 MiB and retain only
identity fields. Neither opens assets/providers listed by the manifest.
Missing or incompatible reports, invalid UTF-8/JSON and oversized input are
errors; handle them without overwriting the report.

`packages/radish/examples/bundle_identity.ct` is a no-window identity probe.
It prints the staged identity when launched from a bundle and a development
message when `RADISH_BUNDLE_MANIFEST` is unset. It doesn't load SDL or a GPU.

This is **descriptive identity, not proof of authenticity**. It does not
verify signatures, file hashes or a trusted bundle digest. Keep bundle
verification separate, and never use this API for an authorization decision.
Single-instance activation, OS deep-link/file-open delivery and update
installation remain separate work; reading the identity enables none of them.

### Pass startup data to your app

If your launcher or app has already decided what to pass, configure
`RunOptions.launch_activation(value, wrap)` with `LaunchActivation.Arguments`,
`Files` or `Url`. The mapper sends one normal app message before the first
frame, after successful setup. The headless startup path uses the same
mapper. A previously requested close or quit takes priority.

Values are inert strings. Radish neither reads nor classifies process
arguments, interprets a URL or path, opens anything, nor installs OS
associations. Validate meaning in the app before acting on a value.

## Experimental native window runner

`NativeRunner` opts a single-window Elm program into the Carrot `window`
package's own host instead of SDL3. It remains separate from `Runner` and
`WindowSet`; this does not establish parity with all of their desktop services.

Build the compiler from the same checkout so it contains the native shim, then
run the example on a supported desktop. Select the backend explicitly:

```bash
target/ci/carrot run packages/radish/examples/native_counter.ct -- x11 software
target/ci/carrot run packages/radish/examples/native_counter.ct -- wayland auto
target/ci/carrot run packages/radish/examples/native_services.ct -- wayland
```

`software` does not open a GPU device. `gpu` requires a direct surface; failure
is reported instead of falling back. `auto` tries a direct GPU surface, then
presents software pixels and exposes the reason in `fallback_reason`. A device
opening successfully does not by itself prove a frame was presented: inspect
`presentation`. On AppKit the runner acquires a Metal layer only for its GPU
surface, releasing it before software fallback or window close.

The native runner uses text clipboard and IME services on backends that
provide them. Request an asynchronous file or folder chooser with
`choose_file` and route its answer with `on_service`. Native service failures
are distinct from cancellation; `desktop_error` reports a clipboard, caret or
Metal-release failure without stopping the Elm loop.

When the pinned AccessKit provider is available, the native runner attaches it
before showing the window and services accessibility even when no repaint is
needed. Check `accessibility_status` rather than inferring support from a visible
window. Real screen-reader behavior, including Wayland window-origin limitations,
still needs to be checked on the target desktop.

When testing, click **Increment**, then focus it with Tab and activate it with
the keyboard. Resize and close the window. Repeat the check with `gpu` and use
a real supported adapter before reporting hardware GPU presentation.

### Route a drained window event batch

If you own the native event pump, keep one `WindowInputRoutes` per loop.
Register each live window with its scale. Before translating a drained batch,
call `retire_destroyed(batch)` and tear down the returned windows' app resources
once. Earlier redraw or resize events in the same batch no longer target a live
handle; a normal close request still goes through your close policy.
Use the returned window ID to route each remaining action, not the focused
window or a shared pointer position. The `WindowInputRoutes` example in the
[API reference](/api/) covers this with synthetic events and no desktop.

### Map native controller input to app messages

Call `runner.on_gamepad(mapper)` to opt in. A mapper receives one
`NativeGamepadEvent` and returns `Option<Msg>`; returning `None` ignores
that packet. `Event` wraps `window.GamepadEvent` with the original device
ID, button/axis or connection data. Map only the controls your app needs.
Radish does not turn a controller into a mouse or keyboard.

The window must be visible and focused, with no blocking Radish modal in the
committed view or active close guard. After the mapper sees input,
`Suspended` is delivered once on route loss (for example blur, hide, a modal,
closing, replacing or removing the mapper, or a failed step). Clear all held
buttons and axes in the model on this signal. It is not a hardware
`Disconnected` event. A closed runner delivers the reset to its model but
does not start new effects. Fresh packets resume when eligible; the hook does
not replay the connection list or held inputs. For decisions made before the
next view commits, also check your model state in `update`.

Run the controller sample on a compatible desktop with
`carrot run packages/radish/examples/native_gamepad_actions.ct -- x11`,
replacing `x11` with `wayland`, `win32` or `cocoa` as appropriate. The
sample maps the south button to an increment and shows the most recent
left-stick X event. It also works with the usual keyboard and pointer
controls when no controller is available.

This hook does not enumerate devices, offer haptics, or route two-contact
gestures. It is not an SDL `Runner` or `WindowSet` API. Actual device support
and real desktop behavior depend on the native backend.

## Configure an opt-in native window

Use `NativeRunner.open_configured(program, window_config, backend, mode)`
when you need the native backend to apply startup size limits, decorations,
initial maximization, or supported topmost hints. It attaches access support
before first show. A hidden configuration stays hidden until
`set_visible(true)`; the app can step without presenting while hidden.

Both the SDL runner and `NativeRunner` install `App.initial_assets()`
before their first frame. Use `install_assets` to upsert a catalog later.
The native runner is still opt-in; its desktop services and GPU presentation
need platform verification.

## Request an opaque custom SDL frame

`RunOptions.decorations(false)` requests a borderless SDL window at
creation. Standard decorations are still the default. Provide accessible
close and maximize/restore buttons, and keep drag regions away from those
controls. Use `Desktop.set_hit_regions` with rectangles in SDL client units
(not framebuffer pixels). The example converts its logical drag strip using
observed geometry and rebuilds the hit map on size or scale changes.

```shell
carrot run packages/radish/examples/frameless_window.ct
```

The example restores standard decorations if the backend rejects custom
hit tests. This API does not provide window transparency, backdrop
materials, compositor snap layouts or guaranteed double-click behavior.

### Choose multiple files

For an SDL-backed desktop window, call `choose_files(host, request)` or
`choose_files_filtered(host, request, filters)`. The matching
`DesktopAction.FileSelection(request, result)` delivers an owned list,
cancellation, or failure. Keep the request ID in your model so you can
ignore an older result. Existing single-file and folder dialogs still
return `DesktopAction.File`; exhaustive desktop-action matches need a
case for the new variant.

The selection is ordered as reported by the platform and never silently
truncated. The limit is 256 UTF-8 paths, up to 1 MiB including
terminators. A selected path is not a guarantee of access, and Radish
does not open it. With an opt-in `NativeRunner`, call
`runner.choose_files(request, filters)` with `window.NativeFileFilter` values
and handle the same `DesktopAction.FileSelection` event. On Linux the
native chooser requires an available desktop FileChooser portal.

```shell
carrot run packages/radish/examples/multi_file_picker.ct
# Opt-in native backend for the current desktop:
carrot run packages/radish/examples/multi_file_picker.ct -- wayland
```

Use `x11`, `win32`, or `cocoa` instead for the corresponding desktop.
The `FileSelectionResult` example in the [API reference](/api/) tests
request matching, ordered selection, and cancellation without a chooser
or any file access.

### Observe terminal run errors

Use `run_with_diagnostics(model, options, observer)` to observe a
returned SDL startup or frame error. An already opened SDL or native
runner also has `run_reported(observer)`. The observer receives a
`RunDiagnostic` with the phase, host, timing, and last presentation
mode if known. The original error still returns to your caller.
Ordinary window closure and successful GPU fallback do not report
a terminal failure.

Nothing is saved or transmitted by default. Keep recent reports in
`RunDiagnostics` (up to 32 entries) or explicitly write reports to four
reused local slots with `DiagnosticJournal`. Choose a directory your
app owns; `DiagnosticJournal.for_app` explicitly creates the per-user
data directory. Reports exclude the raw error and stack trace, window
title, model, input, and file paths. Don't format those details into a
report unless your app has a separate policy for them.

This observes returned errors, not aborting panics. It does not restart
the app, recover a corrupted frame, or open a crash dialog.
