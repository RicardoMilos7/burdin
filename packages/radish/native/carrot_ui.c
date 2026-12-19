// Native desktop host for Radish, backed directly by packages/window.
// All windowing, input, clipboard, IME, GPU handles, software presentation, and
// file dialogs route through carrot_window_*. OS-native accessibility (AccessKit),
// system preferences, notifications, and native menu bars live alongside here.
#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#include <limits.h>
#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "accesskit.h"

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
typedef HMODULE Library;
#define UI_SYMBOL(lib, name) ((void *)GetProcAddress((lib), (name)))
#define UI_UNLOAD(lib) FreeLibrary(lib)
static Library open_library(const char *name) { return LoadLibraryA(name); }
#else
#include <dlfcn.h>
#include <unistd.h>
typedef void *Library;
#define UI_SYMBOL(lib, name) dlsym((lib), (name))
#define UI_UNLOAD(lib) dlclose(lib)
static Library open_library(const char *name) { return dlopen(name, RTLD_NOW | RTLD_LOCAL); }
#endif

// Forward declarations for packages/window/native/carrot_window.c (linked into the binary).
extern const char *carrot_window_error(void);
extern int carrot_window_supported(int backend);
extern uint64_t carrot_window_open(int backend);
extern uint64_t carrot_window_open_headless(void);
extern void carrot_window_close(uint64_t token);
extern unsigned carrot_window_capabilities(uint64_t token);
extern uint64_t carrot_window_create(uint64_t token, const char *title, const int32_t *values, size_t count);
extern int carrot_window_destroy(uint64_t token, uint64_t window);
extern int carrot_window_metrics(uint64_t token, uint64_t window, double *values);
extern int carrot_window_handles(uint64_t token, uint64_t window, uint64_t *values);
extern int carrot_window_title(uint64_t token, uint64_t window, const char *title);
extern int carrot_window_size(uint64_t token, uint64_t window, int32_t width, int32_t height);
extern int carrot_window_visible(uint64_t token, uint64_t window, int32_t visible);
extern int carrot_window_present(uint64_t token, uint64_t window, int32_t width, int32_t height,
                                 const uint8_t *bytes, size_t length);
extern int carrot_window_clipboard_get(uint64_t token, uint64_t window, char *out, size_t capacity, size_t *written);
extern int carrot_window_clipboard_set(uint64_t token, uint64_t window, const char *text, size_t length);
extern int carrot_window_edit(uint64_t token, uint64_t window, int32_t active, double x, double y, double w, double h);
extern int carrot_window_dialog(uint64_t token, uint64_t window, uint32_t request, int32_t kind,
                                const char *filters, size_t length, const char *location);
extern int carrot_window_cursor(uint64_t token, uint64_t window, int32_t icon, int32_t visible, int32_t grab);
extern int carrot_window_manage(uint64_t token, uint64_t window, int32_t action, int32_t a, int32_t b);
extern int carrot_window_metal(uint64_t token, uint64_t window, int32_t acquire, uint64_t *layer);
extern int carrot_window_poll(uint64_t token, int64_t *values, double *coords, char *text, size_t capacity);
extern int carrot_window_dark(uint64_t token);
extern int carrot_window_geometry(uint64_t token, uint64_t window, int32_t *fields);
extern int carrot_window_set_icon(uint64_t token, uint64_t window, int32_t size, const uint8_t *rgba, size_t length);
extern int carrot_window_hit_regions(uint64_t token, uint64_t window, const int32_t *regions, size_t count);
extern int carrot_window_wait(uint64_t token, int32_t timeout_ms);
extern uint8_t *carrot_window_image_get(uint64_t token, uint64_t window, int32_t *info, size_t *length);
extern int carrot_window_image_set(uint64_t token, uint64_t window, int32_t width, int32_t height, const uint8_t *rgba,
                                   size_t rgba_length, const uint8_t *png, size_t png_length);
extern int carrot_window_message(uint64_t token, uint64_t window, int32_t style, const char *title, const char *text);
extern int carrot_window_tray_show(uint64_t token, uint64_t window, const char *tooltip, int32_t width, int32_t height,
                                   const uint8_t *rgba, size_t length);
extern int carrot_window_tray_icon(uint64_t token, uint64_t window, int32_t width, int32_t height, const uint8_t *rgba, size_t length);
extern int carrot_window_tray_tooltip(uint64_t token, uint64_t window, const char *tooltip);
extern int carrot_window_tray_add(uint64_t token, uint64_t window, uint32_t item, const char *label, uint32_t command,
                                  int32_t enabled, int32_t checked);
extern int carrot_window_tray_update(uint64_t token, uint64_t window, uint32_t item, const char *label, int32_t enabled, int32_t checked);
extern int carrot_window_tray_remove(uint64_t token, uint64_t window, uint32_t item);
extern int carrot_window_tray_hide(uint64_t token, uint64_t window);
extern int carrot_window_headless_theme(uint64_t token, int32_t dark);
extern int carrot_window_headless_drag(uint64_t token, uint64_t window, int32_t action, double x, double y,
                                       const char *paths, size_t length);
