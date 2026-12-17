# Integer spin box

`SpinBox` is an Elm model value with a text draft and a separate committed `i64`.
A valid draft can change the total only after Enter or an adjustment. The example
uses integer cents, not floating-point currency.

```carrot
use radish
use radish.{App, Element, SpinBox, SpinEvent}

enum Message : Clone {
    Quantity(SpinEvent),
}

struct Basket {
    quantity: SpinBox,
}

Basket : App<Message> {
    fn view(&self): Element<Message> {
        let total = self.quantity.value() * 250
        radish.column([
            radish.text<Message>("Quantity"),
            self.quantity.view(180.0, |event| Message.Quantity(event)).key("quantity"),
            radish.text<Message>("Total: {total} cents"),
        ]).padding(16.0).spacing(8.0)
    }

    fn update(&mut self, message: Message) {
        match message {
            Message.Quantity(event) => { let _ = self.quantity.update(event) },
        }
    }
}

fn main() {
    let order = Basket { quantity: SpinBox.new("Quantity", 2, 1, 50).unwrap() }
    radish.run<Basket, Message>(order, "Order", 240, 160).unwrap()
}
```

## Model contract

- `SpinBox.new(label, value, minimum, maximum, step = 1)` returns a `Result`.
  Blank names, reversed ranges, non-positive steps and out-of-range initial
  values are rejected. Equal bounds are valid and disable both step buttons.
- The range is inclusive. Any in-range decimal integer is valid, including
  off-step values. A step is relative to the draft. The last step clips at
  the bound, e.g. `4 → 7 → 2` with step 5 and maximum 7. Saturating additions
  and subtractions avoid overflow even when a page spans more than `i64.MAX`.
- `draft()` preserves the editable single-line text. A multi-line paste or
  text insertion containing a CR or LF is rejected in full: two clipboard
  rows must not accidentally become one larger number. `draft_value()` reports
  `NotInteger` for incomplete, malformed or overflowing integers and
  `OutOfRange` for representable values outside the range. An invalid draft
  shows a named “!” marker and a range hint. It disables the step buttons.
- `update(event)` returns `Some(value)` only when the committed integer
  actually changes. Use this result for application effects, such as saving
  a revised quantity. Editing, cancellation and repeated commits return
  `None`. Assigning `enabled = false` disables the whole control.
- An external model change calls `set_value(n)`. Success abandons any pending
  edit, even when `n == value()`. An invalid override leaves both the draft
  and the committed number intact. Use a unique parent key when reordering
  controls; the editor keeps its own focus and selection across rebuilds.

## Keyboard and accessibility

| Action | Behavior |
| --- | --- |
| Type or paste | Edit the draft, without saving it. |
| Enter | Commit a valid draft and normalize its decimal spelling. An invalid draft stays visible. |
| Escape | Restore the previous committed value. |
| Blur or Tab | Leave the draft untouched. There is no implicit commit. |
| Up / Down or + / − | Commit one bounded step from the valid draft. |
| Page Up / Page Down | Commit up to ten steps as one change. |
| Home / End | Jump to minimum / maximum when unedited; move the caret during editing. |

There is one keyboard tab stop and one spinbutton node. The two buttons have
separate accessible action names. The spinbutton exposes the committed value,
minimum, maximum and step. Increment and decrement stay entirely in integer
arithmetic. Native set-value APIs use doubles: only finite, integral, in-domain
values are accepted by the model. For exact values beyond the 53-bit precision
of a double, use text entry or `set_value`. The accessible value string always
preserves the full integer.

Run `carrot test --lib packages/radish spin_box` for the model, headless event,
accessibility and four-theme rendered reference tests.
