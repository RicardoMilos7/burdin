# Radish desktop UI design

This is the design for [#271](https://github.com/RicardoMilos7/carrot/issues/271).
It specifies the framework's intended contracts, not a list of supported features.
A backend or widget is supported only after its tests and public API land.

## Application state

Use Elm's model–view–update loop with an application-owned model. A view is an
owned value built from a shared borrow of the model. Widgets emit typed messages;
only the update function borrows the model mutably. Window effects and long
tasks return messages to the UI thread rather than retaining a model reference
or blocking input.

An immediate-mode API has a simple lifetime model but pays to reconstruct
identity and geometry at each frame. Retained mutable widget objects avoid that
rebuild but split application state between the model and widget callbacks.
Declarative values reconciled into a retained tree keep the model authoritative
while giving focus, edit state, measured layout, and render resources a stable
home. Keyed siblings retain identity when reordered; unkeyed siblings are
matched positionally. Paint and layout invalidation are recorded separately so
a theme or animation change need not remeasure unrelated layout. The UI loop
does not redraw unchanged idle frames.

The core only needs owned structs, enums, generics, interfaces, tasks and
channels. Annotations can add metadata or generate adapters, but the normal
counter and event loop must not require them. The counter's test should drive
the same update function as the desktop window and inspect the resulting tree.

The [architecture comparison](radish-architecture-comparison.md) includes runnable counter and task
prototypes, comparable reference pixels, and deliberately narrow CPU measurements.

## Desktop rendering

Keep the desktop host behind a platform adapter. The existing Carrot `window`
package provides the event vocabulary, but its synthetic handles are not suitable
for native GPU surfaces. Use a runtime-loaded SDL3 host for real windows, input,
IME and presentation handles. SDL3 is [zlib-licensed](https://github.com/libsdl-org/SDL/blob/main/LICENSE.txt).
Use the existing `graphics`/image packages for deterministic software
drawing, the new `gpu` package for accelerated drawing, and the Unicode and
font packages for cluster boundaries and glyph runs. A single ordered draw list
with explicit clipping is shared by the software and GPU paths. Preserve the
order of translucent draws when batching. Keep glyph and texture resources
across unchanged frames; do not make a per-frame GPU readback part of the ideal
presentation path.

| Host | Preferred GPU | Software path |
| --- | --- | --- |
| Linux desktop | Vulkan, then available GLES support | In-process rasterizer |
| macOS | Metal | In-process rasterizer |
| Windows | Direct3D 12, then available Vulkan support | In-process rasterizer |

Adapter choice is ultimately gated by the display surface and the available
native library. Automatic mode falls back for unavailable adapters or device
loss; explicitly requiring GPU must return a useful error instead. Headless
tests request software directly so fixtures do not depend on GPU drivers. GPU
tests separately demonstrate that a native adapter really submits work. A
software GPU adapter is useful for CI correctness but is not evidence of
physical GPU acceleration. Mobile and web are not part of this desktop plan.

The native wrapper follows the official package policy: pin the ABI and audit
the native boundary; don't download or execute arbitrary project code to
select the software path. [wgpu-native](https://github.com/gfx-rs/wgpu-native)
is MIT OR Apache-2.0. Any text backend or data distribution must carry the
notices for the exact versions shipped. The windowless software renderer requires
neither SDL3 nor wgpu-native. A desktop software window still uses its native
host. Keep provider libraries outside the software-only executable.
See [first-frame budgets and measurement instructions](../../spec/ui-platform.md#budgets-and-checks)
and the [release checklist](radish-release-checklist.md) for what to verify on each target.

### Indeterminate progress timing

The segmented indeterminate track is deliberately static. Its pixels do
not depend on the clock, and the native progress role omits a numeric
value, limits, and increment. A determinate replacement can keep the same
key and layout.

For an animated follow-up, use the existing logical clock shared by
`Program` and `WindowSet`; do not schedule recurring application messages.
Track only opt-in indicators, including reused spans. Admit a wake only
for a nonempty clip in the active modal scope and an effectively enabled,
visible window. Use a capped interval and sample current elapsed time
once after a delayed wake. Reduced motion, disabling or unmounting the
control, closing the panel, minimizing/hiding the host, or blocking its
window with a native modal child must leave no progress-specific wake.
Check both SDL and native window metrics rather than assuming an
onscreen-size tree is visible.

Pure paint ticks must not resubmit accessibility or IME geometry:
today the runners use the same dirty frame for both. Separate paint-only
invalidation from layout and semantic changes before enabling a toolkit
clock for this pattern. Test idle wake deadlines and unchanged model /
semantic snapshots alongside CPU and GPU pixel parity. No changes to
retained transition clocks or presenter pacing are needed for the static
version.

## Verification

- Use the headless driver to assert message order, keyed identity, geometry,
  clipping, focus order, and accessibility roles. Compare images through the
  same software renderer used by automatic fallback.
- Exercise Unicode clusters, IME composition, and text caret behavior with
  fixtures. A test font should be pinned and redistributable.
- Run the headless suite on Linux, macOS and Windows. Test native presentation,
  accessibility, and input per platform separately; don't infer those
  capabilities from a headless pass.
- Measure unchanged frames, localized edits, large virtual lists, and resize
  separately from cold startup. Use these measurements to decide where caching
  or batching is warranted rather than making a blanket performance claim.

### Initial software measurement

On one Linux x86-64 cloud runner, in release, the 640×480 software benchmark
created and painted 300 tiles before processing another 16 frames. The median
of ten samples was 2.61 ms for the unchanged frames (no quads redrawn) and
2.88 ms for small edits (at most three intersecting quads per frame). Each
number includes construction of the display lists and the initial full paint;
it is not a desktop input-to-present latency or GPU measurement.

Repeat with
`carrot bench packages/radish software_300_tiles --release --sample-count 10 --warmup 150 --sample-time 100`.

### GPU batching and atlas uploads

On Linux with Mesa llvmpipe/lavapipe (LLVM 19.1.7), the release-mode
`packages/gpu/benchmarks/quad_batch.ct` probe recorded these medians across three runs of nine
alternating paired samples with `LP_NUM_THREADS=2`. Each pair checked equivalent output, waited for
queue completion, and used a warm provider.

| API-path comparison | Vulkan | GL |
| --- | ---: | ---: |
| 4 frames × 64 rounded quads, individual submits → one batch per frame | 33.41 → 2.44 ms | 16.96 → 1.61 ms |
| 16 atlas updates, 512×512 transfers → dirty 16×16 regions | 3.79 → 1.14 ms | 7.79 → 0.12 ms |

These tests isolate submission and upload overhead on software GPU adapters.
They are not ratios for an entire Radish application and do not predict
hardware frame rates. Run either path with
`LP_NUM_THREADS=2 carrot run packages/gpu/benchmarks/quad_batch.ct --release -- Vulkan`
or replace `Vulkan` with `GL` on a compatible machine.

### Native host migration (#1639)

The new opt-in `window.NativeEventLoop` owns actual OS windows independently of
Radish's existing SDL3 host. It is the transport migration surface, not a second
widget toolkit and not a completed SDL replacement. Use the committed native
window example for platform smoke checks. Keep GPU surfaces inside the lifetime
of their native window/display. Until every required service is implemented and
tested, Radish keeps its existing SDL3 fallback and deterministic headless driver.

#### Two-window routing foundation

An application-owned native pump can register its live WindowIds in
`WindowInputRoutes` to preserve each window's pointer position, scale,
touch and typed text/IME event origin. Process terminal destruction for
the bounded drained batch before routing ordinary events. If a
`Destroyed` record exists, that native handle is already invalid even
for a preceding resize/redraw. Drop the route and retire the app pane
once, without querying that handle. A close request is not terminal; the
app decides whether the live window should close.

The `native_multiple_windows.ct` example owns two independent programs
and software renderers under one event loop. Bind a nonzero app key with
`register_keyed` to look up a live destination with `window_for_key`.
The app can reuse a key after retirement, but its new window gets a
fresh native ID, pointer route, tree and renderer. Treat a lookup as a
local binding, not proof that an OS resource is still available. The
example's `--reopen` mode demonstrates this lifecycle without adopting
the SDL host.

After retiring terminal windows and accepting any closes, use
`WindowInputRoutes.route_dialog_answer` or `route_file_selection_answer`
on the owning loop's drained replies. Each returns the app key and
a `DesktopEvent` with the original native ID and request status. Handle the
reply against that pane's current request ID. If a reply is queued for
later, first recheck that the key still maps to the event's native ID;
the replacement pane must not inherit work from an earlier lifetime. Do
not reuse a request ID in one lifetime while an earlier reply may be
queued. Routing neither opens a chooser nor accesses any selected path.

An app-owned pump can opt into the shared model without adopting another
presenter: use `WindowSet.new_routed`, then `mount_routed` with a fresh native
ID and a logical viewport. Pass each drained event batch first to
`advance_routed`. This retires reported destruction before any timers or
other work, and applies close requests with the existing model guard.
Route remaining translated input by ID with `dispatch_routed`; the app owns
input translation, visibility, geometry, painting and OS services. This
core never polls or opens a desktop window and has no native clipboard.

Use `take_routed_retirements` after the event and model work to associate
teardown with the original app key and native ID. Retire that ID from any
external input or service routes and release its presenter resources.
Issue a native close only for a receipt with `needs_native_close` and a
still-live handle. A reported destruction does
not call native operations, and a reused key never takes the old ID's
packets. Dropping the group does not close the caller's windows. Existing
SDL and headless constructors are unchanged.

Native integration with the shared-model `WindowSet` still needs:

- An integrated opt-in host/renderer selected once. Keep retaining both
  app key and actual WindowId per pane, and leave the SDL `Desktop`
  presenter, host signaling and headless mounting behavior unchanged.
- Per-pane metrics/renderer/presentation state, independent GPU retry and
  pacing, and explicit release of all resources before native close.
  For Cocoa, release a real Metal lease only while the owner is live.
  Create hidden, attach AccessKit for the pane, and only then show it.
- Wire the keyed chooser reply helpers into the group pump and check the
  pane-local pending request. Route local AccessKit IDs only via their own
  adapter. Refresh IME
  geometry on that visible active pane, with focus/hidden/modal gating
  and no synthetic clipboard fallback.
- Keep existing owner/child guard, quit and effect cancellation semantics.
  Call `NativeEventLoop.set_modal_parent` for real relationships, retire
  children before owners, restore only live owner focus, and don't start
  new work from a teardown message.

Use synthetic batches to exercise equal local widget/request IDs on
different windows, late packets and app-key reuse, accepted/rejected
close, child-before-parent cleanup and teardown-before-timers. Check
different DPI, focus/IME, two live GPU surfaces, resize/close churn,
and AccessKit on Win32, AppKit, X11 and Wayland separately before any
default transport or SDL3 removal change.
