// Native transport for the official window package. Unlike project C files,
// this allowlisted source is compiled into and distributed with the compiler.
#if defined(__linux__) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#include "window_host.h"
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if !defined(_WIN32)
#include <stdatomic.h>
#endif
#if defined(__linux__)
#include <sys/syscall.h>
#include <unistd.h>
extern long syscall(long number, ...);
#endif

#ifdef _MSC_VER
#define CW_LOCAL __declspec(thread)
#else
#define CW_LOCAL _Thread_local
#endif
static CW_LOCAL char cw_error[512];
static CW_LOCAL unsigned char cw_thread;
static int cw_fail(const char *message) {
    snprintf(cw_error, sizeof(cw_error), "%s", message && *message ? message : "Native window operation failed");
    return 0;
}
const char *carrot_window_error(void) { return cw_error; }

#if defined(_WIN32)
#include "host_win32.h"
#include "win32_work_area.h"
#elif defined(__APPLE__)
#include "host_cocoa.h"
#include "cocoa_work_area.h"
extern int pthread_main_np(void);
#elif defined(__linux__)
#include <dlfcn.h>
static int cw_linux_dark_mode(void) {
    const char *env = getenv("GTK_THEME");
    if (env && (strstr(env, ":dark") || strstr(env, "-dark") || strstr(env, "Dark"))) return 1;
    static void *gio;
    static int gio_tried;
    if (!gio_tried) { gio_tried = 1; gio = dlopen("libgio-2.0.so.0", RTLD_LAZY | RTLD_LOCAL); }
    if (!gio) return 0;
    void *(*source)(void) = (void *(*)(void))dlsym(gio, "g_settings_schema_source_get_default");
    void *(*lookup)(void *, const char *, int) = (void *(*)(void *, const char *, int))dlsym(gio, "g_settings_schema_source_lookup");
    int (*has)(void *, const char *) = (int (*)(void *, const char *))dlsym(gio, "g_settings_schema_has_key");
    void *(*create)(void *, void *, const char *) = (void *(*)(void *, void *, const char *))dlsym(gio, "g_settings_new_full");
    char *(*get_str)(void *, const char *) = (char *(*)(void *, const char *))dlsym(gio, "g_settings_get_string");
    void (*gfree)(void *) = (void (*)(void *))dlsym(gio, "g_free");
    void (*drop_schema)(void *) = (void (*)(void *))dlsym(gio, "g_settings_schema_unref");
    void (*unref)(void *) = (void (*)(void *))dlsym(gio, "g_object_unref");
    if (!source || !lookup || !has || !create || !get_str || !gfree || !drop_schema || !unref) return 0;
    void *schemas = source();
    if (!schemas) return 0;
    void *def = lookup(schemas, "org.gnome.desktop.interface", 1);
    if (!def) return 0;
    int dark = 0;
    if (has(def, "color-scheme")) {
        void *s = create(def, NULL, NULL);
        if (s) {
            char *v = get_str(s, "color-scheme");
            if (v) { dark = strstr(v, "dark") != NULL; gfree(v); }
            unref(s);
        }
    }
    drop_schema(def);
    return dark;
}
#include "host_x11.h"
#include "host_wayland.h"
#endif
#include "host_headless.h"

// Backends are deliberately opt-in until the parity matrix is complete. Radish's
// existing Radish host and deterministic EventLoop.headless remain unchanged.
static const CwBackend *cw_backend(int kind) {
#if defined(_WIN32)
    if (kind == 1) return cw_win32_backend();
#elif defined(__APPLE__)
    if (kind == 2) return cw_cocoa_backend();
#elif defined(__linux__)
    if (kind == 4) return cw_x11_backend();
    if (kind == 3) return cw_wayland_backend();
#else
    (void)kind;
#endif
    return NULL;
}
int carrot_window_supported(int kind) { return cw_backend(kind) != NULL; }

