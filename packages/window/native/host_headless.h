// Deterministic in-memory native transport for headless/dummy testing.
// No OS APIs or headers are used, so it behaves the same on every target.
#ifndef CARROT_WINDOW_HOST_HEADLESS_H
#define CARROT_WINDOW_HOST_HEADLESS_H

#include "window_model.h"
#include <stdlib.h>
#include <string.h>

enum {
    CWH_EVENT_CAPACITY = 64,
    CWH_CLIPBOARD_MAX = 1048576
};

typedef struct CwhWindow {
    struct CwhWindow *next;
    uint64_t token;
    char *title;
    int x, y, width, height;
    int min_width, min_height, max_width, max_height;
    int visible, resizable, decorated, maximized, minimized, fullscreen, topmost;
    uint64_t parent;
    double scale;
    CwHitMap hits;
    CwDrag drag;
    int dark; // last value reported to this window
} CwhWindow;

typedef struct CwhLoop {
    CwhWindow *windows;
    CwEvent events[CWH_EVENT_CAPACITY];
    size_t event_head;
    size_t event_count;
    char *clipboard;
    size_t clipboard_length;
    uint8_t *image; // straight RGBA8; text and image replace each other
    int image_width, image_height;
    int dark;
    char *message_title, *message_text;
    int message_style;
} CwhLoop;

static char *cwh_copy_title(const char *title) {
    size_t length = strlen(title) + 1u;
    char *copy = malloc(length);
    if (copy) memcpy(copy, title, length);
    return copy;
}

static CwhWindow *cwh_live(CwhLoop *loop, void *owner) {
    if (!loop || !owner) return NULL;
    for (CwhWindow *w = loop->windows; w; w = w->next)
        if ((void *)w == owner) return w;
    return NULL;
}

static CwhWindow *cwh_token(CwhLoop *loop, uint64_t token) {
    if (!loop || !token) return NULL;
    for (CwhWindow *w = loop->windows; w; w = w->next)
        if (w->token == token) return w;
    return NULL;
}

static int cwh_push_event(CwhLoop *loop, const CwEvent *event) {
    if (loop->event_count >= (size_t)CWH_EVENT_CAPACITY) {
        cw_fail("Headless event queue is full");
        return 0;
    }
    size_t index = (loop->event_head + loop->event_count) %
                   (size_t)CWH_EVENT_CAPACITY;
    loop->events[index] = *event;
    loop->event_count++;
    return 1;
}

static void *cwh_open(void) {
    CwhLoop *loop = calloc(1, sizeof(*loop));
    if (!loop) {
        cw_fail("Cannot allocate headless event loop");
        return NULL;
    }
    return loop;
}

static void cwh_close(void *ctx) {
    CwhLoop *loop = ctx;
    if (!loop) return;
    CwhWindow *w = loop->windows;
    while (w) {
        CwhWindow *next = w->next;
        free(w->title);
        free(w);
        w = next;
    }
    free(loop->clipboard);
    free(loop->image);
    free(loop->message_title);
    free(loop->message_text);
    free(loop);
}

static void *cwh_create(void *ctx, const CwConfig *config) {
    CwhLoop *loop = ctx;
    if (!loop || !config || !config->title) {
        cw_fail("Invalid headless window configuration");
        return NULL;
    }
    if (config->width <= 0 || config->height <= 0 ||
        config->width > 32768 || config->height > 32768) {
        cw_fail("Invalid headless window dimensions");
        return NULL;
    }
    CwhWindow *w = calloc(1, sizeof(*w));
    if (!w) {
        cw_fail("Cannot allocate headless window");
        return NULL;
    }
    w->title = cwh_copy_title(config->title);
    if (!w->title) {
        free(w);
        cw_fail("Cannot allocate headless window title");
        return NULL;
    }
    w->token = config->token;
    w->x = config->x;
    w->y = config->y;
    w->width = config->width;
    w->height = config->height;
    w->min_width = config->min_width;
    w->min_height = config->min_height;
    w->max_width = config->max_width;
    w->max_height = config->max_height;
    w->visible = (config->flags & 1u) != 0;
    w->resizable = (config->flags & 2u) != 0;
    w->decorated = (config->flags & 4u) != 0;
    w->maximized = (config->flags & 16u) != 0;
    w->minimized = 0;
    w->fullscreen = (config->flags & CW_INITIAL_FULLSCREEN) != 0;
    w->topmost = (config->flags & 32u) != 0;
    w->parent = 0;
    w->scale = 1.0;
    w->dark = loop->dark;
    w->next = loop->windows;
    loop->windows = w;
    return w;
}

