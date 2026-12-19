# Radish wheel scrolling

RW1. After explicit event routing and editor row scrolling, an unhandled wheel
scroll visits eligible scroll surfaces from the hit node toward its ancestors.
Each surface clamps each axis to its viewport bounds. Subtract the actual
movement on each axis from that axis's remaining delta before visiting the next
ancestor. Preserve fractional deltas and their signs. A surface consuming one
axis does not discard the other axis. Stop when both remainders are zero or a
routing boundary is reached, even if some movement remains unconsumed.

RW2. Try the boundary's own viewport before stopping at the root, active modal,
or propagation stop (including portals). Disabled routing starts above the
entire disabled subtree and respects the same boundaries. Explicit handlers
returning a message and editor row scrolling retain ownership as before. After
any viewport movement, refresh an already tracked hover at the wheel position
using the final layout, without changing focus or pointer capture.

Tests under `packages/radish/src/`:

- `wheel_hover_tests.ct`: boundary remainders in both directions and axes,
  fractional orthogonal movement, explicit propagation stops, hover and event ownership.
- `modal_wheel_tests.ct`: multiple ancestors in one gesture and modal isolation.
- `disabled_wheel_tests.ct`: disabled routing and popup boundaries.
- `scrollbar_tests.ct`, `caret_refocus_tests.ct`: scrollbar and editor behavior.

CI runs these as part of `carrot test packages/radish`. The user-facing behavior
is documented in the [Radish styling guide](../website/src/content/docs/radish/docs/styling.md).