typedef struct CwWindow {
    struct CwWindow *next;
    uint64_t token, parent;
    void *state;
} CwWindow;
typedef struct CwLoop {
    struct CwLoop *next;
    uint64_t token;
    const void *owner;
    const CwBackend *api;
    void *state;
    CwWindow *windows;
    size_t count;
} CwLoop;
// Different native loops never race through a process-global registry. Tokens
// remain process-unique even if unsafe C callers create loops on several threads.
static CW_LOCAL CwLoop *cw_loops;
static CW_LOCAL size_t cw_loop_count;
#if defined(_WIN32)
static volatile LONG64 cw_next_token = 1;
#else
static _Atomic uint64_t cw_next_token = 1;
#endif

static uint64_t cw_token(void) {
#if defined(_WIN32)
    LONG64 next = InterlockedCompareExchange64(&cw_next_token, 0, 0);
    while (next < INT64_MAX) {
        LONG64 actual = InterlockedCompareExchange64(&cw_next_token, next + 1, next);
        if (actual == next) return (uint64_t)next;
        next = actual;
    }
#else
    uint64_t next = atomic_load_explicit(&cw_next_token, memory_order_relaxed);
    while (next < INT64_MAX) {
        if (atomic_compare_exchange_weak_explicit(&cw_next_token, &next, next + 1,
                memory_order_relaxed, memory_order_relaxed)) return next;
    }
#endif
    cw_fail("Native window token space exhausted");
    return 0;
}
static CwLoop *cw_loop(uint64_t token) {
    for (CwLoop *loop = cw_loops; loop; loop = loop->next) {
        if (loop->token != token) continue;
        if (loop->owner != &cw_thread) { cw_fail("Native event loop used from another thread"); return NULL; }
        return loop;
    }
    cw_fail("Closed or invalid native event loop");
    return NULL;
}
static CwWindow *cw_window(CwLoop *loop, uint64_t token) {
    if (loop) for (CwWindow *window = loop->windows; window; window = window->next)
        if (window->token == token) return window;
    cw_fail("Closed, invalid or foreign native window");
    return NULL;
}
static int cw_extent(int width, int height) {
    return width > 0 && height > 0 && width <= 32768 && height <= 32768;
}
static uint64_t cw_open_with(const CwBackend *api) {
    if (!api) { cw_fail("Native backend not implemented for this platform"); return 0; }
    if (cw_loop_count >= 64) { cw_fail("At most 64 native event loops may be open"); return 0; }
    CwLoop *loop = calloc(1, sizeof(*loop));
    if (!loop) { cw_fail("Cannot allocate native event loop"); return 0; }
    loop->token = cw_token();
    if (!loop->token) { free(loop); return 0; }
    loop->state = api->open();
    if (!loop->state) { free(loop); return 0; }
    loop->owner = &cw_thread;
    loop->api = api;
    loop->next = cw_loops;
    cw_loops = loop;
    ++cw_loop_count;
    return loop->token;
}
uint64_t carrot_window_open(int kind) {
#if defined(__linux__)
    if (syscall(SYS_gettid) != (long)getpid()) {
        cw_fail("Native windows must be opened on the process main thread"); return 0;
    }
#elif defined(__APPLE__)
    if (!pthread_main_np()) { cw_fail("Native windows must be opened on the process main thread"); return 0; }
#endif
    return cw_open_with(cw_backend(kind));
}
uint64_t carrot_window_open_headless(void) {
    return cw_open_with(cw_headless_backend());
}
unsigned carrot_window_capabilities(uint64_t token) {
    CwLoop *loop = cw_loop(token);
    return loop ? loop->api->capabilities : 0;
}
void carrot_window_close(uint64_t token) {
    CwLoop *loop = cw_loop(token);
    if (!loop) return;
    while (loop->windows) {
        // Retire modal descendants before their borrowed native parent.
        CwWindow *window = loop->windows;
        for (CwWindow *candidate = loop->windows; candidate; candidate = candidate->next) {
            int parent = 0;
            for (CwWindow *child = loop->windows; child; child = child->next)
                if (child->parent == candidate->token) { parent = 1; break; }
            if (!parent) { window = candidate; break; }
        }
        CwWindow **window_link = &loop->windows;
        while (*window_link != window) window_link = &(*window_link)->next;
        *window_link = window->next;
        loop->api->destroy(loop->state, window->state);
        free(window);
    }
    loop->api->close(loop->state);
    CwLoop **link = &cw_loops;
    while (*link != loop) link = &(*link)->next;
    *link = loop->next;
    --cw_loop_count;
    free(loop);
}
uint64_t carrot_window_create(uint64_t token, const char *title, const int *values, size_t count) {
    CwLoop *loop = cw_loop(token);
    if (!loop) return 0;
    if (!title || !values || count != 9 || !cw_extent(values[0], values[1]) || (values[8] & ~(63 | CW_INITIAL_FULLSCREEN))) {
        cw_fail("Invalid native window configuration"); return 0;
    }
    if ((values[8] & 16) && !(values[8] & 2)) {
        cw_fail("Initial native maximization requires a resizable window"); return 0;
    }
    if ((values[8] & CW_INITIAL_FULLSCREEN) && (values[8] & 16)) {
        cw_fail("Initial native fullscreen and maximization are mutually exclusive"); return 0;
    }
    if (loop->count >= 1024) { cw_fail("At most 1024 windows may belong to a native event loop"); return 0; }
    int min_w = values[2], min_h = values[3], max_w = values[4], max_h = values[5];
    if (min_w < 0 || min_h < 0 || max_w < 0 || max_h < 0 ||
        min_w > 32768 || min_h > 32768 || max_w > 32768 || max_h > 32768 ||
        (max_w && min_w > max_w) || (max_h && min_h > max_h)) {
        cw_fail("Invalid native window size limits"); return 0;
    }
    CwWindow *window = calloc(1, sizeof(*window));
    if (!window) { cw_fail("Cannot allocate native window"); return 0; }
    window->token = cw_token();
    if (!window->token) { free(window); return 0; }
    CwConfig config = {window->token, title, values[0], values[1], min_w, min_h, max_w, max_h,
                       values[6], values[7], (unsigned)values[8]};
    if (config.width < min_w) config.width = min_w;
    if (config.height < min_h) config.height = min_h;
    if (max_w && config.width > max_w) config.width = max_w;
    if (max_h && config.height > max_h) config.height = max_h;
    window->state = loop->api->create(loop->state, &config);
    if (!window->state) { free(window); return 0; }
    window->next = loop->windows;
    loop->windows = window;
    ++loop->count;
    return window->token;
}
int carrot_window_destroy(uint64_t token, uint64_t id) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    for (CwWindow *child = loop->windows; child; child = child->next)
        if (child->parent == id) return cw_fail("Close modal children before their native parent");
    CwWindow **link = &loop->windows;
    while (*link != window) link = &(*link)->next;
    *link = window->next;
    loop->api->destroy(loop->state, window->state);
    --loop->count;
    free(window);
    return 1;
}
int carrot_window_metrics(uint64_t token, uint64_t id, double *out) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window || !out) return cw_fail("Invalid native window metrics request");
    CwMetrics metrics = {0};
    if (!loop->api->metrics(loop->state, window->state, &metrics)) return 0;
    out[0] = metrics.width; out[1] = metrics.height;
    out[2] = metrics.x; out[3] = metrics.y; out[4] = metrics.scale;
    out[5] = metrics.visible; out[6] = metrics.maximized;
    return 1;
}
int carrot_window_monitor_work_area(uint64_t token, uint64_t id, int32_t *out, size_t count) {
    if (!out || count != CW_WORK_AREA_COORDS) {
        cw_fail("Invalid native monitor work-area output");
        return CW_WORK_AREA_ERROR;
    }
    memset(out, 0, CW_WORK_AREA_COORDS * sizeof(*out));
    CwLoop *loop = cw_loop(token);
    if (!loop) return CW_WORK_AREA_ERROR;
    CwWindow *window = cw_window(loop, id);
    if (!window) return CW_WORK_AREA_ERROR;
#if defined(_WIN32)
    if (loop->api == cw_win32_backend()) {
        int32_t staged[CW_WORK_AREA_COORDS] = {0};
        int result = cw_win32_monitor_work_area(loop->state, window->state, staged);
        if (result == CW_WORK_AREA_FOUND) memcpy(out, staged, sizeof(staged));
        return result;
    }
#endif
    cw_fail("Native monitor work area is only available on Win32");
    return CW_WORK_AREA_UNSUPPORTED;
}

