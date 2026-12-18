// Platform-neutral helpers every backend shares: hit regions, the external
// file-drag preview, and image bytes. Nothing here calls the OS, so the headless
// backend and the C fixtures exercise the same code.
#ifndef CARROT_WINDOW_STATE_H
#define CARROT_WINDOW_STATE_H
#include "window_host.h"
#include <stdlib.h>
#include <string.h>

// Hit regions use the same units as geometry(): physical pixels on Win32 and
// X11, surface units on Wayland, and points on AppKit.
static void cw_hits_set(CwHitMap *map, const int32_t *regions, size_t count) {
    map->count = count;
    if (count) memcpy(map->regions, regions, count * sizeof(map->regions[0]));
}
// The first matching region wins; a point in no region is ordinary client area.
// Regions left outside a window that shrank simply no longer match.
static int cw_hits_role(const CwHitMap *map, double x, double y) {
    for (size_t i = 0; i < map->count; ++i) {
        const int32_t *r = map->regions[i];
        if (x >= r[0] && y >= r[1] && x < (double)r[0] + r[2] && y < (double)r[1] + r[3]) return r[4];
    }
    return CW_HIT_CLIENT;
}

// One external file drag over a window. The drag lives beside the event queue,
// not in it, so a fast pointer leaves one pending position, never a backlog.
static void cw_drag_over(CwDrag *drag, double x, double y) {
    if (!drag->active) drag->active = drag->entered = 1;
    else if (!drag->entered && (drag->x != x || drag->y != y)) drag->moved = 1;
    drag->x = x;
    drag->y = y;
}
// Leaving, cancelling and dropping all end the preview. A drag that came and
// went between two polls was never reported, so it ends without an event.
static void cw_drag_end(CwDrag *drag) {
    if (!drag->active) return;
    if (!drag->entered) drag->left = 1;
    drag->active = drag->entered = drag->moved = 0;
}
static int cw_drag_next(CwDrag *drag, uint64_t window, CwEvent *out) {
    int kind = drag->left ? CW_DRAG_LEAVE : drag->entered ? CW_DRAG_ENTER : drag->moved ? CW_DRAG_MOVE : 0;
    if (!kind) return 0;
    *out = (CwEvent){.window = window, .kind = kind};
    if (kind == CW_DRAG_LEAVE) { drag->left = 0; return 1; }
    out->x = drag->x;
    out->y = drag->y;
    drag->entered = drag->moved = 0;
    return 1;
}

// Copy one PNG out of a transfer that may be padded. Returns 1, or -1 for data
// that is not a complete chunk sequence from signature to IEND.
static int cw_png_image(const uint8_t *bytes, size_t size, CwImage *out) {
    static const uint8_t signature[8] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};
    size_t at = sizeof(signature);
    int complete = 0;
    if (bytes && size >= at && !memcmp(bytes, signature, at)) while (!complete && size - at >= 12) {
        size_t length = (size_t)bytes[at] << 24 | (size_t)bytes[at + 1] << 16 | (size_t)bytes[at + 2] << 8 | bytes[at + 3];
        if (length > size - at - 12) break;
        complete = !memcmp(bytes + at + 4, "IEND", 4);
        at += length + 12;
    }
    if (!complete) { cw_fail("Clipboard PNG is damaged or incomplete"); return -1; }
    if (at > CW_IMAGE_PNG_BYTES) { cw_fail("Clipboard PNG exceeds 64 MiB"); return -1; }
    uint8_t *copy = malloc(at);
    if (!copy) { cw_fail("Cannot allocate clipboard image"); return -1; }
    memcpy(copy, bytes, at);
    *out = (CwImage){CW_IMAGE_PNG, 0, 0, copy, at};
    return 1;
}

// Fit the icon into a centered square by averaging source boxes. Alpha weights
// the colors, so transparent pixels never darken an edge.
static void cw_tray_square(const CwTray *tray, int size, uint8_t *out) {
    memset(out, 0, (size_t)size * (size_t)size * 4u);
    int side = tray->width > tray->height ? tray->width : tray->height;
    int width = tray->width * size / side, height = tray->height * size / side;
    if (!width) width = 1;
    if (!height) height = 1;
    int left = (size - width) / 2, top = (size - height) / 2;
    for (int y = 0; y < height; ++y) for (int x = 0; x < width; ++x) {
        int x0 = x * tray->width / width, x1 = (x + 1) * tray->width / width;
        int y0 = y * tray->height / height, y1 = (y + 1) * tray->height / height;
        if (x1 <= x0) x1 = x0 + 1;
        if (y1 <= y0) y1 = y0 + 1;
        uint64_t sum[4] = {0};
        for (int sy = y0; sy < y1; ++sy) for (int sx = x0; sx < x1; ++sx) {
            const uint8_t *from = tray->rgba + ((size_t)sy * (size_t)tray->width + (size_t)sx) * 4u;
            for (int c = 0; c < 3; ++c) sum[c] += (uint64_t)from[c] * from[3];
            sum[3] += from[3];
        }
        uint8_t *to = out + ((size_t)(y + top) * (size_t)size + (size_t)(x + left)) * 4u;
        uint64_t count = (uint64_t)(x1 - x0) * (uint64_t)(y1 - y0);
        for (int c = 0; c < 3; ++c) to[c] = sum[3] ? (uint8_t)((sum[c] + sum[3] / 2) / sum[3]) : 0;
        to[3] = (uint8_t)((sum[3] + count / 2) / count);
    }
}
#endif
