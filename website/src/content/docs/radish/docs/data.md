---
title: Lists, tables, trees and selectors
description: Keep large views responsive by rendering the visible window and routing changes with typed messages.
---

Radish's data controls keep viewport state separately from your row model. Use
stable model IDs when rows move. An array index is a position, not identity;
using it as a key can move focus or selection to the wrong item after sorting.

| Control | Use it for | Keep in your model |
| --- | --- | --- |
| `VirtualList` | Many fixed- or variable-height rows | Items, IDs, and row data; pass visible indices to a view builder |
| `ReorderList` | Reorder virtual rows by dragging or using the keyboard | Ordered item keys and a reverse index |
| `DataTable` | Sortable columns, resize grips, selection and editing | Rows and columns; handle edits when the table emits them |
| `TreeView` | Hierarchies that load on expansion | Root IDs and child-loading results |
| `ComboBox` | A searchable selection of typed options | The selected key, not the filtered row index |

> **The core rule:** model rows own identity; the control owns only what is
> visible. Derive positions from model IDs instead of storing indices across
> sorts, inserts, deletes, or refreshes.

## Virtualize the view, not the data

Virtualization means the tree contains the rows near the viewport, rather
than a widget for every item. The data still lives in Carrot values. For
variable-height rows, keep the measured heights in the list and update them
when text or available width changes. Move a viewport anchor by row key if
a sort, insert, or filter changes earlier rows.

```carrot
use radish.{VirtualList, text}

fn main() {
    let rows = VirtualList.fixed(100000, 28.0, 240.0)
    let view = rows.view(
        320.0,
        |index| text<f64>("Row {index}"),
        |offset| offset,
    )
    assert(view.children.len() < 100)
}
```

### Load lazy branches as messages

For asynchronous branches, start the fetch when the tree requests an
expansion. Deliver success or failure as a typed message with the branch ID.

- Avoid doing the fetch in the view: a loading placeholder should not block
  scrolling.
- Asking for the same branch twice should not start two tasks.
- Keep loading and error state in the model, keyed by branch ID.

## Find a record by name

Wrap a `TreeView` in `TreeFind` to add a named search field. It checks
visible names in preorder, including rows outside the viewport. It does
not filter the tree, open branches, or load children. A match scrolls into
view and is announced while focus stays in the field. Enter selects it;
Escape clears the query without changing the selection.

