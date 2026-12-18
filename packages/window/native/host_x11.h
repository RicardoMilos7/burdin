// Native Xlib transport. Only the OS-provided libX11 is loaded; no display
// server, shell, or package installer is launched by this backend; only a
// message box runs the desktop's dialog helper.
#ifndef CARROT_WINDOW_X11_HOST_H
#define CARROT_WINDOW_X11_HOST_H
#include "x11_abi.h"
#include "host_linux_desktop.h"
#include "host_linux_gamepad.h"
#include "xinput2_abi.h"
#include <dlfcn.h>
#include <limits.h>

#define CWX_QUEUE 256
#define CWX_FRAME_LIMIT ((size_t)256 * 1024 * 1024)
typedef struct CwxHost {
    struct CwxHost *next;
    CwxWindow window;
    uint64_t token;
    CwxGC gc;
    CwxIC ic;
    struct CwxIme *ime;
    long event_mask;
    int xi_pointer;
    CwxImage *image;
    struct CwxDrop *drop;
    int width, height, x, y, visible, ever_mapped;
    unsigned initial_states;
    int cursor_icon, cursor_visible, cursor_grab;
    unsigned long cursor;
    uint64_t modal_parent;
    int min_width, min_height, max_width, max_height;
    int logical_min_width, logical_min_height, logical_max_width, logical_max_height, resizable;
    double scale, pending_scale;
    unsigned long scale_serial;
    unsigned int repeated_key;
    unsigned long repeated_time;
    CwHitMap hits;
    CwDrag drag;
    unsigned long pressed_time; // the last press on a move region
    int pressed_x, pressed_y, dark;
} CwxHost;
typedef struct CwxLoop {
    struct CwxLoop *next_connection;
    void *library;
    CwxApi api;
    CwxDisplay *display;
    int screen, depth;
    CwxWindow root;
    CwxVisual *visual;
    CwxAtom protocols, delete_window, utf8, title;
    CwxIM im;
    CwxImCallback im_destroy;
    size_t text_bytes, ime_bytes;
    int text_failed;
    CwPortal portal;
    CwDesktop desktop;
    CwGamepads gamepads;
    uint64_t focused;
    struct CwxXi *xi;
    double preferred_scale;
    CwxWindow settings_owner;
    CwxAtom settings_selection, settings_property, settings_manager, resource_property;
    long root_mask;
    struct CwxClipboard *clipboard;
    struct CwxDropAtoms *drop_atoms;
    size_t drop_bytes;
    void *cursor_library;
    unsigned long (*load_cursor)(CwxDisplay *, const char *);
    int tried_cursor;
    unsigned long hidden_cursor;
    CwxHost *grabbed;
    CwxHost *hosts;
    CwEvent queue[CWX_QUEUE];
    size_t read, count;
    int trapped_error;
    CwxErrorHandler previous_error;
} CwxLoop;

