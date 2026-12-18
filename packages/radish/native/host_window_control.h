// Optional window-management service. The owning SDL host remains unchanged;
// all operations are on main-thread live window IDs, never raw handles.
#ifndef CARROT_UI_HOST_WINDOW_CONTROL_H
#define CARROT_UI_HOST_WINDOW_CONTROL_H

enum {
    UI_CONTROL_RESIZE = 1, UI_CONTROL_MOVE, UI_CONTROL_MINIMUM_SIZE, UI_CONTROL_MAXIMUM_SIZE,
    UI_CONTROL_FULLSCREEN, UI_CONTROL_MAXIMIZE, UI_CONTROL_MINIMIZE, UI_CONTROL_RESTORE,
    UI_CONTROL_RAISE, UI_CONTROL_TOPMOST, UI_CONTROL_CURSOR, UI_CONTROL_DECORATIONS
};
enum { UI_WINDOW_UNSUPPORTED = -1, UI_WINDOW_INVALID = -2 };
enum {
    UI_GEOMETRY_POSITION = 1, UI_GEOMETRY_MINIMIZED = 2, UI_GEOMETRY_MAXIMIZED = 4,
    UI_GEOMETRY_FULLSCREEN = 8, UI_GEOMETRY_TOPMOST = 16, UI_GEOMETRY_DECORATED = 32
};

static int window_unsupported(const char *message) {
    fail(message);
    return UI_WINDOW_UNSUPPORTED;
}

static int window_control_result(bool accepted) {
    if (accepted) return 1;
    const char *error = sdl.GetError();
    // SDL_Unsupported uses this literal, including for optional driver hooks.
    if (error && !strcmp(error, "That operation is not supported")) return window_unsupported(error);
    return fail(error);
}

static int window_control_host(uint32_t id, Host **out) {
    // Avoid consulting the host list on a non-owner thread.
    if (sdl.IsMainThread && !sdl.IsMainThread()) return fail("Control desktop windows on the main thread");
    Host *h = find_host(id);
    if (!h || h->retired || !h->window || sdl.GetWindowFromID(id) != h->window) {
        fail("Window closed or unknown");
        return UI_WINDOW_INVALID;
    }
    *out = h;
    return 1;
}

static const char *window_driver(void) {
    return sdl.GetCurrentVideoDriver ? sdl.GetCurrentVideoDriver() : NULL;
}

static bool window_global_position(void) {
    const char *driver = window_driver();
    // Wayland intentionally does not expose global window coordinates. SDL
    // can still report a zero/default rectangle; never represent it as real.
    return driver && (!strcmp(driver, "x11") || !strcmp(driver, "windows") || !strcmp(driver, "cocoa"));
}

static Cursor *system_cursors[20]; // SDL 3.2 SDL_SystemCursor entries 0..19
static Host *window_cursor_owner;
static Cursor *window_cursor_active;

static void window_cursor_leave(Host *h, bool closing) {
    if (window_cursor_owner != h) return;
    if (!closing && sdl.GetMouseFocus() == h->window) return; // stale delayed leave
    // Don't override changes made by another SDL client after our last set.
    if (sdl.GetCursor() == window_cursor_active) {
        Cursor *normal = sdl.GetDefaultCursor();
        if (normal && normal != window_cursor_active) sdl.SetCursor(normal);
    }
    window_cursor_owner = NULL;
    window_cursor_active = NULL;
}

static int window_cursor_apply(Host *h, Cursor *cursor) {
    if (sdl.GetMouseFocus() != h->window) return 1;
    if (sdl.GetCursor() != cursor && !sdl.SetCursor(cursor)) return window_control_result(false);
    window_cursor_owner = h;
    window_cursor_active = cursor;
    return 1;
}

static void window_cursor_enter(Host *h) {
    if (!sdl.GetMouseFocus || sdl.GetMouseFocus() != h->window) return;
    if (h->window_cursor) {
        (void)window_cursor_apply(h, h->window_cursor);
    } else if (window_cursor_owner && window_cursor_owner != h) {
        window_cursor_leave(window_cursor_owner, false);
    }
}

static void window_cursor_reset(void) {
    window_cursor_owner = NULL;
    window_cursor_active = NULL;
    for (size_t i = 0; i < sizeof(system_cursors) / sizeof(*system_cursors); ++i) {
        if (system_cursors[i]) sdl.DestroyCursor(system_cursors[i]);
        system_cursors[i] = NULL;
    }
}

