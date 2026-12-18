// AppKit host for the private window transport. Included once by carrot_window.c.
// This is C11: the compiler's native-source allowlist does not run Objective-C
// compilers or project scripts. Only Apple's system frameworks are loaded.
#ifndef CARROT_WINDOW_HOST_COCOA_H
#define CARROT_WINDOW_HOST_COCOA_H
#include "window_state.h"
#include <dlfcn.h>
#include <limits.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

_Static_assert(sizeof(void *) == 8 && sizeof(long) == 8, "Cocoa host requires the macOS 64-bit ABI");
typedef void *CwCocoaId;
typedef void *CwCocoaSel;
typedef struct { double x, y; } CwCocoaPoint;
typedef struct { double width, height; } CwCocoaSize;
typedef struct { CwCocoaPoint origin; CwCocoaSize size; } CwCocoaRect;
typedef struct { unsigned long location, length; } CwCocoaRange;
#ifndef CW_COCOA_USE_STRET
#if defined(__x86_64__) && !defined(__aarch64__)
#define CW_COCOA_USE_STRET 1
#else
#define CW_COCOA_USE_STRET 0
#endif
#endif
#define CW_COCOA_NOT_FOUND ULONG_MAX
#define CW_COCOA_QUEUE_LIMIT 4096u
#define CW_COCOA_TEXT_LIMIT (1024u * 1024u)

typedef struct CwCocoaRuntime {
    void *objc, *appkit, *quartz, *stack_block;
    void *(*block_copy)(const void *);
    void (*block_release)(const void *);
    CwCocoaId (*get_class)(const char *);
    CwCocoaSel (*selector)(const char *);
    void (*send)(void);
    void (*stret)(void);
    CwCocoaId (*allocate_class)(CwCocoaId, const char *, size_t);
    unsigned char (*add_ivar)(CwCocoaId, const char *, size_t, unsigned char, const char *);
    unsigned char (*add_method)(CwCocoaId, CwCocoaSel, void (*)(void), const char *);
    void (*register_class)(CwCocoaId);
    void (*dispose_class)(CwCocoaId);
    void *(*get_ivar)(CwCocoaId, const char *, void **);
    void *(*set_ivar)(CwCocoaId, const char *, void *);
    CwCocoaId (*get_protocol)(const char *);
    unsigned char (*add_protocol)(CwCocoaId, CwCocoaId);
    CwCocoaId window_class, view_class, delegate_class, run_mode, rgb;
    int application_launched;
} CwCocoaRuntime;
static CwCocoaRuntime cw_cocoa_runtime;

typedef struct CwCocoaWindow CwCocoaWindow;
typedef struct CwCocoaGamepads CwCocoaGamepads;
typedef struct CwCocoaTouchState CwCocoaTouchState;
typedef struct CwCocoaDialog CwCocoaDialog;
typedef struct CwCocoaLoop {
    CwCocoaId app;
    CwCocoaWindow *windows;
    CwCocoaGamepads *gamepads;
    CwCocoaDialog *dialogs;
    CwEvent *events;
    size_t read, count, capacity;
    int failed, closing, cursor_hidden;
    uint64_t cursor_owner;
} CwCocoaLoop;
struct CwCocoaWindow {
    CwCocoaLoop *loop;
    CwCocoaWindow *next;
    CwCocoaTouchState *touch;
    CwCocoaId window, view, delegate, tracking, marked, metal, cursor;
    uint64_t token;
    uint8_t *pixels;
    size_t pixel_length;
    int pixel_width, pixel_height, live, editing;
    int cursor_visible, pointer_inside, fullscreen_desired, fullscreen_transition, initial_fullscreen;
    double scale;
    CwCocoaRange selection;
    CwCocoaRect caret;
    CwCocoaSize minimum, maximum;
    unsigned char keys[128];
    CwHitMap hits;
    CwDrag drag;
    int dark; // last reported theme, -1 unknown
    int hit_role; // region that took the current left press
    CwCocoaPoint hit_start;
    CwCocoaRect hit_frame;
    CwCocoaId tray;
    const CwTray *tray_model; // borrowed from the common registry until HIDE
    int tray_dirty;
};
static CwCocoaLoop *cw_cocoa_active;
static CwBackend cw_cocoa_api;
static void cw_cocoa_cancel_dialogs(CwCocoaLoop *loop, uint64_t owner);
static void cw_cocoa_touch_cancel_recognizer(CwCocoaWindow *host);
static void cw_cocoa_cursor_sync(CwCocoaWindow *host, int inside);
static void cw_cocoa_cursor_rects(CwCocoaId self, CwCocoaSel command);
static void cw_cocoa_start_initial_fullscreen(CwCocoaWindow *host);
static int cw_cocoa_hit_mouse(CwCocoaWindow *host, CwCocoaSel command, CwCocoaId input);
static int cw_cocoa_drag_next(CwCocoaLoop *loop, CwEvent *out);
static void cw_cocoa_theme_set(CwCocoaLoop *loop, int dark);
static int cw_cocoa_dark_mode(void *opaque);
static void cw_cocoa_tray_menu(CwCocoaWindow *host);
static void cw_cocoa_tray_chosen(CwCocoaId self, CwCocoaSel command, CwCocoaId sender);
static void cw_cocoa_tray_retire(CwCocoaWindow *host);
static void cw_cocoa_fullscreen(CwCocoaId self, CwCocoaSel command, CwCocoaId notification);

