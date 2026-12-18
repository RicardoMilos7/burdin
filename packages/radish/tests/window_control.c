// No SDL binary or display needed. Exercise the exact SDL bridge with a
// deterministic function table; real compositor policy is not modeled.
// cc -std=c11 -O2 -Wall -Wextra -Werror tests/window_control.c -ldl -o controls && ./controls
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "../native/carrot_ui.c"

struct SDL_Window {
    SRect rect;
    int min_w, min_h, max_w, max_h;
    uint64_t flags;
    int raises, icon_size;
    uint8_t icon[16];
    WindowHitTest hit;
    void *hit_data;
    bool closed;
};
struct SDL_Cursor { int kind; };
struct SDL_Surface { int size; const uint8_t *pixels; };

static Window a = {.rect = {-400, 30, 800, 640}}, b = {.rect = {30, 40, 200, 150}};
static Window *mouse;
static Cursor cursor_pool[20], external_cursor;
static Cursor *current = &cursor_pool[0];
static int created, destroyed, quits;
static const char *driver = "x11", *last_sdl_error = "";
static bool main_thread = true, backend_position = true, icon_allowed = true, hit_allowed = true;
static int created_surfaces, destroyed_surfaces, installed_hits, cleared_hits;
static Surface icon_surface;
static HostEvent next_event;

static Window *by_id(uint32_t id) {
    if (id == 1 && !a.closed) return &a;
    if (id == 2 && !b.closed) return &b;
    return NULL;
}
static void close_native(Window *w) { assert(!w->hit); w->closed = true; }
static void quit_video(uint32_t flags) { assert(flags == UI_VIDEO); ++quits; }
static void mock_lock(Mutex *mutex) { (void)mutex; }
static bool poll_event(HostEvent *event) {
    if (!next_event.window.type) return false;
    *event = next_event;
    next_event.window.type = 0;
    return true;
}
static const char *error(void) { return last_sdl_error; }
static const char *video_driver(void) { return driver; }
static bool is_main(void) { return main_thread; }
static bool get_size(Window *w, int *x, int *y) { *x = w->rect.w; *y = w->rect.h; return true; }
static bool get_pixels(Window *w, int *x, int *y) { *x = w->rect.w * 2; *y = w->rect.h * 2; return true; }
static bool get_position(Window *w, int *x, int *y) { *x = w->rect.x; *y = w->rect.y; return backend_position; }
static uint64_t get_flags(Window *w) { return w->flags; }
static float scale(Window *w) { (void)w; return 2.0f; }
static bool position(Window *w, int x, int y) { w->rect.x = x; w->rect.y = y; return true; }
static bool size(Window *w, int x, int y) { w->rect.w = x; w->rect.h = y; return true; }
static bool minimum(Window *w, int x, int y) { w->min_w = x; w->min_h = y; return true; }
static bool maximum(Window *w, int x, int y) { w->max_w = x; w->max_h = y; return true; }
static bool fullscreen(Window *w, bool on) { w->flags = on ? w->flags | UI_FULLSCREEN : w->flags & ~UI_FULLSCREEN; return true; }
static bool maximize(Window *w) { w->flags |= UI_MAXIMIZED; return true; }
static bool minimize(Window *w) { w->flags |= UI_MINIMIZED; return true; }
static bool restore(Window *w) { w->flags &= ~(UI_MAXIMIZED | UI_MINIMIZED); return true; }
static bool raise_window(Window *w) { ++w->raises; return true; }
static bool denied_raise(Window *w) { (void)w; return false; }
static bool topmost(Window *w, bool on) { w->flags = on ? w->flags | UI_ALWAYS_ON_TOP : w->flags & ~UI_ALWAYS_ON_TOP; return true; }
static bool decorated(Window *w, bool on) { w->flags = on ? w->flags & ~UI_BORDERLESS : w->flags | UI_BORDERLESS; return true; }
static Cursor *create_cursor(int kind) { ++created; cursor_pool[kind].kind = kind; return &cursor_pool[kind]; }
static Cursor *normal_cursor(void) { return &cursor_pool[0]; }
static Cursor *get_cursor(void) { return current; }
static bool set_cursor(Cursor *c) { current = c; return true; }
static Window *mouse_focus(void) { return mouse; }
static void destroy_cursor(Cursor *c) { assert(c != current); ++destroyed; }