extern int carrot_window_headless_tray(uint64_t token, uint64_t window, uint32_t command);
extern int carrot_window_headless_message(uint64_t token, const char **title, const char **text);
extern int carrot_window_headless_role(uint64_t token, uint64_t window, double x, double y);

enum { UI_WINDOW_UNSUPPORTED = -1, UI_WINDOW_INVALID = -2 };
enum { UI_THEME = 0x108, UI_DESTROYED = 0x219, UI_DRAG_END = 0x1002, UI_DRAG_OVER = 0x1004 };
enum { UI_KEY_DOWN_NATIVE = 0x20007, UI_KEY_UP_NATIVE = 0x20008 };

typedef struct Host Host;
typedef struct Mail Mail;
typedef struct Access Access;
typedef struct NativeMenu NativeMenu;
typedef struct Notification Notification;
typedef struct DropBatch DropBatch;

struct Host {
    Host *next;
    uint32_t id, token, parent_id, children;
    uint64_t cw_id;
    char title[512];
    int width, height, x, y;
    double scale, mouse_x, mouse_y;
    int focused, maximized, minimized, fullscreen, decorated, resizable, metal_leased, retired;
    void *hwnd, *cocoa_window, *x11_display;
    void *window; // non-null sentinel while live for legacy header checks
    Access *access;
    bool reading;
    NativeMenu *menu, *pending_menu;
    Notification *notification;
    Mail *first, *last;
};

static char last_error_buf[512];
static const char *event_text_ptr = "";
static char event_text_buf[65536];
static Host *hosts;
static uint32_t next_host_id = 1;
static uint64_t cw_loop_token;
static int cw_backend_kind = -1; // 0=Headless, 1=Win32, 2=Cocoa, 3=Wayland, 4=X11

static int fail(const char *message) {
    snprintf(last_error_buf, sizeof(last_error_buf), "%s",
             message && *message ? message : "Native desktop operation failed");
    return 0;
}
static int cw_propagate_error(void) {
    const char *e = carrot_window_error();
    return fail(e && *e ? e : "Native window backend error");
}
const char *carrot_ui_error(void) { return last_error_buf; }

static Host *find_host(uint32_t id) {
    for (Host *h = hosts; h; h = h->next) if (h->id == id) return h;
    return NULL;
}
static Host *find_by_cw(uint64_t cw_id) {
    for (Host *h = hosts; h; h = h->next) if (h->cw_id == cw_id) return h;
    return NULL;
}
static Host *lookup(uint32_t id) {
    Host *h = find_host(id);
    if (!h || h->retired || !h->cw_id) { fail("Window closed or unknown"); return NULL; }
    return h;
}

int carrot_ui_metrics(uint32_t id, double *out);

#include "host_paths.h"
#include "host_queue.h"
#include "host_keyboard.h"
#include "host_preferences.h"
#include "host_menu.h"
#include "host_access.h"
#include "host_native_access.h"

// Dialog request kind tracking (single=1..3 vs multi=4).
typedef struct PendingDialog {
    uint32_t request;
    uint32_t host_id;
    int multi;
    char *accum;
    size_t accum_len, accum_cap;
    DropBatch *batch;
} PendingDialog;
static PendingDialog pending_dialogs[128];

static PendingDialog *dialog_slot_find(uint32_t request) {
    for (size_t i = 0; i < 128; ++i)
        if (pending_dialogs[i].request == request && pending_dialogs[i].host_id) return &pending_dialogs[i];
    return NULL;
}
static PendingDialog *dialog_slot_alloc(uint32_t request, uint32_t host_id, int multi) {
    for (size_t i = 0; i < 128; ++i) {
        if (!pending_dialogs[i].host_id) {
            memset(&pending_dialogs[i], 0, sizeof(pending_dialogs[i]));
            pending_dialogs[i].request = request;
            pending_dialogs[i].host_id = host_id;
            pending_dialogs[i].multi = multi;
            return &pending_dialogs[i];
        }
    }
    return NULL;
}
static void dialog_slot_clear(PendingDialog *d) {
    if (!d) return;
    free(d->accum);
    free(d->batch);
    memset(d, 0, sizeof(*d));
}

// Drop staging for CW_DROP_BEGIN / CW_DROP_FILE / CW_DROP_END.
static DropBatch *current_drop_batch;
static DropBatch *staging_drop_batch;
static char *staging_drop_path;
static size_t staging_drop_len, staging_drop_cap;

const char *carrot_ui_event_drop_path(size_t index) {
    if (!current_drop_batch || index >= current_drop_batch->count) return NULL;
    return current_drop_batch->paths + current_drop_batch->offsets[index];
}
void carrot_ui_enable_drop_preview(uint32_t window) { (void)window; }

static int append_buf(char **buf, size_t *len, size_t *cap, const char *src, size_t n) {
    if (*len + n + 1 > 1048576u) return 0;
    if (*len + n + 1 > *cap) {
        size_t next = *cap ? *cap * 2 : 1024;
        while (next < *len + n + 1) next *= 2;
        char *p = realloc(*buf, next);
        if (!p) return 0;
        *buf = p; *cap = next;
    }
    memcpy(*buf + *len, src, n);
    *len += n;
    (*buf)[*len] = '\0';
    return 1;
}

