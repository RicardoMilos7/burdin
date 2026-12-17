# UI animation and transitions

The `radish` package uses one logical frame clock for effects and motion (#680). Building a view is pure: it
describes the next target, not a series of intermediate views. A transition belongs to the mounted widget,
not to the temporary value the view function returns.

```carrot
use radish.{Easing, Element, Motion, Style, button}

fn tab(selected: bool): Element<i32> {
    let fill: u32 = if selected { 0x375adfff } else { 0x292d34ff }
    button("Library").on_press(1).key("library")
        .width(if selected { 160.0 } else { 110.0 })
        .styled(Style.new().background(fill).rounded(8.0))
        .transition(Motion.tween(0.18, Easing.EaseOut))
}
```

## Frame contract

**AN1. Timing.** `Program.advance(milliseconds)` drives the tree. `Timeline` and `Animation<T>` take
seconds as `f64`, so a host can also supply sub-millisecond deltas. There is no sleep, wall-clock read,
worker or permanent timer. A nonpositive or nonfinite delta does not advance a running timeline. The
last tick reports a change and sets progress to exactly 1; later ticks report no change. A runner can
use `tree.animations.running()` to stop requesting frames when idle.

**AN2. Timing functions.** `Motion.tween(seconds, easing)` supports linear, cubic ease-in, ease-out,
ease-in-out (the default), and cubic Bézier curves. The latter solve for the curve parameter at the
requested time, clamping the x control points to [0, 1] but allowing y overshoot.
`Motion.spring(frequency_hz, damping_ratio)` is the analytic unit-step response from rest. The defaults
are 3 Hz and critical damping. Ratios below one oscillate; ratios above one approach the target without
overshooting. Frame subdivision does not change the trajectory. The spring settles when the sum of squared
remaining distance and squared velocity divided by angular frequency squared is at most 1e-8. Invalid
duration, frequency or damping (nonpositive or nonfinite), and `Motion.None`, are instant.

**AN3. Typed values.** `Animation<T>.new(start, target, motion, mix)` accepts any cloneable endpoints and
a function of type `Fn(T, T, f64): T`. Its third argument is normalized position, which may overshoot.
`lerp`, `mix_rect` and `mix_rgba` are provided for scalars, logical boxes and 0xRRGGBBAA colors. Colors
use premultiplied-alpha interpolation, clamp to the endpoints and return straight alpha. Rectangles cannot
have negative extents. `retarget` samples the current value first, then starts the new motion from that
value, not the previous destination. A new spring starts from rest. Sampling is independent of ticking.

```carrot
use radish.{Animation, Motion, lerp}

fn height_after_frame(): f64 {
    let mut height = Animation<f64>.new(32.0, 120.0, Motion.spring(4.0, 0.8), lerp)
    height.advance(1.0 / 60.0)
    height.value()
}
```

## Retained transitions

**AN4. Identity.** A widget opts in with `.transition(motion)`. Initial mount paints its final value.
When a retained widget gets a new layout or style target, it transitions from its current presentation.
The per-widget snapshot includes bounds, clip, explicit background, text and interaction colors, radius,
and font size. Theme inheritance is not a color: changing to or from an inherited token is discrete.
Unrelated rebuilds do not restart a clock. Moving keyed siblings retain their transitions. Unmounting
discards the snapshot; a new widget never inherits the removed widget's animation.

**AN5. Layout and painting.** The tree restores measured targets before reconciliation and layout, then
reapplies current presentation after layout. Layout caching therefore sees destination geometry. Drawing,
pointer hit testing and accessibility snapshots see the same intermediate coordinates. A frame tick visits
only active IDs and compacts the active list in place. Ticking neither reconstructs the view nor performs
layout. There is no global animation registry.

**AN6. Reduced motion.** Set `tree.reduced_motion` from the host preference. New targets are presented
immediately. A running animation finishes on the next advance, including a zero-duration advance. The
standalone `advance(seconds, reduced_motion)` methods obey the same rule.

## Verification

Run `carrot test --lib packages/radish animation` and `carrot test --release --lib packages/radish animation`.
The tests in `packages/radish/src/animation_tests.ct` cover timing, generic values, interruption, delayed
frames, keyed moves, unmounting and reduced motion. The headless regression in
`packages/radish/src/animation_visual_tests.ct` sends a pointer click, advances 100 ms through a 200 ms
transition, and checks the retained geometry and accessibility snapshot. The software renderer paints
the original and midpoint frames. The stored 8×4 reference is independent of fonts and a display server;
every channel of every pixel must match within one RGBA8 level.