int carrot_window_appkit_screen_work_area(uint64_t token, uint64_t id, double *out, size_t count) {
    if (!out || count != CW_WORK_AREA_COORDS) {
        cw_fail("Invalid AppKit screen work-area output");
        return CW_WORK_AREA_ERROR;
    }
    memset(out, 0, CW_WORK_AREA_COORDS * sizeof(*out));
    CwLoop *loop = cw_loop(token);
    if (!loop) return CW_WORK_AREA_ERROR;
    CwWindow *window = cw_window(loop, id);
    if (!window) return CW_WORK_AREA_ERROR;
#if defined(__APPLE__)
    if (loop->api == cw_cocoa_backend()) {
        double staged[CW_WORK_AREA_COORDS] = {0};
        int result = cw_cocoa_screen_work_area(loop->state, window->state, staged);
        if (result == CW_WORK_AREA_FOUND) memcpy(out, staged, sizeof(staged));
        return result;
    }
#endif
    cw_fail("Native screen work area is only available on AppKit");
    return CW_WORK_AREA_UNSUPPORTED;
}

int carrot_window_handles(uint64_t token, uint64_t id, uint64_t *out) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window || !out) return cw_fail("Invalid native window handle request");
    memset(out, 0, 4 * sizeof(*out));
    return loop->api->native(loop->state, window->state, out);
}
int carrot_window_title(uint64_t token, uint64_t id, const char *title) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window || !title) return cw_fail("Invalid native window title request");
    return loop->api->title(loop->state, window->state, title);
}
int carrot_window_size(uint64_t token, uint64_t id, int width, int height) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window || !cw_extent(width, height)) return cw_fail("Invalid native window dimensions");
    return loop->api->size(loop->state, window->state, width, height);
}
int carrot_window_visible(uint64_t token, uint64_t id, int visible) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    return loop->api->visible(loop->state, window->state, visible != 0);
}
int carrot_window_present(uint64_t token, uint64_t id, int width, int height,
                          const uint8_t *rgba, size_t length) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    if (!cw_extent(width, height) || !rgba ||
        (size_t)width > SIZE_MAX / 4 / (size_t)height || length != (size_t)width * (size_t)height * 4 || length > (size_t)256 * 1024 * 1024)
        return cw_fail("Native RGBA frame dimensions or byte length are invalid");
    return loop->api->present(loop->state, window->state, width, height, rgba, length);
}
int carrot_window_poll(uint64_t token, int64_t *values, double *coords, char *text, size_t capacity) {
    CwLoop *loop = cw_loop(token);
    if (!loop) return -1;
    if (!values || !coords || !text || capacity < 1024) { cw_fail("Invalid native event output buffers"); return -1; }
    // Bound a pump even if a platform continuously produces irrelevant events.
    for (unsigned budget = 0; budget < 512; ++budget) {
        CwEvent event = {0};
        int result = loop->api->poll(loop->state, &event);
        if (result <= 0) return result;
        CwWindow *window = loop->windows;
        while (window && window->token != event.window) window = window->next;
        if (!window) continue; // queued event for an already retired host
        if (event.kind < CW_CLOSE || event.kind > CW_RELATIVE_MOTION || event.length >= sizeof(event.text)) {
            cw_fail("Native backend produced an invalid event"); return -1;
        }
        values[0] = (int64_t)event.window; values[1] = event.kind;
        values[2] = event.a; values[3] = event.b; values[4] = event.modifiers;
        values[5] = event.code; values[6] = event.scan; values[7] = (int64_t)event.length;
        coords[0] = event.x; coords[1] = event.y;
        memcpy(text, event.text, event.length);
        text[event.length] = 0;
        return 1;
    }
    return 0;
}