static DropBatch *batch_append(DropBatch *b, const char *path) {
    (void)append_path(&b, path, true);
    return b;
}

static int ensure_loop(void) {
    if (cw_loop_token) return 1;
    const char *forced = getenv("CARROT_WINDOW_BACKEND");
    if (forced && !strcmp(forced, "headless")) {
        cw_loop_token = carrot_window_open_headless();
        if (!cw_loop_token) return cw_propagate_error();
        cw_backend_kind = 0;
        return 1;
    }
    if (forced && *forced) {
        int kind = -1;
        if (!strcmp(forced, "win32") || !strcmp(forced, "windows")) kind = 1;
        else if (!strcmp(forced, "cocoa") || !strcmp(forced, "macos")) kind = 2;
        else if (!strcmp(forced, "wayland")) kind = 3;
        else if (!strcmp(forced, "x11")) kind = 4;
        if (kind < 0) return fail("Unknown CARROT_WINDOW_BACKEND value");
        cw_loop_token = carrot_window_open(kind);
        if (!cw_loop_token) return cw_propagate_error();
        cw_backend_kind = kind;
        return 1;
    }
#if defined(_WIN32)
    cw_loop_token = carrot_window_open(1);
    if (cw_loop_token) { cw_backend_kind = 1; return 1; }
    return cw_propagate_error();
#elif defined(__APPLE__)
    cw_loop_token = carrot_window_open(2);
    if (cw_loop_token) { cw_backend_kind = 2; return 1; }
    return cw_propagate_error();
#elif defined(__linux__)
    const char *wl = getenv("WAYLAND_DISPLAY");
    const char *x11 = getenv("DISPLAY");
    if (wl && *wl) {
        cw_loop_token = carrot_window_open(3);
        if (cw_loop_token) { cw_backend_kind = 3; return 1; }
    }
    if (x11 && *x11) {
        cw_loop_token = carrot_window_open(4);
        if (cw_loop_token) { cw_backend_kind = 4; return 1; }
    }
    return fail("No desktop display available (set WAYLAND_DISPLAY, DISPLAY, or CARROT_WINDOW_BACKEND=headless)");
#else
    return fail("No native window backend available on this platform");
#endif
}

static void maybe_close_loop(void) {
    if (!hosts && cw_loop_token) {
        carrot_window_close(cw_loop_token);
        cw_loop_token = 0;
        cw_backend_kind = -1;
        free(current_drop_batch); current_drop_batch = NULL;
        free(staging_drop_batch); staging_drop_batch = NULL;
        free(staging_drop_path); staging_drop_path = NULL;
        staging_drop_len = staging_drop_cap = 0;
        for (size_t i = 0; i < 128; ++i) dialog_slot_clear(&pending_dialogs[i]);
    }
}

uint32_t carrot_ui_open_styled(const char *title, int width, int height, uint32_t parent_id,
                               int resizable, uint32_t space, int decorated) {
    (void)space;
    if (!title) { fail("Window title is null"); return 0; }
    if (width < 1 || width > 32768 || height < 1 || height > 32768) {
        fail("Window dimensions must be between 1 and 32768"); return 0;
    }
    Host *parent = NULL;
    if (parent_id) {
        parent = lookup(parent_id);
        if (!parent) return 0;
    }
    if (!ensure_loop()) return 0;
    (void)queue_init();

    // flags: visible=1 (start hidden for AccessKit), resizable=2, decorations=4
    int32_t cfg[9] = {
        width, height,
        0, 0, 0, 0, // min/max
        0, 0,       // x, y
        (resizable ? 2 : 0) | (decorated ? 4 : 0)
    };
    uint64_t cw_id = carrot_window_create(cw_loop_token, title, cfg, 9);
    if (!cw_id) { cw_propagate_error(); maybe_close_loop(); return 0; }

    Host *h = calloc(1, sizeof(*h));
    if (!h) {
        carrot_window_destroy(cw_loop_token, cw_id);
        maybe_close_loop();
        fail("Out of memory creating desktop window");
        return 0;
    }
    h->id = next_host_id++;
    if (!h->id) h->id = next_host_id++;
    h->cw_id = cw_id;
    h->window = h;
    h->parent_id = parent_id;
    h->width = width;
    h->height = height;
    h->scale = 1.0;
    h->resizable = resizable != 0;
    h->decorated = decorated != 0;
    snprintf(h->title, sizeof(h->title), "%s", title);

    uint64_t handles[4] = {0};
    if (cw_backend_kind != 0 && carrot_window_handles(cw_loop_token, cw_id, handles)) {
        if (cw_backend_kind == 1) h->hwnd = (void *)(uintptr_t)handles[0];
        else if (cw_backend_kind == 2) h->cocoa_window = (void *)(uintptr_t)handles[0];
        else if (cw_backend_kind == 4) h->x11_display = (void *)(uintptr_t)handles[0];
    }

    queue_add(h);
    if (parent) {
        parent->children++;
        int32_t lo = (int32_t)(parent->cw_id & 0xffffffffu);
        int32_t hi = (int32_t)(parent->cw_id >> 32);
        (void)carrot_window_manage(cw_loop_token, cw_id, 6, lo, hi);
    }
    access_open(h);
    if (!carrot_window_visible(cw_loop_token, cw_id, 1)) {
        cw_propagate_error();
        access_close(h);
        queue_remove(h);
        if (parent && parent->children) parent->children--;
        carrot_window_destroy(cw_loop_token, cw_id);
        free(h);
        maybe_close_loop();
        return 0;
    }
    double m[7] = {0};
    if (carrot_window_metrics(cw_loop_token, cw_id, m) && m[4] > 0.0) h->scale = m[4];
    return h->id;
}