// objc_msgSend is always cast to the exact method ABI, including floating-point
// and struct arguments. NSRect returns use stret on x86_64, never on arm64.
#define CW_COCOA_SEND(type) ((type)cw_cocoa_runtime.send)
static CwCocoaSel cw_cocoa_sel(const char *name) { return cw_cocoa_runtime.selector(name); }
static CwCocoaId cw_cocoa_id(CwCocoaId object, const char *name) {
    return CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel))(object, cw_cocoa_sel(name));
}
static CwCocoaId cw_cocoa_id1(CwCocoaId object, const char *name, CwCocoaId value) {
    return CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(object, cw_cocoa_sel(name), value);
}
static void cw_cocoa_void(CwCocoaId object, const char *name) {
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel))(object, cw_cocoa_sel(name));
}
static void cw_cocoa_object(CwCocoaId object, const char *name, CwCocoaId value) {
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(object, cw_cocoa_sel(name), value);
}
static void cw_cocoa_bool(CwCocoaId object, const char *name, int value) {
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, unsigned char))(object, cw_cocoa_sel(name), (unsigned char)!!value);
}
static unsigned char cw_cocoa_boolean(CwCocoaId object, const char *name) {
    return CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel))(object, cw_cocoa_sel(name));
}
static unsigned long cw_cocoa_number(CwCocoaId object, const char *name) {
    return CW_COCOA_SEND(unsigned long (*)(CwCocoaId, CwCocoaSel))(object, cw_cocoa_sel(name));
}
static double cw_cocoa_double(CwCocoaId object, const char *name) {
    return CW_COCOA_SEND(double (*)(CwCocoaId, CwCocoaSel))(object, cw_cocoa_sel(name));
}
static CwCocoaRect cw_cocoa_rect(CwCocoaId object, const char *name) {
    CwCocoaRect result = {0};
    if (!object) return result;
#if CW_COCOA_USE_STRET
    ((void (*)(CwCocoaRect *, CwCocoaId, CwCocoaSel))cw_cocoa_runtime.stret)(&result, object, cw_cocoa_sel(name));
#else
    result = CW_COCOA_SEND(CwCocoaRect (*)(CwCocoaId, CwCocoaSel))(object, cw_cocoa_sel(name));
#endif
    return result;
}
static CwCocoaRect cw_cocoa_convert_rect(CwCocoaId object, const char *name, CwCocoaRect rect) {
#if CW_COCOA_USE_STRET
    CwCocoaRect result;
    ((void (*)(CwCocoaRect *, CwCocoaId, CwCocoaSel, CwCocoaRect))cw_cocoa_runtime.stret)(&result, object, cw_cocoa_sel(name), rect);
    return result;
#else
    return CW_COCOA_SEND(CwCocoaRect (*)(CwCocoaId, CwCocoaSel, CwCocoaRect))(object, cw_cocoa_sel(name), rect);
#endif
}
static CwCocoaId cw_cocoa_pool(void) {
    return cw_cocoa_id(cw_cocoa_runtime.get_class("NSAutoreleasePool"), "new");
}
static CwCocoaId cw_cocoa_string(const char *text, size_t length) {
    CwCocoaId object = cw_cocoa_id(cw_cocoa_runtime.get_class("NSString"), "alloc");
    return CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, const void *, unsigned long, unsigned long))(
        object, cw_cocoa_sel("initWithBytes:length:encoding:"), text, (unsigned long)length, 4ul);
}
static CwCocoaWindow *cw_cocoa_host(CwCocoaId object) {
    CwCocoaWindow *host = NULL;
    if (object) cw_cocoa_runtime.get_ivar(object, "_carrotHost", (void **)&host);
    return host && host->live ? host : NULL;
}
static int cw_cocoa_error(CwCocoaLoop *loop, const char *text) {
    if (loop) loop->failed = 1;
    return cw_fail(text);
}
static int cw_cocoa_reserve(CwCocoaLoop *loop, size_t additional) {
    if (additional > CW_COCOA_QUEUE_LIMIT - loop->count)
        return cw_cocoa_error(loop, "AppKit event queue is full; event batch was not accepted");
    if (loop->read && loop->read + loop->count + additional > loop->capacity) {
        memmove(loop->events, loop->events + loop->read, loop->count * sizeof(CwEvent));
        loop->read = 0;
    }
    if (loop->read + loop->count + additional <= loop->capacity) return 1;
    size_t needed = loop->count + additional;
    size_t capacity = loop->capacity ? loop->capacity * 2u : 32u;
    if (capacity < needed) capacity = needed;
    if (capacity > CW_COCOA_QUEUE_LIMIT) capacity = CW_COCOA_QUEUE_LIMIT;
    CwEvent *events = realloc(loop->events, capacity * sizeof(CwEvent));
    if (!events) return cw_cocoa_error(loop, "Could not allocate AppKit event queue");
    loop->events = events;
    loop->capacity = capacity;
    return 1;
}
static void cw_cocoa_queue(CwCocoaWindow *host, CwEvent event) {
    if (!host || !host->live || host->loop->closing) return;
    event.window = host->token;
    if (cw_cocoa_reserve(host->loop, 1)) host->loop->events[host->loop->read + host->loop->count++] = event;
}
static size_t cw_cocoa_utf8_prefix(const char *text, size_t length, size_t limit) {
    if (limit >= length) return length;
    while (limit && ((unsigned char)text[limit] & 0xc0u) == 0x80u) --limit;
    return limit;
}
static int cw_cocoa_utf16_byte(const char *text, size_t length, unsigned long offset) {
    size_t index = 0;
    unsigned long units = 0;
    while (index < length && units < offset) {
        unsigned char byte = (unsigned char)text[index];
        size_t width = byte < 0x80u ? 1u : byte < 0xe0u ? 2u : byte < 0xf0u ? 3u : 4u;
        unsigned long step = width == 4u ? 2ul : 1ul;
        if (width > length - index || offset - units < step) break;
        index += width;
        units += step;
    }
    return (int)index;
}
static unsigned cw_cocoa_modifiers(unsigned long flags) {
    return ((flags & (1ul << 17)) ? 1u : 0u) | ((flags & (1ul << 18)) ? 2u : 0u)
        | ((flags & (1ul << 19)) ? 4u : 0u) | ((flags & (1ul << 20)) ? 8u : 0u)
        | ((flags & (1ul << 16)) ? 16u : 0u);
    // NSEvent's NumericPad bit identifies a keypad key, not Num Lock state.
}
static int cw_cocoa_extent(double value) {
    if (!isfinite(value) || value <= 0.0) return 0;
    if (value >= (double)INT_MAX) return INT_MAX;
    return (int)floor(value + 0.5);
}
static int cw_cocoa_position(double value) {
    if (!isfinite(value)) return 0;
    if (value <= (double)INT_MIN) return INT_MIN;
    if (value >= (double)INT_MAX) return INT_MAX;
    return (int)floor(value + 0.5);
}
static int cw_cocoa_frame_size(int width, int height, size_t length, size_t *bytes) {
    if (width <= 0 || height <= 0 || (size_t)width > SIZE_MAX / 4u / (size_t)height) return 0;
    *bytes = (size_t)width * (size_t)height * 4u;
    return *bytes == length;
}
static int cw_cocoa_copy_frame(CwCocoaWindow *host, int width, int height, const uint8_t *rgba, size_t length) {
    size_t bytes = 0;
    if (!rgba || !cw_cocoa_frame_size(width, height, length, &bytes)) return cw_fail("Invalid AppKit RGBA frame extent or byte count");
    if (host->pixel_length != bytes) {
        uint8_t *pixels = realloc(host->pixels, bytes);
        if (!pixels) return cw_fail("Could not allocate AppKit RGBA frame");
        host->pixels = pixels; host->pixel_length = bytes;
    }
    // Native hosts are opaque. Match the shared straight-RGBA-on-black policy.
    for (size_t i = 0; i < bytes; i += 4u) {
        unsigned alpha = rgba[i + 3u];
        host->pixels[i] = (uint8_t)(((unsigned)rgba[i] * alpha + 127u) / 255u);
        host->pixels[i + 1u] = (uint8_t)(((unsigned)rgba[i + 1u] * alpha + 127u) / 255u);
        host->pixels[i + 2u] = (uint8_t)(((unsigned)rgba[i + 2u] * alpha + 127u) / 255u);
        host->pixels[i + 3u] = 255u;
    }
    host->pixel_width = width; host->pixel_height = height;
    return 1;
}
static CwCocoaPoint cw_cocoa_backing_point(CwCocoaWindow *host, CwCocoaPoint point) {
    point = CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel, CwCocoaPoint, CwCocoaId))(
        host->view, cw_cocoa_sel("convertPoint:fromView:"), point, NULL);
    return CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel, CwCocoaPoint))(
        host->view, cw_cocoa_sel("convertPointToBacking:"), point);
}
static CwCocoaPoint cw_cocoa_point(CwCocoaWindow *host, CwCocoaId event) {
    return cw_cocoa_backing_point(host, CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel))(event, cw_cocoa_sel("locationInWindow")));
}
static CwEvent cw_cocoa_input(CwCocoaWindow *host, CwCocoaId event, int kind) {
    CwEvent output = {0};
    CwCocoaPoint point = cw_cocoa_point(host, event);
    output.kind = kind;
    output.modifiers = cw_cocoa_modifiers(cw_cocoa_number(event, "modifierFlags"));
    output.x = point.x;
    output.y = point.y;
    return output;
}

