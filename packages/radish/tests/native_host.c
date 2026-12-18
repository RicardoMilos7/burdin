// cc -std=c11 -O2 tests/native_host.c -ldl -o host && SDL_VIDEODRIVER=dummy ./host
// Add -DCARROT_CHECK_SDL_ABI -I/path/to/SDL/include to verify event layouts
// and exercise injected SDL events through exactly the production loader.
// These checks and their side effects must also run in optimized builds.
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include "../native/carrot_ui.c"
// Match the production loader: inspect the platform symbol in its generic
// representation before copying it into the exact typed callback.
#define LOAD_TEST_FN(out, library, name) do { \
    void (*raw_test_symbol)(void) = (void (*)(void))UI_SYMBOL(library, name); \
    _Static_assert(sizeof(out) == sizeof(raw_test_symbol), "function pointer representation"); \
    memcpy(&(out), &raw_test_symbol, sizeof(out)); \
} while (0)
#ifdef CARROT_CHECK_SDL_ABI
#include <SDL3/SDL.h>
_Static_assert((int)UI_ENTER == (int)SDL_EVENT_WINDOW_MOUSE_ENTER, "mouse enter event ABI");
_Static_assert((int)UI_ENTER_FULLSCREEN == (int)SDL_EVENT_WINDOW_ENTER_FULLSCREEN, "enter fullscreen event ABI");
_Static_assert((int)UI_LEAVE_FULLSCREEN == (int)SDL_EVENT_WINDOW_LEAVE_FULLSCREEN, "leave fullscreen event ABI");
_Static_assert(UI_BORDERLESS == SDL_WINDOW_BORDERLESS && UI_ALWAYS_ON_TOP == SDL_WINDOW_ALWAYS_ON_TOP, "window flags ABI");
_Static_assert(sizeof(HitPoint) == sizeof(SDL_Point) && offsetof(HitPoint, y) == offsetof(SDL_Point, y), "hit point ABI");
_Static_assert(sizeof(int) == sizeof(SDL_HitTestResult) && (int)UI_HIT_NORMAL == (int)SDL_HITTEST_NORMAL &&
               (int)UI_HIT_DRAG == (int)SDL_HITTEST_DRAGGABLE && (int)UI_HIT_RESIZE_LAST == (int)SDL_HITTEST_RESIZE_LEFT,
               "hit result ABI");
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
_Static_assert(_Generic(&SDL_SetTrayIcon, void (*)(Tray *, Surface *): 1, default: 0), "tray icon setter ABI");
_Static_assert(_Generic(&SDL_SetTrayTooltip, void (*)(Tray *, const char *): 1, default: 0), "tray tooltip setter ABI");
_Static_assert(UI_RGBA32 == (int)SDL_PIXELFORMAT_RGBA32, "RGBA32");
_Static_assert(UI_MAXIMIZED == SDL_WINDOW_MAXIMIZED, "maximized");
_Static_assert(UI_MINIMIZED == SDL_WINDOW_MINIMIZED, "minimized");
_Static_assert(UI_FULLSCREEN == SDL_WINDOW_FULLSCREEN, "fullscreen");
_Static_assert(UI_METAL_PIXELS == (int)SDL_EVENT_WINDOW_METAL_VIEW_RESIZED, "Metal resize");
_Static_assert(UI_MINIMIZE == (int)SDL_EVENT_WINDOW_MINIMIZED, "minimize");
_Static_assert(UI_MAXIMIZE == (int)SDL_EVENT_WINDOW_MAXIMIZED, "maximize");
_Static_assert(UI_RESTORED == (int)SDL_EVENT_WINDOW_RESTORED, "restore");
_Static_assert(UI_CLOSE == (int)SDL_EVENT_WINDOW_CLOSE_REQUESTED, "close request");
_Static_assert(UI_DESTROYED == (int)SDL_EVENT_WINDOW_DESTROYED, "forced destruction");
_Static_assert(UI_SCALE == (int)SDL_EVENT_WINDOW_DISPLAY_SCALE_CHANGED, "scale");
_Static_assert(UI_KEYDOWN == (int)SDL_EVENT_KEY_DOWN, "key");
_Static_assert(UI_SCROLL == (int)SDL_EVENT_MOUSE_WHEEL, "wheel");
_Static_assert(UI_DROP_FILE == (int)SDL_EVENT_DROP_FILE, "drop");
_Static_assert(UI_DROP_BEGIN == (int)SDL_EVENT_DROP_BEGIN, "drop begin");
_Static_assert(UI_DROP_COMPLETE == (int)SDL_EVENT_DROP_COMPLETE, "drop complete");
_Static_assert(UI_DROP_POSITION == (int)SDL_EVENT_DROP_POSITION, "drag position");
_Static_assert(UI_SHOWN_EVENT == (int)SDL_EVENT_WINDOW_SHOWN, "window shown");
_Static_assert(UI_HIDDEN_EVENT == (int)SDL_EVENT_WINDOW_HIDDEN, "window hidden");
_Static_assert(UI_DROP_FILES == 0x20005, "private completed drop");
_Static_assert(sizeof(SDL_DialogFileFilter) == 2 * sizeof(const char *), "file filter size");
_Static_assert(offsetof(SDL_DialogFileFilter, name) == 0, "filter name");
_Static_assert(offsetof(SDL_DialogFileFilter, pattern) == sizeof(const char *), "filter pattern");
_Static_assert(_Generic(&SDL_ShowOpenFileDialog, void (*)(FileSelection, void *, Window *,
    const DialogFilter *, int, const char *, bool): 1, default: 0), "open file dialog");
_Static_assert(_Generic(&SDL_ShowSaveFileDialog, void (*)(FileSelection, void *, Window *,
    const DialogFilter *, int, const char *): 1, default: 0), "save file dialog");
_Static_assert(_Generic(&SDL_ShowOpenFolderDialog, void (*)(FileSelection, void *, Window *,
    const char *, bool): 1, default: 0), "open folder dialog");
static void test_events(uint32_t id) {
    Library lib = open_library(UI_SDL_LIBRARY);
    assert(lib);
    bool (SDLCALL *push)(SDL_Event *) = NULL;
    LOAD_TEST_FN(push, lib, "SDL_PushEvent");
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
    e.window = (SDL_WindowEvent){.type = SDL_EVENT_WINDOW_CLOSE_REQUESTED, .windowID = id};
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_CLOSE);
    assert(fields[0] == id && carrot_ui_title(id, "Still editing"));
    e.key = (SDL_KeyboardEvent){.type = SDL_EVENT_KEY_DOWN, .windowID = id,
        .scancode = SDL_SCANCODE_Q, .mod = SDL_KMOD_SHIFT, .repeat = true};
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_KEYDOWN);
    assert(fields[1] == 20 && fields[2] == 3 && fields[3] == 1);
    e.text = (SDL_TextInputEvent){.type = SDL_EVENT_TEXT_INPUT, .windowID = id, .text = "mañana"};
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_TEXT);
    assert(!strcmp(carrot_ui_event_text(), "mañana"));
