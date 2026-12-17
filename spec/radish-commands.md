# Radish commands

A command has a stable, positive 16-bit menu ID, a label, a typed application
message and optional group, search keywords and keyboard binding. Keep a
`CommandPalette<Action>` in the Elm model. Register once, not in `view`.

```carrot
use radish.{AppCommand, CommandEvent, CommandPalette, MenuSignal}

enum Action : Copy, Clone, Eq, Debug {
    Save,
}

fn main() {
    let mut commands = CommandPalette<Action>.new()
    let save = AppCommand.new(42, "Save", Action.Save).group("File").keywords("write").primary('s')
    commands.register(save).unwrap()
    assert_eq(commands.update(CommandEvent.Menu(MenuSignal.Command(42))), Option.Some(Action.Save))
    let _ = commands.update(CommandEvent.Open)
    let _ = commands.update(CommandEvent.Filter("WRITE".to_string()))
    let id = commands.selected_id().unwrap()
    assert_eq(commands.update(CommandEvent.Choose(id)), Option.Some(Action.Save))
    assert(commands.set_enabled(42, false))
    assert(commands.update(CommandEvent.Shortcut(42)).is_none())
}
```

See [the runnable counter](../packages/radish/examples/commands.ct) for a
complete window. Counter → Add one, Ctrl/Cmd+1 and a palette search for
“plus” all reach the same `Action.Add` branch. Reset is disabled at zero.

## Wiring a window

1. Wrap events in an application message, e.g. `Message.Commands(CommandEvent)`.
   In `update`, pass the inner event to `commands.update` and handle the
   returned `Option<Action>` exactly once. No callback captures the old model.
2. On **every** view, return
   `commands.view<Message>(body, window_width, Message.Commands)`. The stable
   outer stack preserves the invoking control's identity. Supply logical
   pixels; the panel is capped at 520. The argument to `CommandPalette.new`
   is the results viewport height, not the height including the editor.
3. At the desktop boundary, call `commands.install(runner.desktop())`.
   If it returns `MenuPlacement.Client`, put
   `commands.client_menu<Message>(Message.Commands)` inside `body`.
   Convert native `DesktopAction.Command(id)` events for this menu into
   `CommandEvent.Menu(MenuSignal.Command(id))`. Keep unrelated tray IDs
   distinct. Do **not** also call `menu_bar().install` or assign the same
   action an element shortcut: the managed menu installs click handlers
   and captions, leaving key handling to the active tree.
4. Use `set_enabled` or `remove` when the model changes. Reinstall native
   menus after changing definitions or availability, not after each filter
   edit. All command paths check the current registry at dispatch time.
   Keep IDs stable for the life of a command; do not recycle a removed ID
   for a different action while events for the old menu may be pending.

## Input and availability

The default opener is Ctrl+K (Cmd+K on macOS). `set_opener` reserves a
different letter or digit with at least Ctrl, Alt or Meta. Registration
rejects invalid labels, zero/out-of-range IDs, duplicate IDs, bare typing
keys and colliding bindings. A disabled command still reserves its chord.

The editor owns text and selection. Its ordinary editing shortcuts and
active IME composition take priority over command handling. Keys do not
bubble out of a different modal subtree. In an open palette, Up/Down and
PageUp/PageDown move the candidate, skipping disabled options. Enter and a
pointer click send the displayed command ID. Escape or an outside click
dismisses the dialog. Commands from an old result, stale native click or
closed panel cannot bypass the availability check.

The search index is built once on registration. A query is trimmed,
case-folded and NFC-normalized, and matched as a substring against group,
label and aliases. The list stores matching indices, not rendered rows.
Only options intersecting the result viewport are mounted. The selected
option exposes a readable group, label and chord, a selected state and a
live announcement. A query with no results announces “No matching commands”.

## Verification

From a checkout with the matching compiler and packages:

```sh
carrot test packages/radish --lib --filter platform_commands
carrot test packages/radish/examples/commands.ct
carrot run --release packages/radish/tools/commands_bench.ct
```

The headless suite checks conflict handling, stale events, focus restoration,
IME and editor behavior, a real client-menu selection and a 132×204 software
reference with 10,000 commands. The benchmark excludes registration, window
creation and rendering from the measured 200 filter updates. It independently
checks that the 168-pixel result viewport mounts only six 28-pixel rows.