static unsigned char cw_cocoa_yes(CwCocoaId self, CwCocoaSel command) {
    (void)self; (void)command; return 1;
}
static unsigned char cw_cocoa_first_mouse(CwCocoaId self, CwCocoaSel command, CwCocoaId event) {
    (void)self; (void)command; (void)event; return 1;
}
static unsigned char cw_cocoa_should_close(CwCocoaId self, CwCocoaSel command, CwCocoaId window) {
    (void)command; (void)window;
    CwCocoaWindow *host = cw_cocoa_host(self);
    CwEvent event = {0}; event.kind = CW_CLOSE;
    cw_cocoa_queue(host, event);
    return 0; // The app decides whether its unsaved document may close.
}
static void cw_cocoa_resize(CwCocoaId self, CwCocoaSel command, CwCocoaId notification) {
    (void)command; (void)notification;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return;
    CwCocoaRect bounds = cw_cocoa_rect(host->view, "bounds");
    CwCocoaRect backing = cw_cocoa_convert_rect(host->view, "convertRectToBacking:", bounds);
    CwEvent event = {0}; event.kind = CW_RESIZED;
    event.a = cw_cocoa_extent(backing.size.width); event.b = cw_cocoa_extent(backing.size.height);
    cw_cocoa_queue(host, event);
    if (host->metal) {
        double scale = cw_cocoa_double(host->window, "backingScaleFactor");
        CwCocoaSize size = backing.size;
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, double))(host->metal, cw_cocoa_sel("setContentsScale:"), scale);
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(host->metal, cw_cocoa_sel("setDrawableSize:"), size);
    }
}
static CwCocoaId cw_cocoa_first_screen(void) {
    CwCocoaId screens = cw_cocoa_id(cw_cocoa_runtime.get_class("NSScreen"), "screens");
    if (!screens || !cw_cocoa_number(screens, "count")) return NULL;
    return CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned long))(
        screens, cw_cocoa_sel("objectAtIndex:"), 0ul);
}
static double cw_cocoa_screen_top(void) {
    CwCocoaRect frame = cw_cocoa_rect(cw_cocoa_first_screen(), "frame");
    return frame.origin.y + frame.size.height;
}
static void cw_cocoa_move(CwCocoaId self, CwCocoaSel command, CwCocoaId notification) {
    (void)command; (void)notification;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return;
    CwCocoaRect frame = cw_cocoa_rect(host->window, "frame");
    CwEvent event = {0}; event.kind = CW_MOVED;
    event.a = cw_cocoa_position(frame.origin.x);
    event.b = cw_cocoa_position(cw_cocoa_screen_top() - frame.origin.y - frame.size.height);
    cw_cocoa_queue(host, event);
}
static void cw_cocoa_focus(CwCocoaId self, CwCocoaSel command, CwCocoaId notification) {
    (void)notification;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return;
    CwEvent event = {0}; event.kind = CW_FOCUS;
    event.a = command == cw_cocoa_sel("windowDidBecomeKey:");
    if (!event.a) {
        memset(host->keys, 0, sizeof(host->keys));
        cw_cocoa_touch_cancel_recognizer(host);
        int inside = host->pointer_inside; cw_cocoa_cursor_sync(host, 0); host->pointer_inside = inside;
    }
    else cw_cocoa_cursor_sync(host, host->pointer_inside);
    cw_cocoa_queue(host, event);
}
static void cw_cocoa_backing(CwCocoaId self, CwCocoaSel command, CwCocoaId notification) {
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return;
    double scale = cw_cocoa_double(host->window, "backingScaleFactor");
    if (isfinite(scale) && scale > 0.0 && scale != host->scale) {
        host->scale = scale;
        CwEvent event = {0}; event.kind = CW_SCALE; event.x = scale;
        CwCocoaRect bounds = cw_cocoa_convert_rect(host->view, "convertRectToBacking:", cw_cocoa_rect(host->view, "bounds"));
        event.a = cw_cocoa_extent(bounds.size.width); event.b = cw_cocoa_extent(bounds.size.height);
        cw_cocoa_queue(host, event);
    }
    cw_cocoa_resize(self, command, notification);
}
static void cw_cocoa_redraw(CwCocoaId self, CwCocoaSel command, CwCocoaId notification) {
    (void)command; (void)notification;
    CwEvent event = {0}; event.kind = CW_REDRAW;
    cw_cocoa_queue(cw_cocoa_host(self), event);
}
static void cw_cocoa_mouse(CwCocoaId self, CwCocoaSel command, CwCocoaId input) {
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host || cw_cocoa_hit_mouse(host, command, input)) return;
    int kind = command == cw_cocoa_sel("mouseEntered:") ? CW_ENTER
        : command == cw_cocoa_sel("mouseExited:") ? CW_LEAVE
        : command == cw_cocoa_sel("scrollWheel:") ? CW_WHEEL : CW_MOTION;
    if (command == cw_cocoa_sel("mouseDown:") || command == cw_cocoa_sel("mouseUp:")
        || command == cw_cocoa_sel("rightMouseDown:") || command == cw_cocoa_sel("rightMouseUp:")
        || command == cw_cocoa_sel("otherMouseDown:") || command == cw_cocoa_sel("otherMouseUp:")) kind = CW_BUTTON;
    CwEvent event = cw_cocoa_input(host, input, kind);
    if (kind == CW_ENTER) cw_cocoa_cursor_sync(host, 1);
    else if (kind == CW_LEAVE) cw_cocoa_cursor_sync(host, 0);
    else if (kind == CW_MOTION) {
        CwCocoaRect backing = cw_cocoa_convert_rect(host->view, "convertRectToBacking:", cw_cocoa_rect(host->view, "bounds"));
        cw_cocoa_cursor_sync(host, event.x >= 0.0 && event.y >= 0.0 && event.x < backing.size.width && event.y < backing.size.height);
    }
    if (kind == CW_BUTTON) {
        unsigned long button = cw_cocoa_number(input, "buttonNumber");
        event.a = button == 0 ? 1 : button == 1 ? 3 : button == 2 ? 2 : button == 3 ? 4 : button == 4 ? 5 : 0;
        event.b = command == cw_cocoa_sel("mouseDown:") || command == cw_cocoa_sel("rightMouseDown:") || command == cw_cocoa_sel("otherMouseDown:");
        if (!event.a) return;
    } else if (kind == CW_WHEEL) {
        event.a = cw_cocoa_boolean(input, "hasPreciseScrollingDeltas");
        double scale = event.a ? cw_cocoa_double(host->window, "backingScaleFactor") : 1.0;
        event.x = cw_cocoa_double(input, "scrollingDeltaX") * scale;
        event.y = cw_cocoa_double(input, "scrollingDeltaY") * scale;
    }
    cw_cocoa_queue(host, event);
}
static void cw_cocoa_flags(CwCocoaWindow *host, CwEvent event, unsigned long raw_flags) {
    unsigned bit = event.code == 0x38 || event.code == 0x3c ? 1u
        : event.code == 0x3b || event.code == 0x3e ? 2u
        : event.code == 0x3a || event.code == 0x3d ? 4u
        : event.code == 0x37 || event.code == 0x36 ? 8u : 0u;
    if (event.code == 0x39) {
        // Caps Lock supplies lock-state changes, not physical up notifications.
        // Emit one press/release pair per toggle; keep lock state in modifiers.
        event.a = 1; cw_cocoa_queue(host, event);
        event.a = 0; cw_cocoa_queue(host, event);
        host->keys[event.code] = 0;
        return;
    }
    if (event.code == 0x3f) event.a = (raw_flags & (1ul << 23)) != 0; // Fn remains an unknown physical key.
    else {
        if (!bit || event.code >= sizeof(host->keys)) return;
        event.a = (event.modifiers & bit) && !host->keys[event.code];
    }
    if (event.code < sizeof(host->keys)) host->keys[event.code] = (unsigned char)event.a;
    cw_cocoa_queue(host, event);
}
static void cw_cocoa_key(CwCocoaId self, CwCocoaSel command, CwCocoaId input) {
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return;
    CwEvent event = {0}; event.kind = CW_KEY;
    event.code = (uint32_t)CW_COCOA_SEND(unsigned short (*)(CwCocoaId, CwCocoaSel))(input, cw_cocoa_sel("keyCode"));
    event.scan = event.code;
    unsigned long flags = cw_cocoa_number(input, "modifierFlags");
    event.modifiers = cw_cocoa_modifiers(flags);
    event.a = command == cw_cocoa_sel("keyDown:");
    event.b = event.a && cw_cocoa_boolean(input, "isARepeat");
    if (command == cw_cocoa_sel("flagsChanged:")) {
        cw_cocoa_flags(host, event, flags);
        return;
    }
    if (event.code < sizeof(host->keys)) host->keys[event.code] = (unsigned char)event.a;
    cw_cocoa_queue(host, event);
    if (command == cw_cocoa_sel("keyDown:") && host->editing && !(event.modifiers & (2u | 8u))) {
        CwCocoaId list = cw_cocoa_id1(cw_cocoa_runtime.get_class("NSArray"), "arrayWithObject:", input);
        cw_cocoa_object(self, "interpretKeyEvents:", list);
    }
}
static unsigned char cw_cocoa_equivalent(CwCocoaId self, CwCocoaSel command, CwCocoaId input) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host || !cw_cocoa_boolean(host->window, "isKeyWindow")
        || !(cw_cocoa_number(input, "modifierFlags") & (1ul << 20))) return 0;
    cw_cocoa_key(self, cw_cocoa_sel("keyDown:"), input);
    return 1;
}
static CwCocoaId cw_cocoa_plain_string(CwCocoaId value) {
    if (!value) return NULL;
    CwCocoaId attributed = cw_cocoa_runtime.get_class("NSAttributedString");
    if (CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(value, cw_cocoa_sel("isKindOfClass:"), attributed)) return cw_cocoa_id(value, "string");
    return value;
}
static void cw_cocoa_unmark(CwCocoaId self, CwCocoaSel command) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return;
    if (host->marked) cw_cocoa_void(host->marked, "release");
    host->marked = NULL;
    host->selection = (CwCocoaRange){CW_COCOA_NOT_FOUND, 0};
    CwEvent event = {0}; event.kind = CW_PREEDIT;
    cw_cocoa_queue(host, event);
}
static int cw_cocoa_replacement_valid(int marked, unsigned long units, CwCocoaRange range) {
    return range.location == CW_COCOA_NOT_FOUND || (marked && range.location <= units && range.length <= units - range.location);
}
static CwCocoaId cw_cocoa_replace(CwCocoaWindow *host, CwCocoaId string, CwCocoaRange replacement) {
    unsigned long units = host->marked ? cw_cocoa_number(host->marked, "length") : 0ul;
    if (!cw_cocoa_replacement_valid(host->marked != NULL, units, replacement)) {
        cw_cocoa_error(host->loop, "AppKit requested surrounding-document replacement not supplied by this transport");
        return NULL;
    }
    if (replacement.location == CW_COCOA_NOT_FOUND) return string;
    return CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaRange, CwCocoaId))(
        host->marked, cw_cocoa_sel("stringByReplacingCharactersInRange:withString:"), replacement, string);
}
static void cw_cocoa_insert(CwCocoaId self, CwCocoaSel command, CwCocoaId value, CwCocoaRange replacement) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host || !host->editing) return;
    CwCocoaId string = cw_cocoa_replace(host, cw_cocoa_plain_string(value), replacement);
    if (!string) return;
    const char *text = CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(string, cw_cocoa_sel("UTF8String"));
    size_t length = (size_t)CW_COCOA_SEND(unsigned long (*)(CwCocoaId, CwCocoaSel, unsigned long))(string, cw_cocoa_sel("lengthOfBytesUsingEncoding:"), 4ul);
    if ((!text && length) || length > CW_COCOA_TEXT_LIMIT) { cw_cocoa_error(host->loop, "AppKit committed text exceeds the native transport limit"); return; }
    size_t chunks = length / (sizeof(((CwEvent *)0)->text) - 4u) + 2u;
    if (!cw_cocoa_reserve(host->loop, chunks)) return;
    if (host->marked) cw_cocoa_unmark(self, cw_cocoa_sel("unmarkText"));
    while (length) {
        CwEvent event = {0}; event.kind = CW_TEXT;
        event.length = cw_cocoa_utf8_prefix(text, length, sizeof(event.text) - 1u);
        memcpy(event.text, text, event.length);
        cw_cocoa_queue(host, event);
        text += event.length; length -= event.length;
    }
}
static void cw_cocoa_mark(CwCocoaId self, CwCocoaSel command, CwCocoaId value, CwCocoaRange selected, CwCocoaRange replacement) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host || !host->editing) return;
    CwCocoaId string = cw_cocoa_replace(host, cw_cocoa_plain_string(value), replacement);
    if (!string) return;
    const char *text = CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(string, cw_cocoa_sel("UTF8String"));
    size_t length = (size_t)CW_COCOA_SEND(unsigned long (*)(CwCocoaId, CwCocoaSel, unsigned long))(string, cw_cocoa_sel("lengthOfBytesUsingEncoding:"), 4ul);
    CwEvent event = {0}; event.kind = CW_PREEDIT;
    if ((!text && length) || length >= sizeof(event.text)) { cw_cocoa_error(host->loop, "AppKit preedit exceeds the native transport limit"); return; }
    if (replacement.location != CW_COCOA_NOT_FOUND && selected.location != CW_COCOA_NOT_FOUND) {
        if (selected.location > ULONG_MAX - replacement.location) selected.location = CW_COCOA_NOT_FOUND;
        else selected.location += replacement.location;
    }
    unsigned long units = cw_cocoa_number(string, "length");
    if (selected.location != CW_COCOA_NOT_FOUND) {
        if (selected.location > units) selected.location = units;
        if (selected.length > units - selected.location) selected.length = units - selected.location;
    }
    CwCocoaId retained = cw_cocoa_id(string, "copy");
    if (host->marked) cw_cocoa_void(host->marked, "release");
    host->marked = retained; host->selection = selected;
    event.length = length;
    if (length) memcpy(event.text, text, length);
    if (selected.location == CW_COCOA_NOT_FOUND) event.a = event.b = -1;
    else {
        unsigned long end = selected.length > ULONG_MAX - selected.location ? ULONG_MAX : selected.location + selected.length;
        event.a = cw_cocoa_utf16_byte(text, length, selected.location);
        event.b = cw_cocoa_utf16_byte(text, length, end);
    }
    cw_cocoa_queue(host, event);
}
static unsigned char cw_cocoa_has_marked(CwCocoaId self, CwCocoaSel command) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    return host && host->marked && cw_cocoa_number(host->marked, "length") != 0;
}
static CwCocoaRange cw_cocoa_marked_range(CwCocoaId self, CwCocoaSel command) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    return host && host->marked ? (CwCocoaRange){0, cw_cocoa_number(host->marked, "length")} : (CwCocoaRange){CW_COCOA_NOT_FOUND, 0};
}
static CwCocoaRange cw_cocoa_selected_range(CwCocoaId self, CwCocoaSel command) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    return host ? host->selection : (CwCocoaRange){CW_COCOA_NOT_FOUND, 0};
}
static CwCocoaId cw_cocoa_attributes(CwCocoaId self, CwCocoaSel command) {
    (void)self; (void)command;
    return cw_cocoa_id(cw_cocoa_runtime.get_class("NSArray"), "array");
}
static CwCocoaId cw_cocoa_substring(CwCocoaId self, CwCocoaSel command, CwCocoaRange range, CwCocoaRange *actual) {
    (void)self; (void)command; (void)range;
    if (actual) *actual = (CwCocoaRange){CW_COCOA_NOT_FOUND, 0};
    return NULL; // The app owns the editor document, not this transport view.
}
static unsigned long cw_cocoa_character(CwCocoaId self, CwCocoaSel command, CwCocoaPoint point) {
    (void)self; (void)command; (void)point; return CW_COCOA_NOT_FOUND;
}
static CwCocoaRect cw_cocoa_first_rect(CwCocoaId self, CwCocoaSel command, CwCocoaRange range, CwCocoaRange *actual) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (actual) *actual = range;
    if (!host) return (CwCocoaRect){0};
    CwCocoaRect rect;