#if defined(__linux__)
    assert(carrot_ui_menu_begin(id));
    assert(carrot_ui_menu_section(id, "File"));
    assert(carrot_ui_menu_item(id, "Save", 12, 's', 2, 1));
    assert(carrot_ui_menu_item(id, "Print", 17, 'p', 2, 0));
    assert(carrot_ui_menu_commit(id));
    e.key = (SDL_KeyboardEvent){.type = SDL_EVENT_KEY_DOWN, .windowID = id,
        .scancode = SDL_SCANCODE_S, .key = SDLK_S, .mod = SDL_KMOD_CTRL};
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_COMMAND && fields[1] == 12);
    e.key.key = 'S';
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_COMMAND && fields[1] == 12);
    e.key.key = SDLK_P;
    e.key.scancode = SDL_SCANCODE_P;
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_KEYDOWN);
    // CommandPalette.install uses the same native menu, but registers no
    // accelerator. A physical shortcut must reach the tree exactly once,
    // where modal, editing and IME scopes can decide what consumes it.
    assert(carrot_ui_menu_begin(id));
    assert(carrot_ui_menu_section(id, "File"));
    assert(carrot_ui_menu_item(id, "Save   Ctrl+S", 12, 0, 2, 1));
    assert(carrot_ui_menu_commit(id));
    e.key.key = SDLK_S;
    e.key.scancode = SDL_SCANCODE_S;
    assert(push(&e));
    assert(carrot_ui_next(100, fields) == UI_KEYDOWN);
    assert(fields[4] == SDLK_S && fields[2] == SDL_KMOD_CTRL);
    assert(!carrot_ui_next(0, fields));
    carrot_ui_menu_clear(id);
    assert(!lookup(id)->menu);
#endif
    UI_UNLOAD(lib);
}

typedef bool (SDLCALL *PushEvent)(SDL_Event *);

static uint32_t push_drop(PushEvent push, SDL_EventType type, uint32_t id, const char *path, double *fields) {
    SDL_Event event = {.drop = {.type = type, .windowID = id, .data = path}};
    assert(push(&event));
    return carrot_ui_next(100, fields);
}

static uint32_t push_drop_position(PushEvent push, uint32_t id, float x, float y, double *fields) {
    SDL_Event event = {.drop = {.type = SDL_EVENT_DROP_POSITION, .windowID = id, .x = x, .y = y}};
    assert(push(&event));
    return carrot_ui_next(100, fields);
}

// New dummy windows may deliver their first pixel-size, expose and focus
// notifications before an already queued drag position.
static void check_preview_generation(PushEvent push, uint32_t id, bool expected) {
    SDL_Event event = {.drop = {.type = SDL_EVENT_DROP_POSITION, .windowID = id, .x = 1.25f, .y = 2.5f}};
    assert(push(&event));
    bool seen = false;
    for (int i = 0; i < 32; ++i) {
        double fields[8] = {0};
        uint32_t tag = carrot_ui_next(20, fields);
        if (!tag) {
            assert(seen == expected);
            return;
        }
        if (tag == UI_DROP_POSITION) {
            assert(!seen && fields[0] == id);
            seen = true;
        }
    }
    assert(!"Unexpected event flood in preview generation test");
}

static uint32_t push_preview_window(PushEvent push, SDL_EventType type, uint32_t id, double *fields) {
    SDL_Event event = {.window = {.type = type, .windowID = id}};
    assert(push(&event));
    return carrot_ui_next(100, fields);
}

static float preview_density(Window *window) { (void)window; return 1.5f; }
static float preview_scale(Window *window) { (void)window; return 2.0f; }
static float preview_bad_scale(Window *window) { (void)window; return 0.0f; }
static uint64_t preview_live_flags;
static uint64_t preview_flags(Window *window) { (void)window; return preview_live_flags; }

static void test_drop_preview(uint32_t a, uint32_t b) {
    Library lib = open_library(UI_SDL_LIBRARY);
    assert(lib);
    PushEvent push = NULL;
    LOAD_TEST_FN(push, lib, "SDL_PushEvent");
    assert(push);
    double fields[8] = {0};
    while (carrot_ui_next(0, fields)) {}
    assert(push_drop_position(push, a, 1.0f, 2.0f, fields) == 1);
    carrot_ui_enable_drop_preview(a);
    assert(!lookup(b)->drop_preview);
    assert(push_drop_position(push, b, 1.0f, 2.0f, fields) == 1);
    carrot_ui_enable_drop_preview(b);

    Sdl saved = sdl;
    sdl.GetWindowPixelDensity = preview_density;
    sdl.GetWindowDisplayScale = preview_scale;
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, a, NULL, fields) == UI_DROP_BEGIN);
    assert(push_drop_position(push, a, 4.25f, -3.5f, fields) == UI_DROP_POSITION);
    assert(fields[0] == a && fields[1] == 6.375 && fields[2] == -5.25 && fields[5] == 2);
    assert(!carrot_ui_event_drop_path(0) && !*carrot_ui_event_text());
    assert(push_drop_position(push, a, NAN, 1.0f, fields) == 1);
    assert(push_drop_position(push, a, 1.0f, INFINITY, fields) == 1);
    assert(push_drop_position(push, 0, 1.0f, 1.0f, fields) == 1);
    sdl.GetWindowDisplayScale = preview_bad_scale;
    assert(push_drop_position(push, a, 1.0f, 1.0f, fields) == 1);
    sdl.GetWindowDisplayScale = preview_scale;

    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, "/tmp/ordered one", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, b, NULL, fields) == UI_DROP_BEGIN);
    assert(push_drop_position(push, b, 0.0f, 0.0f, fields) == UI_DROP_POSITION);
    assert(fields[0] == b && fields[1] == 0 && fields[2] == 0);
    assert(push_drop(push, SDL_EVENT_DROP_TEXT, b, "text, not paths", fields) == UI_DROP_TEXT);
    assert(fields[0] == b && !strcmp(carrot_ui_event_text(), "text, not paths"));
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, b, NULL, fields) == UI_DROP_COMPLETE);
    assert(!carrot_ui_event_drop_path(0));
    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, "/tmp/ordered two", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, a, NULL, fields) == UI_DROP_FILES);
    assert(fields[0] == a && fields[1] == 2);
    assert(!strcmp(carrot_ui_event_drop_path(0), "/tmp/ordered one"));
    assert(!strcmp(carrot_ui_event_drop_path(1), "/tmp/ordered two"));
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, a, NULL, fields) == UI_DROP_COMPLETE);
    assert(!carrot_ui_event_drop_path(0));

    assert(push_drop_position(push, a, 1.5f, 2.5f, fields) == UI_DROP_POSITION);
    assert(push_preview_window(push, SDL_EVENT_WINDOW_HIDDEN, a, fields) == UI_HIDDEN_EVENT);
    assert(push_drop_position(push, a, 1.5f, 2.5f, fields) == 1);
    assert(push_drop_position(push, b, 1.5f, 2.5f, fields) == UI_DROP_POSITION);
    assert(push_preview_window(push, SDL_EVENT_WINDOW_MINIMIZED, a, fields) == UI_MINIMIZE);
    assert(push_drop_position(push, a, 1.5f, 2.5f, fields) == 1);
    // Showing clears both suspensions, even if no RESTORED follows.
    assert(push_preview_window(push, SDL_EVENT_WINDOW_SHOWN, a, fields) == 1);
    assert(push_drop_position(push, a, 1.5f, 2.5f, fields) == UI_DROP_POSITION);
    // Actual native flags still win if another visibility change is queued.
    sdl.GetWindowFlags = preview_flags;
    preview_live_flags = UI_HIDDEN;
    assert(push_drop_position(push, a, 1.5f, 2.5f, fields) == 1);
    preview_live_flags = UI_MINIMIZED;
    assert(push_drop_position(push, a, 1.5f, 2.5f, fields) == 1);
    sdl.GetWindowFlags = saved.GetWindowFlags;
    assert(push_preview_window(push, SDL_EVENT_WINDOW_MINIMIZED, a, fields) == UI_MINIMIZE);
    assert(push_preview_window(push, SDL_EVENT_WINDOW_RESTORED, a, fields) == UI_RESTORED);
    assert(push_drop_position(push, a, 1.5f, 2.5f, fields) == UI_DROP_POSITION);
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, a, NULL, fields) == UI_DROP_BEGIN);
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, a, NULL, fields) == UI_DROP_COMPLETE);
    sdl = saved;

    uint32_t old = carrot_ui_open("Preview generation", 40, 40, 0);
    assert(old);
    while (carrot_ui_next(0, fields)) {}
    carrot_ui_enable_drop_preview(old);
    check_preview_generation(push, old, true);
    carrot_ui_close(old);
    uint32_t fresh = carrot_ui_open("New preview generation", 40, 40, 0);
    assert(fresh && fresh != old);
    while (carrot_ui_next(0, fields)) {}
    check_preview_generation(push, old, false);
    check_preview_generation(push, fresh, false);
    carrot_ui_enable_drop_preview(fresh);
    check_preview_generation(push, fresh, true);
    carrot_ui_close(fresh);
    UI_UNLOAD(lib);
}