static int window_set_cursor(Host *h, int icon) {
    // Radish/window CursorIcon order is not the SDL enum. SDL 3.2 has
    // no hand-grab or zoom cursor; don't imply an approximate shape exists.
    static const int mapped[] = {0, 11, 1, 3, 9, 10, 2, 4, -1, -1, 13, 17, 15, 19, 14, 12, 16, 18, 8, 7, -1, -1};
    if (icon < 0 || (size_t)icon >= sizeof(mapped) / sizeof(*mapped)) return fail("Invalid window cursor");
    int kind = mapped[icon];
    if (kind < 0 || !sdl.CreateSystemCursor || !sdl.GetDefaultCursor || !sdl.GetCursor ||
        !sdl.GetMouseFocus || !sdl.SetCursor || !sdl.DestroyCursor)
        return window_unsupported("This SDL host does not provide the requested cursor shape");
    Cursor *cursor;
    if (kind == 0) {
        cursor = sdl.GetDefaultCursor();
    } else {
        if (!system_cursors[kind]) system_cursors[kind] = sdl.CreateSystemCursor(kind);
        cursor = system_cursors[kind];
    }
    if (!cursor) return window_control_result(false);
    int result = window_cursor_apply(h, cursor);
    if (result == 1) h->window_cursor = cursor;
    return result;
}

static bool valid_window_axis(int value, bool limit) {
    return value >= (limit ? 0 : 1) && value <= 32768;
}

static bool absolute_window_axis(int value) {
    // SDL reserves two otherwise valid i32 ranges for automatic placement.
    uint32_t high = (uint32_t)value & UINT32_C(0xffff0000);
    return high != UINT32_C(0x1fff0000) && high != UINT32_C(0x2fff0000) &&
        value >= INT_MIN / 2 && value <= INT_MAX / 2;
}

// Save the last non-maximized rectangle before either the event pump or a
// direct embedding transitions away from it. Pending compositor transitions
// remain observations, not synthetic state.
static void window_remember_placement(Host *h, uint64_t flags, int width, int height) {
    if (flags & (UI_MINIMIZED | UI_FULLSCREEN)) return;
    h->maximized = !!(flags & UI_MAXIMIZED);
    if (!h->maximized && width > 0 && height > 0) {
        sdl.GetWindowPosition(h->window, &h->placement.x, &h->placement.y);
        h->placement.w = width;
        h->placement.h = height;
    }
}

static void window_before_mode_change(Host *h) {
    uint64_t flags = sdl.GetWindowFlags(h->window);
    int width = 0, height = 0;
    if (!(flags & (UI_MINIMIZED | UI_FULLSCREEN | UI_MAXIMIZED)) &&
        !sdl.GetWindowSize(h->window, &width, &height)) return;
    window_remember_placement(h, flags, width, height);
}