#if CW_COCOA_USE_STRET
    // convertRect:toView: also returns a large struct on Intel.
    ((void (*)(CwCocoaRect *, CwCocoaId, CwCocoaSel, CwCocoaRect, CwCocoaId))cw_cocoa_runtime.stret)(
        &rect, self, cw_cocoa_sel("convertRect:toView:"), host->caret, NULL);
#else
    rect = CW_COCOA_SEND(CwCocoaRect (*)(CwCocoaId, CwCocoaSel, CwCocoaRect, CwCocoaId))(
        self, cw_cocoa_sel("convertRect:toView:"), host->caret, NULL);
#endif
    return cw_cocoa_convert_rect(host->window, "convertRectToScreen:", rect);
}
static void cw_cocoa_command(CwCocoaId self, CwCocoaSel command, CwCocoaSel action) {
    (void)self; (void)command; (void)action; // Key events already reached the app; do not beep.
}
static void cw_cocoa_draw(CwCocoaId self, CwCocoaSel command, CwCocoaRect dirty) {
    (void)command; (void)dirty;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host || !host->pixels || host->metal) return;
    unsigned char *planes[5] = {host->pixels, NULL, NULL, NULL, NULL};
    CwCocoaId image = cw_cocoa_id(cw_cocoa_runtime.get_class("NSBitmapImageRep"), "alloc");
    image = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned char **, long, long, long, long, unsigned char, unsigned char, CwCocoaId, unsigned long, long, long))(
        image, cw_cocoa_sel("initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bitmapFormat:bytesPerRow:bitsPerPixel:"),
        planes, (long)host->pixel_width, (long)host->pixel_height, 8l, 4l, 1, 0, cw_cocoa_runtime.rgb, 2ul, (long)host->pixel_width * 4l, 32l);
    if (!image) { cw_cocoa_error(host->loop, "Could not create AppKit RGBA image representation"); return; }
    CwCocoaRect bounds = cw_cocoa_rect(self, "bounds");
    CwCocoaSize image_size = {(double)host->pixel_width, (double)host->pixel_height};
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(image, cw_cocoa_sel("setSize:"), image_size);
    unsigned char drawn = CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaRect, CwCocoaRect, unsigned long, double, unsigned char, CwCocoaId))(
        image, cw_cocoa_sel("drawInRect:fromRect:operation:fraction:respectFlipped:hints:"), bounds, (CwCocoaRect){0}, 1ul, 1.0, 1, NULL);
    if (!drawn) cw_cocoa_error(host->loop, "AppKit could not draw the RGBA frame");
    cw_cocoa_void(image, "release");
}