static void test_drop_events(uint32_t a, uint32_t b) {
    Library lib = open_library(UI_SDL_LIBRARY);
    assert(lib);
    PushEvent push = NULL;
    LOAD_TEST_FN(push, lib, "SDL_PushEvent");
    assert(push);
    double fields[8] = {0};
    while (carrot_ui_next(0, fields)) {}
    char first[] = "/tmp/campaña\nfirst file.ct";
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, a, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, first, fields) == 1);
    memset(first, 'x', sizeof(first)); // Cannot retain this event's pointer.
    assert(!carrot_ui_event_drop_path(0));
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, b, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, b, "/tmp/other window", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_POSITION, a, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, 0, "/tmp/no window", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_TEXT, a, "pasted text", fields) == UI_DROP_TEXT);
    assert(!strcmp(carrot_ui_event_text(), "pasted text") && !carrot_ui_event_drop_path(0));
    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, "/tmp/z-last", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, a, NULL, fields) == UI_DROP_FILES);
    assert(fields[0] == a && fields[1] == 2);
    assert(!strcmp(carrot_ui_event_drop_path(0), "/tmp/campaña\nfirst file.ct"));
    assert(!strcmp(carrot_ui_event_drop_path(1), "/tmp/z-last"));
    assert(!carrot_ui_event_drop_path(2) && !carrot_ui_event_drop_path(SIZE_MAX));
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, b, NULL, fields) == UI_DROP_FILES);
    assert(fields[0] == b && fields[1] == 1);
    assert(!strcmp(carrot_ui_event_drop_path(0), "/tmp/other window") && !carrot_ui_event_drop_path(1));
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, b, NULL, fields) == 1);
    assert(!carrot_ui_event_drop_path(0));
    assert(push_drop(push, SDL_EVENT_DROP_FILE, b, "/tmp/standalone", fields) == UI_DROP_FILE);
    assert(fields[0] == b && !strcmp(carrot_ui_event_text(), "/tmp/standalone"));

    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, a, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, "/tmp/interrupted", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, a, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, a, NULL, fields) == 1);
    assert(!lookup(a)->drop && !carrot_ui_event_drop_path(0));

    // Exactly the count limit is accepted. The next entry invalidates
    // the entire gesture, including any subsequent file events.
    for (int too_many = 0; too_many <= 1; ++too_many) {
        assert(push_drop(push, SDL_EVENT_DROP_BEGIN, a, NULL, fields) == 1);
        for (size_t i = 0; i < DROP_MAX_PATHS + (size_t)too_many; ++i)
            assert(push_drop(push, SDL_EVENT_DROP_FILE, a, "/tmp/source", fields) == 1);
        if (too_many)
            assert(push_drop(push, SDL_EVENT_DROP_FILE, a, "/tmp/not standalone", fields) == 1);
        assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, a, NULL, fields) == (too_many ? 1u : UI_DROP_FILES));
        if (too_many) assert(!carrot_ui_event_drop_path(0));
        else {
            assert(fields[1] == DROP_MAX_PATHS);
            assert(!strcmp(carrot_ui_event_drop_path(DROP_MAX_PATHS - 1), "/tmp/source"));
            assert(!carrot_ui_event_drop_path(DROP_MAX_PATHS));
        }
    }

    char *limit = malloc(DROP_MAX_BYTES);
    assert(limit);
    memset(limit, 'x', DROP_MAX_BYTES - 1);
    limit[DROP_MAX_BYTES - 1] = '\0';
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, a, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, limit, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, a, NULL, fields) == UI_DROP_FILES);
    assert(fields[1] == 1 && strlen(carrot_ui_event_drop_path(0)) == DROP_MAX_BYTES - 1);
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, a, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, "/tmp/prefix", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, limit, fields) == 1);
    free(limit);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, a, "/tmp/ignored tail", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, a, NULL, fields) == 1);
    assert(!lookup(a)->drop && !carrot_ui_event_drop_path(0));

    uint32_t closed = carrot_ui_open("Abandoned drop", 40, 40, 0);
    assert(closed);
    while (carrot_ui_next(0, fields)) {}
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, closed, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, closed, "/tmp/never delivered", fields) == 1);
    carrot_ui_close(closed);
    uint32_t replaced = carrot_ui_open("Replacement host", 40, 40, 0);
    assert(replaced && replaced != closed);
    while (carrot_ui_next(0, fields)) {}
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, closed, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, replaced, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, replaced, "/tmp/fresh", fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, replaced, NULL, fields) == UI_DROP_FILES);
    assert(fields[0] == replaced && fields[1] == 1);
    assert(!strcmp(carrot_ui_event_drop_path(0), "/tmp/fresh"));
    carrot_ui_close(replaced);
    assert(!carrot_ui_event_drop_path(0));

    uint32_t destroyed = carrot_ui_open("Destroyed during drop", 40, 40, 0);
    assert(destroyed);
    while (carrot_ui_next(0, fields)) {}
    assert(push_drop(push, SDL_EVENT_DROP_BEGIN, destroyed, NULL, fields) == 1);
    assert(push_drop(push, SDL_EVENT_DROP_FILE, destroyed, "/tmp/unreported", fields) == 1);
    sdl.DestroyWindow(lookup(destroyed)->window);
    uint32_t event = 0;
    for (int i = 0; i < 32 && event != UI_DESTROYED; ++i)
        event = carrot_ui_next(0, fields);
    assert(event == UI_DESTROYED && fields[0] == destroyed);
    assert(!find_host(destroyed)->drop);
    assert(push_drop(push, SDL_EVENT_DROP_COMPLETE, destroyed, NULL, fields) == 1);
    assert(!carrot_ui_event_drop_path(0));
    carrot_ui_close(destroyed);
    UI_UNLOAD(lib);
}
#endif