static void cwh_destroy(void *ctx, void *window) {
    CwhLoop *loop = ctx;
    if (!loop || !window) return;
    CwhWindow **link = &loop->windows;
    while (*link && (void *)*link != window) link = &(*link)->next;
    if (!*link) return;
    CwhWindow *w = *link;
    *link = w->next;
    free(w->title);
    free(w);
}

static int cwh_metrics(void *ctx, void *window, CwMetrics *out) {
    CwhLoop *loop = ctx;
    CwhWindow *w = cwh_live(loop, window);
    if (!w || !out) return cw_fail("Invalid headless window metrics request");
    *out = (CwMetrics){
        .width = w->width,
        .height = w->height,
        .x = w->x,
        .y = w->y,
        .scale = w->scale,
        .visible = w->visible,
        .maximized = w->maximized
    };
    return 1;
}

static int cwh_native(void *ctx, void *window, uint64_t out[4]) {
    (void)ctx;
    (void)window;
    (void)out;
    return cw_fail("Headless window has no native GPU handle");
}

static int cwh_title(void *ctx, void *window, const char *title) {
    CwhWindow *w = cwh_live(ctx, window);
    if (!w || !title) return cw_fail("Invalid headless window title request");
    char *copy = cwh_copy_title(title);
    if (!copy) return cw_fail("Cannot allocate headless window title");
    free(w->title);
    w->title = copy;
    return 1;
}

static int cwh_size(void *ctx, void *window, int width, int height) {
    CwhWindow *w = cwh_live(ctx, window);
    if (!w) return cw_fail("Invalid headless window size request");
    if (width <= 0 || height <= 0 || width > 32768 || height > 32768)
        return cw_fail("Invalid headless window dimensions");
    if (w->min_width > 0 && width < w->min_width) width = w->min_width;
    if (w->min_height > 0 && height < w->min_height) height = w->min_height;
    if (w->max_width > 0 && width > w->max_width) width = w->max_width;
    if (w->max_height > 0 && height > w->max_height) height = w->max_height;
    w->width = width;
    w->height = height;
    return 1;
}

static int cwh_visible(void *ctx, void *window, int visible) {
    CwhWindow *w = cwh_live(ctx, window);
    if (!w) return cw_fail("Invalid headless window visibility request");
    w->visible = visible != 0;
    return 1;
}

static int cwh_present(void *ctx, void *window, int width, int height,
                       const uint8_t *rgba, size_t length) {
    CwhWindow *w = cwh_live(ctx, window);
    if (!w) return cw_fail("Invalid headless frame submission");
    if (!rgba || width != w->width || height != w->height ||
        length != (size_t)width * (size_t)height * 4u)
        return cw_fail("Headless software frame does not match the window extent");
    return CW_SUBMITTED;
}

static int cwh_poll(void *ctx, CwEvent *out) {
    CwhLoop *loop = ctx;
    if (!loop || !out) {
        cw_fail("Invalid headless event poll");
        return -1;
    }
    for (CwhWindow *w = loop->windows; w; w = w->next) {
        if (cw_drag_next(&w->drag, w->token, out)) return 1;
        if (w->dark != loop->dark) {
            w->dark = loop->dark;
            *out = (CwEvent){.window = w->token, .kind = CW_THEME, .a = w->dark};
            return 1;
        }
    }
    if (loop->event_count == 0) return 0;
    *out = loop->events[loop->event_head];
    memset(&loop->events[loop->event_head], 0, sizeof(CwEvent));
    loop->event_head = (loop->event_head + 1u) % (size_t)CWH_EVENT_CAPACITY;
    loop->event_count--;
    return 1;
}

