// cc -std=c11 -O2 tests/native_host.c -ldl -o host && SDL_VIDEODRIVER=dummy ./host
// Add -DCARROT_CHECK_SDL_ABI -I/path/to/SDL/include to verify event layouts
// and exercise injected SDL events through exactly the production loader.
#include <assert.h>
#include <stdio.h>
#include "../native/carrot_ui.c"
#ifdef CARROT_CHECK_SDL_ABI
#include <SDL3/SDL.h>
#define MATCH(field, real) _Static_assert(offsetof(HostEvent, field) == offsetof(SDL_Event, real), #field)
MATCH(window.id, window.windowID);
MATCH(key.scan, key.scancode);
MATCH(key.key, key.key);
MATCH(key.mod, key.mod);
MATCH(key.repeat, key.repeat);
MATCH(edit.text, text.text);
MATCH(edit.start, edit.start);
MATCH(edit.length, edit.length);
MATCH(motion.x, motion.x);
MATCH(motion.y, motion.y);
MATCH(button.button, button.button);
MATCH(button.x, button.x);
MATCH(button.y, button.y);
MATCH(wheel.mouse_x, wheel.mouse_x);
MATCH(wheel.mouse_y, wheel.mouse_y);
MATCH(wheel.x, wheel.x);
MATCH(wheel.y, wheel.y);
MATCH(wheel.direction, wheel.direction);
MATCH(drop.x, drop.x);
MATCH(drop.y, drop.y);
MATCH(drop.data, drop.data);
_Static_assert(sizeof(HostEvent) == sizeof(SDL_Event), "SDL_Event size");
_Static_assert(UI_RGBA32 == (int)SDL_PIXELFORMAT_RGBA32, "RGBA32");
_Static_assert(UI_SCALE == (int)SDL_EVENT_WINDOW_DISPLAY_SCALE_CHANGED, "scale");
_Static_assert(UI_KEYDOWN == (int)SDL_EVENT_KEY_DOWN, "key");
_Static_assert(UI_SCROLL == (int)SDL_EVENT_MOUSE_WHEEL, "wheel");
_Static_assert(UI_DROP_FILE == (int)SDL_EVENT_DROP_FILE, "drop");
static void test_events(uint32_t id) {
    Library lib = open_library(UI_SDL_LIBRARY);
    assert(lib);
    bool (*push)(SDL_Event *) = (bool (*)(SDL_Event *))UI_SYMBOL(lib, "SDL_PushEvent");
    assert(push);
    double fields[8] = {0};
    while (carrot_ui_next(0, fields)) {}
    SDL_Event e = {.wheel = {.type = SDL_EVENT_MOUSE_WHEEL, .windowID = id,
        .direction = SDL_MOUSEWHEEL_FLIPPED, .mouse_x = 18, .mouse_y = 33,
        .x = -2.5f, .y = 4}};
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_SCROLL);
    assert(fields[0] == id && fields[1] == 18 && fields[2] == 33);
    assert(fields[3] == 2.5 && fields[4] == -4);
    e.key = (SDL_KeyboardEvent){.type = SDL_EVENT_KEY_DOWN, .windowID = id,
        .scancode = SDL_SCANCODE_Q, .mod = SDL_KMOD_SHIFT, .repeat = true};
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_KEYDOWN);
    assert(fields[1] == 20 && fields[2] == 3 && fields[3] == 1);
    e.text = (SDL_TextInputEvent){.type = SDL_EVENT_TEXT_INPUT, .windowID = id, .text = "mañana"};
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_TEXT);
    assert(!strcmp(carrot_ui_event_text(), "mañana"));
    UI_UNLOAD(lib);
}
#endif

int main(void) {
    assert(!carrot_ui_open("invalid", 0, 40, 0));
    assert(!carrot_ui_open("orphaned modal", 20, 40, 123));
    uint32_t first = carrot_ui_open("Carrot", 64, 40, 0);
    if (!first) { fprintf(stderr, "%s\n", carrot_ui_error()); return 1; }
    uint32_t second = carrot_ui_open("Second", 42, 24, 0);
    assert(first != second && second);
    assert(carrot_ui_title(first, "ñ"));
    double metrics[8];
    assert(carrot_ui_metrics(first, metrics));
    assert(metrics[0] == 64 && metrics[1] == 40 && metrics[2] > 0);
    uint8_t rgba[64 * 40 * 4] = {0};
    assert(!carrot_ui_present(first, 64, 40, rgba, sizeof(rgba) - 1));
    assert(!carrot_ui_present(first, 40, 64, rgba, sizeof(rgba)));
    assert(carrot_ui_present(first, 64, 40, rgba, sizeof(rgba)));
    assert(carrot_ui_edit(first, 1, 0, 0, 10, 10));
    assert(carrot_ui_edit(first, 0, 0, 0, 0, 0));
    assert(carrot_ui_restore(second, -20000, 50, 0));
#ifdef CARROT_CHECK_SDL_ABI
    test_events(first);
#endif
    carrot_ui_close(first);
    assert(!carrot_ui_metrics(first, metrics));
    assert(carrot_ui_metrics(second, metrics) && metrics[0] == 42);
    carrot_ui_close(first);
    carrot_ui_close(second);
    assert(!hosts);
    uint32_t next = carrot_ui_open("Reopened", 20, 30, 0);
    assert(next);
    carrot_ui_close(next);
    puts("desktop host: ok");
    return 0;
}