static void test_services(uint32_t id) {
    // Scope writes to the isolated dummy video driver's private clipboard.
    const char *driver = getenv("SDL_VIDEODRIVER");
    if (driver && !strcmp(driver, "dummy")) {
        assert(carrot_ui_set_text(id, "Carrot ñ"));
        char *title = carrot_ui_text(id);
        assert(title && !strcmp(title, "Carrot ñ"));
        carrot_ui_free(title);
        const uint8_t sample[] = {7, 0, 5, 1};
        assert(!carrot_ui_set_image(id, sample, 0));
        assert(carrot_ui_set_image(id, sample, sizeof(sample)));
        size_t count = 0;
        uint8_t *copy = carrot_ui_image(id, &count);
        assert(copy && count == sizeof(sample) && !memcmp(copy, sample, count));
        carrot_ui_free(copy);
        assert(carrot_ui_set_text(id, "cleared"));
    }
    int preferences = carrot_ui_preferences(id);
    assert((preferences & ~(UI_HIGH_CONTRAST | UI_REDUCED_MOTION)) == 0);
#ifdef __linux__
    if (getenv("GTK_THEME") && !strcmp(getenv("GTK_THEME"), "HighContrast"))
        assert(preferences & UI_HIGH_CONTRAST);
#endif
    assert(!carrot_ui_notify(0, "invalid target", ""));
    assert(!carrot_ui_tray(id, "bad", NULL, 0, 4, 4));
    assert(!carrot_ui_tray_item(id, "bad", 1, 1));
    double data[8] = {0};
    const char *text = NULL;
    MenuItem item = {.token = lookup(id)->token, .command = 123, .enabled = true};
    tray_selected(&item, NULL);
    assert(queue_next(data, &text) == UI_COMMAND);
    assert(data[1] == 123);
}

// Keep the real queue, host and window; replace just the SDL launch
// functions. This exercises deferred callbacks without opening a chooser.
typedef struct {
    FileSelection callback;
    void *owner;
    const DialogFilter *filters;
    int count;
    const char *location;
} DeferredDialog;

static DeferredDialog pending;
static void fake_save(FileSelection callback, void *owner, Window *window, const DialogFilter *filters,
                      int count, const char *location) {
    assert(!pending.owner && window && callback && owner);
    pending = (DeferredDialog){callback, owner, filters, count, location};
}

static void fake_open(FileSelection callback, void *owner, Window *window, const DialogFilter *filters,
                      int count, const char *location, bool many) {
    assert(!many);
    fake_save(callback, owner, window, filters, count, location);
}

static void fake_folder(FileSelection callback, void *owner, Window *window, const char *location, bool many) {
    assert(!many);
    fake_save(callback, owner, window, NULL, 0, location);
}

static const char *dialog_error(void) { return "Picker unavailable"; }
static void reject_save(FileSelection callback, void *owner, Window *window, const DialogFilter *filters,
                        int count, const char *location) {
    assert(window && count == 1 && !strcmp(filters[0].pattern, "ct") && !location);
    callback(owner, NULL, -1); // SDL may fail before returning to our caller.
}

static void reject_folder(FileSelection callback, void *owner, Window *window, const char *location, bool many) {
    assert(window && !location && !many);
    callback(owner, NULL, -1);
}

static void answer(const char *const *paths, int filter) {
    assert(pending.owner);
    pending.callback(pending.owner, paths, filter);
    pending = (DeferredDialog){0};
}

static void fake_open_multiple(FileSelection callback, void *owner, Window *window, const DialogFilter *filters,
                               int count, const char *location, bool many) {
    assert(many);
    fake_save(callback, owner, window, filters, count, location);
}

static void reject_open_multiple(FileSelection callback, void *owner, Window *window, const DialogFilter *filters,
                                 int count, const char *location, bool many) {
    assert(window && many && !filters && count == 0 && !location);
    callback(owner, NULL, -1);
}

