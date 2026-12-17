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

For asynchronous branches, start the fetch when the tree requests an
expansion. Deliver success or failure as a typed message with the branch ID.
Avoid doing the fetch in the view: a loading placeholder should not block
scrolling, and asking for the same branch twice should not start two tasks.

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
deleted key but not its ID. Pass events from `table.view` directly to
`table.update` so queued clicks, navigation and edits keep their original
targets. A hand-written `Commit` or `Input` is a command for the *current*
draft, not a delayed edit for a particular record.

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