// A drop is atomic at the transport boundary: validate every path and reserve
// the complete frame before publishing Begin. Payloads are owned bytes, never
// borrowed pasteboard pointers or delimiter-separated filenames.
static int cw_cocoa_drop_batch(CwCocoaWindow *host, const char *const *paths, const size_t *lengths, size_t count) {
    if (!host || !host->live || !paths || !lengths || !count || count > 256u) return cw_fail("Invalid AppKit file-drop batch");
    size_t total = 0, fragments = 0;
    for (size_t i = 0; i < count; ++i) {
        if (!paths[i] || !lengths[i] || lengths[i] >= CW_COCOA_TEXT_LIMIT - total)
            return cw_fail("AppKit file-drop batch exceeds 1 MiB");
        if (paths[i][0] != '/' || memchr(paths[i], 0, lengths[i])) return cw_fail("AppKit file-drop path is invalid");
        total += lengths[i] + 1u;
        fragments += lengths[i] / (sizeof(((CwEvent *)0)->text) - 4u) + 1u;
    }
    if (!cw_cocoa_reserve(host->loop, fragments + 2u)) return 0;
    CwEvent event = {0}; event.kind = CW_DROP_BEGIN;
    cw_cocoa_queue(host, event);
    for (size_t i = 0; i < count; ++i) {
        size_t offset = 0;
        while (offset < lengths[i]) {
            event = (CwEvent){0}; event.kind = CW_DROP_FILE;
            event.length = cw_cocoa_utf8_prefix(paths[i] + offset, lengths[i] - offset, sizeof(event.text) - 1u);
            event.a = event.length < lengths[i] - offset;
            memcpy(event.text, paths[i] + offset, event.length);
            cw_cocoa_queue(host, event);
            offset += event.length;
        }
    }
    event = (CwEvent){0}; event.kind = CW_DROP_END;
    cw_cocoa_queue(host, event);
    return 1;
}
static CwCocoaId cw_cocoa_drop_types(void) {
    CwCocoaId names[2] = {
        cw_cocoa_string("public.file-url", sizeof("public.file-url") - 1u),
        cw_cocoa_string("NSFilenamesPboardType", sizeof("NSFilenamesPboardType") - 1u)};
    CwCocoaId list = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaId *, unsigned long))(
        cw_cocoa_runtime.get_class("NSArray"), cw_cocoa_sel("arrayWithObjects:count:"), names, 2ul);
    cw_cocoa_void(names[0], "release"); cw_cocoa_void(names[1], "release");
    return list;
}
static unsigned long cw_cocoa_drag_enter(CwCocoaId self, CwCocoaSel command, CwCocoaId info) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return 0;
    CwCocoaId pasteboard = cw_cocoa_id(info, "draggingPasteboard");
    if (!cw_cocoa_id1(pasteboard, "availableTypeFromArray:", cw_cocoa_drop_types())) return 0ul;
    CwCocoaPoint point = cw_cocoa_backing_point(host, CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel))(
        info, cw_cocoa_sel("draggingLocation")));
    cw_drag_over(&host->drag, point.x, point.y);
    return 1ul;
}
// Sent when the pointer leaves, the source cancels, or the drag ends anywhere.
static void cw_cocoa_drag_exit(CwCocoaId self, CwCocoaSel command, CwCocoaId info) {
    (void)command; (void)info;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (host) cw_drag_end(&host->drag);
}
static unsigned char cw_cocoa_drag_prepare(CwCocoaId self, CwCocoaSel command, CwCocoaId info) {
    return cw_cocoa_drag_enter(self, command, info) != 0;
}
static unsigned char cw_cocoa_drag_perform(CwCocoaId self, CwCocoaSel command, CwCocoaId info) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return 0;
    cw_drag_end(&host->drag);
    CwCocoaId pasteboard = cw_cocoa_id(info, "draggingPasteboard");
    CwCocoaId types = cw_cocoa_id1(cw_cocoa_runtime.get_class("NSArray"), "arrayWithObject:", cw_cocoa_runtime.get_class("NSURL"));
    CwCocoaId *file_only = dlsym(cw_cocoa_runtime.appkit, "NSPasteboardURLReadingFileURLsOnlyKey");
    CwCocoaId objects = NULL;
    if (file_only) {
        CwCocoaId yes = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned char))(
            cw_cocoa_runtime.get_class("NSNumber"), cw_cocoa_sel("numberWithBool:"), 1);
        CwCocoaId options = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaId, CwCocoaId))(
            cw_cocoa_runtime.get_class("NSDictionary"), cw_cocoa_sel("dictionaryWithObject:forKey:"), yes, *file_only);
        objects = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaId, CwCocoaId))(
            pasteboard, cw_cocoa_sel("readObjectsForClasses:options:"), types, options);
    }
    int urls = objects && cw_cocoa_number(objects, "count");
    if (!urls) {
        CwCocoaId legacy = cw_cocoa_string("NSFilenamesPboardType", sizeof("NSFilenamesPboardType") - 1u);
        objects = cw_cocoa_id1(pasteboard, "propertyListForType:", legacy);
        cw_cocoa_void(legacy, "release");
    }
    if (!objects || !CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(
        objects, cw_cocoa_sel("isKindOfClass:"), cw_cocoa_runtime.get_class("NSArray"))) return 0;
    unsigned long count = cw_cocoa_number(objects, "count");
    if (!count || count > 256ul) return 0;
    const char *paths[256]; size_t lengths[256];
    for (unsigned long i = 0; i < count; ++i) {
        CwCocoaId path = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned long))(
            objects, cw_cocoa_sel("objectAtIndex:"), i);
        if (urls) {
            if (!CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(
                path, cw_cocoa_sel("isKindOfClass:"), cw_cocoa_runtime.get_class("NSURL")) || !cw_cocoa_boolean(path, "isFileURL")) return 0;
            path = cw_cocoa_id(path, "path");
        }
        if (!path || !CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(
            path, cw_cocoa_sel("isKindOfClass:"), cw_cocoa_runtime.get_class("NSString"))) return 0;
        paths[i] = CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(path, cw_cocoa_sel("UTF8String"));
        lengths[i] = (size_t)CW_COCOA_SEND(unsigned long (*)(CwCocoaId, CwCocoaSel, unsigned long))(
            path, cw_cocoa_sel("lengthOfBytesUsingEncoding:"), 4ul);
    }
    return (unsigned char)cw_cocoa_drop_batch(host, paths, lengths, (size_t)count);
}

static int cw_cocoa_method(CwCocoaId type, const char *name, void (*method)(void), const char *encoding) {
    return cw_cocoa_runtime.add_method(type, cw_cocoa_sel(name), method, encoding) != 0;
}
#define CW_COCOA_METHOD(type, name, function, encoding) \
    do { if (!cw_cocoa_method(type, name, (void (*)(void))(function), encoding)) { cw_fail("Could not register AppKit host method: " name); goto failed; } } while (0)