static void test_dialog_multiple(uint32_t first, uint32_t second, bool mock_only) {
    Sdl saved = sdl;
    sdl.ShowOpenFileDialog = fake_open_multiple;
    sdl.GetError = dialog_error;
    uint8_t filter[] = "Carrot\0ct";
    char location[] = "/tmp/start";
    assert(carrot_ui_open_multiple(first, 735, location, filter, sizeof(filter), 1));
    DeferredDialog original = pending;
    pending = (DeferredDialog){0};
    memset(location, 'x', sizeof(location));
    memset(filter, 'x', sizeof(filter));
    assert(!strcmp(original.location, "/tmp/start") && !strcmp(original.filters[0].pattern, "ct"));

    assert(carrot_ui_open_multiple(second, 811, "", NULL, 0, 0));
    const char *cancel[] = {NULL};
    answer(cancel, -1);
    double data[8] = {0};
    const char *text = NULL;
    assert(queue_next(data, &text) == UI_DIALOG_FILES && data[0] == second && data[1] == 811 && data[2] == 0);
    assert(!carrot_ui_event_dialog_path(0));

    char one[] = "/tmp/mañana.ct", two[] = "/tmp/white space\nand newline.ct";
    const char *paths[] = {one, two, NULL};
    original.callback(original.owner, paths, 0);
    memset(one, 'x', sizeof(one)); memset(two, 'x', sizeof(two));
    assert(queue_next(data, &text) == UI_DIALOG_FILES && data[0] == first && data[1] == 735 && data[2] == 1 && data[4] == 2);
    assert(!strcmp(carrot_ui_event_dialog_path(0), "/tmp/mañana.ct"));
    assert(!strcmp(carrot_ui_event_dialog_path(1), "/tmp/white space\nand newline.ct"));
    assert(!carrot_ui_event_dialog_path(2) && !queue_next(data, &text) && !carrot_ui_event_dialog_path(0));

    // Neither too many entries nor one invalid path can emit a partial list.
    const char *large[DROP_MAX_PATHS + 2];
    for (size_t i = 0; i <= DROP_MAX_PATHS; ++i) large[i] = "/tmp/file";
    large[DROP_MAX_PATHS + 1] = NULL;
    assert(carrot_ui_open_multiple(first, 921, "", NULL, 0, 0));
    answer(large, -1);
    assert(queue_next(data, &text) == UI_DIALOG_FILES && data[1] == 921 && data[2] == 2 && !carrot_ui_event_dialog_path(0));
    const char invalid_utf8[] = {(char)0xf0, (char)0x80, (char)0x80, (char)0x80, 0};
    const char *invalid[] = {"/first", invalid_utf8, NULL};
    assert(carrot_ui_open_multiple(first, 922, "", NULL, 0, 0)); answer(invalid, -1);
    assert(queue_next(data, &text) == UI_DIALOG_FILES && data[2] == 2 && !carrot_ui_event_dialog_path(0));
    char *oversized = malloc(DROP_MAX_BYTES + 1u); assert(oversized);
    memset(oversized, 'x', DROP_MAX_BYTES); oversized[DROP_MAX_BYTES] = 0;
    const char *over[] = {"/first", oversized, NULL};
    assert(carrot_ui_open_multiple(second, 923, "", NULL, 0, 0)); answer(over, -1);
    free(oversized);
    assert(queue_next(data, &text) == UI_DIALOG_FILES && data[0] == second && data[2] == 2 && !carrot_ui_event_dialog_path(0));

    Host closed = {.id = 103, .window = (Window *)&closed};
    uint32_t gone;
    if (mock_only) {
        queue_add(&closed);
        gone = closed.id;
    } else gone = carrot_ui_open("Closed chooser", 30, 30, 0);
    assert(gone && carrot_ui_open_multiple(gone, 932, "", NULL, 0, 0));
    if (mock_only) queue_remove(&closed);
    else carrot_ui_close(gone);
    const char *late[] = {"/late", "/other", NULL}; answer(late, -1);
    assert(!queue_next(data, &text));
    sdl.ShowOpenFileDialog = reject_open_multiple;
    assert(carrot_ui_open_multiple(first, 941, "", NULL, 0, 0));
    assert(queue_next(data, &text) == UI_DIALOG_FILES && data[1] == 941 && data[2] == 2);
    assert(!strcmp(text, "Picker unavailable") && !queue_next(data, &text));
    sdl = saved;
}

static void test_dialog_filters(uint32_t id) {
    Sdl saved = sdl;
    sdl.ShowOpenFileDialog = fake_open;
    sdl.ShowSaveFileDialog = fake_save;
    uint8_t pairs[] = "Imágenes\0png;jpg\0All files\0*";
    char location[] = "/tmp/files";
    assert(carrot_ui_filtered_dialog(id, 987, 0, location, pairs, sizeof(pairs), 2));
    memset(pairs, 'x', sizeof(pairs));
    memset(location, 'x', sizeof(location));
    assert(pending.count == 2 && !strcmp(pending.location, "/tmp/files"));
    assert(!strcmp(pending.filters[0].name, "Imágenes") && !strcmp(pending.filters[0].pattern, "png;jpg"));
    assert(!strcmp(pending.filters[1].name, "All files") && !strcmp(pending.filters[1].pattern, "*"));
    char path[] = "/tmp/mañana.ct";
    const char *paths[] = {path, NULL};
    answer(paths, 1);
    memset(path, 'x', sizeof(path));
    double data[8] = {0};
    const char *text = NULL;
    assert(queue_next(data, &text) == UI_DIALOG_RESULT);
    assert(data[0] == id && data[1] == 987 && data[2] == 1);
    assert(!strcmp(text, "/tmp/mañana.ct") && !queue_next(data, &text));

    const uint8_t source[] = "Carrot\0ct";
    assert(carrot_ui_filtered_dialog(id, 2, 1, "note.ct", source, sizeof(source), 1));
    assert(pending.count == 1 && !strcmp(pending.location, "note.ct"));
    assert(!strcmp(pending.filters[0].name, "Carrot") && !strcmp(pending.filters[0].pattern, "ct"));
    const char *cancel[] = {NULL};
    answer(cancel, -1);
    assert(queue_next(data, &text) == UI_DIALOG_RESULT);
    assert(data[0] == id && data[1] == 2 && data[2] == 0 && !text[0]);
    assert(!queue_next(data, &text));

    assert(carrot_ui_file_dialog(id, 3, 0, ""));
    assert(!pending.location && !pending.filters && !pending.count);
    answer(cancel, -1);
    assert(queue_next(data, &text) == UI_DIALOG_RESULT && data[1] == 3 && data[2] == 0);
    sdl.GetError = dialog_error;
    sdl.ShowSaveFileDialog = reject_save;
    assert(carrot_ui_filtered_dialog(id, 4, 1, "", source, sizeof(source), 1));
    assert(queue_next(data, &text) == UI_DIALOG_RESULT && data[1] == 4 && data[2] == 2);
    assert(!strcmp(text, "Picker unavailable") && !queue_next(data, &text));
    sdl.GetError = saved.GetError;

    // Reject malformed payloads synchronously and never launch a chooser.
    const uint8_t empty[] = "Empty\0";
    uint8_t long_field[259];
    memset(long_field, 'z', 256);
    memcpy(long_field + 256, "\0x", 3);
    assert(!carrot_ui_filtered_dialog(id, 5, 0, "", empty, sizeof(empty), 1));
    assert(!carrot_ui_filtered_dialog(id, 5, 0, "", long_field, sizeof(long_field), 1));
    assert(!carrot_ui_filtered_dialog(id, 5, 0, "", source, sizeof(source) - 1, 1));
    assert(!carrot_ui_filtered_dialog(id, 5, 0, "", source, sizeof(source), 2));
    assert(!carrot_ui_filtered_dialog(id, 5, 0, "", source, sizeof(source), 0));
    assert(!carrot_ui_filtered_dialog(id, 5, 0, "", NULL, sizeof(source), 1));
    assert(!carrot_ui_filtered_dialog(id, 5, 0, "", source, SIZE_MAX, SIZE_MAX));
    assert(!pending.owner && !queue_next(data, &text));

    uint32_t gone = carrot_ui_open("Chooser", 40, 40, 0);
    assert(gone && carrot_ui_filtered_dialog(gone, 6, 0, "", source, sizeof(source), 1));
    carrot_ui_close(gone);
    assert(!strcmp(pending.filters[0].name, "Carrot"));
    const char *late[] = {"must not reach any active window", NULL};
    answer(late, 0);
    assert(!queue_next(data, &text));
    sdl = saved;
}

