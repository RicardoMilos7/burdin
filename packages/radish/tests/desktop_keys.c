// Exact Linux menu bridge and pure AppKit equivalent contract; no SDL runtime.
// cc -std=c11 -O2 -Wall -Wextra -Werror tests/desktop_keys.c -ldl -lm -o keys && ./keys
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "../native/carrot_ui.c"

struct SDL_Window { int dummy; };
static uint64_t no_flags(Window *window) { (void)window; return 0; }

static uint32_t command(Host *host, uint32_t scan, uint32_t symbol, uint16_t mods, bool repeat) {
    HostEvent ev = {0};
    ev.key.scan = scan;
    ev.key.key = symbol;
    ev.key.mod = mods;
    ev.key.repeat = repeat;
    double fields[8] = {0};
    return menu_key(host, &ev, fields) ? (uint32_t)fields[1] : 0;
}

int main(void) {
    Window window = {0};
    Host host = {.window = &window, .id = 1};
    hosts = &host;
    sdl.GetWindowFlags = no_flags;
    assert(carrot_ui_menu_begin(1));
    assert(carrot_ui_menu_section(1, "View"));
    assert(carrot_ui_menu_item(1, "Refresh", 5, UI_KEY_NAMED | 62, 0, 1));
    assert(carrot_ui_menu_item(1, "Hard refresh", 6, UI_KEY_NAMED | 62, 2, 1));
    assert(carrot_ui_menu_item(1, "Fullscreen", 11, UI_KEY_NAMED | 68, 0, 1));
    assert(carrot_ui_menu_item(1, "One", 1, '1', 0, 1));
    assert(carrot_ui_menu_item(1, "Keypad one", 21, UI_KEY_NAMED | 89, 0, 1));
    assert(carrot_ui_menu_item(1, "Menu", 24, UI_KEY_NAMED | 101, 0, 1));
    assert(carrot_ui_menu_item(1, "Insert", 25, UI_KEY_NAMED | 73, 0, 0));
    assert(!carrot_ui_menu_item(1, "Unknown", 50, UI_KEY_NAMED | 900, 0, 1));
    assert(carrot_ui_menu_commit(1));
    assert(command(&host, 62, 0, 0, false) == 5);
    assert(command(&host, 0, UI_KEY_NAMED | 62, 0, false) == 5);
    assert(command(&host, 62, 0, 0x40, false) == 6);
    assert(command(&host, 62, 0, 0x80, false) == 6);
    assert(command(&host, 62, 0, 0x41, false) == 0);
    assert(command(&host, 62, 0, 0, true) == 0);
    assert(command(&host, 68, 0, 0, false) == 11);
    assert(command(&host, 30, '1', 0, false) == 1);
    assert(command(&host, 89, '1', 0, false) == 21);
    assert(command(&host, 118, 0, 0, false) == 24);
    assert(command(&host, 73, 0, 0, false) == 0);
    assert(command(&host, 900, UI_KEY_NAMED | 900, 0, false) == 0);
    host.children = 1;
    assert(command(&host, 62, 0, 0, false) == 0);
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
    assert(command(&host, 62, 0, 0, false) == 0);
    puts("SDL desktop keyboard fixture passed");
    return 0;
}