// Xlib's error hook is process-global. Scope the hook to one synchronous batch
// on our owned display and forward errors from unrelated Xlib users unchanged.
// Calls must remain serialized on the main thread, including with other Xlib
// integrations. Connection loss still has Xlib's process-fatal I/O semantics.
static CwxLoop *cwx_trap;
static CwxLoop *cwx_connections;
static void cwx_clipboard_dispose(CwxLoop *loop);
static void cwx_clipboard_retire(CwxLoop *loop, CwxHost *host);
static int cwx_clipboard_event(CwxLoop *loop, CwxEvent *event);
static int cwx_drop_setup(CwxLoop *loop, CwxHost *host);
static void cwx_drop_retire(CwxLoop *loop, CwxHost *host);
static void cwx_drop_cancel(CwxLoop *loop, CwxHost *host);
static void cwx_drop_inactive(CwxLoop *loop, CwxHost *host);
static int cwx_drop_event(CwxLoop *loop, CwxEvent *event);
static int cwx_drop_next(CwxLoop *loop, CwEvent *out);
static void cwx_cursor_release(CwxLoop *loop, CwxHost *host);
static int cwx_accepts_input(CwxLoop *loop, CwxHost *host);
static int cwx_initial_state(CwxLoop *loop, CwxHost *host, unsigned flags);
static void cwx_control_metrics(CwxLoop *loop, CwxHost *host, CwMetrics *out);
static CwxIM cwx_ime_open(CwxLoop *loop);
static void cwx_ime_create(CwxLoop *loop, CwxHost *host);
static void cwx_ime_retire(CwxLoop *loop, CwxHost *host);
static void cwx_ime_focus(CwxLoop *loop, CwxHost *host, int focused);
static void cwx_text_retire(CwxLoop *loop, uint64_t window);
static int cwx_text_next(CwxLoop *loop, CwEvent *out);
static void cwx_touch_open(CwxLoop *loop);
static void cwx_touch_close(CwxLoop *loop);
static void cwx_touch_setup(CwxLoop *loop, CwxHost *host);
static void cwx_touch_cancel(CwxLoop *loop, CwxHost *host);
static int cwx_touch_event(CwxLoop *loop, CwxEvent *event);
static void cwx_scale_open(CwxLoop *loop);
static int cwx_frame_press(CwxLoop *loop, CwxHost *host, double x, double y, double root_x, double root_y, unsigned long time);
static int cwx_dark_mode(void *state);
static int cwx_scale_window(CwxLoop *loop, CwxHost *host, const CwConfig *config);
static int cwx_scale_event(CwxLoop *loop, CwxEvent *event);
static void cwx_scale_configure(CwxLoop *loop, CwxHost *host, int width, int height, unsigned long serial);
static int cwx_error(CwxDisplay *display, CwxErrorEvent *event) {
    CwxLoop *loop = cwx_trap;
    if (loop && loop->display == display) { loop->trapped_error = event->error_code; return 0; }
    return loop && loop->previous_error ? loop->previous_error(display, event) : 0;
}
static void cwx_begin(CwxLoop *loop) {
    loop->trapped_error = 0;
    cwx_trap = loop;
    loop->previous_error = loop->api.SetErrorHandler(cwx_error);
}
static int cwx_end(CwxLoop *loop) {
    loop->api.Sync(loop->display, 0);
    loop->api.SetErrorHandler(loop->previous_error);
    cwx_trap = NULL;
    if (loop->trapped_error) return cw_fail("X11 rejected a native window operation");
    return 1;
}
static int cwx_load(CwxLoop *loop) {
    loop->library = dlopen("libX11.so.6", RTLD_LOCAL | RTLD_NOW);
    if (!loop->library) return cw_fail("Cannot load the system libX11.so.6");
#define CWX_LOAD(result, name, args) do { \
    void *symbol = dlsym(loop->library, "X" #name); \
    if (!symbol) return cw_fail("The system X11 library lacks X" #name); \
    _Static_assert(sizeof(loop->api.name) == sizeof(symbol), "Xlib function pointer ABI"); \
    memcpy(&loop->api.name, &symbol, sizeof(symbol)); \
} while (0);
    CWX_FUNCTIONS(CWX_LOAD)
#undef CWX_LOAD
#define CWX_OPTIONAL(name) do { void *symbol = dlsym(loop->library, "X" #name); memcpy(&loop->api.name, &symbol, sizeof(symbol)); } while (0)
    CWX_OPTIONAL(OpenIM); CWX_OPTIONAL(CloseIM); CWX_OPTIONAL(CreateIC);
    CWX_OPTIONAL(DestroyIC); CWX_OPTIONAL(SetICFocus); CWX_OPTIONAL(UnsetICFocus);
    CWX_OPTIONAL(FilterEvent); CWX_OPTIONAL(utf8LookupString);
    CWX_OPTIONAL(SetIMValues); CWX_OPTIONAL(GetIMValues); CWX_OPTIONAL(SetICValues);
    CWX_OPTIONAL(GetICValues); CWX_OPTIONAL(VaCreateNestedList); CWX_OPTIONAL(utf8ResetIC);
    CWX_OPTIONAL(SetLocaleModifiers);
#undef CWX_OPTIONAL
    return 1;
}
static int cwx_has_im(const CwxLoop *loop) {
    return loop->api.OpenIM && loop->api.CloseIM && loop->api.CreateIC &&
        loop->api.DestroyIC && loop->api.SetICFocus && loop->api.UnsetICFocus &&
        loop->api.FilterEvent && loop->api.utf8LookupString;
}
static void *cwx_open(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop));
    if (!loop) { cw_fail("Cannot allocate X11 connection"); return NULL; }
    if (!cwx_load(loop)) { if (loop->library) dlclose(loop->library); free(loop); return NULL; }
    loop->display = loop->api.OpenDisplay(NULL);
    if (!loop->display) {
        cw_fail("Cannot open the X11 DISPLAY (use a native X11 or XWayland session)");
        dlclose(loop->library); free(loop); return NULL;
    }
    loop->screen = loop->api.DefaultScreen(loop->display);
    loop->root = loop->api.RootWindow(loop->display, loop->screen);
    loop->visual = loop->api.DefaultVisual(loop->display, loop->screen);
    loop->depth = loop->api.DefaultDepth(loop->display, loop->screen);
    if (!loop->root || !loop->visual || loop->visual->visual_class != 4) {
        cw_fail("Native X11 requires a TrueColor default visual");
        loop->api.CloseDisplay(loop->display); dlclose(loop->library); free(loop); return NULL;
    }
    cwx_begin(loop);
    loop->protocols = loop->api.InternAtom(loop->display, "WM_PROTOCOLS", 0);
    loop->delete_window = loop->api.InternAtom(loop->display, "WM_DELETE_WINDOW", 0);
    loop->utf8 = loop->api.InternAtom(loop->display, "UTF8_STRING", 0);
    loop->title = loop->api.InternAtom(loop->display, "_NET_WM_NAME", 0);
    if (cwx_has_im(loop)) loop->im = cwx_ime_open(loop);
    if (!cwx_end(loop)) {
        if (loop->im) loop->api.CloseIM(loop->im);
        loop->api.CloseDisplay(loop->display); dlclose(loop->library); free(loop); return NULL;
    }
    cwx_scale_open(loop);
    cwx_touch_open(loop);
    cw_desktop_watch(&loop->desktop);
    loop->next_connection = cwx_connections; cwx_connections = loop;
    return loop;
}
static void cwx_release_image(CwxLoop *loop, CwxHost *host) {
    if (host->image) loop->api.DestroyImage(host->image);
    host->image = NULL;
}
static void cwx_destroy(void *state, void *window) {
    CwxLoop *loop = state;
    CwxHost *host = window;
    CwxHost **link = &loop->hosts;
    while (*link && *link != host) link = &(*link)->next;
    if (*link) *link = host->next;
    cw_portal_retire(&loop->portal, host->token);
    cw_desktop_retire(&loop->desktop, host->token);
    cwx_begin(loop);
    cwx_touch_cancel(loop, host);
    cwx_drop_retire(loop, host);
    cwx_clipboard_retire(loop, host);
    cwx_release_image(loop, host);
    cwx_cursor_release(loop, host);
    if (host->cursor) loop->api.FreeCursor(loop->display, host->cursor);
    cwx_ime_retire(loop, host);
    if (host->gc) loop->api.FreeGC(loop->display, host->gc);
    if (host->window) loop->api.DestroyWindow(loop->display, host->window);
    (void)cwx_end(loop);
    free(host);
}
static void cwx_close(void *state) {
    CwxLoop *loop = state;
    CwxLoop **link = &cwx_connections;
    while (*link && *link != loop) link = &(*link)->next_connection;
    if (*link) *link = loop->next_connection;
    cw_portal_close(&loop->portal);
    cw_desktop_close(&loop->desktop);
    cw_pad_close(&loop->gamepads);
    while (loop->hosts) cwx_destroy(loop, loop->hosts);
    cwx_clipboard_dispose(loop);
    free(loop->drop_atoms);
    if (loop->im) loop->api.CloseIM(loop->im);
    if (loop->hidden_cursor) {
        cwx_begin(loop); loop->api.FreeCursor(loop->display, loop->hidden_cursor); (void)cwx_end(loop);
    }
    loop->api.CloseDisplay(loop->display);
    cwx_touch_close(loop);
    if (loop->cursor_library) dlclose(loop->cursor_library);
    dlclose(loop->library);
    free(loop);
}
static int cwx_title(void *state, void *window, const char *title) {
    CwxLoop *loop = state;
    CwxHost *host = window;
    if (!host->window) return cw_fail("X11 window was destroyed");
    size_t length = strlen(title);
    if (length > 1024 * 1024) return cw_fail("Native X11 title exceeds 1 MiB");
    cwx_begin(loop);
    loop->api.StoreName(loop->display, host->window, title);
    loop->api.ChangeProperty(loop->display, host->window, loop->title, loop->utf8, 8, 0,
                             (const unsigned char *)title, (int)length);
    return cwx_end(loop);
}
static void *cwx_create(void *state, const CwConfig *config) {
    CwxLoop *loop = state;
    CwxHost *host = calloc(1, sizeof(*host));
    if (!host) { cw_fail("Cannot allocate X11 window"); return NULL; }
    host->token = config->token;
    host->dark = cwx_dark_mode(loop);
    host->cursor_visible = 1;
    host->width = config->width; host->height = config->height;
    host->x = (config->flags & 8) ? config->x : 0;
    host->y = (config->flags & 8) ? config->y : 0;
    host->visible = (config->flags & 1) != 0;
    host->min_width = config->min_width; host->min_height = config->min_height;
    host->max_width = config->max_width; host->max_height = config->max_height;
    if (!cwx_scale_window(loop, host, config)) { free(host); return NULL; }
    int startup_ok = 1;
    cwx_begin(loop);
    host->window = loop->api.CreateSimpleWindow(loop->display, loop->root, host->x, host->y,
                                               (unsigned)host->width, (unsigned)host->height, 0, 0, 0);
    if (host->window) {
        // Key/button/motion/enter/leave/expose/structure/focus events only.
        host->event_mask = 1L | 2L | 4L | 8L | 16L | 32L | 64L | 32768L | 131072L | 2097152L;
        loop->api.SelectInput(loop->display, host->window, host->event_mask);
        loop->api.SetWMProtocols(loop->display, host->window, &loop->delete_window, 1);
        host->gc = loop->api.CreateGC(loop->display, host->window, 0, NULL);
        CwxSizeHints hints = {0};
        hints.flags = 16L | 32L; // PMinSize / PMaxSize
        hints.min_width = host->min_width ? host->min_width : 1;
        hints.min_height = host->min_height ? host->min_height : 1;
        hints.max_width = host->max_width ? host->max_width : 32768;
        hints.max_height = host->max_height ? host->max_height : 32768;
        if (!(config->flags & 2)) {
            hints.min_width = hints.max_width = host->width;
            hints.min_height = hints.max_height = host->height;
        }
        if (config->flags & 8) { hints.flags |= 4L; hints.x = host->x; hints.y = host->y; }
        loop->api.SetWMNormalHints(loop->display, host->window, &hints);
        if (!(config->flags & 4)) {
            CwxAtom motif = loop->api.InternAtom(loop->display, "_MOTIF_WM_HINTS", 0);
            unsigned long decorations[5] = {2, 0, 0, 0, 0};
            loop->api.ChangeProperty(loop->display, host->window, motif, motif, 32, 0,
                                     (const unsigned char *)decorations, 5);
        }
        if (loop->im) cwx_ime_create(loop, host);
        startup_ok = cwx_initial_state(loop, host, config->flags);
        if (startup_ok && host->visible) {
            loop->api.MapWindow(loop->display, host->window);
            host->ever_mapped = 1;
        }
    }
    int ok = cwx_end(loop);
    if (!ok || !startup_ok || !host->window || !host->gc) {
        cwx_destroy(loop, host); cw_fail("Cannot create a native X11 window"); return NULL;
    }
    host->next = loop->hosts; loop->hosts = host;
    cwx_touch_setup(loop, host);
    if (!cwx_drop_setup(loop, host)) { cwx_destroy(loop, host); return NULL; }
    if (!cwx_title(loop, host, config->title)) { cwx_destroy(loop, host); return NULL; }
    return host;
}
static int cwx_metrics(void *state, void *window, CwMetrics *out) {
    CwxLoop *loop = state;
    CwxHost *host = window;
    if (!host->window) return cw_fail("X11 window was destroyed");
    CwxWindow root, child;
    unsigned width = 0, height = 0, border, depth;
    int x, y;
    cwx_begin(loop);
    int ok = loop->api.GetGeometry(loop->display, host->window, &root, &x, &y, &width, &height, &border, &depth);
    if (ok) ok = loop->api.TranslateCoordinates(loop->display, host->window, loop->root, 0, 0, &x, &y, &child);
    int clean = cwx_end(loop);
    if (!ok || !clean || !width || !height || width > 32768 || height > 32768)
        return cw_fail("Cannot query live X11 window geometry");
    out->width = (int)width; out->height = (int)height;
    out->x = x; out->y = y; out->scale = host->scale > 0.0 ? host->scale : 1.0; out->visible = host->visible; out->maximized = 0;
    cwx_control_metrics(loop, host, out);
    return 1;
}
static int cwx_native(void *state, void *window, uint64_t out[4]) {
    CwxLoop *loop = state;
    CwxHost *host = window;
    if (!host->window) return cw_fail("X11 window was destroyed");
    out[0] = (uint64_t)(uintptr_t)loop->display; out[1] = host->window;
    out[2] = loop->visual->visualid; out[3] = (uint64_t)loop->screen;
    return 1;
}
static int cwx_size(void *state, void *window, int width, int height) {
    CwxLoop *loop = state;
    CwxHost *host = window;
    if (!host->window) return cw_fail("X11 window was destroyed");
    if (width < host->min_width) width = host->min_width;
    if (height < host->min_height) height = host->min_height;
    if (host->max_width && width > host->max_width) width = host->max_width;
    if (host->max_height && height > host->max_height) height = host->max_height;
    cwx_begin(loop);
    // Non-resizable constrains user/WM resizing, not explicit app resizing.
    // Update its fixed hints before requesting a different physical extent.
    if (!host->resizable) {
        CwxSizeHints hints = {0}; hints.flags = 16L | 32L;
        hints.min_width = hints.max_width = width; hints.min_height = hints.max_height = height;
        loop->api.SetWMNormalHints(loop->display, host->window, &hints);
    }
    loop->api.ResizeWindow(loop->display, host->window, (unsigned)width, (unsigned)height);
    return cwx_end(loop);
}
static int cwx_visible(void *state, void *window, int visible) {
    CwxLoop *loop = state;
    CwxHost *host = window;
    if (!host->window) return cw_fail("X11 window was destroyed");
    cwx_begin(loop);
    if (visible) {
        loop->api.MapWindow(loop->display, host->window);
        if (host->modal_parent) for (CwxHost *parent = loop->hosts; parent; parent = parent->next)
            if (parent->token == host->modal_parent) { cwx_ime_focus(loop, parent, 0); cwx_touch_cancel(loop, parent); cwx_cursor_release(loop, parent); }
    } else {
        loop->api.UnmapWindow(loop->display, host->window);
        cwx_ime_focus(loop, host, 0);
        cwx_touch_cancel(loop, host);
        cwx_cursor_release(loop, host);
    }
    if (!cwx_end(loop)) return 0;
    host->visible = visible;
    if (visible) host->ever_mapped = 1;
    if (!visible && loop->focused == host->token) loop->focused = 0;
    return 1;
}
static unsigned long cwx_channel(unsigned char value, unsigned long mask) {
    if (!mask) return 0;
    unsigned shift = 0;
    while (!(mask & 1UL)) { mask >>= 1; ++shift; }
    return (((unsigned long)value * mask + 127UL) / 255UL) << shift;
}
static int cwx_mask(unsigned long mask) {
    if (!mask || mask > UINT32_MAX) return 0;
    while (!(mask & 1UL)) mask >>= 1;
    return (mask & (mask + 1UL)) == 0;
}
static int cwx_fill(CwxImage *image, const uint8_t *rgba, int width, int height, size_t length) {
    if (width <= 0 || height <= 0 || width > 32768 || height > 32768 || !rgba ||
        length != (size_t)width * (size_t)height * 4 || length > CWX_FRAME_LIMIT ||
        image->width != width || image->height != height || !image->data ||
        (image->bits_per_pixel != 16 && image->bits_per_pixel != 24 && image->bits_per_pixel != 32) ||
        (image->byte_order != 0 && image->byte_order != 1) ||
        image->bytes_per_line < width * (image->bits_per_pixel / 8) ||
        !cwx_mask(image->red_mask) || !cwx_mask(image->green_mask) || !cwx_mask(image->blue_mask) ||
        (image->red_mask & image->green_mask) || (image->red_mask & image->blue_mask) ||
        (image->green_mask & image->blue_mask)) return cw_fail("Unsupported or invalid X11 software framebuffer layout");
    int bytes = image->bits_per_pixel / 8;
    for (int y = 0; y < height; ++y) {
        unsigned char *dst = (unsigned char *)image->data + (size_t)y * (size_t)image->bytes_per_line;
        const uint8_t *src = rgba + (size_t)y * (size_t)width * 4;
        for (int x = 0; x < width; ++x) {
            unsigned alpha = src[3];
            unsigned long pixel = cwx_channel((unsigned char)((src[0] * alpha + 127) / 255), image->red_mask) |
                cwx_channel((unsigned char)((src[1] * alpha + 127) / 255), image->green_mask) |
                cwx_channel((unsigned char)((src[2] * alpha + 127) / 255), image->blue_mask);
            for (int byte = 0; byte < bytes; ++byte) {
                int shift = (image->byte_order ? bytes - 1 - byte : byte) * 8;
                dst[x * bytes + byte] = (unsigned char)(pixel >> shift);
            }
            src += 4;
        }
    }
    return 1;
}
static int cwx_present(void *state, void *window, int width, int height, const uint8_t *rgba, size_t length) {
    CwxLoop *loop = state;
    CwxHost *host = window;
    CwMetrics live = {0};
    if (!cwx_metrics(loop, host, &live)) return 0;
    if (width != live.width || height != live.height) return cw_fail("RGBA frame no longer matches the X11 client area");
    if (!host->image || host->image->width != width || host->image->height != height) {
        cwx_release_image(loop, host);
        host->image = loop->api.CreateImage(loop->display, loop->visual, (unsigned)loop->depth,
                                           2, 0, NULL, (unsigned)width, (unsigned)height, 32, 0);
        if (!host->image) return cw_fail("Cannot create X11 software framebuffer");
        if (host->image->bytes_per_line <= 0 ||
            (size_t)host->image->bytes_per_line > CWX_FRAME_LIMIT / (size_t)height) {
            cwx_release_image(loop, host); return cw_fail("X11 software framebuffer exceeds 256 MiB");
        }
        host->image->data = calloc((size_t)height, (size_t)host->image->bytes_per_line);
        if (!host->image->data) { cwx_release_image(loop, host); return cw_fail("Cannot allocate X11 software framebuffer"); }
    }
    if (!cwx_fill(host->image, rgba, width, height, length)) return 0;
    cwx_begin(loop);
    loop->api.PutImage(loop->display, host->window, host->gc, host->image, 0, 0, 0, 0,
                       (unsigned)width, (unsigned)height);
    return cwx_end(loop);
}
static CwxHost *cwx_find(CwxLoop *loop, CwxWindow window) {
    for (CwxHost *host = loop->hosts; host; host = host->next) if (host->window == window) return host;
    return NULL;
}
static unsigned cwx_modifiers(unsigned state) {
    return ((state & 1) ? 1u : 0u) | ((state & 4) ? 2u : 0u) | ((state & 8) ? 4u : 0u) |
        ((state & 64) ? 8u : 0u) | ((state & 2) ? 16u : 0u) | ((state & 16) ? 32u : 0u);
}
static int cwx_queue(CwxLoop *loop, CwEvent event) {
    if (loop->count == CWX_QUEUE) return cw_fail("Native X11 event queue overflow");
    loop->queue[(loop->read + loop->count) % CWX_QUEUE] = event;
    ++loop->count;
    return 1;
}
#include "host_x11_scale.h"
#include "host_x11_text.h"
#include "host_x11_ime.h"
#include "host_x11_touch.h"