static int cw_cocoa_classes(void) {
    CwCocoaRuntime *r = &cw_cocoa_runtime;
    if (r->view_class) return 1;
    CwCocoaId view = r->allocate_class(r->get_class("NSView"), "CarrotWindowHostViewV1", 0);
    CwCocoaId window = r->allocate_class(r->get_class("NSWindow"), "CarrotWindowHostWindowV1", 0);
    CwCocoaId delegate = r->allocate_class(r->get_class("NSObject"), "CarrotWindowHostDelegateV1", 0);
    if (!window || !view || !delegate) { cw_fail("Could not allocate AppKit host classes"); goto failed; }
    if (!r->add_ivar(view, "_carrotHost", sizeof(void *), 3, "^v") || !r->add_ivar(delegate, "_carrotHost", sizeof(void *), 3, "^v")) { cw_fail("Could not register AppKit host state"); goto failed; }
    CW_COCOA_METHOD(window, "canBecomeKeyWindow", cw_cocoa_yes, "c@:");
    CW_COCOA_METHOD(window, "canBecomeMainWindow", cw_cocoa_yes, "c@:");
    CW_COCOA_METHOD(view, "acceptsFirstResponder", cw_cocoa_yes, "c@:");
    CW_COCOA_METHOD(view, "acceptsFirstMouse:", cw_cocoa_first_mouse, "c@:@");
    CW_COCOA_METHOD(view, "isFlipped", cw_cocoa_yes, "c@:");
    CW_COCOA_METHOD(view, "resetCursorRects", cw_cocoa_cursor_rects, "v@:");
    CW_COCOA_METHOD(view, "drawRect:", cw_cocoa_draw, "v@:{CGRect={CGPoint=dd}{CGSize=dd}}");
    const char *mouse[] = {"mouseDown:", "mouseUp:", "rightMouseDown:", "rightMouseUp:", "otherMouseDown:", "otherMouseUp:", "mouseMoved:", "mouseDragged:", "rightMouseDragged:", "otherMouseDragged:", "mouseEntered:", "mouseExited:", "scrollWheel:"};
    for (size_t i = 0; i < sizeof(mouse) / sizeof(*mouse); ++i) if (!cw_cocoa_method(view, mouse[i], (void (*)(void))cw_cocoa_mouse, "v@:@")) { cw_fail("Could not register AppKit pointer methods"); goto failed; }
    CW_COCOA_METHOD(view, "draggingEntered:", cw_cocoa_drag_enter, "Q@:@");
    CW_COCOA_METHOD(view, "draggingUpdated:", cw_cocoa_drag_enter, "Q@:@");
    CW_COCOA_METHOD(view, "draggingExited:", cw_cocoa_drag_exit, "v@:@");
    CW_COCOA_METHOD(view, "draggingEnded:", cw_cocoa_drag_exit, "v@:@");
    CW_COCOA_METHOD(view, "prepareForDragOperation:", cw_cocoa_drag_prepare, "c@:@");
    CW_COCOA_METHOD(view, "performDragOperation:", cw_cocoa_drag_perform, "c@:@");
    CW_COCOA_METHOD(view, "performKeyEquivalent:", cw_cocoa_equivalent, "c@:@");
    CW_COCOA_METHOD(view, "keyDown:", cw_cocoa_key, "v@:@");
    CW_COCOA_METHOD(view, "keyUp:", cw_cocoa_key, "v@:@");
    CW_COCOA_METHOD(view, "flagsChanged:", cw_cocoa_key, "v@:@");
    CW_COCOA_METHOD(view, "insertText:replacementRange:", cw_cocoa_insert, "v@:@{_NSRange=QQ}");
    CW_COCOA_METHOD(view, "setMarkedText:selectedRange:replacementRange:", cw_cocoa_mark, "v@:@{_NSRange=QQ}{_NSRange=QQ}");
    CW_COCOA_METHOD(view, "unmarkText", cw_cocoa_unmark, "v@:");
    CW_COCOA_METHOD(view, "hasMarkedText", cw_cocoa_has_marked, "c@:");
    CW_COCOA_METHOD(view, "markedRange", cw_cocoa_marked_range, "{_NSRange=QQ}@:");
    CW_COCOA_METHOD(view, "selectedRange", cw_cocoa_selected_range, "{_NSRange=QQ}@:");
    CW_COCOA_METHOD(view, "validAttributesForMarkedText", cw_cocoa_attributes, "@@:");
    CW_COCOA_METHOD(view, "attributedSubstringForProposedRange:actualRange:", cw_cocoa_substring, "@@:{_NSRange=QQ}^{_NSRange=QQ}");
    CW_COCOA_METHOD(view, "characterIndexForPoint:", cw_cocoa_character, "Q@:{CGPoint=dd}");
    CW_COCOA_METHOD(view, "firstRectForCharacterRange:actualRange:", cw_cocoa_first_rect, "{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}");
    CW_COCOA_METHOD(view, "doCommandBySelector:", cw_cocoa_command, "v@::");
    CwCocoaId protocol = r->get_protocol("NSTextInputClient");
    if (!protocol || !r->add_protocol(view, protocol)) { cw_fail("Could not register AppKit text input client"); goto failed; }
    CW_COCOA_METHOD(delegate, "carrotTrayChosen:", cw_cocoa_tray_chosen, "v@:@");
    CW_COCOA_METHOD(delegate, "windowShouldClose:", cw_cocoa_should_close, "c@:@");
    CW_COCOA_METHOD(delegate, "windowDidResize:", cw_cocoa_resize, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidMove:", cw_cocoa_move, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidBecomeKey:", cw_cocoa_focus, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidResignKey:", cw_cocoa_focus, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidChangeBackingProperties:", cw_cocoa_backing, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidDeminiaturize:", cw_cocoa_redraw, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidExpose:", cw_cocoa_redraw, "v@:@");
    CW_COCOA_METHOD(delegate, "windowWillEnterFullScreen:", cw_cocoa_fullscreen, "v@:@");
    CW_COCOA_METHOD(delegate, "windowWillExitFullScreen:", cw_cocoa_fullscreen, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidEnterFullScreen:", cw_cocoa_fullscreen, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidExitFullScreen:", cw_cocoa_fullscreen, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidFailToEnterFullScreen:", cw_cocoa_fullscreen, "v@:@");
    CW_COCOA_METHOD(delegate, "windowDidFailToExitFullScreen:", cw_cocoa_fullscreen, "v@:@");
    r->register_class(window); r->register_class(view); r->register_class(delegate);
    r->window_class = window;
    r->view_class = view; r->delegate_class = delegate;
    return 1;
failed:
    if (window) r->dispose_class(window);
    if (view) r->dispose_class(view);
    if (delegate) r->dispose_class(delegate);
    return 0;
}
#undef CW_COCOA_METHOD
static int cw_cocoa_load(void) {
    CwCocoaRuntime *r = &cw_cocoa_runtime;
    if (r->view_class) return 1;
    if (!r->objc) r->objc = dlopen("/usr/lib/libobjc.A.dylib", RTLD_LOCAL | RTLD_NOW);
    if (!r->appkit) r->appkit = dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_LOCAL | RTLD_NOW);
    if (!r->objc || !r->appkit) return cw_fail("Could not load Apple's Objective-C runtime and AppKit framework");
#define CW_COCOA_SYMBOL(member, name) do { \
        *(void **)(&r->member) = dlsym(r->objc, name); \
        if (!r->member) return cw_fail("Missing Apple Objective-C runtime symbol: " name); \
    } while (0)
    CW_COCOA_SYMBOL(get_class, "objc_getClass"); CW_COCOA_SYMBOL(selector, "sel_registerName");
    CW_COCOA_SYMBOL(send, "objc_msgSend");
#if CW_COCOA_USE_STRET
    CW_COCOA_SYMBOL(stret, "objc_msgSend_stret");
#endif
    CW_COCOA_SYMBOL(allocate_class, "objc_allocateClassPair"); CW_COCOA_SYMBOL(add_ivar, "class_addIvar");
    CW_COCOA_SYMBOL(add_method, "class_addMethod"); CW_COCOA_SYMBOL(register_class, "objc_registerClassPair");
    CW_COCOA_SYMBOL(dispose_class, "objc_disposeClassPair");
    CW_COCOA_SYMBOL(get_ivar, "object_getInstanceVariable"); CW_COCOA_SYMBOL(set_ivar, "object_setInstanceVariable");
    CW_COCOA_SYMBOL(get_protocol, "objc_getProtocol"); CW_COCOA_SYMBOL(add_protocol, "class_addProtocol");
