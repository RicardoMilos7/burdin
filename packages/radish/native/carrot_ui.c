// ui's optional desktop host. All calls except explicitly marked native
// callbacks run on the process main thread. The event loop is owned by ui.
#include "sdl_abi.h"
#include <limits.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0602
#endif
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#undef CreateWindow
#undef CreateMutex
typedef HMODULE Library;
static Library open_library(const char *name) {
    // Look in the app directory or the system/user-approved DLL directories,
    // never implicitly in the current directory.
    return LoadLibraryExA(name, NULL, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
}
#define UI_SYMBOL(lib, name) GetProcAddress(lib, name)
#define UI_UNLOAD(lib) FreeLibrary(lib)
#define UI_SDL_LIBRARY "SDL3.dll"
#else
#include <dlfcn.h>
typedef void *Library;
static Library open_library(const char *name) { return dlopen(name, RTLD_LOCAL | RTLD_NOW); }
#define UI_SYMBOL(lib, name) dlsym(lib, name)
#define UI_UNLOAD(lib) dlclose(lib)
#ifdef __APPLE__
#define UI_SDL_LIBRARY "libSDL3.dylib"
#else
#define UI_SDL_LIBRARY "libSDL3.so.0"
#endif
#endif

static Sdl sdl;
static char error_buffer[512];
static int fail(const char *error) {
    snprintf(error_buffer, sizeof(error_buffer), "%s", error && *error ? error : "Desktop operation failed");
    return 0;
}
static int sdl_error(void) { return fail(sdl.GetError()); }
const char *carrot_ui_error(void) { return error_buffer; }

// SDL stays loaded, but the video subsystem is reference-counted. Loader
// failure does not poison later attempts to start a desktop session.
static bool load_sdl(void) {
    if (sdl.GetVersion) return true;
    Library lib = open_library(UI_SDL_LIBRARY);
    if (!lib) return fail("Cannot load " UI_SDL_LIBRARY " (install SDL 3.2 or newer)");
    Sdl api = {0};
#define UI_LOAD(result, name, parameters) do { \
    void (*fn)(void) = (void (*)(void))UI_SYMBOL(lib, "SDL_" #name); \
    if (!fn) { UI_UNLOAD(lib); return fail("Missing SDL_" #name); } \
    memcpy(&api.name, &fn, sizeof(fn)); \
} while (0);
    UI_SDL_FUNCTIONS(UI_LOAD)
    UI_SDL_METAL(UI_LOAD)
#undef UI_LOAD
#define UI_LOAD_OPTIONAL(result, name, parameters) do { \
    void (*fn)(void) = (void (*)(void))UI_SYMBOL(lib, "SDL_" #name); \
    if (fn) memcpy(&api.name, &fn, sizeof(fn)); \
} while (0);
    UI_SDL_WINDOW_FUNCTIONS(UI_LOAD_OPTIONAL)
#undef UI_LOAD_OPTIONAL
    void (*open_folder)(void) = (void (*)(void))UI_SYMBOL(lib, "SDL_ShowOpenFolderDialog");
    if (open_folder) memcpy(&api.ShowOpenFolderDialog, &open_folder, sizeof(open_folder));
    int version = api.GetVersion();
    if (version < 3002000 || version >= 4000000) {
        UI_UNLOAD(lib);
        return fail("Unsupported SDL ABI (expected SDL 3.2 or newer, major version 3)");
    }
    api.SetMainReady();
    sdl = api;
    return true;
}

typedef struct Mail Mail;
typedef struct Access Access;
typedef struct MenuItem MenuItem;
typedef struct NativeMenu NativeMenu;
typedef struct DropBatch DropBatch;
typedef struct WindowHitMap WindowHitMap;
typedef enum { DROP_IDLE, DROP_ACTIVE, DROP_REJECTED } DropStage;

typedef struct Host {
    struct Host *next;
    Window *window;
    uint32_t id, token;
    struct Host *parent;
    size_t children;
    bool retired;
    SRect placement;
    bool maximized;
    Mail *first, *last;
    Access *access;
    bool reading;
    void *metal;
    bool editing;
#ifdef _WIN32
    HWND notification;
#endif
    Tray *tray;
    TrayMenu *tray_menu;
    MenuItem *tray_actions;
    NativeMenu *menu, *pending_menu;
    DropBatch *drop;
    DropStage drop_stage;
    bool drop_preview, preview_hidden, preview_minimized;
    Cursor *window_cursor;
    WindowHitMap *window_hits;
    bool hit_test_installed, hit_test_attempted;
} Host;

static Host *hosts;
static Host *find_host(uint32_t id) {
    for (Host *h = hosts; h; h = h->next)
        if (h->id == id) return h;
    return NULL;
}

static Host *lookup(uint32_t id) {
    Host *h = find_host(id);
    if (h && h->window) return h;
    fail("Window closed or unknown");
    return NULL;
}

#include "host_paths.h"
#include "host_queue.h"
#include "host_access.h"
#include "host_native_access.h"
#include "host_system.h"
#include "host_preferences.h"
#include "host_menu.h"
#include "host_drop.h"
#include "host_window_control.h"

static uint64_t startup_window_flags(bool resizable, bool decorated) {
    return UI_HIDPI | UI_HIDDEN | (resizable ? UI_RESIZABLE : 0) | (decorated ? 0 : UI_BORDERLESS);
}

enum { START_RAW = 0, START_LOGICAL = 1, START_PHYSICAL = 2 };

static int startup_axis(int requested, int pixels, int units, float scale, unsigned space) {
    if (pixels <= 0 || units <= 0 || (space == START_LOGICAL && (!isfinite(scale) || scale <= 0))) return 0;
    double drawable = (double)requested * (space == START_LOGICAL ? scale : 1.0);
    double rounded = drawable * units / pixels + 0.5;
    if (!(rounded >= 1 && rounded < 32769)) return 0;
    return (int)rounded;
}

static bool startup_size(Host *host, int *width, int *height, unsigned space) {
    if (space == START_RAW) return true;
    int w, h, vw, vh;
    bool measured = sdl.GetWindowSize(host->window, &w, &h) && sdl.GetWindowSizeInPixels(host->window, &vw, &vh);
    float scale = space == START_LOGICAL ? sdl.GetWindowDisplayScale(host->window) : 1.0f;
    // Some compositors only report pixel geometry after the first configure.
    // Use their nominal client units for logical startup, but do not claim
    // an explicit physical size without a usable conversion.
    if (!measured || vw <= 0 || vh <= 0 || w <= 0 || h <= 0 || !isfinite(scale) || scale <= 0) {
        return space == START_LOGICAL || fail("Physical startup geometry is not available");
    }
    int x = startup_axis(*width, vw, w, scale, space);
    int y = startup_axis(*height, vh, h, scale, space);
    if (!x || !y) return fail("Converted startup dimensions are outside the native window range");
    if ((x != w || y != h) && !sdl.SetWindowSize(host->window, x, y)) return sdl_error();
    *width = x;
    *height = y;
    return true;
}

static uint32_t open_window(const char *title, int width, int height, uint32_t modal_parent, bool resizable, unsigned space, bool decorated) {
    if (width <= 0 || height <= 0 || width > 32768 || height > 32768)
        return fail("Window size must be between 1 and 32768 per axis");
    Host *parent = modal_parent ? lookup(modal_parent) : NULL;
    if (modal_parent && !parent) return 0;
    if (!load_sdl()) return 0;
    if (!sdl.IsMainThread()) return fail("Open desktop windows on the main thread");
    Host *h = calloc(1, sizeof(*h));
    if (!h) return fail("Cannot allocate desktop host");
    if (!hosts && !sdl.InitSubSystem(UI_VIDEO)) {
        free(h);
        return sdl_error();
    }
    if (!hosts && !queue_init()) goto failed;
    h->window = sdl.CreateWindow(title, width, height, startup_window_flags(resizable, decorated));
    if (!h->window || !(h->id = sdl.GetWindowID(h->window))) goto failed;
    if (parent) {
        if (!sdl.SetWindowParent(h->window, parent->window) ||
            !sdl.SetWindowModal(h->window, true)) goto failed;
    }
    if (!startup_size(h, &width, &height, space)) goto cleanup;
    queue_add(h);
    access_open(h);  // Windows subclassing requires an initially hidden HWND.
    if (!sdl.ShowWindow(h->window)) {
        access_close(h);
        queue_remove(h);
        goto failed;
    }
    if (parent) {
        h->parent = parent;
        ++parent->children;
    }
    h->placement = (SRect){0, 0, width, height};
    sdl.GetWindowPosition(h->window, &h->placement.x, &h->placement.y);
    return h->id;
failed:
    sdl_error();
cleanup:
    if (h->window) sdl.DestroyWindow(h->window);
    if (!hosts) sdl.QuitSubSystem(UI_VIDEO);
    free(h);
    return 0;
}

uint32_t carrot_ui_open(const char *title, int width, int height, uint32_t modal_parent) {
    return open_window(title, width, height, modal_parent, true, START_RAW, true);
}

uint32_t carrot_ui_open_fixed(const char *title, int width, int height) {
    return open_window(title, width, height, 0, false, START_RAW, true);
}

uint32_t carrot_ui_open_sized(const char *title, int width, int height, uint32_t parent, int resizable, unsigned space) {
    if (space > START_PHYSICAL) return fail("Invalid startup size mode");
    return open_window(title, width, height, parent, resizable != 0, space, true);
}

uint32_t carrot_ui_open_styled(const char *title, int width, int height, uint32_t parent,
                               int resizable, unsigned space, int decorated) {
    if (space > START_PHYSICAL || (decorated != 0 && decorated != 1)) return fail("Invalid startup window style");
    return open_window(title, width, height, parent, resizable != 0, space, decorated != 0);
}

void carrot_ui_release_metal(uint32_t id) {
#ifdef __APPLE__
    Host *h = find_host(id);
    if (h && h->metal) {
        sdl.Metal_DestroyView(h->metal);
        h->metal = NULL;
    }
#else
    (void)id;
#endif
}

void carrot_ui_close(uint32_t id) {
    Host *h = find_host(id);
    if (!h) return;
    // SDL can destroy a window (and all modal descendants) before we
    // dequeue the notification. Never query an expired window pointer.
    if (!sdl.GetWindowFromID(id)) {
        h->window = NULL;
    }
    window_cursor_leave(h, true);
    window_hit_close(h);
    clear_drop(h);
    carrot_ui_release_metal(id);
    clear_menu(h);
    clear_tray(h);
    clear_notification(h);
    access_close(h);
    queue_remove(h);
    // Destroying an SDL parent destroys its modal children too. A child can
    // still own a live GPU surface, even if a caller has dropped the parent
    // Desktop first. Retire the parent's public ID and callbacks now, but
    // let the last child release its native parent (and ancestors) in order.
    h->retired = true;
    while (h && h->retired && !h->children) {
        Host *parent = h->parent;
        Window *live = sdl.GetWindowFromID(h->id);
        if (live && live == h->window) sdl.DestroyWindow(live);
        free(h);
        if (parent) --parent->children;
        h = parent;
    }
    if (!hosts) {
        window_cursor_reset();
        sdl.QuitSubSystem(UI_VIDEO);
    }
}

// Return Win32, Wayland, Xlib or CAMetalLayer. Unknown drivers (e.g. SDL's
// dummy test driver) have no GPU surface and can still render in software.
int carrot_ui_native(uint32_t id, uint64_t *a, uint64_t *b) {
    Host *h = lookup(id);
    if (!h) return 0;
#ifdef __APPLE__
    if (!h->metal) h->metal = sdl.Metal_CreateView(h->window);
    *a = h->metal ? (uintptr_t)sdl.Metal_GetLayer(h->metal) : 0;
    *b = 0;
    if (*a) return 4;
    carrot_ui_release_metal(id);
#else
    uint32_t p = sdl.GetWindowProperties(h->window);
#define POINTER(name) (uintptr_t)sdl.GetPointerProperty(p, "SDL.window." name, NULL)
#ifdef _WIN32
    *a = POINTER("win32.hwnd");
    *b = POINTER("win32.instance");
    if (*a && *b) return 1;
#else
    *a = POINTER("wayland.display");
    *b = POINTER("wayland.surface");
    if (*a && *b) return 2;
    *a = POINTER("x11.display");
    *b = (uint64_t)sdl.GetNumberProperty(p, "SDL.window.x11.window", 0);
    if (*a && *b) return 3;
#endif
#undef POINTER
#endif
    return fail("The selected video driver has no supported GPU surface");
}

int carrot_ui_metrics(uint32_t id, double *out) {
    Host *h = lookup(id);
    if (!h) return 0;
    Window *w = h->window;
    int pw, ph, ww, wh;
    if (!sdl.GetWindowSizeInPixels(w, &pw, &ph) || !sdl.GetWindowSize(w, &ww, &wh))
        return sdl_error();
    // The framebuffer reflects the live window, but restored placement is
    // the last normal rectangle. Otherwise unmaximizing a restored window
    // incorrectly leaves a border-sized copy of the full desktop.
    uint64_t flags = sdl.GetWindowFlags(w);
    window_remember_placement(h, flags, ww, wh);
    float scale = sdl.GetWindowDisplayScale(w);
    // SDL can keep reporting the previous framebuffer size while minimized.
    // Suspend presentation until a restore/resize refreshes these metrics.
    out[0] = (flags & UI_MINIMIZED) ? 0 : pw;
    out[1] = (flags & UI_MINIMIZED) ? 0 : ph;
    out[2] = scale > 0 ? scale : 1;
    out[3] = h->placement.x;
    out[4] = h->placement.y;
    out[5] = h->placement.w;
    out[6] = h->placement.h;
    out[7] = h->maximized;
    return 1;
}

int carrot_ui_restore(uint32_t id, int x, int y, int maximized) {
    Host *h = lookup(id);
    if (!h) return 0;
    // A monitor saved last session may no longer be present. Keep the
    // compositor's placement in that case, not an unreachable title bar.
    SRect title = {x, y, 32, 24}, bounds;
    bool safe = x >= INT_MIN / 2 && x <= INT_MAX / 2 && y >= INT_MIN / 2 && y <= INT_MAX / 2;
    uint32_t display = safe ? sdl.GetDisplayForRect(&title) : 0;
    if (display && sdl.GetDisplayUsableBounds(display, &bounds) &&
        x >= bounds.x && y >= bounds.y &&
        (int64_t)x + 32 <= (int64_t)bounds.x + bounds.w &&
        (int64_t)y + 24 <= (int64_t)bounds.y + bounds.h &&
        sdl.SetWindowPosition(h->window, x, y)) {
        h->placement.x = x;
        h->placement.y = y;
    }
    if (maximized && !sdl.MaximizeWindow(h->window)) return sdl_error();
    return 1;
}

int carrot_ui_title(uint32_t id, const char *title) {
    Host *h = lookup(id);
    return h && (sdl.SetWindowTitle(h->window, title) || sdl_error());
}

int carrot_ui_edit(uint32_t id, int enabled, double x, double y, double w, double h) {
    Host *host = lookup(id);
    if (!host) return 0;
    Window *window = host->window;
    if (enabled) {
        float density = sdl.GetWindowPixelDensity(window);
        double scale = sdl.GetWindowDisplayScale(window);
        double ratio = density > 0 && scale > 0 ? scale / density : 1;
        x *= ratio; y *= ratio; w *= ratio; h *= ratio;
        // Test the scaled values before converting to int (NaN, infinity
        // and out-of-range values are undefined conversions in C). Leave
        // room to compute the bottom and right edges in backend arithmetic.
        if (!(x >= INT_MIN / 2 && x <= INT_MAX / 2 && y >= INT_MIN / 2 && y <= INT_MAX / 2 &&
              w >= 0 && w <= INT_MAX / 2 && h >= 0 && h <= INT_MAX / 2))
            return fail("Invalid text input rectangle");
        SRect rect = {(int)x, (int)y, w < 1 ? 1 : (int)w, h < 1 ? 1 : (int)h};
        sdl.SetTextInputArea(window, &rect, 0);
    }
    if (host->editing == !!enabled) return 1;
    if (!(enabled ? sdl.StartTextInput(window) : sdl.StopTextInput(window))) return sdl_error();
    host->editing = !!enabled;
    return 1;
}

int carrot_ui_dark(void) { return hosts && sdl.GetSystemTheme() == UI_DARK; }

// Recheck only after an SDL failure, preserving that failure's diagnostic
// when dimensions stay unchanged. -1 explicitly requests fresh metrics.
static int present_failed(Host *host, int width, int height) {
    sdl_error();
    int w, h;
    if (sdl.GetWindowSizeInPixels(host->window, &w, &h) && (w != width || h != height)) return -1;
    return 0;
}

int carrot_ui_try_present(uint32_t id, int width, int height, const uint8_t *rgba, size_t length) {
    Host *h = lookup(id);
    if (!h) return 0;
    if (!rgba || width <= 0 || height <= 0 || width > INT_MAX / 4 ||
        (uint64_t)width * height * 4 != length)
        return fail("Expected one RGBA8 pixel per device pixel");
    int w, y;
    if (!sdl.GetWindowSizeInPixels(h->window, &w, &y)) return sdl_error();
    if (w != width || y != height) return -1;
    Surface *dst = sdl.GetWindowSurface(h->window);
    if (!dst) return present_failed(h, width, height);
    // Wrap, don't copy, the Carrot buffer. SDL performs the one format
    // conversion into the actual platform surface. No pointer is retained.
    Surface *src = sdl.CreateSurfaceFrom(width, height, UI_RGBA32, (void *)rgba, width * 4);
    if (!src) return sdl_error();
    bool ok = sdl.SetSurfaceBlendMode(src, 0) && sdl.BlitSurface(src, NULL, dst, NULL);
    int status = ok ? 1 : present_failed(h, width, height);
    sdl.DestroySurface(src);
    if (!ok) return status;
    return sdl.UpdateWindowSurface(h->window) ? 1 : present_failed(h, width, height);
}

int carrot_ui_present(uint32_t id, int width, int height, const uint8_t *rgba, size_t length) {
    int status = carrot_ui_try_present(id, width, height, rgba, length);
    if (status < 0) return fail("Surface resized before presentation");
    return status;
}

// Return one event and copy numeric fields to the caller's stack. Text is
// borrowed until the next event pump. Unknown events are ignored by Carrot.
static const char *event_string;
const char *carrot_ui_event_text(void) { return event_string ? event_string : ""; }

uint32_t carrot_ui_next(int wait_ms, double *out) {
    HostEvent ev = {0};
    event_string = NULL;
    if (current_drop) clear_drop(current_drop);
    if (!hosts) return 0;
    uint32_t pending = queue_next(out, &event_string);
    if (pending) return pending;
    bool received = wait_ms ? sdl.WaitEventTimeout(&ev, wait_ms) : sdl.PollEvent(&ev);
    if (!received) return 0;
    uint32_t type = ev.window.type;
    if (type == UI_QUIT || type == UI_THEME) return type;
    if (type == wake_event) {
        pending = queue_next(out, &event_string);
        return pending ? pending : 1;
    }
    if (type < UI_SHOWN_EVENT || type > UI_DROP_POSITION) return 1;
    Host *h = lookup(ev.window.id);
    if (!h) return 1;
    out[0] = ev.window.id;
    if (type == UI_DESTROYED) {
        if (sdl.GetWindowFromID(h->id)) return 1; // stale notification
        // Keep the generation and ancillary resources until the presenter
        // releases its GPU surface, but reject all further window operations.
        window_cursor_leave(h, true);
        h->window = NULL;
        window_hit_close(h);
        clear_drop(h);
        return type;
    }
    if (type == UI_SHOWN_EVENT || type == UI_HIDDEN_EVENT) {
        if (!h->drop_preview) return 1;
        h->preview_hidden = type == UI_HIDDEN_EVENT;
        // SDL's SHOWN transition clears both flags. A subsequent RESTORED
        // can be suppressed if SDL has already cleared MINIMIZED.
        if (!h->preview_hidden) h->preview_minimized = false;
        return h->preview_hidden ? type : 1;
    }
    if (h->drop_preview) {
        if (type == UI_MINIMIZE) h->preview_minimized = true;
        if (type == UI_RESTORED || type == UI_MAXIMIZE) h->preview_minimized = false;
    }
    if (type == UI_DROP_POSITION) return drop_preview_position(h, &ev, out);
    if (type == UI_DROP_BEGIN || type == UI_DROP_FILE || type == UI_DROP_COMPLETE) {
        uint32_t framed = file_drop_event(h, &ev, out);
        if (framed != UI_DROP_FILE) {
            // Opted-in consumers get an empty end/reset without affecting
            // the completed batch delivered in the same pump call.
            if (framed == 1 && h->drop_preview && type != UI_DROP_FILE &&
                sdl.GetWindowFromID(h->id) == h->window) return type;
            return framed;
        }
    }
    if (type == UI_ENTER) window_cursor_enter(h);
    if (type == UI_LEAVE) window_cursor_leave(h, false);
    // Both mode transitions invalidate drawable metrics even when the new
    // fullscreen window has the same size as its previous rectangle.
    if (type == UI_ENTER_FULLSCREEN || type == UI_LEAVE_FULLSCREEN) type = UI_RESIZED;
    if (type == UI_FOCUS || type == UI_BLUR || type == UI_MOVED ||
        (type >= UI_RESIZED && type <= UI_RESTORED) || type == UI_SCALE) access_window(h);
    double density = 1;
    if ((type >= UI_MOVE && type <= UI_SCROLL) || type == UI_DROP_FILE || type == UI_DROP_TEXT) {
        density = sdl.GetWindowPixelDensity(h->window);
        if (!(density > 0)) density = 1;
        double scale = sdl.GetWindowDisplayScale(h->window);
        out[5] = scale > 0 ? scale : 1;
    }
    if (type == UI_FOCUS) focus_menu(h);
    if (type == UI_KEYDOWN && menu_key(h, &ev, out)) return UI_COMMAND;
    switch (type) {
    case UI_KEYDOWN: case UI_KEYUP:
        out[1] = ev.key.scan;
        out[2] = ev.key.mod;
        out[3] = ev.key.repeat;
        out[4] = ev.key.key;
        break;
    case UI_PREEDIT:
        out[1] = ev.edit.start;
        out[2] = ev.edit.length;
        // fall through
    case UI_TEXT:
        event_string = ev.edit.text;
        break;
    case UI_MOVE:
        out[1] = ev.motion.x * density;
        out[2] = ev.motion.y * density;
        break;
    case UI_DOWN: case UI_UP:
        out[1] = ev.button.x * density;
        out[2] = ev.button.y * density;
        out[3] = ev.button.button;
        break;
    case UI_SCROLL: {
        double sign = ev.wheel.direction ? -1 : 1;
        out[1] = ev.wheel.mouse_x * density;
        out[2] = ev.wheel.mouse_y * density;
        out[3] = ev.wheel.x * sign;
        out[4] = ev.wheel.y * sign;
        break;
    }
    case UI_DROP_FILE: case UI_DROP_TEXT:
        event_string = ev.drop.data;
        out[1] = ev.drop.x * density;
        out[2] = ev.drop.y * density;
        break;
    }
    return type;
}
