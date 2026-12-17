# Declarative desktop UI (issue #271)

## UI1. Values and messages

A view returns an owned `Element<M>` value. A container consumes children, never
borrowed model data. A button or checkbox starts as an `Action`; supplying its
activation message with `.on_press(msg)` determines `M`. A passive leaf sometimes
needs an explicit type argument (`text<Msg>("Count")`) inside nested arrays.
`Element<M>.group(..., items)` accepts a dynamic list. The component tree is
homogeneous in the application's message type, not in the widget kinds.

```carrot
use ui.{button, column, row, text}

enum Msg : Clone { Increment, Decrement }

fn main() {
    let count = 0
    let view = column([
        text<Msg>("Count: {count}"),
        row([button("-").on_press(Msg.Decrement), button("+").on_press(Msg.Increment)]).spacing(8.0),
    ]).padding(16.0)
    assert_eq(view.children.len(), 2)
}
```

See `docs/packages/ui-design.md` for ownership, rejected models, and backend policy.

## UI2. Geometry

Layout uses logical pixels. A half-open rectangle includes its top and left edges.
Hit testing excludes right and bottom edges to give adjacent siblings an unambiguous
boundary. Empty intersections have zero extent. Device-pixel snapping rounds edges
independently, so an edge shared in logical space remains shared on fractional scales.

The package's `core_tests.ct` and runnable declaration examples exercise UI1 and
UI2 via `carrot test packages/ui`.
