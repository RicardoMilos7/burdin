// Deterministic in-memory native transport for headless/dummy testing.
// No OS APIs or headers are used, so it behaves the same on every target.
#ifndef CARROT_WINDOW_HOST_HEADLESS_H
#define CARROT_WINDOW_HOST_HEADLESS_H

#include "window_host.h"
#include <stdlib.h>
#include <string.h>

enum {
    CWH_EVENT_CAPACITY = 64,
    CWH_CLIPBOARD_MAX = 1048576,
    CWH_HIT_REGION_LIMIT = 16,
    CWH_HIT_ROLE_MAX = 9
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
} CwhWindow;

typedef struct CwhLoop {
    CwhWindow *windows;
    CwEvent events[CWH_EVENT_CAPACITY];
    size_t event_head;
    size_t event_count;
    char *clipboard;
    size_t clipboard_length;
} CwhLoop;

static char *cwh_copy_title(const char *title) {
    size_t length = strlen(title) + 1u;
    char *copy = malloc(length);
    if (copy) memcpy(copy, title, length);
    return copy;
}

static int cwh_utf8(const char *text, size_t length) {
    size_t i = 0;
    while (i < length) {
        unsigned lead = (unsigned char)text[i++];
        if (!lead) return 0;
        if (lead < 0x80u) continue;
        unsigned rest;
        uint32_t cp, minimum;
        if (lead >= 0xc2u && lead <= 0xdfu) {
            rest = 1u; cp = lead & 0x1fu; minimum = 0x80u;
        } else if (lead >= 0xe0u && lead <= 0xefu) {
            rest = 2u; cp = lead & 0x0fu; minimum = 0x800u;
        } else if (lead >= 0xf0u && lead <= 0xf4u) {
            rest = 3u; cp = lead & 0x07u; minimum = 0x10000u;
        } else {
            return 0;
        }
        if (rest > length - i) return 0;
        for (unsigned j = 0; j < rest; ++j) {
            unsigned next = (unsigned char)text[i++];
            if ((next & 0xc0u) != 0x80u) return 0;
            cp = (cp << 6) | (next & 0x3fu);
        }
        if (cp < minimum || cp > 0x10ffffu ||
            (cp >= 0xd800u && cp <= 0xdfffu)) return 0;
    }
    return 1;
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
        (length && !cwh_utf8(text, length))) {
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
    return 1;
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
    (void)ctx;
    return 0;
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
    if (count > (size_t)CWH_HIT_REGION_LIMIT || (count && !regions))
        return cw_fail("Headless hit tests accept at most 16 regions");
    for (size_t i = 0; i < count; ++i) {
        const int32_t *r = regions + i * 5u;
        if (r[0] < 0 || r[1] < 0 || r[2] < 1 || r[2] > 32768 ||
            r[3] < 1 || r[3] > 32768 || r[0] > 32768 - r[2] ||
            r[1] > 32768 - r[3] || r[4] < 0 ||
            r[4] > CWH_HIT_ROLE_MAX)
            return cw_fail("Invalid headless hit region rectangle or role");
    }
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
                        CW_CAP_DROP | CW_CAP_CURSOR | CW_CAP_MANAGE,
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
        .wait = cwh_wait
    };
    return &backend;
}

#endif