static void test_folder_dialog(uint32_t id) {
    Sdl saved = sdl;
    sdl.ShowOpenFolderDialog = fake_folder;
    double data[8] = {0};
    const char *text = NULL;
    char location[] = "/tmp/campaña";
    assert(carrot_ui_folder_dialog(id, 17, location) == 1);
    memset(location, 'x', sizeof(location));
    assert(!strcmp(pending.location, "/tmp/campaña") && !pending.filters && !pending.count);
    char selected[] = "/tmp/campaña/Workspace";
    const char *paths[] = {selected, "/tmp/ignore extra results", NULL};
    answer(paths, -1);
    memset(selected, 'x', sizeof(selected));
    assert(queue_next(data, &text) == UI_DIALOG_RESULT);
    assert(data[0] == id && data[1] == 17 && data[2] == 1);
    assert(!strcmp(text, "/tmp/campaña/Workspace") && !queue_next(data, &text));

    assert(carrot_ui_folder_dialog(id, 18, "") == 1);
    assert(!pending.location);
    const char *cancel[] = {NULL};
    answer(cancel, -1);
    assert(queue_next(data, &text) == UI_DIALOG_RESULT);
    assert(data[0] == id && data[1] == 18 && data[2] == 0 && !text[0]);

    sdl.GetError = dialog_error;
    sdl.ShowOpenFolderDialog = reject_folder; // May fail on the launching thread.
    assert(carrot_ui_folder_dialog(id, 19, "") == 1);
    assert(queue_next(data, &text) == UI_DIALOG_RESULT);
    assert(data[0] == id && data[1] == 19 && data[2] == 2 && !strcmp(text, "Picker unavailable"));
    sdl.GetError = saved.GetError;

    sdl.ShowOpenFolderDialog = NULL;
    sdl.ShowOpenFileDialog = fake_open;
    assert(carrot_ui_folder_dialog(id, 20, "") == -1);
    assert(!strcmp(carrot_ui_error(), "SDL does not provide a folder picker"));
    assert(!pending.owner && !queue_next(data, &text));
    assert(carrot_ui_title(id, "Still works without the folder picker"));
    const uint8_t source[] = "Carrot\0ct";
    assert(carrot_ui_filtered_dialog(id, 21, 0, "", source, sizeof(source), 1));
    assert(pending.count == 1 && !strcmp(pending.filters[0].pattern, "ct"));
    answer(cancel, -1);
    assert(queue_next(data, &text) == UI_DIALOG_RESULT && data[1] == 21 && data[2] == 0);

    sdl.ShowOpenFolderDialog = fake_folder;
    assert(carrot_ui_folder_dialog(id, 22, NULL) == 0 && !pending.owner);
    uint32_t gone = carrot_ui_open("Open folder", 40, 40, 0);
    assert(gone && carrot_ui_folder_dialog(gone, 23, "/tmp/Workspace") == 1);
    carrot_ui_close(gone);
    assert(carrot_ui_folder_dialog(gone, 24, "") == 0);
    assert(!strcmp(pending.location, "/tmp/Workspace"));
    // An unrelated window can reuse the SDL ID, but not the callback token.
    Host *live = lookup(id);
    sdl.LockMutex(queue_lock);
    live->id = gone;
    sdl.UnlockMutex(queue_lock);
    const char *late[] = {"/tmp/late folder", NULL};
    answer(late, -1);
    sdl.LockMutex(queue_lock);
    live->id = id;
    sdl.UnlockMutex(queue_lock);
    assert(!queue_next(data, &text));
    sdl = saved;
}

static void test_callbacks(uint32_t id) {
    Host *h = lookup(id);
    double data[8] = {0};
    const char *text = NULL;
    post(h->token, UI_ACCESS_ACTION, 2, UINT64_C(0x4000000000007b), NULL);
    assert(queue_next(data, &text) == UI_ACCESS_ACTION);
    assert(data[0] == id && data[1] == 2 && data[2] == 123 && data[3] == 4194304);
    post_value(h->token, UI_ACCESS_ACTION, 6, 9, NULL, 0.75);
    assert(queue_next(data, &text) == UI_ACCESS_ACTION);
    assert(data[1] == 6 && data[2] == 9 && data[4] == 0.75);
    if (!getenv("CARROT_TEST_ACCESSKIT")) return;
    // The test loads the real pinned provider. Trigger its deferred activation
    // hook without depending on an AT-SPI session bus or human screen reader.
    assert(carrot_ui_access_status(id) != 0);
    assert(!activate_access((void *)(uintptr_t)h->token));
    assert(queue_next(data, &text) == UI_ACCESS_ACTIVE);
    assert(carrot_ui_access_status(id) == 2);
    assert(carrot_ui_access_begin(id, 2, 8));
    assert(!carrot_ui_access_node(id, 7, 9, 0, 0, "", "", "", 0, 0, 0, 0, 0, 0));
    assert(carrot_ui_access_node(id, 7, 0, 0, 0, "Group", "", "", 0, 0, 0, 64, 40, 0));
    assert(!carrot_ui_access_commit(id)); // Reject an incomplete frame.
    assert(carrot_ui_access_node(id, 8, 1, 3, 54, "Enabled", "Setting", "", 0, 0, 0, 20, 12, 0));
    assert(carrot_ui_access_commit(id));
    assert(carrot_ui_access_begin(id, 1, 0));
    assert(carrot_ui_access_node(id, 9, 0, 1, 8, "Saving", "", "Saving", 0, 5, 6, 32, 10, 0));
    assert(carrot_ui_access_commit(id));
    assert(carrot_ui_access_begin(id, 2, 0));
    assert(carrot_ui_access_node(id, 11, 0, 9, 0, "Notes", "", "", 0, 0, 0, 64, 40, 0));
    carrot_ui_access_scroll(id, 0, 8, 0, 90, 1);
    assert(carrot_ui_access_node(id, 12, 1, 15, 258, "Title", "", "Notes", 0, 0, 0, 55, 24, 0));
    assert(carrot_ui_access_commit(id));
    assert(carrot_ui_access_begin(id, 1, 13));
    uint32_t flags = 2 | 4 | 512 | 1024 | 2048 | 8192;
    assert(carrot_ui_access_node(id, 13, 0, 31, flags, "Folder", "", "", 0, 0, 0, 55, 24, 3));
    const char *path = getenv("CARROT_ACCESSKIT_LIBRARY");
    Library library = open_library(path && *path ? path : AK_LIBRARY);
    assert(library);
    accesskit_opt_index (*level)(const accesskit_node *) = NULL;
    accesskit_opt_bool (*selected)(const accesskit_node *) = NULL;
    accesskit_opt_bool (*expanded)(const accesskit_node *) = NULL;
    bool (*supports)(const accesskit_node *, accesskit_action) = NULL;
    LOAD_TEST_FN(level, library, "accesskit_node_level");
    LOAD_TEST_FN(selected, library, "accesskit_node_is_selected");
    LOAD_TEST_FN(expanded, library, "accesskit_node_is_expanded");
    LOAD_TEST_FN(supports, library, "accesskit_node_supports_action");
    assert(level && selected && expanded && supports);
    const accesskit_node *folder = h->access->entries[1].node;
    assert(level(folder).has_value && level(folder).value == 3);
    assert(selected(folder).has_value && selected(folder).value);
    assert(expanded(folder).has_value && !expanded(folder).value);
    assert(supports(folder, ACCESSKIT_ACTION_EXPAND) && !supports(folder, ACCESSKIT_ACTION_COLLAPSE));
    assert(carrot_ui_access_commit(id));
    assert(carrot_ui_access_begin(id, 1, 14));
    assert(carrot_ui_access_node(id, 14, 0, 33, 2 | 64 | 128 | 256, "Count", "", "-4", -4, 0, 0, 48, 24, 0));
    carrot_ui_access_range(id, -10, 30, 2);
    const accesskit_node *spin = h->access->entries[1].node;
    assert(supports(spin, ACCESSKIT_ACTION_INCREMENT) && supports(spin, ACCESSKIT_ACTION_DECREMENT));
    assert(supports(spin, ACCESSKIT_ACTION_SET_VALUE));
#define CHECK_NUMBER(field, expected) do { \
    accesskit_opt_double (*get)(const accesskit_node *) = NULL; \
    LOAD_TEST_FN(get, library, "accesskit_node_" #field); \
    assert(get && get(spin).has_value && get(spin).value == (expected)); \
} while (0)
    CHECK_NUMBER(numeric_value, -4);
    CHECK_NUMBER(min_numeric_value, -10);
    CHECK_NUMBER(max_numeric_value, 30);
    CHECK_NUMBER(numeric_value_step, 2);
#undef CHECK_NUMBER
    UI_UNLOAD(library);
    assert(carrot_ui_access_commit(id));
}