static Surface *create_surface(int width, int height, uint32_t format, void *pixels, int pitch) {
    assert(width == height && format == UI_RGBA32 && pitch == width * 4);
    ++created_surfaces;
    icon_surface = (Surface){width, pixels};
    return &icon_surface;
}
static void destroy_surface(Surface *surface) {
    assert(surface == &icon_surface);
    ++destroyed_surfaces;
    icon_surface.pixels = NULL;
}
static bool set_icon(Window *w, Surface *surface) {
    assert(surface == &icon_surface);
    if (!icon_allowed) {
        last_sdl_error = "wayland: cannot set icon; required xdg_toplevel_icon_v1 protocol not supported";
        return false;
    }
    assert(surface->size <= 2);
    w->icon_size = surface->size;
    memcpy(w->icon, surface->pixels, (size_t)surface->size * (size_t)surface->size * 4);
    return true;
}
static bool set_hit_test(Window *w, WindowHitTest hit, void *data) {
    // SDL installs its callback pointer before the driver can reject it.
    w->hit = hit;
    w->hit_data = data;
    if (!hit) { ++cleared_hits; return true; }
    ++installed_hits;
    HitPoint probe = {10, 10};
    assert(hit(w, &probe, data) == UI_HIT_NORMAL);
    if (!hit_allowed) last_sdl_error = "That operation is not supported";
    return hit_allowed;
}
static int hit_at(Window *w, int x, int y) {
    const HitPoint at = {x, y};
    return w->hit ? w->hit(w, &at, w->hit_data) : UI_HIT_NORMAL;
}

static void dispatch(uint32_t id, uint32_t type, uint32_t expected) {
    double fields[8] = {0};
    next_event.window.type = type;
    next_event.window.id = id;
    assert(carrot_ui_next(0, fields) == expected);
    assert(fields[0] == id);
}