In the [Market directory screenshot](../../#capture-find-commands), Radish
matches `STRASSE` with `Straße` without hiding the other records. The frame
also shows a [palette with recent commands](../styling/#show-recently-used-commands).
The palette has keyboard focus while it is open, not the Find field.

Reproduce this 900 × 532 software capture from the repository root. It
uses the real Radish widgets and headless input, not a browser demo or a
native window:

```sh
carrot run packages/radish/examples/find_commands.ct -- website/public/radish/find-commands.png
```

```carrot
use radish.{App, Driver, Effect, Element, Key, Modifiers, TreeEntry, TreeEvent, TreeFind, TreeFindEvent, TreeView}

enum Msg : Clone {
    Tree(TreeEvent),
    Find(TreeFindEvent),
}

struct Catalog {
    finder: TreeFind,
}

Catalog : App<Msg> {
    fn view(&self): Element<Msg> {
        self.finder.view(280.0, Msg.Tree, Msg.Find)
    }

    fn update_effect(&mut self, message: Msg): Effect<Msg> {
        match message {
            Msg.Tree(action) => {
                // If this returned a key for a lazy branch, start a load.
                let _ = self.finder.update_tree(action)
                Effect<Msg>.none()
            }
            Msg.Find(input) => self.finder.update(input).map<Msg>("catalog-find", Msg.Find),
        }
    }
}

fn main() {
    let mut tree = TreeView.new(100.0)
    assert(tree.push(TreeEntry.new("garden", "Garden")))
    assert(tree.push(TreeEntry.new("street", "Straße")))
    let mut d = Driver<Catalog, Msg>.new(Catalog { finder: TreeFind.new(tree) }, 300.0, 184.0)
    assert(d.focus("tree-find-query"))
    assert(d.type_text("STRASSE"))
    assert(d.program.model.finder.tree().selected().is_none())
    let _ = d.press(Key.Enter, Modifiers.none())
    assert_eq(d.program.model.finder.tree().selected().unwrap().key.as_str(), "street")
}
```

The real text editor accepts committed Unicode, not unfinished IME text.
Matching uses canonical normalization and full case folding. Accents
still matter. The field rejects input over 64 UTF-8 bytes. To bound work
on unusually long names, the matcher reads at most the first 384 label
bytes and drops a potentially incomplete last grapheme. A match beyond
that prefix, or inside an extreme first grapheme, is not guaranteed.

Return the finder's effect from your update, as above. Each step examines
up to 256 visible rows, then queues the next step for another clock turn.
Use a **different stable scope** with `Effect.map` for each independent
finder: they use the same internal continuation key. Cancel that scope
when removing its finder. If a tree change invalidates a search, the query
stays in the editor; change or resubmit it to search the new visible tree.
Use `tree_mut()` for changes such as adding records or supplying children.

The headless checks exercise preedit and committed text through Radish's
editor. Test an actual desktop IME before assuming every platform input
method behaves the same way.

## Mark rows for a batch action

Use `view_with_row_checks` for a leading checkbox column. Name each checkbox
for its record and keep marked insertion IDs in the app model. Space on the
focused checkbox, a click, and assistive activation send the same typed
toggle. Marking a row doesn't select a data cell or commit an edit.
`DataTable.view` still has no checkbox column.

```carrot
use radish.{App, DataTable, Driver, Element, Key, Modifiers, Role, TableCheckEvent, TableColumn, TableEvent, TableRow}

enum Msg : Clone {
    Table(TableEvent),
    Check(TableCheckEvent),
}

struct Packing {
    table: DataTable,
    marked: Set<usize>,
}

Packing : App<Msg> {
    fn view(&self): Element<Msg> {
        self.table.view_with_row_checks(
            &self.marked,
            |row| format("Mark {}", row.cells[0]),
            Msg.Table,
            Msg.Check,
        )
    }

    fn update(&mut self, message: Msg) {
        match message {
            Msg.Table(event) => { let _ = self.table.update(event) }
            Msg.Check(TableCheckEvent.Toggle(id)) => {
                if self.table.row_by_source_id(id).is_none() {
                    return
                }
                if !self.marked.remove(&id) {
                    let _ = self.marked.insert(id)
                }
            }
        }
    }
}

fn main() {
    let columns = List<TableColumn>.from([TableColumn.new("Produce", 150.0)])
    let mut table = DataTable.new(columns, 84.0)
    assert(table.push(TableRow.new("red", ["Radishes"])))
    assert(table.push(TableRow.new("gold", ["Squash"])))
    let red = table.source_id("red").unwrap()
    let mut d = Driver<Packing, Msg>.new(Packing { table, marked: Set<usize>.new() }, 240.0, 120.0)
    let mark = d.find_role(Role.Checkbox, "Mark Radishes").unwrap()
    assert(d.focus_id(mark))
    assert(d.press(Key.Space, Modifiers.none()))
    assert(d.program.model.marked.contains(&red))
    assert(d.program.model.table.selected().is_none())
    assert_eq(d.semantics().get(mark).unwrap().checked, Option.Some(true))
    assert_eq(d.program.model.table.row_by_source_id(red).unwrap().key.as_str(), "red")
}
```

Keep marked IDs consistent with the current table:

- Always check `row_by_source_id` before changing membership or resolving a
  marked record for a batch.
- Sorting and refreshing don't change the ID.
- When deleting a record, remove its mark by source ID.
- A record inserted later under the same key gets a new ID and starts unchecked.
- If you replace the whole table, reset its marks and discard queued messages
  for the old instance.
- Use domain keys, not table insertion IDs, if you need to save marks
  between sessions.

Membership is borrowed while building the view, not copied. A checkbox
is present when the center of its row is visible, even if the row is partly
clipped. This feature marks individual records for batch work; it does
not add Ctrl/Shift range selection, Select All, or a separate native protocol.

## Refresh a sorted table from a background effect

Use `replace_row` when a reply updates a record that is already in the
table. The key and insertion ID stay the same. A change to the sort column
moves only that record, preserving the order of equal values. The update
does not pull the viewport back to the selected row.

```carrot
use radish.{DataTable, TableColumn, TableRow}

fn main() {
    let columns = List<TableColumn>.from([TableColumn.new("Crate", 160.0)])
    let mut table = DataTable.new(columns, 120.0)
    assert(table.push(TableRow.new("red", ["Chard"])))
    assert(table.push(TableRow.new("gold", ["Squash"])))
    assert(table.sort(0, false))
    assert(table.replace_row(TableRow.new("gold", ["Broccoli"])))
    assert_eq(table.row(0).unwrap().key.as_str(), "gold")
}
```

If the person is editing that record, the draft stays open. Cancelling
reveals the new value. Committing updates the one edited cell and keeps
the other refreshed cells. The app still decides how to resolve conflicts
between local edits and a server version.

## Remove records without rebuilding the table

Call `remove_row(key)` when a sync reply removes a record. A draft stays open if
its row remains; deleting the edited row discards its draft. A surviving
selection stays on its record without pulling the viewport back to it. The
scroll position only clamps when the remaining content no longer reaches it.

```carrot
use radish.{DataTable, TableColumn, TableEvent, TableRow}

fn main() {
    let columns = List<TableColumn>.from([TableColumn.new("Crate", 160.0)])
    let mut table = DataTable.new(columns, 120.0)
    assert(table.push(TableRow.new("red", ["Chard"])))
    assert(table.push(TableRow.new("gold", ["Squash"])))
    let removed = table.source_id("red").unwrap()
    let kept = table.source_id("gold").unwrap()
    assert(table.remove_row("red"))
    assert(table.push(TableRow.new("red", ["Radishes"])))
    assert(!table.update(TableEvent.Select(removed, 0)))
    assert(table.update(TableEvent.Select(kept, 0)))
    assert_eq(table.selected().unwrap().key.as_str(), "gold")
}
```

`row(i)` reads the current display order. `Select` and `Edit` instead take
the immutable insertion ID from `source_id(key)`. A new row can reuse a
deleted key but not its ID.

> **Pass events straight through.** Pass events from `table.view` directly to
> `table.update` so queued clicks, navigation and edits keep their original
> targets. A hand-written `Commit` or `Input` is a command for the *current*
> draft, not a delayed edit for a particular record.

## Reorder by key

In the harvest queue, drag a crate to the red line or select it with the
arrow keys and press **Alt + Up** or **Alt + Down**. Escape cancels a drag.
Run the native example from the repository root, or pass a path to capture
the [mid-drag frame](../../#dui-screens-title) without opening a window:

```shell
carrot run packages/radish/examples/reorder.ct
carrot run packages/radish/examples/reorder.ct -- reorder.png
```

Implement `ReorderItems` on your data and give the list a unique key. Keep
buttons and editors outside its passive rows. After each frame, forward
the event from `observe` so the list sees clipping and lost capture. Send
`Tick` events while `scrolling()` is true. When `update` returns a `Reorder`,
call `resolve` against the current data, remove the source, insert it at the
returned destination, and send `ReorderEvent.Refresh`. The source keeps its
identity even when it scrolls off screen.

## Measure the workloads you care about

A tiny synthetic benchmark is useful for detecting regressions, not for
predicting frame rate. Measure layout, rendering, and native presentation
separately. The package's scroll benchmark moves a visible window through
100,000 rows; the software paint benchmark covers a first paint and then
unchanged or localized frames.

```shell
carrot bench packages/radish data_scroll --release
carrot bench packages/radish software_300_tiles --release
```

### Edit cost for a sorted table

To isolate the cost of editing a sorted table, build the standalone probe
from the repository root:

```shell
carrot build --release packages/radish/tools/table_edit_probe.ct -o radish-table-probe
./radish-table-probe
```

It prints microseconds for 300 edits of one cell in a table with 100,000
already-populated rows. Each edit changes the sort value without moving the
record to another part of the table. Rendering, window presentation, and
initial population are not timed. Use a separate benchmark for bulk
refreshes or edits that move records a long distance.

Reference run on a Linux x86-64 development VM: the median of seven paired
release runs went from **375.9 ms** with the previous full sort on every
edit to **0.056 ms** with the incremental update. A second paired run
measured **0.061 ms** after adding the stable row identities used for safe
deletion, about 17 ns more per edit. These numbers cover a single
unchanged-position edit sequence, not overall UI performance.

### Find cost per search turn

The Find probe reports median and p95 time per search turn for an ASCII
late match and a Unicode no-match in a 100,000-row tree:

```shell
carrot build --release packages/radish/tools/tree_find_probe.ct -o radish-find-probe
./radish-find-probe
```

Each case checks that it took 391 turns at a maximum of 256 rows per turn.
The timings include the logical-clock scheduler but not tree construction,
view layout, drawing, or native window presentation.

One optimized Linux x86-64 development VM run measured **4.52 µs median /
6.09 µs p95** per turn for the ASCII late match and **451 µs median /
754 µs p95** for the Unicode no-match. These are per-turn timings for the
two probe datasets, not end-to-end search latency or display performance.