void carrot_ui_close(uint32_t id) {
    Host *h = find_host(id);
    if (!h) return;
    clear_notification(h);
    clear_menu(h);
    access_close(h);
    if (h->parent_id) {
        Host *p = find_host(h->parent_id);
        if (p && p->children) p->children--;
    }
    if (h->metal_leased && cw_loop_token && h->cw_id) {
        uint64_t dummy = 0;
        (void)carrot_window_metal(cw_loop_token, h->cw_id, 0, &dummy);
        h->metal_leased = 0;
    }
    uint64_t cw_id = h->cw_id;
    h->cw_id = 0;
    h->window = NULL;
    h->retired = 1;
    queue_remove(h);
    if (cw_loop_token && cw_id) (void)carrot_window_destroy(cw_loop_token, cw_id);
    free(h);
    maybe_close_loop();
}

int carrot_ui_metrics(uint32_t id, double *out) {
    Host *h = lookup(id);
    if (!h || !out) return 0;
    double m[7] = {0};
    if (!carrot_window_metrics(cw_loop_token, h->cw_id, m)) return cw_propagate_error();
    double scale = m[4] > 0.0 ? m[4] : 1.0;
    h->scale = scale;
    h->maximized = m[6] != 0.0;
    double lw = m[0] / scale;
    double lh = m[1] / scale;
    if (!h->maximized && lw >= 1.0 && lh >= 1.0) {
        h->x = (int)m[2]; h->y = (int)m[3];
        h->width = (int)(lw + 0.5); h->height = (int)(lh + 0.5);
    }
    out[0] = m[0];
    out[1] = m[1];
    out[2] = scale;
    out[3] = h->x;
    out[4] = h->y;
    out[5] = h->width > 0 ? h->width : (int)(lw + 0.5);
    out[6] = h->height > 0 ? h->height : (int)(lh + 0.5);
    out[7] = h->maximized ? 1.0 : 0.0;
    return 1;
}

int carrot_ui_native(uint32_t id, uint64_t *a, uint64_t *b) {
    Host *h = lookup(id);
    if (!h || !a || !b) return 0;
    *a = 0; *b = 0;
    if (cw_backend_kind == 0) return fail("Headless window has no native GPU surface");
    if (cw_backend_kind == 2) {
        uint64_t layer = 0;
        if (!carrot_window_metal(cw_loop_token, h->cw_id, 1, &layer)) return cw_propagate_error();
        h->metal_leased = 1;
        *a = layer; *b = 0;
        return 4;
    }
    uint64_t handles[4] = {0};
    if (!carrot_window_handles(cw_loop_token, h->cw_id, handles)) return cw_propagate_error();
    *a = handles[0]; *b = handles[1];
    if (cw_backend_kind == 1) return 1;
    if (cw_backend_kind == 3) return 2;
    if (cw_backend_kind == 4) return 3;
    return fail("Unknown native surface backend");
}

void carrot_ui_release_metal(uint32_t id) {
    Host *h = find_host(id);
    if (h && h->metal_leased && cw_loop_token && h->cw_id) {
        uint64_t dummy = 0;
        (void)carrot_window_metal(cw_loop_token, h->cw_id, 0, &dummy);
        h->metal_leased = 0;
    }
}

// 1 presented, 0 failure, -1 the window no longer has this size, -2 the window
// cannot take a frame yet (Wayland before its first configure). A resize can land
// between reading the metrics and presenting, so a stale size is not a failure:
// the managed loops read the metrics again and redraw.
int carrot_ui_try_present(uint32_t id, int w, int h_px, const uint8_t *pixels, size_t length) {
    Host *h = lookup(id);
    if (!h) return 0;
    if (!pixels || w <= 0 || h_px <= 0 || w > INT_MAX / 4 || (uint64_t)w * (uint64_t)h_px * 4u != length)
        return fail("Expected one RGBA8 pixel per device pixel");
    double live[7] = {0};
    if (!carrot_window_metrics(cw_loop_token, h->cw_id, live)) return cw_propagate_error();
    if (live[0] != (double)w || live[1] != (double)h_px) return -1;
    int r = carrot_window_present(cw_loop_token, h->cw_id, w, h_px, pixels, length);
    if (r == 1) return 1;
    if (r == 2) return -2;
    return cw_propagate_error();
}

