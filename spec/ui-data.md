# Data widgets

The data widgets in `ui` (#677) are ordinary Elm model values. A view builds a bounded tree of
`Element<M>` values. Event constructors only map a widget action into the application's message type;
`update` is the only place that changes selection, coordinates, text or expansion.

```carrot
use radish.{App, ComboBox, ComboEvent, Element}

enum Message : Clone {
    Choose(ComboEvent),
}

struct Picker {
    cities: ComboBox,
}

Picker : App<Message> {
    fn view(&self): Element<Message> {
        self.cities.view(220.0, |event| Message.Choose(event))
    }

    fn update(&mut self, message: Message) {
        match message {
            Message.Choose(event) => { let _ = self.cities.update(event) },
        }
    }
}
```

## Lists

**DW1. Visible range.** `VirtualList.fixed(count, row_height, viewport_height)` uses constant storage and
constant-time indexing. `VirtualList.variable(heights, viewport_height)` builds a Fenwick tree in O(n).
A measured height correction, a prefix query and a lookup by pointer position cost O(log n). Calling
`set_height` on a uniform list materializes its variable index once. A correction above the viewport
adjusts the offset to keep the first visible row anchored. Heights must be finite and positive; invalid
initial heights become one logical pixel and invalid edits are rejected.

**DW2. Identity and input.** `window()` returns a half-open range, one overscan row on each side by
default. `view(width, row_builder, on_scroll)` invokes the builder only in this range. A row can use
`.key(record.id)` to retain focus, editor and animation state as slots change. Missing keys default to
source indices; supply stable keys before sorting or inserting. The parent clips partial rows. Offsets
preserve fractional wheel deltas and clamp to the content. At a limit, outward scrolling can bubble to an
ancestor. `navigate` and `reveal` support arrows, Home, End and Page Up/Down without building skipped rows.

## Tables

**DW3. Source and display order.** `DataTable` stores a unique nonempty key and an owned string per column
for each row. Duplicate keys and malformed rows are rejected atomically. `row(i)` reads display order;
`TableEvent.Select`, `Edit` and `KeyDownFrom` carry an immutable source ID. IDs start at zero and
increase with each successful insertion, including after deletion. For a table that only appends, these
are the same source indices as before. `source_id(key)` looks up a live insertion ID. Stable text sorting
permutes only display indices. An inverse index keeps selection lookup constant-time; selection survives
sorting and appending rows. The header stays outside the virtualized viewport.

`remove_row(key)` retires the source ID and compacts storage without re-sorting the surviving display
order. Reusing a key does not reuse its ID. The selection and draft survive unless this removes their
record. The viewport keeps its logical offset, clamped only to the new content limit. The live source
index stores displaced rows only; it never retains tombstones. Only viewport rows and overscan become
elements, regardless of row count.

**DW4. Interaction.** Click a heading to alternate ascending and descending text order. Drag the divider to
change width, or resize the selected column with Ctrl/Command plus Left/Right. Arrows and paging select cells.
Double-click or press Enter to edit; Enter commits and Escape discards the draft. Selecting another cell commits
the current draft. Committing to the sort column reorders the index before the next view. Columns can opt
out of editing or sorting. Mounted cell messages carry the row's live source ID; input, commit and cancel
from a mounted editor also carry its draft session. Retired row IDs are rejected before mutating the
model; a delayed editor event cannot change a later draft. After same-key reinsertion, new actionable
cells have new retained IDs, even if the app performed both changes before a frame. Explicit app-issued
`Input`, `Commit`, `Cancel` and `KeyDown` act on the current model rather than a captured cell.

## Trees and selection

**DW5. Lazy children.** `TreeView.update(event)` returns `Some(key)` only when an expansion needs data and
has no outstanding request. Start the effect in the application and return a message calling `supply(key,
children)` or `failed(key)`. A result received after collapse is cached, not reopened. The batch is validated
before insertion; duplicate keys, unknown parents and unsolicited results leave the tree unchanged.
The flat arena retains branch identity. Iterative preorder is rebuilt when visible structure changes, not on
scroll. Right expands or enters a child, Left collapses or visits its parent, and vertical movement follows
visible preorder.

**DW6. Combo and select.** A `ComboBox` caches normalized, Unicode case-folded labels and searches those
strings, never the displayed text. Disabled items are skipped. The keyboard candidate is independent of the
committed key. Enter or a click commits, Escape cancels, and reopening clears the old search. With
`searchable = false` the same control becomes a select without a text editor. Only visible matches and
overscan become elements.

## Focus and accessibility

**DW7. Roles and state.** A plain text list row has a list-item role. Explicit semantic hints, buttons
and editors keep their own roles. A table exposes its row groups, rows, column headers and cells. Sorting
is announced on the header; the selected cell carries a selection flag, not an extra word baked into its
name. Tree items expose a one-based depth, selection, and expansion only on branches. Combo boxes expose
expansion on the trigger. Their options expose the committed selection independently of the temporary
keyboard highlight. Disabled options cannot be activated by an accessibility request.

**DW8. Keyboard origin.** Focus may enter a cell or tree item via Tab or an accessibility action before
selection changes. Navigation starts at that focused item, not an unrelated old selection. The routed
event records the selection seen at view construction. If an earlier key in the same frame has moved the
selection, a repeated arrow continues from the new position. A newly selected mounted item requests focus
on the transition only; subsequent frames do not steal focus back from another control.

**DW9. Opt-in Find.** `TreeFind` owns a `TreeView` and its search state.
The ordinary tree has no search index or buffer. A named real editor sends
committed text; IME preedit stays in the editor. The finder checks the first
matching visible-preorder label, case folded and canonically normalized,
without expanding or requesting children. The query is at most 64 UTF-8
bytes; name comparison is limited to a complete-grapheme prefix within
384 bytes. Each turn checks at most 256 records. Continuations and
generated commits are scoped to the query that produced them; structural
changes invalidate the preview and scan. The preview reveals a virtualized
row and announces it without selecting it or moving keyboard focus out
of the Find field. Enter selects the matched stable identity and Escape
clears the query. Return the typed continuation effect under a separate
scope for each mounted finder.

## Verification

Run the following from the repository root:

```sh
carrot test --lib packages/radish data_
carrot test --release --lib packages/radish data_
carrot bench packages/radish data_scroll --sample-count 20 --sample-time 15
```

`packages/radish/src/data_tests.ct` compares the variable window with a linear oracle. The table, tree and
combo tests use synthetic input, including a real column drag, an editor commit and delayed child loading.
`data_visual_tests.ct` scrolls a 100,000-row list to row 50,001, checks the retained and accessibility trees,
and compares all pixels of the new software frame to an independent 8×4 reference at tolerance one.

Both `data_bench.ct` measurements cover 60 logical scroll/view/reconcile/layout cycles in a 480-pixel viewport,
with an assertion that the retained arena never exceeds 24 nodes. The variable-height case also times building
the 100,000-entry index. These are CPU measurements; they exclude rasterization, presentation and GPU work.