int carrot_ui_window_control(uint32_t id, int action, int a, int b) {
    Host *h;
    int result = window_control_host(id, &h);
    if (result != 1) return result;
    Window *w = h->window;
    switch (action) {
    case UI_CONTROL_RESIZE:
        if (!valid_window_axis(a, false) || !valid_window_axis(b, false))
            return fail("Window size must be between 1 and 32768 per axis");
        if (!sdl.SetWindowSize) break;
        return window_control_result(sdl.SetWindowSize(w, a, b));
    case UI_CONTROL_MOVE:
        if (!absolute_window_axis(a) || !absolute_window_axis(b)) return fail("Invalid absolute window position");
        if (!window_global_position()) return window_unsupported("This SDL host has no global window position");
        return window_control_result(sdl.SetWindowPosition(w, a, b));
    case UI_CONTROL_MINIMUM_SIZE:
    case UI_CONTROL_MAXIMUM_SIZE: {
        if (!valid_window_axis(a, true) || !valid_window_axis(b, true))
            return fail("Window limits must be between 0 and 32768 per axis");
        bool (*set)(Window *, int, int) = action == UI_CONTROL_MINIMUM_SIZE
            ? sdl.SetWindowMinimumSize : sdl.SetWindowMaximumSize;
        if (!set) break;
        return window_control_result(set(w, a, b));
    }
    case UI_CONTROL_FULLSCREEN:
        if (a && (h->children || h->parent)) return fail("Fullscreen is unavailable while in a modal relationship");
        if (!sdl.SetWindowFullscreen) break;
        if (a) window_before_mode_change(h);
        return window_control_result(sdl.SetWindowFullscreen(w, a != 0));
    case UI_CONTROL_MAXIMIZE:
        window_before_mode_change(h);
        return window_control_result(sdl.MaximizeWindow(w));
    case UI_CONTROL_MINIMIZE:
        if (h->children || h->parent) return fail("Cannot minimize a modal window or its blocked parent");
        if (!sdl.MinimizeWindow) break;
        window_before_mode_change(h);
        return window_control_result(sdl.MinimizeWindow(w));
    case UI_CONTROL_RESTORE:
        if (!sdl.RestoreWindow) break;
        return window_control_result(sdl.RestoreWindow(w));
    case UI_CONTROL_RAISE:
        if (h->children) return fail("Raise the active modal child instead of its blocked parent");
        if (!sdl.RaiseWindow) break;
        return window_control_result(sdl.RaiseWindow(w));
    case UI_CONTROL_TOPMOST:
        if (!window_global_position()) return window_unsupported("This SDL host has no always-on-top window role");
        if (!sdl.SetWindowAlwaysOnTop) break;
        return window_control_result(sdl.SetWindowAlwaysOnTop(w, a != 0));
    case UI_CONTROL_CURSOR:
        return window_set_cursor(h, a);
    case UI_CONTROL_DECORATIONS:
        if (!sdl.SetWindowBordered) break;
        return window_control_result(sdl.SetWindowBordered(w, a != 0));
    default:
        return fail("Invalid window operation");
    }
    return window_unsupported("This SDL host does not provide the requested window operation");
}

// Layout: width, height, x, y, geometry flags. Unlike metrics, these are
// current SDL window units and flags; no remembered normal placement is used.
int carrot_ui_window_geometry(uint32_t id, int *out) {
    Host *h;
    int result = window_control_host(id, &h);
    if (result != 1) return result;
    int width = 0, height = 0, x = 0, y = 0, flags = 0;
    if (!sdl.GetWindowSize(h->window, &width, &height)) return window_control_result(false);
    if (window_global_position() && sdl.GetWindowPosition(h->window, &x, &y)) flags |= UI_GEOMETRY_POSITION;
    uint64_t window = sdl.GetWindowFlags(h->window);
    if (window & UI_MINIMIZED) flags |= UI_GEOMETRY_MINIMIZED;
    if (window & UI_MAXIMIZED) flags |= UI_GEOMETRY_MAXIMIZED;
    if (window & UI_FULLSCREEN) flags |= UI_GEOMETRY_FULLSCREEN;
    if (window & UI_ALWAYS_ON_TOP) flags |= UI_GEOMETRY_TOPMOST;
    if (!(window & UI_BORDERLESS)) flags |= UI_GEOMETRY_DECORATED;
    out[0] = width;
    out[1] = height;
    out[2] = x;
    out[3] = y;
    out[4] = flags;
    return 1;
}
// SDL keeps a converted copy from SetWindowIcon; the source surface is a
// temporary view over app pixels and does not outlive this call. Requiring a
// square image gives Wayland and the other hosts one portable contract.
int carrot_ui_window_icon(uint32_t id, int size, const uint8_t *rgba, size_t length) {
    Host *h;
    int result = window_control_host(id, &h);
    if (result != 1) return result;
    if (size < 1 || size > 512 || !rgba || length != (size_t)size * (size_t)size * 4)
        return fail("A window icon must be square RGBA8, 1 to 512 pixels per side");
    if (!sdl.SetWindowIcon) return window_unsupported("This SDL host does not provide window icons");
    Surface *surface = sdl.CreateSurfaceFrom(size, size, UI_RGBA32, (void *)rgba, size * 4);
    if (!surface) return window_control_result(false);
    if (sdl.SetWindowIcon(h->window, surface)) {
        result = 1;
    } else {
        const char *error = sdl.GetError();
        if (error && !strcmp(error, "wayland: cannot set icon; required xdg_toplevel_icon_v1 protocol not supported"))
            result = window_unsupported("The Wayland compositor does not provide toplevel icons");
        else
            result = window_control_result(false);
    }
    sdl.DestroySurface(surface);
    return result;
}

enum { UI_WINDOW_HIT_LIMIT = 16, UI_HIT_NORMAL = 0, UI_HIT_DRAG = 1, UI_HIT_RESIZE_LAST = 9 };
typedef struct { SRect area; int result; } WindowHitZone;
struct WindowHitMap {
    size_t count;
    WindowHitZone zones[];
};