int carrot_window_clipboard_get(uint64_t token, uint64_t id, char *out, size_t capacity, size_t *written) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window || !out || !written || capacity < 1048577) {
        cw_fail("Invalid clipboard snapshot output"); return -1;
    }
    *written = 0;
    if (!loop->api->clipboard_get) { cw_fail("Native clipboard is not implemented for this backend"); return -1; }
    int result = loop->api->clipboard_get(loop->state, window->state, out, capacity, written);
    if (*written > 1048576 || *written >= capacity) { cw_fail("Native clipboard snapshot exceeds bounds"); return -1; }
    if (result > 0) out[*written] = 0;
    return result;
}
int carrot_window_clipboard_set(uint64_t token, uint64_t id, const char *text, size_t length) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window || !text || length > 1048576 || memchr(text, 0, length)) return cw_fail("Invalid clipboard text");
    if (!loop->api->clipboard_set) return cw_fail("Native clipboard is not implemented for this backend");
    return loop->api->clipboard_set(loop->state, window->state, text, length);
}
int carrot_window_edit(uint64_t token, uint64_t id, int active, double x, double y, double width, double height) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    if (!(x >= -1e7 && x <= 1e7 && y >= -1e7 && y <= 1e7 &&
          width >= 0.0 && width <= 32768.0 && height >= 0.0 && height <= 32768.0))
        return cw_fail("Invalid native IME caret rectangle");
    if (!loop->api->edit) return cw_fail("Native text-input positioning is not implemented for this backend");
    return loop->api->edit(loop->state, window->state, active != 0, x, y, width, height);
}
int carrot_window_dialog(uint64_t token, uint64_t id, uint32_t request, int kind,
                          const char *filters, size_t length, const char *location) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    if (kind < 1 || kind > 4 || !filters || length > 16384 || !location || (kind == 3 && length))
        return cw_fail("Invalid native dialog request");
    if (!loop->api->dialog) return cw_fail("Native dialogs are not implemented for this backend");
    return loop->api->dialog(loop->state, window->state, request, kind, filters, length, location);
}
int carrot_window_metal(uint64_t token, uint64_t id, int acquire, uint64_t *layer) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window || !layer) return cw_fail("Invalid Metal layer request");
    *layer = 0;
    if (!loop->api->metal) return cw_fail("Metal layers are not implemented for this backend");
    return loop->api->metal(loop->state, window->state, acquire != 0, layer);
}