int carrot_ui_present(uint32_t id, int w, int h_px, const uint8_t *pixels, size_t length) {
    int r = carrot_ui_try_present(id, w, h_px, pixels, length);
    if (r == -1) return fail("Surface resized before presentation");
    return r == -2 ? 1 : r;
}

int carrot_ui_title(uint32_t id, const char *title) {
    Host *h = lookup(id);
    if (!h || !title) return fail("Invalid window title");
    if (!carrot_window_title(cw_loop_token, h->cw_id, title)) return cw_propagate_error();
    snprintf(h->title, sizeof(h->title), "%s", title);
    return 1;
}

int carrot_ui_edit(uint32_t id, int active, double x, double y, double width, double height) {
    Host *h = lookup(id);
    if (!h) return 0;
    double s = h->scale > 0.0 ? h->scale : 1.0;
    if (!carrot_window_edit(cw_loop_token, h->cw_id, active != 0, x * s, y * s, width * s, height * s))
        return cw_propagate_error();
    return 1;
}

int carrot_ui_restore(uint32_t id, int x, int y, int maximized) {
    Host *h = lookup(id);
    if (!h) return 0;
    h->x = x; h->y = y;
    (void)carrot_window_manage(cw_loop_token, h->cw_id, 1, x, y);
    if (maximized) (void)carrot_window_manage(cw_loop_token, h->cw_id, 3, 1, 0);
    return 1;
}

int carrot_ui_dark(void) {
    if (!cw_loop_token) return 0;
    return carrot_window_dark(cw_loop_token) == 1 ? 1 : 0;
}

int carrot_ui_window_control(uint32_t id, int action, int a, int b) {
    Host *h = find_host(id);
    if (!h || h->retired || !h->cw_id) { fail("Window closed or unknown"); return UI_WINDOW_INVALID; }
    int r = 0;
    switch (action) {
        case 1: r = carrot_window_size(cw_loop_token, h->cw_id, a, b); break;
        case 2: r = carrot_window_manage(cw_loop_token, h->cw_id, 1, a, b); break;
        case 3: r = carrot_window_manage(cw_loop_token, h->cw_id, 8, a, b); break;
        case 4: r = carrot_window_manage(cw_loop_token, h->cw_id, 9, a, b); break;
        case 5: r = carrot_window_manage(cw_loop_token, h->cw_id, 2, a != 0, 0); break;
        case 6: r = carrot_window_manage(cw_loop_token, h->cw_id, 3, 1, 0); break;
        case 7: r = carrot_window_manage(cw_loop_token, h->cw_id, 7, 0, 0); break;
        case 8: r = carrot_window_manage(cw_loop_token, h->cw_id, 10, 0, 0); break;
        case 9: r = carrot_window_manage(cw_loop_token, h->cw_id, 5, 0, 0); break;
        case 10: r = carrot_window_manage(cw_loop_token, h->cw_id, 4, a != 0, 0); break;
        case 11: r = carrot_window_cursor(cw_loop_token, h->cw_id, a, 1, 0); break;
        case 12: r = carrot_window_manage(cw_loop_token, h->cw_id, 11, a != 0, 0); break;
        default: return fail("Unknown window control action");
    }
    if (!r) {
        const char *e = carrot_window_error();
        if (e && (strstr(e, "unavailable") || strstr(e, "not supported") || strstr(e, "does not advertise"))) {
            fail(e);
            return UI_WINDOW_UNSUPPORTED;
        }
        return cw_propagate_error();
    }
    return 1;
}

int carrot_ui_window_geometry(uint32_t id, int32_t *fields) {
    Host *h = find_host(id);
    if (!h || h->retired || !h->cw_id) { fail("Window closed or unknown"); return UI_WINDOW_INVALID; }
    if (!fields) return fail("Invalid geometry output");
    int32_t g[5] = {0};
    if (!carrot_window_geometry(cw_loop_token, h->cw_id, g)) return cw_propagate_error();
    // carrot_window_geometry returns [x, y, w, h, flags]; platform.ct expects [w, h, x, y, flags].
    fields[0] = g[2];
    fields[1] = g[3];
    fields[2] = g[0];
    fields[3] = g[1];
    fields[4] = g[4];
    return 1;
}

int carrot_ui_window_icon(uint32_t id, int size, const uint8_t *rgba, size_t length) {
    Host *h = find_host(id);
    if (!h || h->retired || !h->cw_id) { fail("Window closed or unknown"); return UI_WINDOW_INVALID; }
    int r = carrot_window_set_icon(cw_loop_token, h->cw_id, size, rgba, length);
    if (r == -1) { fail("Window icon is not supported on this backend"); return UI_WINDOW_UNSUPPORTED; }
    if (!r) return cw_propagate_error();
    return 1;
}

int carrot_ui_window_hit_regions(uint32_t id, const int32_t *regions, size_t count) {
    Host *h = find_host(id);
    if (!h || h->retired || !h->cw_id) { fail("Window closed or unknown"); return UI_WINDOW_INVALID; }
    int r = carrot_window_hit_regions(cw_loop_token, h->cw_id, regions, count);
    if (r == -1) { fail("Custom hit-test regions are not supported on this backend"); return UI_WINDOW_UNSUPPORTED; }
    if (!r) return cw_propagate_error();
    return 1;
}