// A platform hit test may run during event dispatch or an SDL call. It reads
// only this host's C-owned immutable snapshot, without issuing SDL calls or
// retaining a pointer into an application frame/layout.
static int window_hit_test(Window *w, const HitPoint *point, void *data) {
    const Host *h = data;
    if (h->window != w || h->retired || h->children || !point || !h->window_hits) return UI_HIT_NORMAL;
    const WindowHitMap *map = h->window_hits;
    for (size_t i = 0; i < map->count; ++i) {
        const WindowHitZone *z = &map->zones[i];
        if (point->x >= z->area.x && point->x < z->area.x + z->area.w &&
            point->y >= z->area.y && point->y < z->area.y + z->area.h) return z->result;
    }
    return UI_HIT_NORMAL;
}

static void window_hit_clear(Host *h) {
    WindowHitMap *previous = h->window_hits;
    h->window_hits = NULL;
    free(previous);
}

static int window_hit_detach(Host *h) {
    window_hit_clear(h);
    h->hit_test_installed = false;
    if (!h->hit_test_attempted) return 1;
    if (h->window && sdl.GetWindowFromID(h->id) == h->window) {
        // SDL can record userdata before the driver reports failure. Detach
        // while Host is alive. An empty map alone is insufficient on Wayland:
        // SDL 3.2 caches the previous result until pointer motion.
        int result = window_control_result(sdl.SetWindowHitTest(h->window, NULL, NULL));
        if (result != 1) return result;
    }
    h->hit_test_attempted = false;
    return 1;
}

static void window_hit_close(Host *h) {
    (void)window_hit_detach(h);
}

// Regions are packed `[x, y, width, height, result]` in window units. The
// first match wins, including client zones that keep interactive controls
// out of a larger draggable region. An empty list clears without allocation.
int carrot_ui_window_hit_regions(uint32_t id, const int *fields, size_t count) {
    Host *h;
    int result = window_control_host(id, &h);
    if (result != 1) return result;
    if (count > UI_WINDOW_HIT_LIMIT || (count && !fields)) return fail("Window hit tests accept at most 16 regions");
    if (!count) return window_hit_detach(h);
    if (!sdl.SetWindowHitTest) return window_unsupported("This SDL host does not provide native window hit testing");
    WindowHitZone zones[UI_WINDOW_HIT_LIMIT];
    const char *driver = window_driver();
    bool cocoa = driver && !strcmp(driver, "cocoa");
    bool unchanged = h->window_hits && h->window_hits->count == count;
    for (size_t i = 0; i < count; ++i) {
        const int *r = fields + i * 5;
        if (r[0] < 0 || r[1] < 0 || !valid_window_axis(r[2], false) || !valid_window_axis(r[3], false) ||
            r[0] > 32768 - r[2] || r[1] > 32768 - r[3] || r[4] < UI_HIT_NORMAL || r[4] > UI_HIT_RESIZE_LAST)
            return fail("Invalid window hit region rectangle or role");
        if (cocoa && r[4] > UI_HIT_DRAG)
            return window_unsupported("The SDL Cocoa host does not provide custom native resize regions");
        zones[i] = (WindowHitZone){{r[0], r[1], r[2], r[3]}, r[4]};
        if (unchanged) {
            const WindowHitZone *z = &h->window_hits->zones[i];
            unchanged = z->area.x == r[0] && z->area.y == r[1] && z->area.w == r[2] &&
                z->area.h == r[3] && z->result == r[4];
        }
    }
    if (unchanged) return 1;
    WindowHitMap *map = malloc(sizeof(*map) + count * sizeof(*zones));
    if (!map) return fail("Cannot allocate native window hit regions");
    map->count = count;
    memcpy(map->zones, zones, count * sizeof(*zones));
    if (!h->hit_test_installed) {
        // Install once until explicitly cleared; updates swap only the map. A
        // driver may observe the callback during installation, so publish
        // nothing until native installation succeeds.
        h->hit_test_attempted = true;
        result = window_control_result(sdl.SetWindowHitTest(h->window, window_hit_test, h));
        if (result != 1) {
            free(map);
            return result;
        }
        h->hit_test_installed = true;
    }
    WindowHitMap *previous = h->window_hits;
    h->window_hits = map;
    free(previous);
    return 1;
}
#endif