int main(void) {
    assert(startup_window_flags(true, true) == (UI_HIDPI | UI_HIDDEN | UI_RESIZABLE));
    assert(startup_window_flags(false, true) == (UI_HIDPI | UI_HIDDEN));
    assert(startup_window_flags(true, false) == (UI_HIDPI | UI_HIDDEN | UI_RESIZABLE | UI_BORDERLESS));
    assert(startup_window_flags(false, false) == (UI_HIDPI | UI_HIDDEN | UI_BORDERLESS));
    assert(!carrot_ui_open_styled("Invalid flag", 20, 20, 0, 1, START_RAW, 2));
    sdl = (Sdl){
        .GetError = error, .GetCurrentVideoDriver = video_driver, .IsMainThread = is_main,
        .GetWindowSize = get_size, .GetWindowSizeInPixels = get_pixels, .GetWindowPosition = get_position,
        .GetWindowFlags = get_flags, .GetWindowDisplayScale = scale, .GetWindowFromID = by_id,
        .SetWindowPosition = position, .SetWindowSize = size, .SetWindowMinimumSize = minimum,
        .SetWindowMaximumSize = maximum, .SetWindowFullscreen = fullscreen, .MaximizeWindow = maximize,
        .MinimizeWindow = minimize, .RestoreWindow = restore, .RaiseWindow = raise_window,
        .SetWindowAlwaysOnTop = topmost, .SetWindowBordered = decorated,
        .CreateSurfaceFrom = create_surface, .DestroySurface = destroy_surface, .SetWindowIcon = set_icon,
        .SetWindowHitTest = set_hit_test,
        .CreateSystemCursor = create_cursor, .GetDefaultCursor = normal_cursor, .GetCursor = get_cursor,
        .GetMouseFocus = mouse_focus, .SetCursor = set_cursor, .DestroyCursor = destroy_cursor,
        .DestroyWindow = close_native, .QuitSubSystem = quit_video, .PollEvent = poll_event,
        .LockMutex = mock_lock, .UnlockMutex = mock_lock
    };
    Host *first = calloc(1, sizeof(*first)), *second = calloc(1, sizeof(*second));
    assert(first && second);
    *first = (Host){.id = 1, .window = &a, .placement = a.rect, .next = second};
    *second = (Host){.id = 2, .window = &b, .placement = b.rect};
    hosts = first;
    int geometry[5] = {0};
    double pixels[8] = {0};
    assert(carrot_ui_window_control(1, UI_CONTROL_RESIZE, 640, 480) == 1);
    assert(carrot_ui_window_control(1, UI_CONTROL_MOVE, -900, -20) == 1);
    assert(carrot_ui_window_control(1, UI_CONTROL_MOVE, 0x2fff1234, 0) == 0);
    assert(carrot_ui_window_control(1, UI_CONTROL_RESIZE, 0, 480) == 0);
    assert(carrot_ui_window_control(1, UI_CONTROL_MINIMUM_SIZE, 300, 240) == 1);
    assert(carrot_ui_window_control(1, UI_CONTROL_MAXIMUM_SIZE, 0, 720) == 1);
    assert(carrot_ui_window_control(1, UI_CONTROL_MAXIMUM_SIZE, 0, 32769) == 0);
    assert(a.min_w == 300 && a.min_h == 240 && a.max_w == 0 && a.max_h == 720);
    assert(carrot_ui_window_geometry(1, geometry) == 1);
    assert(geometry[0] == 640 && geometry[1] == 480 && geometry[2] == -900 && geometry[3] == -20);
    assert(geometry[4] == (UI_GEOMETRY_POSITION | UI_GEOMETRY_DECORATED));
    assert(b.rect.w == 200 && b.rect.x == 30);
    assert(carrot_ui_metrics(1, pixels) == 1 && pixels[0] == 1280 && pixels[5] == 640);

    // An embedding need not call metrics between a confirmed resize and
    // entering fullscreen to keep the last normal rectangle.
    assert(carrot_ui_window_control(1, UI_CONTROL_RESIZE, 700, 500) == 1);
    assert(carrot_ui_window_control(1, UI_CONTROL_FULLSCREEN, 1, 0) == 1);
    dispatch(1, UI_ENTER_FULLSCREEN, UI_RESIZED);
    a.rect.w = 1920;
    assert(carrot_ui_window_geometry(1, geometry) == 1 && geometry[0] == 1920);
    assert(geometry[4] & UI_GEOMETRY_FULLSCREEN);
    assert(carrot_ui_metrics(1, pixels) == 1 && pixels[5] == 700);
    assert(carrot_ui_window_control(1, UI_CONTROL_FULLSCREEN, 0, 0) == 1);
    a.rect.w = 700; // model the window manager completing the restore
    dispatch(1, UI_LEAVE_FULLSCREEN, UI_RESIZED);
    assert(carrot_ui_window_control(1, UI_CONTROL_MAXIMIZE, 0, 0) == 1);
    assert(carrot_ui_window_control(1, UI_CONTROL_MINIMIZE, 0, 0) == 1);
    assert(carrot_ui_metrics(1, pixels) == 1 && pixels[0] == 0 && pixels[5] == 700);
    assert(carrot_ui_window_control(1, UI_CONTROL_RESTORE, 0, 0) == 1);
    assert(carrot_ui_window_control(1, UI_CONTROL_TOPMOST, 1, 0) == 1);
    assert(carrot_ui_window_control(1, UI_CONTROL_DECORATIONS, 0, 0) == 1);
    assert(carrot_ui_window_geometry(1, geometry) == 1 && geometry[4] == (UI_GEOMETRY_POSITION | UI_GEOMETRY_TOPMOST));

    driver = "wayland";
    assert(carrot_ui_window_geometry(1, geometry) == 1 && !(geometry[4] & UI_GEOMETRY_POSITION));
    assert(carrot_ui_window_control(1, UI_CONTROL_MOVE, 45, 50) == UI_WINDOW_UNSUPPORTED);
    assert(carrot_ui_window_control(1, UI_CONTROL_TOPMOST, 0, 0) == UI_WINDOW_UNSUPPORTED);
    driver = "x11";
    backend_position = false;
    assert(carrot_ui_window_geometry(1, geometry) == 1 && !(geometry[4] & UI_GEOMETRY_POSITION));
    backend_position = true;
    sdl.SetWindowSize = NULL;
    assert(carrot_ui_window_control(1, UI_CONTROL_RESIZE, 100, 100) == UI_WINDOW_UNSUPPORTED);
    sdl.RaiseWindow = denied_raise;
    last_sdl_error = "That operation is not supported";
    assert(carrot_ui_window_control(1, UI_CONTROL_RAISE, 0, 0) == UI_WINDOW_UNSUPPORTED);
    last_sdl_error = "window manager denied activation";
    assert(carrot_ui_window_control(1, UI_CONTROL_RAISE, 0, 0) == 0);
    assert(!strcmp(carrot_ui_error(), last_sdl_error));
    sdl.RaiseWindow = raise_window;
    main_thread = false;
    assert(carrot_ui_window_control(1, UI_CONTROL_RAISE, 0, 0) == 0 && a.raises == 0);
    main_thread = true;
    assert(carrot_ui_window_control(42, UI_CONTROL_RAISE, 0, 0) == UI_WINDOW_INVALID);
    uint8_t rgba[] = {41, 12, 73, 128};
    assert(carrot_ui_window_icon(1, 0, rgba, sizeof(rgba)) == 0);
    assert(carrot_ui_window_icon(1, 1, rgba, sizeof(rgba) - 1) == 0);
    assert(carrot_ui_window_icon(1, 513, rgba, sizeof(rgba)) == 0);
    assert(carrot_ui_window_icon(1, 1, NULL, sizeof(rgba)) == 0);
    assert(created_surfaces == 0);
    assert(carrot_ui_window_icon(1, 1, rgba, sizeof(rgba)) == 1);
    rgba[0] = 0;
    assert(a.icon_size == 1 && a.icon[0] == 41 && a.icon[3] == 128 && b.icon_size == 0);
    assert(created_surfaces == 1 && destroyed_surfaces == 1 && !icon_surface.pixels);
    icon_allowed = false;
    assert(carrot_ui_window_icon(2, 1, rgba, sizeof(rgba)) == UI_WINDOW_UNSUPPORTED);
    assert(b.icon_size == 0 && created_surfaces == 2 && destroyed_surfaces == 2);
    sdl.SetWindowIcon = NULL;
    assert(carrot_ui_window_icon(2, 1, rgba, sizeof(rgba)) == UI_WINDOW_UNSUPPORTED);
    assert(created_surfaces == 2);

    int zones[] = {
        0, 0, 20, 20, UI_HIT_NORMAL, // Keep a button clickable inside the title bar.
        0, 0, 400, 40, UI_HIT_DRAG,
        0, 40, 4, 500, UI_HIT_RESIZE_LAST,
    };
    assert(carrot_ui_window_hit_regions(1, zones, 17) == 0 && !a.hit);
    assert(carrot_ui_window_hit_regions(1, zones, 3) == 1 && a.hit && installed_hits == 1);
    const WindowHitMap *same_map = first->window_hits;
    assert(carrot_ui_window_hit_regions(1, zones, 3) == 1 && first->window_hits == same_map);
    zones[9] = UI_HIT_NORMAL; // The C callback owns the accepted snapshot.
    assert(hit_at(&a, 19, 19) == UI_HIT_NORMAL && hit_at(&a, 20, 19) == UI_HIT_DRAG);
    assert(hit_at(&a, 2, 39) == UI_HIT_DRAG && hit_at(&a, 2, 40) == UI_HIT_RESIZE_LAST);
    assert(hit_at(&a, 400, 0) == UI_HIT_NORMAL && hit_at(&b, 30, 20) == UI_HIT_NORMAL);
    int bad[] = {INT_MAX, 0, 8, 8, UI_HIT_DRAG};
    assert(carrot_ui_window_hit_regions(1, bad, 1) == 0 && hit_at(&a, 20, 19) == UI_HIT_DRAG);
    driver = "cocoa";
    assert(carrot_ui_window_hit_regions(1, zones, 3) == UI_WINDOW_UNSUPPORTED && hit_at(&a, 20, 19) == UI_HIT_DRAG);
    driver = "wayland";
    assert(carrot_ui_window_hit_regions(1, NULL, 0) == 1 && !a.hit && cleared_hits == 1);
    assert(carrot_ui_window_hit_regions(1, NULL, 0) == 1 && cleared_hits == 1);
    driver = "x11";
    zones[9] = UI_HIT_DRAG;
    assert(carrot_ui_window_hit_regions(1, zones, 3) == 1 && hit_at(&a, 20, 19) == UI_HIT_DRAG && installed_hits == 2);
    hit_allowed = false;
    assert(carrot_ui_window_hit_regions(2, zones, 3) == UI_WINDOW_UNSUPPORTED);
    assert(b.hit && hit_at(&b, 40, 10) == UI_HIT_NORMAL && installed_hits == 3);

    first->children = 1;
    second->parent = first;
    assert(carrot_ui_window_control(1, UI_CONTROL_RAISE, 0, 0) == 0);
    assert(hit_at(&a, 30, 10) == UI_HIT_NORMAL);
    assert(carrot_ui_window_control(1, UI_CONTROL_FULLSCREEN, 1, 0) == 0);
    assert(carrot_ui_window_control(2, UI_CONTROL_MINIMIZE, 0, 0) == 0);
    assert(carrot_ui_window_control(2, UI_CONTROL_RAISE, 0, 0) == 1 && b.raises == 1);

    mouse = &a;
    assert(carrot_ui_window_control(2, UI_CONTROL_CURSOR, 2, 0) == 1 && current == normal_cursor());
    assert(carrot_ui_window_control(1, UI_CONTROL_CURSOR, 1, 0) == 1 && current->kind == 11);
    assert(carrot_ui_window_control(1, UI_CONTROL_CURSOR, 20, 0) == UI_WINDOW_UNSUPPORTED && current->kind == 11);
    dispatch(1, UI_LEAVE, UI_LEAVE); // stale focus event must not reset the current cursor
    assert(current->kind == 11);
    mouse = &b;
    dispatch(2, UI_ENTER, UI_ENTER);
    dispatch(1, UI_LEAVE, UI_LEAVE);
    assert(current->kind == 1 && created == 2);
    assert(carrot_ui_window_control(2, UI_CONTROL_CURSOR, 2, 0) == 1 && created == 2);
    current = &external_cursor;
    mouse = NULL;
    dispatch(2, UI_LEAVE, UI_LEAVE);
    assert(current == &external_cursor);
    mouse = &a;
    dispatch(1, UI_ENTER, UI_ENTER);
    assert(current == &cursor_pool[11]);

    // Retirement of a blocked modal parent immediately invalidates controls,
    // but only the last child's close destroys both native windows.
    carrot_ui_close(1);
    assert(!a.closed && !b.closed && !quits && current == normal_cursor() && !a.hit && cleared_hits == 2);
    assert(carrot_ui_window_geometry(1, geometry) == UI_WINDOW_INVALID);
    carrot_ui_close(2);
    assert(a.closed && b.closed && quits == 1 && destroyed == 2 && !hosts && !b.hit && cleared_hits == 3);
    assert(carrot_ui_window_geometry(2, geometry) == UI_WINDOW_INVALID);
    puts("SDL window-control fixture passed");
    return 0;
}