// Clipboard text via packages/window
void carrot_ui_free(void *data) { free(data); }

int carrot_ui_set_text(uint32_t id, const char *text) {
    Host *h = lookup(id);
    if (!h || !text) return fail("Invalid clipboard text");
    if (!carrot_window_clipboard_set(cw_loop_token, h->cw_id, text, strlen(text)))
        return cw_propagate_error();
    return 1;
}

char *carrot_ui_text(uint32_t id) {
    Host *h = lookup(id);
    if (!h) return NULL;
    char *buf = malloc(1048577);
    if (!buf) { fail("Out of memory reading clipboard"); return NULL; }
    size_t written = 0;
    int r = carrot_window_clipboard_get(cw_loop_token, h->cw_id, buf, 1048577, &written);
    if (r < 0) { free(buf); cw_propagate_error(); return NULL; }
    if (r == 0) { buf[0] = '\0'; return buf; }
    buf[written] = '\0';
    return buf;
}

// Image clipboard, message boxes and tray via packages/window
int carrot_ui_set_image(uint32_t id, const uint8_t *rgba, size_t length, int32_t width, int32_t height,
                        const uint8_t *png, size_t png_length) {
    Host *h = lookup(id);
    if (!h) return 0;
    return carrot_window_image_set(cw_loop_token, h->cw_id, width, height, rgba, length, png, png_length) ? 1 : cw_propagate_error();
}
// info receives the format (1 PNG, 2 RGBA8), width and height. Free with carrot_ui_free.
uint8_t *carrot_ui_image(uint32_t id, int32_t *info, size_t *length) {
    Host *h = lookup(id);
    if (!h) return NULL;
    uint8_t *bytes = carrot_window_image_get(cw_loop_token, h->cw_id, info, length);
    if (bytes) return bytes;
    if (!info[0]) fail("The clipboard has no image");
    else cw_propagate_error();
    return NULL;
}
// style: 0 information, 1 warning, 2 error
int carrot_ui_message(uint32_t id, uint32_t style, const char *title, const char *message) {
    Host *h = lookup(id);
    if (!h) return 0;
    return carrot_window_message(cw_loop_token, h->cw_id, (int)style, title, message) ? 1 : cw_propagate_error();
}

static int start_dialog(uint32_t id, uint32_t request, int kind, const char *location,
                        const uint8_t *data, size_t size) {
    Host *h = lookup(id);
    if (!h) return 0;
    PendingDialog *slot = dialog_slot_alloc(request, h->id, kind == 4);
    if (!slot) return fail("Too many pending file dialogs");
    const char *filters = data ? (const char *)data : "";
    const char *loc = location ? location : "";
    if (!carrot_window_dialog(cw_loop_token, h->cw_id, request, kind, filters, size, loc)) {
        dialog_slot_clear(slot);
        return cw_propagate_error();
    }
    return 1;
}
int carrot_ui_file_dialog(uint32_t id, uint32_t request, int save, const char *location) {
    return start_dialog(id, request, save ? 2 : 1, location, NULL, 0);
}
int carrot_ui_folder_dialog(uint32_t id, uint32_t request, const char *location) {
    return start_dialog(id, request, 3, location, NULL, 0);
}
int carrot_ui_filtered_dialog(uint32_t id, uint32_t request, int save, const char *location,
                              const uint8_t *data, size_t size, size_t count) {
    (void)count;
    return start_dialog(id, request, save ? 2 : 1, location, data, size);
}
int carrot_ui_open_multiple(uint32_t id, uint32_t request, const char *location,
                            const uint8_t *data, size_t size, size_t count) {
    (void)count;
    return start_dialog(id, request, 4, location, data, size);
}

static int tray_result(int result) { return result > 0 ? 1 : cw_propagate_error(); }
int carrot_ui_tray(uint32_t id, const char *label, const uint8_t *rgba, size_t len, int w, int h_px) {
    Host *h = lookup(id);
    return h ? tray_result(carrot_window_tray_show(cw_loop_token, h->cw_id, label, w, h_px, rgba, len)) : 0;
}
int carrot_ui_set_tray_icon(uint32_t id, const uint8_t *rgba, size_t len, int w, int h_px) {
    Host *h = lookup(id);
    return h ? tray_result(carrot_window_tray_icon(cw_loop_token, h->cw_id, w, h_px, rgba, len)) : 0;
}
int carrot_ui_set_tray_tooltip(uint32_t id, const char *tooltip) {
    Host *h = lookup(id);
    return h ? tray_result(carrot_window_tray_tooltip(cw_loop_token, h->cw_id, tooltip)) : 0;
}
int carrot_ui_tray_item(uint32_t id, const char *label, uint32_t command, int enabled) {
    Host *h = lookup(id);
    return h ? tray_result(carrot_window_tray_add(cw_loop_token, h->cw_id, 0, label, command, enabled, -1)) : 0;
}
int carrot_ui_add_tray_item(uint32_t id, uint32_t item, const char *label, uint32_t command, int enabled, int checked) {
    Host *h = lookup(id);
    if (!h) return 0;
    if (!item) return fail("Expected a tray item ID from 1 to 65535");
    return tray_result(carrot_window_tray_add(cw_loop_token, h->cw_id, item, label, command, enabled, checked));
}
int carrot_ui_update_tray_item(uint32_t id, uint32_t item, const char *label, int enabled, int checked) {
    Host *h = lookup(id);
    return h ? tray_result(carrot_window_tray_update(cw_loop_token, h->cw_id, item, label, enabled, checked)) : 0;
}
int carrot_ui_remove_tray_item(uint32_t id, uint32_t item) {
    Host *h = lookup(id);
    return h ? tray_result(carrot_window_tray_remove(cw_loop_token, h->cw_id, item)) : 0;
}
void carrot_ui_hide_tray(uint32_t id) {
    Host *h = find_host(id);
    if (h && !h->retired && h->cw_id) (void)carrot_window_tray_hide(cw_loop_token, h->cw_id);
}