static void cwx_decode(CwxLoop *loop, CwxEvent *native) {
    if (cwx_scale_event(loop, native)) return;
    if (cwx_touch_event(loop, native)) return;
    if (cwx_clipboard_event(loop, native) || cwx_drop_event(loop, native)) return;
    CwxWindow window = native->any.window;
    if (native->type == 22) window = native->configure.window;
    if (native->type == 17) window = native->destroy.window;
    if (native->type == 18) window = native->unmap.window;
    if (native->type == 19) window = native->map.window;
    CwxHost *host = cwx_find(loop, window);
    if (!host) return;
    if ((native->type >= 2 && native->type <= 8) && (!host->visible || !cwx_accepts_input(loop, host))) return;
    CwEvent event = {0}; event.window = host->token;
    switch (native->type) {
    case 2: case 3:
        if (native->type == 3 && loop->api.Pending(loop->display)) {
            CwxEvent next = {0}; loop->api.PeekEvent(loop->display, &next);
            if (next.type == 2 && next.key.window == native->key.window &&
                next.key.time == native->key.time && next.key.keycode == native->key.keycode) {
                host->repeated_key = native->key.keycode; host->repeated_time = native->key.time; return;
            }
        }
        event.kind = CW_KEY; event.a = native->type == 2;
        event.b = event.a && host->repeated_key == native->key.keycode && host->repeated_time == native->key.time;
        host->repeated_key = 0; host->repeated_time = 0;
        event.code = (uint32_t)loop->api.LookupKeysym(&native->key, 0);
        event.scan = native->key.keycode; event.modifiers = cwx_modifiers(native->key.state);
        (void)cwx_queue(loop, event);
        if (event.a && !(native->key.state & (4u | 8u | 64u))) cwx_text(loop, host, &native->key);
        return;
    case 4: case 5: {
        unsigned button = native->button.button;
        event.modifiers = cwx_modifiers(native->button.state);
        if (button >= 4 && button <= 7) {
            if (native->type == 5) return;
            event.kind = CW_WHEEL;
            if (button <= 5) event.y = button == 4 ? 1.0 : -1.0;
            else event.x = button == 6 ? -1.0 : 1.0;
        } else {
            if (native->type == 4 && button == 1 && cwx_frame_press(loop, host, native->button.x, native->button.y,
                    native->button.x_root, native->button.y_root, native->button.time)) return;
            event.kind = CW_BUTTON; event.b = native->type == 4;
            event.a = button == 8 ? 4 : button == 9 ? 5 : (int)button;
        }
        break;
    }
    case 6: event.kind = CW_MOTION; event.x = native->motion.x; event.y = native->motion.y; break;
    case 7: event.kind = CW_ENTER; break;
    case 8: event.kind = CW_LEAVE; break;
    case 9: case 10:
        event.kind = CW_FOCUS; event.a = native->type == 9;
        if (event.a) loop->focused = host->token;
        else if (loop->focused == host->token) loop->focused = 0;
        if (!event.a) { cwx_cursor_release(loop, host); cwx_touch_cancel(loop, host); }
        cwx_ime_focus(loop, host, event.a);
        break;
    case 12:
        event.kind = CW_REDRAW;
        if (host->image) loop->api.PutImage(loop->display, host->window, host->gc, host->image, 0, 0, 0, 0,
                                           (unsigned)host->image->width, (unsigned)host->image->height);
        break;
    case 17:
        event.kind = CW_DESTROYED;
        if (loop->focused == host->token) loop->focused = 0;
        cw_portal_retire(&loop->portal, host->token);
        cwx_drop_cancel(loop, host);
        cw_drag_end(&host->drag);
        cw_desktop_retire(&loop->desktop, host->token);
        cwx_touch_cancel(loop, host);
        cwx_ime_retire(loop, host);
        cwx_clipboard_retire(loop, host);
        cwx_cursor_release(loop, host);
        host->window = 0; host->visible = 0;
        break;
    case 18:
        host->visible = 0;
        if (loop->focused == host->token) loop->focused = 0;
        host->repeated_key = 0; host->repeated_time = 0;
        cwx_ime_focus(loop, host, 0); cwx_touch_cancel(loop, host);
        cwx_cursor_release(loop, host); cwx_drop_inactive(loop, host);
        return;
    case 19: host->visible = 1; return;
    case 22: {
        CwxConfigureEvent *c = &native->configure;
        cwx_scale_configure(loop, host, c->width, c->height, c->serial);
        if (c->width > 0 && c->height > 0 && c->width <= 32768 && c->height <= 32768 &&
            (c->width != host->width || c->height != host->height)) {
            host->width = c->width; host->height = c->height; cwx_release_image(loop, host);
            CwEvent resized = {0}; resized.window = host->token; resized.kind = CW_RESIZED;
            resized.a = c->width; resized.b = c->height; (void)cwx_queue(loop, resized);
        }
        // ICCCM: real ConfigureNotify uses parent coordinates, which are not
        // global under a reparenting WM. Synthetic events already use root
        // coordinates (our client border is zero). Never relabel frame-relative
        // coordinates as the public global position.
        int x = c->x, y = c->y;
        CwxWindow child = 0;
        if (!c->send_event && !loop->api.TranslateCoordinates(loop->display, host->window, loop->root, 0, 0, &x, &y, &child)) return;
        if (x == host->x && y == host->y) return;
        host->x = x; host->y = y; event.kind = CW_MOVED; event.a = x; event.b = y;
        break;
    }
    case 33:
        if (native->client.message_type != loop->protocols || native->client.format != 32 ||
            (CwxAtom)native->client.data.l[0] != loop->delete_window) return;
        event.kind = CW_CLOSE; break;
    default: return;
    }
    (void)cwx_queue(loop, event);
}
// Every path that services X events also services the IM filter. Clipboard
// transfers must not lose composition messages while waiting for selection data.
static void cwx_dispatch(CwxLoop *loop, CwxEvent *event) {
    if (event->type == 2 || event->type == 3) {
        CwxHost *host = cwx_find(loop, event->key.window);
        if (host && (!host->visible || !cwx_accepts_input(loop, host))) return;
    }
    if (loop->im && loop->api.FilterEvent(event, 0)) return;
    cwx_decode(loop, event);
}
#include "host_x11_clipboard.h"
#include "host_x11_drop.h"
#include "host_x11_controls.h"
#include "host_x11_frame.h"