static void (*real_destroy)(Window *);
static uint32_t destroyed[3];
static size_t destroy_count;
static void track_destroy(Window *w) {
    assert(destroy_count < 3);
    destroyed[destroy_count++] = sdl.GetWindowID(w);
    real_destroy(w);
}

// Some SDL drivers (notably dummy) lack native parenting. Exercise our
// lifetime bookkeeping even there, with real windows and a fake relation.
static bool fake_parent(Window *child, Window *parent) { return child && parent; }
static bool fake_modal(Window *child, bool enabled) { return child && enabled; }

static void test_modal_lifetime(void) {
    uint32_t first = carrot_ui_open("Parent", 64, 40, 0);
    assert(first);
    Sdl saved = sdl;
    uint32_t child = carrot_ui_open("Child", 30, 20, first);
    if (!child) {
        sdl.SetWindowParent = fake_parent;
        sdl.SetWindowModal = fake_modal;
        child = carrot_ui_open("Child", 30, 20, first);
    }
    assert(child);
    uint32_t leaf = carrot_ui_open("Leaf", 20, 10, child);
    assert(leaf);
    real_destroy = saved.DestroyWindow;
    sdl.DestroyWindow = track_destroy;
    carrot_ui_close(child);
    carrot_ui_close(first);
    double metrics[8];
    assert(!destroy_count && !carrot_ui_metrics(first, metrics));
    assert(!carrot_ui_metrics(child, metrics) && carrot_ui_metrics(leaf, metrics));
    carrot_ui_close(leaf);
    assert(destroy_count == 3 && !hosts);
    assert(destroyed[0] == leaf && destroyed[1] == child && destroyed[2] == first);
    sdl = saved;
}

static void already_destroyed(Window *w) {
    (void)w;
    assert(!"SDL_DestroyWindow called twice");
}

static void test_forced_destruction(void) {
    uint32_t id = carrot_ui_open("Forced close", 64, 40, 0);
    assert(id);
    double fields[8] = {0};
    while (carrot_ui_next(0, fields)) {}
    Sdl saved = sdl;
    sdl.DestroyWindow(lookup(id)->window); // host no longer owns a live SDL handle
    sdl.DestroyWindow = already_destroyed;
    uint32_t event = 0;
    for (int i = 0; i < 32 && event != UI_DESTROYED; ++i)
        event = carrot_ui_next(0, fields);
    assert(event == UI_DESTROYED && fields[0] == id);
    assert(!carrot_ui_title(id, "cannot reopen"));
    assert(!carrot_ui_metrics(id, fields));
    carrot_ui_close(id);
    carrot_ui_close(id);
    assert(!hosts);
    sdl = saved;
}

static uint64_t fake_flags;
static uint64_t test_flags(Window *window) { (void)window; return fake_flags; }
static bool test_size(Window *window, int *w, int *h) {
    (void)window;
    *w = 1600;
    *h = 900;
    return true;
}

static void test_placement(uint32_t id) {
    double m[8];
    Sdl saved = sdl;
    assert(carrot_ui_metrics(id, m) && m[5] == 64 && m[6] == 40);
    sdl.GetWindowFlags = test_flags;
    sdl.GetWindowSize = test_size;
    sdl.GetWindowSizeInPixels = test_size;
    fake_flags = UI_MAXIMIZED;
    assert(carrot_ui_metrics(id, m) && m[0] == 1600 && m[1] == 900);
    assert(m[5] == 64 && m[6] == 40 && m[7] == 1);
    fake_flags = UI_MINIMIZED;
    assert(carrot_ui_metrics(id, m) && m[5] == 64 && m[6] == 40 && m[7] == 1);
    assert(m[0] == 0 && m[1] == 0);
    fake_flags = 0;
    assert(carrot_ui_metrics(id, m) && m[5] == 1600 && m[6] == 900 && m[7] == 0);
    assert(m[0] == 1600 && m[1] == 900);
    sdl = saved;
    assert(carrot_ui_metrics(id, m) && m[5] == 64 && m[6] == 40);
}

static void test_mail_lock(Mutex *mutex) { assert(mutex == queue_lock); }
static bool test_mail_wake(HostEvent *event) { assert(event->window.type == wake_event); return true; }

static void test_dialog_without_sdl(void) {
    unsigned char mutex = 0;
    queue_lock = (Mutex *)&mutex;
    wake_event = 0x8101;
    sdl.LockMutex = test_mail_lock;
    sdl.UnlockMutex = test_mail_lock;
    sdl.PushEvent = test_mail_wake;
    Host first = {.id = 101, .window = (Window *)&first};
    Host second = {.id = 102, .window = (Window *)&second};
    queue_add(&first);
    queue_add(&second);
    test_dialog_multiple(first.id, second.id, true);
    queue_remove(&first);
    queue_remove(&second);
    assert(!hosts && !current_mail);
    puts("multi-file chooser callback and mail routing: ok (no SDL or desktop)");
}