int carrot_window_cursor(uint64_t token, uint64_t id, int icon, int visible, int grab) {
    CwLoop *loop = cw_loop(token); CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    if (icon < 0 || icon > 21 || grab < 0 || grab > 2) return cw_fail("Invalid native cursor request");
    if (!loop->api->cursor) return cw_fail("Native cursor control is not implemented for this backend");
    return loop->api->cursor(loop->state, window->state, icon, visible != 0, grab);
}
int carrot_window_manage(uint64_t token, uint64_t id, int action, int a, int b) {
    CwLoop *loop = cw_loop(token); CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    if (!loop->api->manage) return cw_fail("Native window management is not implemented for this backend");
    if (action < 1 || action > CW_MANAGE_DECORATIONS || (action == 2 && (a < 0 || a > 1)) ||
        ((action == 3 || action == 4 || action == CW_MANAGE_DECORATIONS) && (a < 0 || a > 1)) ||
        ((action == CW_MANAGE_MINIMIZE || action == CW_MANAGE_RESTORE) && (a || b)) ||
        ((action == CW_MANAGE_MIN_SIZE || action == CW_MANAGE_MAX_SIZE) && (a < 0 || a > 32768 || b < 0 || b > 32768)))
        return cw_fail("Invalid native window management request");
    if (action == CW_MANAGE_MINIMIZE) {
        if (window->parent) return cw_fail("Detach the native modal child before minimizing it");
        for (CwWindow *child = loop->windows; child; child = child->next)
            if (child->parent == id) return cw_fail("Detach or close native modal children before minimizing their parent");
    }
    uint64_t parent = 0;
    if (action == 6) {
        parent = (uint32_t)a | ((uint64_t)(uint32_t)b << 32);
        if (parent) {
            CwWindow *ancestor = cw_window(loop, parent);
            if (!ancestor) return 0;
            for (size_t budget = 0; ancestor; ++budget) {
                if (ancestor == window || budget >= loop->count) return cw_fail("Cyclic native modal relationship");
                ancestor = ancestor->parent ? cw_window(loop, ancestor->parent) : NULL;
            }
        }
    }
    int result = loop->api->manage(loop->state, window->state, action, a, b);
    if (result && action == 6) window->parent = parent;
    return result;
}