static int cwx_dialog(void *state, void *owner, uint32_t request, int kind,
        const char *filters, size_t length, const char *location) {
    CwxLoop *loop = state; CwxHost *host = owner;
    if (!host->window) return cw_fail("X11 dialog owner was destroyed");
    char parent[64];
    snprintf(parent, sizeof(parent), "x11:%lx", host->window);
    return cw_portal_dialog(&loop->portal, host->token, parent, request, kind, filters, length, location);
}

static uint64_t cwx_gamepad_focus(CwxLoop *loop) {
    for (CwxHost *host = loop->hosts; host; host = host->next)
        if (host->token == loop->focused && host->window && host->visible && cwx_accepts_input(loop, host)) return host->token;
    return 0;
}
static int cwx_poll(void *state, CwEvent *out) {
    CwxLoop *loop = state;
    cwx_expire_sends(loop);
    if (!loop->count) {
        cwx_begin(loop);
        cwx_drop_expire(loop, cwx_milliseconds());
        unsigned budget = 0;
        while (budget++ < 512 && loop->count < CWX_QUEUE - 2 && loop->api.Pending(loop->display)) {
            CwxEvent event = {0}; loop->api.NextEvent(loop->display, &event);
            cwx_dispatch(loop, &event);
        }
        if (!cwx_end(loop)) return -1;
    }
    if (!loop->count) {
        if (loop->text_failed) { loop->text_failed = 0; return -1; }
        for (CwxHost *host = loop->hosts; host; host = host->next)
            if (cw_drag_next(&host->drag, host->token, out) ||
                cw_desktop_theme(&loop->desktop, &host->dark, host->token, out)) return 1;
        if (cwx_drop_next(loop, out)) return 1;
        if (cw_desktop_poll(&loop->desktop, out)) return 1;
        if (cw_portal_poll(&loop->portal, out)) return 1;
        return cw_pad_next(&loop->gamepads, cwx_milliseconds() * UINT64_C(1000000), cwx_gamepad_focus(loop), out);
    }
    return cwx_text_next(loop, out);
}
static int cwx_dark_mode(void *state) {
    return cw_desktop_dark(&((const CwxLoop *)state)->desktop, cw_linux_dark_mode());
}
static int cwx_geometry(void *state, void *owner, int32_t out[5]) {
    CwxLoop *loop = state; CwxHost *host = owner;
    if (!host->window) return cw_fail("X11 window was destroyed");
    CwMetrics m = {0};
    if (!cwx_metrics(state, owner, &m)) return 0;
    int32_t flags = CW_GEOM_POSITION;
    cwx_begin(loop);
    CwxAtom st = loop->api.InternAtom(loop->display, "_NET_WM_STATE", 0);
    if (m.maximized) flags |= CW_GEOM_MAXIMIZED;
    if (cwx_atom_list(loop, host->window, st, loop->api.InternAtom(loop->display, "_NET_WM_STATE_FULLSCREEN", 0), 0))
        flags |= CW_GEOM_FULLSCREEN;
    if (cwx_atom_list(loop, host->window, st, loop->api.InternAtom(loop->display, "_NET_WM_STATE_ABOVE", 0), 0))
        flags |= CW_GEOM_TOPMOST;
    if (cwx_atom_list(loop, host->window, st, loop->api.InternAtom(loop->display, "_NET_WM_STATE_HIDDEN", 0), 0))
        flags |= CW_GEOM_MINIMIZED;
    (void)cwx_end(loop);
    out[0] = m.x; out[1] = m.y; out[2] = m.width; out[3] = m.height; out[4] = flags;
    return 1;
}
static int cwx_set_icon(void *state, void *owner, int32_t size, const uint8_t *rgba, size_t length) {
    CwxLoop *loop = state; CwxHost *host = owner;
    if (!host->window || size <= 0 || size > 256 || !rgba || length != (size_t)size * (size_t)size * 4u)
        return cw_fail("Invalid X11 window icon");
    size_t count = 2u + (size_t)size * (size_t)size;
    unsigned long *data = calloc(count, sizeof(unsigned long));
    if (!data) return cw_fail("Out of memory for X11 window icon");
    data[0] = (unsigned long)size; data[1] = (unsigned long)size;
    for (size_t i = 0; i < (size_t)size * (size_t)size; ++i) {
        unsigned long r = rgba[i * 4u], g = rgba[i * 4u + 1u], b = rgba[i * 4u + 2u], a = rgba[i * 4u + 3u];
        data[2u + i] = (a << 24) | (r << 16) | (g << 8) | b;
    }
    cwx_begin(loop);
    CwxAtom icon = loop->api.InternAtom(loop->display, "_NET_WM_ICON", 0);
    CwxAtom card = loop->api.InternAtom(loop->display, "CARDINAL", 0);
    loop->api.ChangeProperty(loop->display, host->window, icon, card, 32, 0, (const unsigned char *)data, (int)count);
    free(data);
    return cwx_end(loop);
}
static const CwBackend *cw_x11_backend(void) {
    static const CwBackend api = {
        CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE | CW_CAP_POINTER | CW_CAP_KEYBOARD | CW_CAP_TEXT | CW_CAP_PREEDIT | CW_CAP_CLIPBOARD | CW_CAP_DROP | CW_CAP_DIALOGS | CW_CAP_CURSOR | CW_CAP_MANAGE | CW_CAP_GAMEPAD | CW_CAP_TOUCH | CW_CAP_HIDPI |
            CW_CAP_TRAY | CW_CAP_IMAGE | CW_CAP_MESSAGE | CW_CAP_DRAG | CW_CAP_THEME | CW_CAP_HIT_REGIONS,
        cwx_open, cwx_close, cwx_create, cwx_destroy, cwx_metrics, cwx_native,
        cwx_title, cwx_size, cwx_visible, cwx_present, cwx_poll,
        cwx_clipboard_get, cwx_clipboard_set, cwx_edit, cwx_dialog, NULL, cwx_cursor, cwx_manage, NULL, NULL,
        cwx_dark_mode, cwx_geometry, cwx_set_icon, cwx_set_hit_regions, NULL,
        cwx_image_get, cwx_image_set, cwx_message, cwx_tray
    };
    return &api;
}
#endif