static int cwh_clipboard_get(void *ctx, void *owner, char *out,
                             size_t capacity, size_t *written) {
    CwhLoop *loop = ctx;
    if (!loop || !out || !written) {
        cw_fail("Invalid headless clipboard output");
        return -1;
    }
    *written = 0;
    if (!cwh_live(loop, owner)) {
        cw_fail("Invalid headless clipboard window");
        return -1;
    }
    if (!loop->clipboard) return 0;
    if (loop->clipboard_length > (size_t)CWH_CLIPBOARD_MAX) {
        cw_fail("Headless clipboard snapshot exceeds 1 MiB");
        return -1;
    }
    if (loop->clipboard_length >= capacity) {
        cw_fail("Headless clipboard output capacity is too small");
        return -1;
    }
    if (loop->clipboard_length)
        memcpy(out, loop->clipboard, loop->clipboard_length);
    out[loop->clipboard_length] = 0;
    *written = loop->clipboard_length;
    return 1;
}

static int cwh_clipboard_set(void *ctx, void *owner, const char *text,
                             size_t length) {
    CwhLoop *loop = ctx;
    if (!loop || !cwh_live(loop, owner)) {
        cw_fail("Invalid headless clipboard window");
        return 0;
    }
    if (length > (size_t)CWH_CLIPBOARD_MAX || (!text && length) ||
        (length && !cw_text_valid(text, length))) {
        cw_fail("Headless clipboard text is invalid or too large");
        return 0;
    }
    char *copy = malloc(length ? length : 1u);
    if (!copy) {
        cw_fail("Cannot allocate headless clipboard buffer");
        return 0;
    }
    if (length) memcpy(copy, text, length);
    free(loop->clipboard);
    loop->clipboard = copy;
    loop->clipboard_length = length;
    free(loop->image);
    loop->image = NULL;
    return 1;
}

static int cwh_image_set(void *ctx, void *owner, int width, int height, const uint8_t *rgba, size_t rgba_length,
                         const uint8_t *png, size_t png_length) {
    CwhLoop *loop = ctx;
    (void)png; (void)png_length;
    if (!cwh_live(loop, owner)) return cw_fail("Invalid headless clipboard window");
    uint8_t *copy = malloc(rgba_length);
    if (!copy) return cw_fail("Cannot allocate headless clipboard image");
    memcpy(copy, rgba, rgba_length);
    free(loop->image);
    free(loop->clipboard);
    loop->clipboard = NULL;
    loop->clipboard_length = 0;
    loop->image = copy;
    loop->image_width = width;
    loop->image_height = height;
    return 1;
}

static int cwh_image_get(void *ctx, void *owner, CwImage *out) {
    CwhLoop *loop = ctx;
    if (!cwh_live(loop, owner)) { cw_fail("Invalid headless clipboard window"); return -1; }
    if (!loop->image) return 0;
    size_t length = (size_t)loop->image_width * (size_t)loop->image_height * 4u;
    uint8_t *copy = malloc(length);
    if (!copy) { cw_fail("Cannot allocate headless clipboard image"); return -1; }
    memcpy(copy, loop->image, length);
    *out = (CwImage){CW_IMAGE_RGBA, loop->image_width, loop->image_height, copy, length};
    return 1;
}

// No screen to show it on: keep the request and answer at once.
static int cwh_message(void *ctx, void *owner, int style, const char *title, const char *text) {
    CwhLoop *loop = ctx;
    if (!cwh_live(loop, owner)) return cw_fail("Invalid headless message box parent");
    char *name = cwh_copy_title(title), *body = cwh_copy_title(text);
    if (!name || !body) { free(name); free(body); return cw_fail("Cannot allocate headless message box"); }
    free(loop->message_title);
    free(loop->message_text);
    loop->message_title = name;
    loop->message_text = body;
    loop->message_style = style;
    return 1;
}

static int cwh_tray(void *ctx, void *owner, const CwTray *tray, int change) {
    (void)tray; (void)change; // the common registry already holds the whole model
    return cwh_live(ctx, owner) ? 1 : cw_fail("Invalid headless tray window");
}

static int cwh_set_theme(CwhLoop *loop, int dark) { loop->dark = dark; return 1; }

