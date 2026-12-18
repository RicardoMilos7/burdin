// Native transport for the official window package. Unlike project C files,
// this allowlisted source is compiled into and distributed with the compiler.
#include "window_host.h"
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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

#if defined(__linux__)
#include "host_x11.h"
#include "host_wayland.h"
#endif

// Backends are deliberately opt-in until the parity matrix is complete. Radish's
// existing SDL host and deterministic EventLoop.headless remain unchanged.
static const CwBackend *cw_backend(int kind) {
#if defined(__linux__)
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
    uint64_t token;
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
static CwLoop *cw_loops;
static uint64_t cw_next_token = 1;
static size_t cw_loop_count;

static uint64_t cw_token(void) {
    // Never wrap a token: an old user-visible ID must not name a new object.
    if (cw_next_token == INT64_MAX) { cw_fail("Native window token space exhausted"); return 0; }
    return cw_next_token++;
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
uint64_t carrot_window_open(int kind) {
    const CwBackend *api = cw_backend(kind);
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
unsigned carrot_window_capabilities(uint64_t token) {
    CwLoop *loop = cw_loop(token);
    return loop ? loop->api->capabilities : 0;
}
void carrot_window_close(uint64_t token) {
    CwLoop *loop = cw_loop(token);
    if (!loop) return;
    while (loop->windows) {
        CwWindow *window = loop->windows;
        loop->windows = window->next;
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
    if (!title || !values || count != 9 || !cw_extent(values[0], values[1]) || (values[8] & ~15)) {
        cw_fail("Invalid native window configuration"); return 0;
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
        if (event.kind < CW_CLOSE || event.kind > CW_DROP_END || event.length >= sizeof(event.text)) {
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
