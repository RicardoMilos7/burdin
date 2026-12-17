---
title: Support status and release checks
description: See what the Radish verification covers and which production checks still need real desktop hardware.
---

Radish is under development. The headless examples exercise the same model,
layout, event dispatch, and software renderer that the desktop runner uses.
They are suitable as repeatable examples and tests, not a claim that the
framework is finished.

| Area | How it is checked |
| --- | --- |
| Layout, editing and data widgets | Headless input and event tests, measured row windows, semantic snapshots, and fixed-size image references. |
| Software rendering | Deterministic Carrot screenshots and per-channel reference comparisons. |
| GPU commands, shaders and textures | Vulkan and GL tests on Linux software adapters, comparing pixels or mapped bytes. Linux CI separately requires the application runner to report a direct GPU surface under X11, rather than a GPU readback. |
| Desktop hosts | SDL3 dummy-window smoke tests and cross-target native object checks. Real window presentation, DPI, clipboard, and IME still need target-by-target verification. |
| Accessibility | Radish's semantic tree, action routing and the AccessKit bridge have automated checks. Real screen-reader sessions on each target remain a separate release requirement. |
| Text | Unicode break, normalization, bidi and collation vectors; native outline shaping when the supported provider is present. A synthetic COLR v0/CPAL fixture also verifies native color glyphs in software Vulkan and GL on Linux. The deterministic fallback does not provide full color emoji; this check does not cover every color font format or native platform. |

## If you try Radish

- Start with the headless counter or form. A debugger or built-in desktop
  inspector isn't required to understand an application message.
- Choose software explicitly when comparing screenshots. Check the real
  window on the operating systems and display scales you plan to ship.
- Report the smallest input, theme, scale, and sequence of messages that
  reproduces a problem. For native issues, include the OS, SDL3 version and
  GPU adapter if known. Don't paste credentials or a screenshot of a
  sensitive application.