// Replays what a desktop sends during an external file drag.
static int cwh_drag(CwhLoop *loop, CwhWindow *w, int action, double x, double y, const char *paths, size_t length) {
    if (action == 0) {
        if (!(x >= -1e7 && x <= 1e7 && y >= -1e7 && y <= 1e7)) return cw_fail("Invalid headless drag position");
        cw_drag_over(&w->drag, x, y);
        return 1;
    }
    if (action == 1) { cw_drag_end(&w->drag); return 1; }
    if (action != 2 || !paths || !length || paths[length - 1]) return cw_fail("Invalid headless drop");
    size_t events = 2;
    for (size_t i = 0; i < length;) {
        size_t size = strlen(paths + i);
        if (!size || size >= sizeof(((CwEvent *)0)->text) || !cw_text_valid(paths + i, size))
            return cw_fail("Headless drop paths need 1 to 1023 bytes of UTF-8");
        ++events;
        i += size + 1;
    }
    if (events > (size_t)CWH_EVENT_CAPACITY - loop->event_count) return cw_fail("Headless event queue is full");
    cw_drag_end(&w->drag);
    CwEvent event = {.window = w->token, .kind = CW_DROP_BEGIN};
    (void)cwh_push_event(loop, &event);
    for (size_t i = 0; i < length;) {
        event = (CwEvent){.window = w->token, .kind = CW_DROP_FILE, .length = strlen(paths + i)};
        memcpy(event.text, paths + i, event.length);
        (void)cwh_push_event(loop, &event);
        i += event.length + 1;
    }
    event = (CwEvent){.window = w->token, .kind = CW_DROP_END};
    return cwh_push_event(loop, &event);
}

static int cwh_edit(void *ctx, void *owner, int active,
                    double x, double y, double width, double height) {
    (void)ctx;
    (void)owner;
    (void)active;
    (void)x;
    (void)y;
    (void)width;
    (void)height;
    return 1;
}

static int cwh_dialog(void *ctx, void *owner, uint32_t request, int kind,
                      const char *filters, size_t filters_length,
                      const char *location) {
    CwhLoop *loop = ctx;
    CwhWindow *w = cwh_live(loop, owner);
    if (!w) return cw_fail("Invalid headless dialog request");
    (void)kind;
    (void)filters;
    (void)filters_length;
    (void)location;
    CwEvent event = {0};
    event.window = w->token;
    event.kind = CW_DIALOG;
    event.a = 0;
    event.b = 0;
    event.code = request;
    if (!cwh_push_event(loop, &event)) return 0;
    return 1;
}

static int cwh_cursor(void *ctx, void *owner, int icon, int visible, int grab) {
    (void)ctx;
    (void)owner;
    (void)icon;
    (void)visible;
    (void)grab;
    return 1;
}

static int cwh_manage(void *ctx, void *owner, int action, int a, int b) {
    CwhLoop *loop = ctx;
    CwhWindow *w = cwh_live(loop, owner);
    if (!w) return cw_fail("Invalid headless window management request");
    switch (action) {
        case 1:
            w->x = a;
            w->y = b;
            break;
        case 2:
            if (a != 0 && a != 1)
                return cw_fail("Headless only implements borderless fullscreen");
            w->fullscreen = a != 0;
            break;
        case 3:
            if (a != 0 && a != 1)
                return cw_fail("Invalid headless maximize request");
            w->maximized = a != 0;
            break;
        case 4:
            if (a != 0 && a != 1)
                return cw_fail("Invalid headless topmost request");
            w->topmost = a != 0;
            break;
        case 5:
            break;
        case 6: {
            uint64_t parent = (uint32_t)a | ((uint64_t)(uint32_t)b << 32);
            if (parent) {
                CwhWindow *p = cwh_token(loop, parent);
                if (!p || p == w)
                    return cw_fail("Invalid or cyclic headless modal parent");
                for (CwhWindow *ancestor = p; ancestor; ) {
                    if (ancestor == w)
                        return cw_fail("Cyclic headless modal parent");
                    if (!ancestor->parent) break;
                    ancestor = cwh_token(loop, ancestor->parent);
                }
            }
            w->parent = parent;
            break;
        }
        case CW_MANAGE_MINIMIZE:
            if (a || b) return cw_fail("Invalid headless minimize request");
            w->minimized = 1;
            break;
        case CW_MANAGE_MIN_SIZE:
            if (a < 0 || b < 0 || a > 32768 || b > 32768)
                return cw_fail("Invalid headless minimum size request");
            w->min_width = a;
            w->min_height = b;
            break;
        case CW_MANAGE_MAX_SIZE:
            if (a < 0 || b < 0 || a > 32768 || b > 32768)
                return cw_fail("Invalid headless maximum size request");
            w->max_width = a;
            w->max_height = b;
            break;
        case CW_MANAGE_RESTORE:
            if (a || b) return cw_fail("Invalid headless restore request");
            w->minimized = 0;
            w->maximized = 0;
            break;
        case CW_MANAGE_DECORATIONS:
            if (a != 0 && a != 1)
                return cw_fail("Invalid headless decorations request");
            w->decorated = a != 0;
            break;
        default:
            return cw_fail("Invalid headless window management request");
    }
    return 1;
}

