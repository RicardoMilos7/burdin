# Desktop verification: Carrot #1639–#1759

This is the handoff for tests that require a real desktop, physical GPU, or
assistive technology. Missing desktop coverage is not a reason to hold an
implementation off this branch. A **planned** entry is still being implemented;
only a **ready** entry names a pushed, runnable checkpoint. Leave a test
unchecked until you have run it on the target environment.

When reporting a result, include `git rev-parse --short HEAD`, the Carrot
compiler build, OS/version, Linux session type if applicable, GPU/driver and
adapter, and the exact command and result. For a failure, add the shortest
repeatable sequence and relevant log output. Test the native backend explicitly
when the checkpoint provides a selector: an SDL3 or software fallback can
otherwise hide an untested native path.

## #1639: native Radish windows

**Status: planned / in implementation.** SDL3 remains the default until native
parity is established. An offscreen render, cross-compile or synthetic input
test does not verify a real desktop session. Build and launch commands belong
here as each checkpoint lands.

| Environment | Native path to select | Presentation to verify |
| --- | --- | --- |
| Windows desktop | Win32 | CPU blit, D3D12 and Vulkan where supported |
| macOS desktop | AppKit | CPU blit and Metal |
| Linux X11 session | X11 (not Wayland) | CPU blit, Vulkan and OpenGL |
| Linux Wayland session | Wayland (not XWayland) | CPU blit, Vulkan and OpenGL |

On each environment, once the corresponding feature is available:

- [ ] Open two windows, resize each to its limits, change focus, close one, and reopen it. Verify the other window stays responsive. Try fullscreen, then restore and check size and position.
- [ ] Move a window between different-scale monitors. Check text sharpness and click alignment. Verify logical and framebuffer dimensions change as expected.
- [ ] Verify keyboard shortcuts, wheel and pointer input, cursor state, and focus loss. Enter composed text with an IME and check preedit, commit, and candidate position.
- [ ] Present both a known-color software frame and the corresponding native GPU frame. Resize, minimize/restore, and repeat without SDL3 available.
- [ ] Copy and paste Unicode between Radish and another app. Drop multiple files with spaces and non-ASCII names. Verify order and cancel a second drag.
- [ ] Open, save, and choose a folder; exercise filters, cancel the picker, and close its owner with a picker open. On Linux, confirm that portal results and cancellation are handled.
- [ ] Use the platform screen reader to navigate and activate controls. Verify focus announcements and that inaccessible/hidden controls do not receive focus.

## Other desktop-only checks

### #1676, #1677, #1684: website keyboard and screen reader

Static checks cover the landmarks, skip-link structure, and copy controls.
Real browser and screen-reader behavior have **not** been verified. In a built
Radish site on this branch:

- [ ] From a fresh page, press Tab and confirm the skip link is visible above the navigation. Press Enter; focus moves to main, and the next Tab advances through main content.
- [ ] In a screen reader's landmark list, confirm one banner, one main, and one content information landmark; the header/footer are outside main.
- [ ] Copy a code sample and confirm the right panel announces success once. Deny clipboard permission and verify the manual-copy and retry paths. Close the panel during a copy request and confirm no stale feedback appears when reopened.
