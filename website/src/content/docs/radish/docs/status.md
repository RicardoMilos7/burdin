---
title: Support status and release checks
description: See what the Radish verification covers and which production checks still need real desktop hardware.
---

Radish is under development. The headless examples exercise the same model,
layout, event dispatch, and software renderer that the desktop runner uses.
They are suitable as repeatable examples and tests, not a claim that the
framework is finished.

> **Read the coverage honestly:** an automated check proves the logic and
> pixels it exercises. It does not replace a real screen reader, display
> server, window manager, or GPU driver on the platform you ship.

## What is checked today

These are checks configured in the [CI workflow](https://github.com/RicardoMilos7/carrot/blob/main/.github/workflows/ci.yml),
not a claim that every provider was exercised on every target.

| Area | Automated check | Still verify on real hardware |
| --- | --- | --- |
| Layout, editing and data widgets | **Check the headless UI package** runs `target/ci/carrot test packages/radish` on Linux, macOS and Windows. It exercises input, layout, virtualization and state without a display. | Platform fonts, display scaling and IME. |
| Software rendering | The same headless suite compares deterministic screenshots and fixed-size pixel references. | Your app's content, fonts and display scales. |
| GPU commands, shaders and textures | **Check Linux GPU oracle and native Radish surface** runs `bash tests/check_radish_native.sh`. It requires the software Vulkan path and a direct Radish GPU surface under SDL3/X11 in Xvfb, not GPU readback. The backend matrix can also exercise GL if an adapter is available; GL is not required. | Physical adapters, drivers, swapchains and window presentation on each target. |
| Desktop hosts | **Build and smoke-test the Radish examples** runs `python tests/check_radish_examples.py` on each CI host: examples build, and the headless programs run. The separate Linux GPU/native script compiles the ABI fixture and runs it with SDL3's dummy video driver. This is not a cross-target native host run. | Real display servers, window management, DPI, clipboard, dialogs and IME. |
| Accessibility | The headless suite checks Radish's semantic tree, names, focus and action routing. The Linux SDL3 fixture checks action-queue encoding; its pinned AccessKit-provider assertions are **opt-in**, not enabled in CI. | The pinned adapter and real screen readers on each target. |
| Text | **Check Unicode segmentation vectors**, **Check Unicode bidirectional vectors** and **Check Unicode collation vectors** run their respective vector suites. **Check font fixtures** requires native shaping on Linux; the Linux GPU/native script requires its synthetic COLR v0/CPAL fixture on software Vulkan. This does not cover every font format or color emoji. | Your locale's fonts, color glyphs and input methods. |

## Run the optional native checks

The Linux dummy-window fixture and the Xvfb check above do not exercise an
actual desktop. The provider-backed portion of the dummy fixture requires
`CARROT_TEST_ACCESSKIT=1` and `CARROT_ACCESSKIT_LIBRARY` set to the pinned
provider's local path. Set those only for an intentional provider check.
A separate local mock validates the experimental native AccessKit bridge's
ABI and callback flow without SDL, a live assistive client or a display:

```shell
python3 tests/check_radish_native_access.py
```

Cross-target compilation and native host smoke checks are separate from CI's
Linux SDL3 fixture. SDL3 is still the default host. To try the opt-in native
transport, build the compiler from the same checkout and see the example's
supported backend arguments before choosing the one for your desktop:

```shell
target/ci/carrot run packages/window/examples/native.ct -- --help
```

A successful build, native mock, or `--help` is not a desktop test. The
[desktop verification checklist](https://github.com/RicardoMilos7/carrot/blob/dot/carrot-1639-1759/docs/desktop-verification-1639-1759.md)
tracks the real checks separately; do not treat all transports or integrations
as production-ready.

## Match the checks to the app you are shipping

| Workflow | Try this first | Before shipping |
| --- | --- | --- |
| Editable forms and settings | Use the [forms examples](../forms/) to exercise validation, keyboard input, civil dates, and advanced sections without a window. | Try your actual IME, clipboard, platform accessibility tools and scaled displays. |
| Large lists and tables | The [data guide](../data/) covers virtual rows, selection and keyboard reorder. | Measure sustained scroll performance and memory on your real data and the slowest target you support. |
| App and backend | [Harvest Sync](../full-stack/) uses a typed Radish effect, a real HTTP request and SQLite. Its local check verifies persistence across a restart. | Deploy and test your own authentication, access controls and service configuration. The example is local-only. |
| Portable distribution | [Package a prebuilt project in one command](../desktop/#package-a-prebuilt-project-in-one-command), or [archive a verified stage](../desktop/#package-a-portable-archive). | Extract and launch on each clean target. The archive is unsigned and does not install or set up automatic updates. |
| Windows distribution | [Prepare a Windows MSI](../desktop/#prepare-a-windows-msi) from a verified stage using trusted, preinstalled WiX v4. Offline fixtures check the proposed MSI authoring and file snapshot with a substitute runner. | Actual WiX builds, package validation, Start Menu, uninstall, and clean launches need Windows x64/Arm64 checks. Unsigned and no shortcut icon conversion. |
| Debian distribution | [Prepare a Debian package](../desktop/#prepare-a-debian-package) from a verified Linux stage. Fixture checks inspect format, checksums, metadata, permissions and notices without installing. | Inspect on your distribution and test actual dependencies and desktop launches before shipping. Packages are unsigned, with no maintainer scripts or rollback support. |
| macOS distribution | [Prepare a macOS package](../desktop/#prepare-a-macos-package) from a verified thin stage using Apple's local packaging tool. Offline fixtures exercise the payload and invocation with a substitute runner, not an Apple-built installer. | Inspect and test on each clean Mac. No signing, notarization, app upgrades, or Finder icon conversion is provided. |
| Offline release integrity | [Assemble and verify an Ed25519-signed release manifest](../desktop/#verify-a-signed-release-manifest-offline) with a pinned public key and a local artifact. | Use an independent signer and trusted version/channel policy. OS signing, notarization, update downloads and installation are not covered. |

## If you try Radish

- Start with the headless counter or form. A debugger or built-in desktop
  inspector isn't required to understand an application message.
- Choose software explicitly when comparing screenshots. Check the real
  window on the operating systems and display scales you plan to ship.
- Report the smallest input, theme, scale, and sequence of messages that
  reproduces a problem. For native issues, include the OS, SDL3 version and
  GPU adapter if known. Don't paste credentials or a screenshot of a
  sensitive application.

## Release checklist

Before treating an app as ready to ship:

1. Run the headless tests and compare any reference images with a deliberate tolerance.
2. Check the native window on each target: presentation, scaling, text entry, clipboard, and system menu behavior.
3. Run a real screen-reader session on every target where accessibility is required.
4. Stage and verify the bundle. If you distribute an archive, check its hash and test the extracted app in a clean environment.
5. Test failure paths for network requests, file access, and SQLite writes, including app restarts.
