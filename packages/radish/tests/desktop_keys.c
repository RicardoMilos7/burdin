// Client-side menu shortcuts and the AppKit key-equivalent contract. No display needed.
// cc -std=c11 -O2 -Wall -Wextra -Werror tests/desktop_keys.c ../window/native/carrot_window.c -pthread -ldl -lm -o keys && ./keys
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "../native/carrot_ui.c"

static uint32_t named(uint32_t usage, uint32_t mods) {
    return carrot_ui_menu_key(1, UI_KEY_NAMED | usage, mods);
}

int main(void) {
    Host host = {.id = 1, .cw_id = 42};
    host.window = &host;
    hosts = &host;
    assert(named(62, 0) == 0); // no menu yet
    assert(carrot_ui_menu_begin(1));
    assert(carrot_ui_menu_section(1, "View"));
    assert(carrot_ui_menu_item(1, "Refresh", 5, UI_KEY_NAMED | 62, 0, 1));
    assert(carrot_ui_menu_item(1, "Hard refresh", 6, UI_KEY_NAMED | 62, 2, 1));
    assert(carrot_ui_menu_item(1, "Fullscreen", 11, UI_KEY_NAMED | 68, 0, 1));
    assert(carrot_ui_menu_item(1, "One", 1, '1', 0, 1));
    assert(carrot_ui_menu_item(1, "Keypad one", 21, UI_KEY_NAMED | 89, 0, 1));
    assert(carrot_ui_menu_item(1, "Menu", 24, UI_KEY_NAMED | 101, 0, 1));
    assert(carrot_ui_menu_item(1, "Insert", 25, UI_KEY_NAMED | 73, 0, 0));
    assert(carrot_ui_menu_item(1, "No shortcut", 26, 0, 0, 1));
    assert(!carrot_ui_menu_item(1, "Unknown", 50, UI_KEY_NAMED | 900, 0, 1));
    assert(!carrot_ui_menu_item(1, "Upper case", 51, 'A', 0, 1));
    assert(named(62, 0) == 0); // not committed
    assert(carrot_ui_menu_commit(1));
    assert(named(62, 0) == 5);
    assert(named(62, 2) == 6);
    assert(named(62, 3) == 0); // an extra modifier is a different shortcut
    assert(named(68, 0) == 11);
    assert(carrot_ui_menu_key(1, '1', 0) == 1);
    assert(named(89, 0) == 21); // the keypad keeps its identity
    assert(named(101, 0) == 24);
    assert(named(73, 0) == 0); // disabled
    assert(named(900, 0) == 0);
    assert(carrot_ui_menu_key(1, 0, 0) == 0); // an unbound item never matches an unknown key
    assert(carrot_ui_menu_key(2, UI_KEY_NAMED | 62, 0) == 0); // another window
    host.children = 1; // a modal child owns the keyboard
    assert(named(62, 0) == 0);
    host.children = 0;

    char eq[4];
    assert(ui_cocoa_key_equivalent(UI_KEY_NAMED | 62, eq) && !strcmp(eq, "\xef\x9c\x88"));
    assert(ui_cocoa_key_equivalent(UI_KEY_NAMED | 68, eq) && !strcmp(eq, "\xef\x9c\x8e"));
    assert(ui_cocoa_key_equivalent(UI_KEY_NAMED | 115, eq) && !strcmp(eq, "\xef\x9c\x9b"));
    assert(ui_cocoa_key_equivalent(UI_KEY_NAMED | 73, eq) && !strcmp(eq, "\xef\x9c\xa7"));
    assert(ui_cocoa_key_equivalent('1', eq) && !strcmp(eq, "1"));
    assert(!ui_cocoa_key_equivalent(UI_KEY_NAMED | 89, eq) && !*eq);
    assert(!ui_cocoa_key_equivalent(UI_KEY_NAMED | 101, eq) && !*eq);
    clear_menu(&host);
    assert(named(62, 0) == 0);
    puts("Desktop menu shortcuts passed");
    return 0;
}