// Headless controls for tests. Each fails on a real desktop.
int carrot_ui_headless_theme(uint32_t id, int dark) {
    return lookup(id) && carrot_window_headless_theme(cw_loop_token, dark) ? 1 : cw_propagate_error();
}
int carrot_ui_headless_drag(uint32_t id, int action, double x, double y, const char *paths, size_t length) {
    Host *h = lookup(id);
    return h && carrot_window_headless_drag(cw_loop_token, h->cw_id, action, x, y, paths, length) ? 1 : cw_propagate_error();
}
int carrot_ui_headless_tray(uint32_t id, uint32_t command) {
    Host *h = lookup(id);
    return h && carrot_window_headless_tray(cw_loop_token, h->cw_id, command) ? 1 : cw_propagate_error();
}
// The style of the latest message box, or -1. *text is its title, a newline, and its body; free it.
int carrot_ui_headless_message(uint32_t id, char **text) {
    const char *title = NULL, *body = NULL;
    int style = lookup(id) ? carrot_window_headless_message(cw_loop_token, &title, &body) : -1;
    if (style < 0) return -1;
    size_t size = strlen(title) + strlen(body) + 2;
    *text = malloc(size);
    if (!*text) return -1;
    snprintf(*text, size, "%s\n%s", title, body);
    return style;
}
int carrot_ui_headless_role(uint32_t id, double x, double y) {
    Host *h = lookup(id);
    return h ? carrot_window_headless_role(cw_loop_token, h->cw_id, x, y) : -1;
}

const char *carrot_ui_event_text(void) { return event_text_ptr ? event_text_ptr : ""; }

static char *staged_text;
static size_t staged_text_len, staged_text_cap;