#undef CW_COCOA_SYMBOL
    CwCocoaId *mode = dlsym(r->appkit, "NSDefaultRunLoopMode");
    CwCocoaId *rgb = dlsym(r->appkit, "NSDeviceRGBColorSpace");
    if (!mode || !rgb) return cw_fail("AppKit is missing its run loop or RGB color-space constants");
    r->run_mode = *mode; r->rgb = *rgb;
    return cw_cocoa_classes();
}
static int cw_cocoa_main(void) {
    if (!cw_cocoa_boolean(cw_cocoa_runtime.get_class("NSThread"), "isMainThread")) return cw_fail("AppKit operations must run on the process main thread");
    return 1;
}
#include "host_cocoa_gamepad.h"
#include "host_cocoa_touch.h"
static void *cw_cocoa_open(void) {
#if defined(__APPLE__)
    extern int pthread_main_np(void);
    if (!pthread_main_np()) { cw_fail("AppKit must be initialized on the process main thread"); return NULL; }
#endif
    if (!cw_cocoa_load() || !cw_cocoa_main()) return NULL;
    if (cw_cocoa_active) { cw_fail("Only one AppKit event loop may own the process application"); return NULL; }
    CwCocoaLoop *loop = calloc(1, sizeof(*loop));
    if (!loop) { cw_fail("Could not allocate AppKit event loop"); return NULL; }
    CwCocoaId pool = cw_cocoa_pool();
    loop->app = cw_cocoa_id(cw_cocoa_runtime.get_class("NSApplication"), "sharedApplication");
    if (!loop->app) { cw_cocoa_void(pool, "drain"); free(loop); cw_fail("Could not initialize NSApplication"); return NULL; }
    CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, long))(loop->app, cw_cocoa_sel("setActivationPolicy:"), 0l);
    if (!cw_cocoa_runtime.application_launched) {
        cw_cocoa_void(loop->app, "finishLaunching");
        cw_cocoa_runtime.application_launched = 1;
    }
    if (cw_cocoa_gamepads_open(loop)) cw_cocoa_api.capabilities |= CW_CAP_GAMEPAD;
    else cw_cocoa_api.capabilities &= ~CW_CAP_GAMEPAD;
    if (cw_cocoa_touch_open()) cw_cocoa_api.capabilities |= CW_CAP_TOUCH;
    else cw_cocoa_api.capabilities &= ~CW_CAP_TOUCH;
    cw_cocoa_void(pool, "drain");
    cw_cocoa_active = loop;
    return loop;
}
static void cw_cocoa_destroy(void *opaque, void *value) {
    CwCocoaLoop *loop = opaque;
    CwCocoaWindow *host = value;
    if (!host || host->loop != loop || !cw_cocoa_main()) return;
    CwCocoaWindow **entry = &loop->windows;
    while (*entry && *entry != host) entry = &(*entry)->next;
    if (*entry != host) return;
    CwCocoaId pool = cw_cocoa_pool();
    *entry = host->next;
    cw_cocoa_cancel_dialogs(loop, host->token);
    if (loop->cursor_owner == host->token) cw_cocoa_cursor_sync(host, 0);
    CwEvent event = {0}; event.kind = CW_DESTROYED;
    cw_cocoa_queue(host, event);
    host->live = 0; // Native callbacks must never dereference freed application state.
    cw_cocoa_touch_detach(host);
    cw_cocoa_tray_retire(host);
    cw_cocoa_void(host->view, "unregisterDraggedTypes");
    cw_cocoa_runtime.set_ivar(host->view, "_carrotHost", NULL);
    cw_cocoa_runtime.set_ivar(host->delegate, "_carrotHost", NULL);
    cw_cocoa_object(host->window, "setDelegate:", NULL);
    CwCocoaId parent = cw_cocoa_id(host->window, "sheetParent");
    if (parent) cw_cocoa_object(parent, "endSheet:", host->window);
    cw_cocoa_object(host->window, "orderOut:", NULL);
    cw_cocoa_void(host->window, "close");
    if (host->tracking) { cw_cocoa_object(host->view, "removeTrackingArea:", host->tracking); cw_cocoa_void(host->tracking, "release"); }
    if (host->marked) cw_cocoa_void(host->marked, "release");
    if (host->cursor) cw_cocoa_void(host->cursor, "release");
    if (host->metal) cw_cocoa_void(host->metal, "release");
    cw_cocoa_void(host->window, "release"); cw_cocoa_void(host->view, "release"); cw_cocoa_void(host->delegate, "release");
    free(host->pixels); free(host);
    cw_cocoa_void(pool, "drain");
}
static void cw_cocoa_close(void *opaque) {
    CwCocoaLoop *loop = opaque;
    if (!loop || !cw_cocoa_main()) return;
    loop->closing = 1;
    while (loop->windows) cw_cocoa_destroy(loop, loop->windows);
    CwCocoaId pool = cw_cocoa_pool();
    cw_cocoa_cancel_dialogs(loop, 0);
    cw_cocoa_gamepads_close(loop);
    cw_cocoa_void(pool, "drain");
    free(loop->events);
    if (cw_cocoa_active == loop) cw_cocoa_active = NULL;
    free(loop);
}
static int cw_cocoa_manage(void *opaque, void *owner, int action, int a, int b);
static void *cw_cocoa_create(void *opaque, const CwConfig *config) {
    CwCocoaLoop *loop = opaque;
    if (!loop || !config || !cw_cocoa_main()) return NULL;
    if (config->width <= 0 || config->height <= 0 || config->min_width < 0 || config->min_height < 0 || config->max_width < 0 || config->max_height < 0
        || (config->max_width > 0 && config->max_width < config->min_width)
        || (config->max_height > 0 && config->max_height < config->min_height)) {
        cw_fail("Invalid AppKit window extents"); return NULL;
    }
    CwCocoaWindow *host = calloc(1, sizeof(*host));
    if (!host) { cw_fail("Could not allocate AppKit window"); return NULL; }
    host->loop = loop; host->token = config->token; host->live = 1; host->cursor_visible = 1;
    host->dark = cw_cocoa_dark_mode(loop);
    host->caret = (CwCocoaRect){{0, 0}, {1, 16}};
    host->selection = (CwCocoaRange){CW_COCOA_NOT_FOUND, 0};
    if ((config->flags & CW_INITIAL_FULLSCREEN) && (config->flags & 6u) != 6u) {
        cw_fail("Initial AppKit fullscreen requires a titled, resizable window"); return NULL;
    }
    CwCocoaId pool = cw_cocoa_pool();
    const char *text = config->title ? config->title : "";
    CwCocoaId title = cw_cocoa_string(text, strlen(text));
    if (!title) { free(host); cw_cocoa_void(pool, "drain"); cw_fail("AppKit title is not valid UTF-8"); return NULL; }
    host->minimum = (CwCocoaSize){(double)(config->min_width > 0 ? config->min_width : 1), (double)(config->min_height > 0 ? config->min_height : 1)};
    host->maximum = (CwCocoaSize){(double)(config->max_width > 0 ? config->max_width : INT_MAX), (double)(config->max_height > 0 ? config->max_height : INT_MAX)};
    CwCocoaRect rect = {{0, 0}, {
        fmin(fmax((double)config->width, host->minimum.width), host->maximum.width),
        fmin(fmax((double)config->height, host->minimum.height), host->maximum.height)}};
    unsigned long style = (config->flags & 4u) ? 1ul | 2ul | 4ul : 0ul;
    if (config->flags & 2u) style |= 8ul;
    host->window = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaRect, unsigned long, unsigned long, unsigned char))(
        cw_cocoa_id(cw_cocoa_runtime.window_class, "alloc"), cw_cocoa_sel("initWithContentRect:styleMask:backing:defer:"), rect, style, 2ul, 0);
    host->view = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaRect))(
        cw_cocoa_id(cw_cocoa_runtime.view_class, "alloc"), cw_cocoa_sel("initWithFrame:"), rect);
    host->delegate = cw_cocoa_id(cw_cocoa_runtime.delegate_class, "new");
    if (!host->window || !host->view || !host->delegate) {
        if (host->window) { cw_cocoa_bool(host->window, "setReleasedWhenClosed:", 0); cw_cocoa_void(host->window, "close"); cw_cocoa_void(host->window, "release"); }
        if (host->view) cw_cocoa_void(host->view, "release");
        if (host->delegate) cw_cocoa_void(host->delegate, "release");
        cw_cocoa_void(title, "release"); free(host); cw_cocoa_void(pool, "drain"); cw_fail("Could not create AppKit window, view or delegate"); return NULL;
    }
    cw_cocoa_runtime.set_ivar(host->view, "_carrotHost", host);
    cw_cocoa_runtime.set_ivar(host->delegate, "_carrotHost", host);
    cw_cocoa_bool(host->window, "setReleasedWhenClosed:", 0);
    cw_cocoa_bool(host->window, "setAcceptsMouseMovedEvents:", 1);
    cw_cocoa_object(host->window, "setContentView:", host->view);
    cw_cocoa_touch_attach(host);
    cw_cocoa_object(host->window, "setDelegate:", host->delegate);
    CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(host->window, cw_cocoa_sel("makeFirstResponder:"), host->view);

    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(host->window, cw_cocoa_sel("setContentMinSize:"), host->minimum);
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(host->window, cw_cocoa_sel("setContentMaxSize:"), host->maximum);
    if (config->flags & 8u) {
        CwCocoaPoint point = {(double)config->x, cw_cocoa_screen_top() - (double)config->y};
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaPoint))(host->window, cw_cocoa_sel("setFrameTopLeftPoint:"), point);
    } else cw_cocoa_void(host->window, "center");
    cw_cocoa_object(host->window, "setTitle:", title); cw_cocoa_void(title, "release");
    host->tracking = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaRect, unsigned long, CwCocoaId, CwCocoaId))(
        cw_cocoa_id(cw_cocoa_runtime.get_class("NSTrackingArea"), "alloc"), cw_cocoa_sel("initWithRect:options:owner:userInfo:"), (CwCocoaRect){0}, 0x283ul, host->view, NULL);
    if (host->tracking) cw_cocoa_object(host->view, "addTrackingArea:", host->tracking);
    cw_cocoa_object(host->view, "registerForDraggedTypes:", cw_cocoa_drop_types());
    host->scale = cw_cocoa_double(host->window, "backingScaleFactor");
    host->next = loop->windows; loop->windows = host;
    // Configure the hidden NSWindow before ordering it in. Initial zoom does
    // not opt into an AppKit fullscreen space or synthesize isZoomed metrics.
    if (((config->flags & 32u) && !cw_cocoa_manage(loop, host, 4, 1, 0)) ||
        ((config->flags & 16u) && !cw_cocoa_manage(loop, host, 3, 1, 0))) {
        cw_cocoa_destroy(loop, host); cw_cocoa_void(pool, "drain"); return NULL;
    }
    host->initial_fullscreen = (config->flags & CW_INITIAL_FULLSCREEN) != 0;
    if (config->flags & 1u) {
        cw_cocoa_object(host->window, "makeKeyAndOrderFront:", NULL);
        cw_cocoa_bool(loop->app, "activateIgnoringOtherApps:", 1);
        cw_cocoa_start_initial_fullscreen(host);
    }
    cw_cocoa_void(pool, "drain");
    return host;
}
static int cw_cocoa_metrics(void *opaque, void *value, CwMetrics *out) {
    CwCocoaWindow *host = value;
    if (!host || !host->live || host->loop != opaque || !out || !cw_cocoa_main()) return cw_fail("Invalid AppKit window metrics request");
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaRect bounds = cw_cocoa_rect(host->view, "bounds");
    CwCocoaRect frame = cw_cocoa_rect(host->window, "frame");
    CwCocoaRect backing = cw_cocoa_convert_rect(host->view, "convertRectToBacking:", bounds);
    out->width = cw_cocoa_extent(backing.size.width); out->height = cw_cocoa_extent(backing.size.height);
    out->x = cw_cocoa_position(frame.origin.x); out->y = cw_cocoa_position(cw_cocoa_screen_top() - frame.origin.y - frame.size.height);
    out->scale = cw_cocoa_double(host->window, "backingScaleFactor");
    if (!isfinite(out->scale) || out->scale <= 0.0) { cw_cocoa_void(pool, "drain"); return cw_fail("AppKit reported an invalid backing scale"); }
    out->visible = cw_cocoa_boolean(host->window, "isVisible") && !cw_cocoa_boolean(host->window, "isMiniaturized");
    out->maximized = cw_cocoa_boolean(host->window, "isZoomed");
    cw_cocoa_void(pool, "drain");
    return 1;
}
static int cw_cocoa_native(void *opaque, void *value, uint64_t out[4]) {
    CwCocoaWindow *host = value;
    if (!host || !host->live || host->loop != opaque || !out || !cw_cocoa_main()) return cw_fail("Invalid AppKit native handle request");
    out[0] = (uint64_t)(uintptr_t)host->window; out[1] = (uint64_t)(uintptr_t)host->view;
    out[2] = (uint64_t)(uintptr_t)host->metal; out[3] = 0;
    // Merely requesting AppKit handles must not switch software presentation off.
    // An explicit acquire/release-GPU API is needed before attaching CAMetalLayer.
    return 1;
}
static int cw_cocoa_title(void *opaque, void *value, const char *text) {
    CwCocoaWindow *host = value;
    if (!host || !host->live || host->loop != opaque || !text || !cw_cocoa_main()) return cw_fail("Invalid AppKit title request");
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId title = cw_cocoa_string(text, strlen(text));
    if (!title) { cw_cocoa_void(pool, "drain"); return cw_fail("AppKit title is not valid UTF-8"); }
    cw_cocoa_object(host->window, "setTitle:", title); cw_cocoa_void(title, "release"); cw_cocoa_void(pool, "drain");
    return 1;
}
static int cw_cocoa_size(void *opaque, void *value, int width, int height) {
    CwCocoaWindow *host = value;
    if (!host || !host->live || host->loop != opaque || width <= 0 || height <= 0 || !cw_cocoa_main()) return cw_fail("Invalid AppKit size request");
    CwCocoaId pool = cw_cocoa_pool();
    double scale = cw_cocoa_double(host->window, "backingScaleFactor");
    if (!isfinite(scale) || scale <= 0.0) { cw_cocoa_void(pool, "drain"); return cw_fail("AppKit reported an invalid backing scale"); }
    CwCocoaSize size = {
        fmin(fmax((double)width / scale, host->minimum.width), host->maximum.width),
        fmin(fmax((double)height / scale, host->minimum.height), host->maximum.height)};
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(host->window, cw_cocoa_sel("setContentSize:"), size);
    cw_cocoa_void(pool, "drain");
    return 1;
}
static int cw_cocoa_visible(void *opaque, void *value, int visible) {
    CwCocoaWindow *host = value;
    if (!host || !host->live || host->loop != opaque || !cw_cocoa_main()) return cw_fail("Invalid AppKit visibility request");
    CwCocoaId pool = cw_cocoa_pool();
    if (!visible) cw_cocoa_touch_cancel_recognizer(host);
    cw_cocoa_object(host->window, visible ? "makeKeyAndOrderFront:" : "orderOut:", NULL);
    if (visible) cw_cocoa_start_initial_fullscreen(host);
    cw_cocoa_void(pool, "drain");
    return 1;
}
static int cw_cocoa_present(void *opaque, void *value, int width, int height, const uint8_t *rgba, size_t length) {
    CwCocoaWindow *host = value;
    size_t bytes = 0;
    if (!host || !host->live || host->loop != opaque || !rgba || !cw_cocoa_frame_size(width, height, length, &bytes) || !cw_cocoa_main()) return cw_fail("Invalid AppKit RGBA frame extent or byte count");
    if (host->metal) return cw_fail("Release the AppKit Metal surface before software presentation");
    if (!cw_cocoa_copy_frame(host, width, height, rgba, length)) return 0;
    CwCocoaId pool = cw_cocoa_pool();
    cw_cocoa_bool(host->view, "setNeedsDisplay:", 1); cw_cocoa_void(host->view, "displayIfNeeded");
    cw_cocoa_void(pool, "drain");
    return 1;
}
static int cw_cocoa_poll(void *opaque, CwEvent *out) {
    CwCocoaLoop *loop = opaque;
    if (!loop || !out || !cw_cocoa_main()) { cw_fail("Invalid AppKit event poll"); return -1; }
    if (!loop->count && !loop->failed) {
        CwCocoaId pool = cw_cocoa_pool();
        cw_cocoa_touch_pump(loop);
        for (CwCocoaWindow *host = loop->windows; host; host = host->next) cw_cocoa_tray_menu(host);
        for (unsigned i = 0; i < 128u && !loop->count && !loop->failed; ++i) {
            CwCocoaId date = cw_cocoa_id(cw_cocoa_runtime.get_class("NSDate"), "distantPast");
            CwCocoaId event = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned long, CwCocoaId, CwCocoaId, unsigned char))(
                loop->app, cw_cocoa_sel("nextEventMatchingMask:untilDate:inMode:dequeue:"), ULONG_MAX, date, cw_cocoa_runtime.run_mode, 1);
            if (!event) break;
            // AppKit otherwise withholds some Command-key releases from NSView.
            unsigned long type = cw_cocoa_number(event, "type");
            CwCocoaId window = cw_cocoa_id(event, "window");
            CwCocoaWindow *host = loop->windows;
            while (host && host->window != window) host = host->next;
            if (host && type == 11ul && (cw_cocoa_number(event, "modifierFlags") & (1ul << 20))
                && cw_cocoa_boolean(host->window, "isKeyWindow")) cw_cocoa_key(host->view, cw_cocoa_sel("keyUp:"), event);
            else cw_cocoa_object(loop->app, "sendEvent:", event);
        }
        cw_cocoa_void(loop->app, "updateWindows");
        cw_cocoa_gamepads_poll(loop);
        cw_cocoa_theme_set(loop, cw_cocoa_dark_mode(loop));
        cw_cocoa_void(pool, "drain");
    }
    if (cw_cocoa_drag_next(loop, out)) return 1;
    if (loop->count) {
        *out = loop->events[loop->read++];
        if (!--loop->count) loop->read = 0;
        return 1;
    }
    if (loop->failed) { loop->failed = 0; return -1; }
    return 0;
}
#include "host_cocoa_services.h"
#include "host_cocoa_dialogs.h"
#include "host_cocoa_control.h"
#include "host_cocoa_desktop.h"
static CwBackend cw_cocoa_api = {
        .capabilities = CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE
            | CW_CAP_POINTER | CW_CAP_KEYBOARD | CW_CAP_TEXT | CW_CAP_HIDPI | CW_CAP_DROP | CW_CAP_CLIPBOARD | CW_CAP_PREEDIT | CW_CAP_DIALOGS | CW_CAP_CURSOR | CW_CAP_MANAGE
            | CW_CAP_TRAY | CW_CAP_IMAGE | CW_CAP_MESSAGE | CW_CAP_DRAG | CW_CAP_THEME | CW_CAP_HIT_REGIONS,
        .open = cw_cocoa_open, .close = cw_cocoa_close, .create = cw_cocoa_create,
        .destroy = cw_cocoa_destroy, .metrics = cw_cocoa_metrics, .native = cw_cocoa_native,
        .title = cw_cocoa_title, .size = cw_cocoa_size, .visible = cw_cocoa_visible,
        .present = cw_cocoa_present, .poll = cw_cocoa_poll,
        .clipboard_get = cw_cocoa_clipboard_get, .clipboard_set = cw_cocoa_clipboard_set,
        .edit = cw_cocoa_edit, .metal = cw_cocoa_metal, .dialog = cw_cocoa_dialog, .cursor = cw_cocoa_cursor, .manage = cw_cocoa_manage,
        .dark_mode = cw_cocoa_dark_mode, .geometry = cw_cocoa_geometry,
        .set_hit_regions = cw_cocoa_set_hit_regions, .image_get = cw_cocoa_image_get, .image_set = cw_cocoa_image_set,
        .message = cw_cocoa_message, .tray = cw_cocoa_tray,
};
static const CwBackend *cw_cocoa_backend(void) {
    // PREEDIT covers native composition/caret placement. Surrounding-document
    // reconversion is not supplied by this transport; see the readiness notes.
    return &cw_cocoa_api;
}
#undef CW_COCOA_SEND
#endif