static Tray *appearance_tray;
static uint32_t appearance_stale;
static bool appearance_main_thread = true;
static bool appearance_fail_surface;
static int appearance_icon_calls, appearance_tip_calls, appearance_surfaces_freed, appearance_trays_freed;
static uintptr_t appearance_surface;
static bool appearance_thread(void) { return appearance_main_thread; }
static const char *appearance_error(void) { return "mock tray surface failed"; }
static Window *appearance_window(uint32_t id) {
    Host *h = find_host(id);
    return h && id != appearance_stale ? h->window : NULL;
}
static Surface *appearance_create_surface(int w, int h, uint32_t format, void *data, int stride) {
    const uint8_t *bytes = data;
    assert(w == 1 && h == 1 && format == UI_RGBA32 && stride == 4 && bytes[0] == 0xc1 && bytes[3] == 255);
    return appearance_fail_surface ? NULL : (Surface *)&appearance_surface;
}
static void appearance_set_icon(Tray *tray, Surface *surface) {
    assert(tray == appearance_tray && surface == (Surface *)&appearance_surface);
    ++appearance_icon_calls;
}
static void appearance_set_tooltip(Tray *tray, const char *tip) {
    assert(tray == appearance_tray && !strcmp(tip, "Sync paused"));
    ++appearance_tip_calls;
}
static void appearance_destroy_surface(Surface *surface) {
    assert(surface == (Surface *)&appearance_surface && appearance_icon_calls > appearance_surfaces_freed);
    ++appearance_surfaces_freed;
}
static void appearance_destroy_tray(Tray *tray) {
    assert(tray == appearance_tray);
    ++appearance_trays_freed;
}

static void test_tray_appearance_without_sdl(void) {
    uintptr_t mutex = 0, tray = 0, menu = 0, entry = 0;
    queue_lock = (Mutex *)&mutex;
    wake_event = 0x8101;
    sdl.LockMutex = test_mail_lock;
    sdl.UnlockMutex = test_mail_lock;
    sdl.PushEvent = test_mail_wake;
    sdl.IsMainThread = appearance_thread;
    sdl.GetError = appearance_error;
    sdl.GetWindowFromID = appearance_window;
    sdl.CreateSurfaceFrom = appearance_create_surface;
    sdl.DestroySurface = appearance_destroy_surface;
    sdl.DestroyTray = appearance_destroy_tray;
    const uint8_t rgba[4] = {0xc1, 12, 34, 255};
    Host owner = {.id = 101, .window = (Window *)&owner, .tray = (Tray *)&tray, .tray_menu = (TrayMenu *)&menu};
    Host sibling = {.id = 102, .window = (Window *)&sibling};
    queue_add(&owner);
    queue_add(&sibling);
    appearance_tray = owner.tray;
    MenuItem *item = calloc(1, sizeof(*item));
    assert(item);
    *item = (MenuItem){.token = owner.token, .command = 42, .item_id = 7,
                       .entry = (TrayEntry *)&entry, .checkable = true, .enabled = true};
    owner.tray_actions = item;

    assert(carrot_ui_set_tray_icon(owner.id, rgba, sizeof(rgba), 1, 1) == -1);
    assert(carrot_ui_set_tray_tooltip(owner.id, "Sync paused") == -1);
    sdl.SetTrayIcon = appearance_set_icon;
    sdl.SetTrayTooltip = appearance_set_tooltip;
    assert(!carrot_ui_set_tray_icon(sibling.id, rgba, sizeof(rgba), 1, 1));
    assert(!carrot_ui_set_tray_tooltip(99, "Sync paused"));
    appearance_stale = owner.id;
    assert(!carrot_ui_set_tray_tooltip(owner.id, "Sync paused"));
    appearance_stale = 0;
    appearance_main_thread = false;
    assert(!carrot_ui_set_tray_tooltip(owner.id, "Sync paused"));
    appearance_main_thread = true;
    assert(!carrot_ui_set_tray_icon(owner.id, rgba, sizeof(rgba) - 1, 1, 1));
    appearance_fail_surface = true;
    assert(!carrot_ui_set_tray_icon(owner.id, rgba, sizeof(rgba), 1, 1));
    assert(!strcmp(carrot_ui_error(), "mock tray surface failed"));
    appearance_fail_surface = false;
    assert(!appearance_icon_calls && !appearance_tip_calls && !appearance_surfaces_freed);

    assert(carrot_ui_set_tray_icon(owner.id, rgba, sizeof(rgba), 1, 1) == 1);
    assert(carrot_ui_set_tray_tooltip(owner.id, "Sync paused") == 1);
    assert(appearance_icon_calls == 1 && appearance_tip_calls == 1 && appearance_surfaces_freed == 1);
    assert(!appearance_trays_freed && owner.tray == appearance_tray && owner.tray_menu == (TrayMenu *)&menu);
    assert(owner.tray_actions == item && item->checkable && item->enabled && item->item_id == 7);

    tray_selected(item, item->entry);
    double data[8] = {0};
    const char *text = NULL;
    assert(queue_next(data, &text) == UI_COMMAND && data[0] == owner.id && data[1] == 42);
    assert(!queue_next(data, &text) && !sibling.first);
    carrot_ui_hide_tray(owner.id); // Calls the fake DestroyTray.
    assert(appearance_trays_freed == 1 && !owner.tray && !owner.tray_actions);
    assert(!carrot_ui_set_tray_tooltip(owner.id, "Sync paused") && appearance_tip_calls == 1);
    queue_remove(&owner);
    queue_remove(&sibling);
    assert(!hosts && !current_mail);
    puts("in-place tray appearance and owned command routing: ok (no SDL or desktop)");
}

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "--tray-appearance-only")) {
        test_tray_appearance_without_sdl();
        return 0;
    }
    if (argc == 2 && !strcmp(argv[1], "--dialog-mail-only")) {
        test_dialog_without_sdl();
        return 0;
    }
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
    assert(!carrot_ui_edit(first, 1, NAN, 0, 10, 10));
    assert(!carrot_ui_edit(first, 1, 0, INFINITY, 10, 10));
    assert(!carrot_ui_edit(first, 1, 0, 0, -1, 10));
    assert(!carrot_ui_edit(first, 1, 0, 0, 10, 1e30));
    assert(carrot_ui_edit(first, 1, -3.2, 0.1, 0.2, 5));
    assert(carrot_ui_edit(first, 1, 0, 0, 10, 10));
    assert(carrot_ui_edit(first, 0, 0, 0, 0, 0));
    assert(carrot_ui_restore(second, -20000, 50, 0));
    assert(carrot_ui_restore(second, INT_MAX, INT_MIN, 0));
    test_placement(first);
#ifdef CARROT_CHECK_SDL_ABI
    test_events(first);
    test_drop_events(first, second);
    test_drop_preview(first, second);
#endif
    test_services(first);
    test_dialog_filters(first);
    test_dialog_multiple(first, second, false);
    test_folder_dialog(first);
    test_callbacks(first);
    uint32_t stale = lookup(first)->token;
    carrot_ui_close(first);
    post(stale, UI_COMMAND, 1, 0, "must not reach a different window");
    assert(!lookup(second)->first);
    assert(!carrot_ui_metrics(first, metrics));
    assert(carrot_ui_metrics(second, metrics) && metrics[0] == 42);
    carrot_ui_close(first);
    carrot_ui_close(second);
    assert(!hosts);
    uint32_t next = carrot_ui_open("Reopened", 20, 30, 0);
    assert(next);
    carrot_ui_close(next);
    test_modal_lifetime();
    test_forced_destruction();
    puts("desktop host: ok");
    return 0;
}