uint32_t carrot_ui_next(int wait_ms, double *out) {
    if (!out) return 0;
    memset(out, 0, sizeof(double) * 8);
    event_text_ptr = "";
    uint32_t queued = queue_next(out, &event_text_ptr);
    if (queued) return queued;
    if (!cw_loop_token) return 0;

    int waited = 0;
    for (int budget = 0; budget < 512; ++budget) {
        int64_t vals[8] = {0};
        double coords[2] = {0};
        char text[1024] = {0};
        int r = carrot_window_poll(cw_loop_token, vals, coords, text, sizeof(text));
        if (r < 0) return 0;
        if (r == 0) {
            if (!waited && wait_ms > 0) {
                waited = 1;
                (void)carrot_window_wait(cw_loop_token, wait_ms);
                queued = queue_next(out, &event_text_ptr);
                if (queued) return queued;
                continue;
            }
            return 0;
        }
        Host *h = find_by_cw((uint64_t)vals[0]);
        if (!h) continue;
        out[0] = (double)h->id;
        int kind = (int)vals[1];
        double scale = h->scale > 0.0 ? h->scale : 1.0;

        switch (kind) {
            case 1: return 0x210; // CW_CLOSE
            case 2: // CW_DESTROYED
                h->retired = 1;
                return UI_DESTROYED;
            case 3: return 0x206; // CW_RESIZED
            case 4: return 0x205; // CW_MOVED
            case 5: // CW_FOCUS
                h->focused = vals[2] != 0;
                access_window(h);
                if (h->focused) focus_menu(h);
                return h->focused ? 0x20e : 0x20f;
            case 6: return 0x204; // CW_REDRAW
            case 7: // CW_KEY
                out[1] = (double)cw_backend_kind;
                out[2] = (double)(uint32_t)vals[5];
                out[3] = (double)(uint32_t)vals[6];
                out[4] = (double)(uint32_t)vals[4];
                out[5] = (double)vals[3]; // repeat
                return vals[2] != 0 ? UI_KEY_DOWN_NATIVE : UI_KEY_UP_NATIVE;
            case 8: // CW_MOTION
                h->mouse_x = coords[0] / scale;
                h->mouse_y = coords[1] / scale;
                out[1] = h->mouse_x;
                out[2] = h->mouse_y;
                return 0x400;
            case 10: // CW_LEAVE
                return 0x20d;
            case 11: // CW_BUTTON
                out[1] = h->mouse_x;
                out[2] = h->mouse_y;
                out[3] = (double)vals[2]; // 1=left, 2=middle, 3=right
                return vals[3] != 0 ? 0x401 : 0x402;
            case 12: // CW_WHEEL
                out[1] = h->mouse_x;
                out[2] = h->mouse_y;
                if (vals[2] == 1) { // pixels -> normalize to ~lines for platform_events (*32.0)
                    out[3] = coords[0] / (32.0 * scale);
                    out[4] = -coords[1] / (32.0 * scale);
                } else {
                    out[3] = coords[0];
                    out[4] = -coords[1];
                }
                return 0x403;
            case 13: // CW_TEXT
            case 20: // CW_IME_COMMIT
                if (!append_buf(&staged_text, &staged_text_len, &staged_text_cap, text, (size_t)vals[7])) {
                    staged_text_len = 0;
                    continue;
                }
                if (vals[5] != 0) continue; // continuation fragment
                snprintf(event_text_buf, sizeof(event_text_buf), "%s", staged_text ? staged_text : "");
                staged_text_len = 0;
                event_text_ptr = event_text_buf;
                return 0x303;
            case 14: // CW_PREEDIT
                if (!append_buf(&staged_text, &staged_text_len, &staged_text_cap, text, (size_t)vals[7])) {
                    staged_text_len = 0;
                    continue;
                }
                if (vals[5] != 0) continue;
                snprintf(event_text_buf, sizeof(event_text_buf), "%s", staged_text ? staged_text : "");
                staged_text_len = 0;
                event_text_ptr = event_text_buf;
                return 0x302;
            case 15: // CW_SCALE
                if (coords[0] > 0.0) h->scale = coords[0];
                return 0x207;
            case 16: // CW_DROP_BEGIN
                free(staging_drop_batch); staging_drop_batch = NULL;
                staging_drop_len = 0;
                continue;
            case 17: // CW_DROP_FILE
                if (!append_buf(&staging_drop_path, &staging_drop_len, &staging_drop_cap, text, (size_t)vals[7])) {
                    staging_drop_len = 0;
                    continue;
                }
                if (vals[2] == 0) {
                    staging_drop_batch = batch_append(staging_drop_batch, staging_drop_path);
                    staging_drop_len = 0;
                }
                continue;
            case 18: // CW_DROP_END
                free(current_drop_batch);
                current_drop_batch = staging_drop_batch;
                staging_drop_batch = NULL;
                staging_drop_len = 0;
                if (!current_drop_batch || current_drop_batch->count == 0) continue;
                out[1] = (double)current_drop_batch->count;
                return UI_DROP_FILES;
            case 24: // CW_DRAG_ENTER
            case 25: // CW_DRAG_MOVE
                out[1] = coords[0];
                out[2] = coords[1];
                out[5] = scale;
                return UI_DRAG_OVER;
            case 26: return UI_DRAG_END; // CW_DRAG_LEAVE
            case 27: return UI_THEME;
            case 28: // CW_TRAY_COMMAND
                out[1] = (double)(uint32_t)vals[5];
                return UI_COMMAND;
            case 19: { // CW_DIALOG
                uint32_t req = (uint32_t)vals[5];
                int status = (int)vals[2]; // 1=selected, 0=cancelled, -1=failed
                int cont = (int)vals[3];
                PendingDialog *d = dialog_slot_find(req);
                if (!d) continue;
                if (status == 1) {
                    if (!append_buf(&d->accum, &d->accum_len, &d->accum_cap, text, (size_t)vals[7])) {
                        dialog_slot_clear(d); continue;
                    }
                    if (cont != 0) continue;
                    if (d->multi) {
                        d->batch = batch_append(d->batch, d->accum ? d->accum : "");
                        d->accum_len = 0;
                        // Emit multi selection (single-path or final)
                        DropBatch *paths = d->batch;
                        d->batch = NULL;
                        uint32_t hid = d->host_id;
                        dialog_slot_clear(d);
                        post_payload(h->token, UI_DIALOG_FILES, req, 1, "", (double)(paths ? paths->count : 0), paths);
                        (void)hid;
                        queued = queue_next(out, &event_text_ptr);
                        if (queued) return queued;
                        continue;
                    } else {
                        snprintf(event_text_buf, sizeof(event_text_buf), "%s", d->accum ? d->accum : "");
                        event_text_ptr = event_text_buf;
                        dialog_slot_clear(d);
                        out[1] = (double)req;
                        out[2] = 1.0;
                        return UI_DIALOG_RESULT;
                    }
                } else {
                    int is_multi = d->multi;
                    snprintf(event_text_buf, sizeof(event_text_buf), "%s", text);
                    event_text_ptr = event_text_buf;
                    dialog_slot_clear(d);
                    out[1] = (double)req;
                    out[2] = (double)(status == 0 ? 0 : -1);
                    return is_multi ? UI_DIALOG_FILES : UI_DIALOG_RESULT;
                }
            }
            default:
                continue;
        }
    }
    return 0;
}