static int cwh_dark_mode(void *ctx) {
    return ((const CwhLoop *)ctx)->dark;
}

static int cwh_geometry(void *ctx, void *owner, int32_t out[5]) {
    CwhLoop *loop = ctx;
    CwhWindow *w = cwh_live(loop, owner);
    if (!w || !out) return cw_fail("Invalid headless geometry request");
    int32_t flags = CW_GEOM_POSITION;
    if (w->minimized) flags |= CW_GEOM_MINIMIZED;
    if (w->maximized) flags |= CW_GEOM_MAXIMIZED;
    if (w->fullscreen) flags |= CW_GEOM_FULLSCREEN;
    if (w->topmost) flags |= CW_GEOM_TOPMOST;
    if (w->decorated) flags |= CW_GEOM_DECORATED;
    out[0] = w->x;
    out[1] = w->y;
    out[2] = w->width;
    out[3] = w->height;
    out[4] = flags;
    return 1;
}

static int cwh_set_icon(void *ctx, void *owner, int32_t size,
                        const uint8_t *rgba, size_t length) {
    CwhWindow *w = cwh_live(ctx, owner);
    if (!w) return cw_fail("Invalid headless window");
    if (size < 1 || size > 512 || !rgba ||
        length != (size_t)size * (size_t)size * 4u)
        return cw_fail("A headless window icon must be square RGBA8, 1 to 512 pixels per side");
    return 1;
}

static int cwh_set_hit_regions(void *ctx, void *owner,
                               const int32_t *regions, size_t count) {
    CwhWindow *w = cwh_live(ctx, owner);
    if (!w) return cw_fail("Invalid headless window");
    cw_hits_set(&w->hits, regions, count);
    return 1;
}

static int cwh_wait(void *ctx, int timeout_ms) {
    (void)ctx;
    (void)timeout_ms;
    return 0;
}

static const CwBackend *cw_headless_backend(void) {
    static const CwBackend backend = {
        .capabilities = CW_CAP_LIFECYCLE | CW_CAP_SOFTWARE | CW_CAP_POINTER |
                        CW_CAP_KEYBOARD | CW_CAP_TEXT | CW_CAP_PREEDIT |
                        CW_CAP_HIDPI | CW_CAP_CLIPBOARD | CW_CAP_DIALOGS |
                        CW_CAP_DROP | CW_CAP_CURSOR | CW_CAP_MANAGE |
                        CW_CAP_TRAY | CW_CAP_IMAGE | CW_CAP_MESSAGE |
                        CW_CAP_DRAG | CW_CAP_THEME | CW_CAP_HIT_REGIONS,
        .open = cwh_open,
        .close = cwh_close,
        .create = cwh_create,
        .destroy = cwh_destroy,
        .metrics = cwh_metrics,
        .native = cwh_native,
        .title = cwh_title,
        .size = cwh_size,
        .visible = cwh_visible,
        .present = cwh_present,
        .poll = cwh_poll,
        .clipboard_get = cwh_clipboard_get,
        .clipboard_set = cwh_clipboard_set,
        .edit = cwh_edit,
        .dialog = cwh_dialog,
        .cursor = cwh_cursor,
        .manage = cwh_manage,
        .dark_mode = cwh_dark_mode,
        .geometry = cwh_geometry,
        .set_icon = cwh_set_icon,
        .set_hit_regions = cwh_set_hit_regions,
        .wait = cwh_wait,
        .image_get = cwh_image_get,
        .image_set = cwh_image_set,
        .message = cwh_message,
        .tray = cwh_tray
    };
    return &backend;
}

#endif
