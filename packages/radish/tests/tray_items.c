// Exercise the exact tray adapter against a fake SDL menu. No shell is contacted.
// cc -std=c11 -O2 -Wall -Wextra -Werror tests/tray_items.c -ldl -o tray-items && ./tray-items
#include <assert.h>
#include "../native/carrot_ui.c"

struct SDL_Window { int unused; };
struct SDL_Tray { bool destroyed; };
struct SDL_TrayMenu { int unused; };
struct SDL_TrayEntry { const char *label; uint32_t flags; TrayCallback callback; void *owner; bool removed; };
static TrayEntry entries[6];
static size_t used;
static const char *error(void) { return "mock SDL error"; }
static void lock(Mutex *mutex) { (void)mutex; }
static bool wake(HostEvent *event) { (void)event; return true; }
static void destroyed(Tray *tray) { tray->destroyed = true; }
static TrayEntry *insert(TrayMenu *menu, int at, const char *label, uint32_t flags) {
    assert(menu && at == -1 && used < sizeof(entries) / sizeof(*entries));
    TrayEntry *e = &entries[used++];
    *e = (TrayEntry){.label = label, .flags = flags};
    return e;
}
static void callback(TrayEntry *e, TrayCallback f, void *owner) { e->callback = f; e->owner = owner; }
static void label(TrayEntry *e, const char *text) { e->label = text; }
static void enabled(TrayEntry *e, bool on) { if (on) e->flags &= ~0x80000000u; else e->flags |= 0x80000000u; }
static void checked(TrayEntry *e, bool on) {
    assert(e->flags & 2u);
    if (on) e->flags |= 0x40000000u; else e->flags &= ~0x40000000u;
}
static void remove_entry(TrayEntry *e) { assert(!e->callback && !e->owner); e->removed = true; }

int main(void) {
    Window wa = {0}, wb = {0};
    Tray a = {0}, b = {0};
    TrayMenu ma = {0}, mb = {0};
    Host first = {.id = 1, .window = &wa, .tray = &a, .tray_menu = &ma};
    Host second = {.id = 2, .window = &wb, .tray = &b, .tray_menu = &mb};
    sdl = (Sdl){.GetError = error, .LockMutex = lock, .UnlockMutex = lock, .PushEvent = wake,
        .DestroyTray = destroyed, .InsertTrayEntryAt = insert, .SetTrayEntryCallback = callback,
        .SetTrayEntryLabel = label, .SetTrayEntryEnabled = enabled, .SetTrayEntryChecked = checked,
        .RemoveTrayEntry = remove_entry};
    queue_add(&first);
    queue_add(&second);
    assert(!carrot_ui_tray_item(1, " \t", 1, 1));
    assert(!carrot_ui_tray_item(1, "bad", 0, 1));
    assert(!carrot_ui_tray_item(1, "bad", 65536, 1));
    assert(!carrot_ui_add_tray_item(1, 0, "bad", 1, 1, -1));
    assert(used == 0);
    assert(carrot_ui_add_tray_item(1, 7, "Enabled", 111, 1, 0));
    assert(!carrot_ui_add_tray_item(1, 7, "Duplicate", 121, 1, 1));
    assert(carrot_ui_add_tray_item(2, 7, "Independent", 222, 1, -1));
    assert(carrot_ui_tray_item(1, "Legacy", 333, 1));
    assert(!carrot_ui_update_tray_item(2, 7, "No check", 1, 1));
    assert(carrot_ui_update_tray_item(1, 7, "Paused", 0, 1));
    assert(!strcmp(entries[0].label, "Paused") && entries[0].flags == 0xc0000002u);
    assert(!strcmp(entries[1].label, "Independent") && entries[1].flags == 1u);
    double out[8] = {0};
    const char *text;
    entries[0].callback(entries[0].owner, &entries[0]);
    assert(queue_next(out, &text) == 0);
    assert(carrot_ui_update_tray_item(1, 7, "Continue", 1, -1));
    assert(entries[0].flags == 0x40000002u);
    entries[0].callback(entries[0].owner, &entries[0]);
    entries[1].callback(entries[1].owner, &entries[1]);
    assert(queue_next(out, &text) == UI_COMMAND && out[0] == 2 && out[1] == 222);
    assert(queue_next(out, &text) == UI_COMMAND && out[0] == 1 && out[1] == 111);
    assert(carrot_ui_remove_tray_item(1, 7) && entries[0].removed);
    assert(!entries[1].removed && !entries[2].removed);
    assert(!carrot_ui_remove_tray_item(1, 7));
    assert(!carrot_ui_remove_tray_item(1, 0));
    assert(carrot_ui_add_tray_item(1, 7, "Reused", 444, 1, 0));
    assert(!entries[3].removed && entries[3].callback);
    clear_tray(&first);
    clear_tray(&second);
    assert(a.destroyed && b.destroyed && !first.tray_actions && !second.tray_actions);
    queue_remove(&first);
    queue_remove(&second);
    return 0;
}