int carrot_window_gamepad_rumble_supported(uint64_t token, uint64_t id, uint32_t device) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return -1;
    if (!loop->api->gamepad_rumble_supported) return 0;
    return loop->api->gamepad_rumble_supported(loop->state, window->state, device);
}
int carrot_window_gamepad_rumble(uint64_t token, uint64_t id, uint32_t device,
                                uint16_t low, uint16_t high, uint32_t milliseconds) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return -1;
    if (milliseconds > CW_RUMBLE_MAX_MS || ((milliseconds == 0) != (low == 0 && high == 0))) {
        cw_fail("Gamepad rumble needs a nonzero motor and 1..2000 ms, or all zero to stop");
        return -1;
    }
    if (!loop->api->gamepad_rumble) return 0;
    return loop->api->gamepad_rumble(loop->state, window->state, device, low, high, milliseconds);
}

int carrot_window_dark(uint64_t token) {
    CwLoop *loop = cw_loop(token);
    if (!loop) return -1;
    if (!loop->api->dark_mode) return 0;
    return loop->api->dark_mode(loop->state);
}
int carrot_window_geometry(uint64_t token, uint64_t id, int32_t *fields) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window || !fields) return cw_fail("Invalid native geometry output");
    if (loop->api->geometry) return loop->api->geometry(loop->state, window->state, fields);
    CwMetrics m = {0};
    if (!loop->api->metrics(loop->state, window->state, &m)) return 0;
    fields[0] = m.x; fields[1] = m.y; fields[2] = m.width; fields[3] = m.height;
    fields[4] = m.maximized ? CW_GEOM_MAXIMIZED : 0;
    return 1;
}
int carrot_window_set_icon(uint64_t token, uint64_t id, int32_t size, const uint8_t *rgba, size_t length) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    if (size <= 0 || size > 256 || !rgba || length != (size_t)size * (size_t)size * 4u)
        return cw_fail("Invalid native window icon");
    if (!loop->api->set_icon) return -1;
    return loop->api->set_icon(loop->state, window->state, size, rgba, length);
}
int carrot_window_hit_regions(uint64_t token, uint64_t id, const int32_t *regions, size_t count) {
    CwLoop *loop = cw_loop(token);
    CwWindow *window = cw_window(loop, id);
    if (!window) return 0;
    if (count > 256 || (count > 0 && !regions)) return cw_fail("Invalid native hit regions");
    if (!loop->api->set_hit_regions) return -1;
    return loop->api->set_hit_regions(loop->state, window->state, regions, count);
}
int carrot_window_wait(uint64_t token, int timeout_ms) {
    CwLoop *loop = cw_loop(token);
    if (!loop) return -1;
    if (timeout_ms < 0) timeout_ms = 0;
    if (!loop->api->wait) return 0;
    return loop->api->wait(loop->state, timeout_ms);
}

// Explicit process-global startup operation, never called by native open.
// The public Carrot API is unsafe: the caller must run it before other threads
// or locale-sensitive application/library initialization.
int carrot_window_x11_text_locale(void) {
#if defined(__linux__)
    if (syscall(SYS_gettid) != (long)getpid() || cw_loops || cwx_connections)
        return cw_fail("Configure X11 text locale on the main thread before opening windows");
    return cwx_configure_text_locale();
#else
    return cw_fail("X11 text locale setup is only available on Linux");
#endif
}
