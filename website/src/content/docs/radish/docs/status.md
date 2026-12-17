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

| Area | How it is checked | Still verify on real hardware |
| --- | --- | --- |
| Layout, editing and data widgets | Headless input and event tests, measured row windows, semantic snapshots, and fixed-size image references. | Platform fonts, DPI scaling, and IME behavior. |
| Software rendering | Deterministic Carrot screenshots and per-channel reference comparisons. | — |
| GPU commands, shaders and textures | Vulkan and GL tests on Linux software adapters, comparing pixels or mapped bytes. Linux CI separately requires the application runner to report a direct GPU surface under X11, rather than a GPU readback. | Physical GPU drivers, swapchains, and presentation. |
| Desktop hosts | SDL3 dummy-window smoke tests and cross-target native object checks. | Real window presentation, DPI, clipboard, and IME target-by-target. |
| Accessibility | Radish's semantic tree, action routing and the AccessKit bridge have automated checks. | Real screen-reader sessions on each target. |
| Text | Unicode break, normalization, bidi and collation vectors; native outline shaping when the supported provider is present. A synthetic COLR v0/CPAL fixture also verifies native color glyphs in software Vulkan and GL on Linux. The deterministic fallback does not provide full color emoji; this check does not cover every color font format or native platform. | Your locale's fonts and input methods. |

## Match the checks to the app you are shipping

| Workflow | Try this first | Before shipping |
| --- | --- | --- |
| Editable forms and settings | Use the [forms examples](../forms/) to exercise validation, keyboard input, civil dates, and advanced sections without a window. | Try your actual IME, clipboard, platform accessibility tools and scaled displays. |
| Large lists and tables | The [data guide](../data/) covers virtual rows, selection and keyboard reorder. | Measure sustained scroll performance and memory on your real data and the slowest target you support. |
| App and backend | [Harvest Sync](../full-stack/) uses a typed Radish effect, a real HTTP request and SQLite. Its local check verifies persistence across a restart. | Deploy and test your own authentication, access controls and service configuration. The example is local-only. |
| Installation and distribution | [Stage the native executable and its assets](../desktop/#stage-an-app-with-its-assets), then test it without your build environment. | Test the bundle on each target. Staging does not sign, notarize, create an installer or set up automatic updates. |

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
4. Stage the executable and assets, verify the bundle, and test it from a clean environment.
5. Test failure paths for network requests, file access, and SQLite writes, including app restarts.
