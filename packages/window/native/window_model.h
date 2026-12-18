// What the common registry validates and owns before a backend sees it.
#ifndef CARROT_WINDOW_MODEL_H
#define CARROT_WINDOW_MODEL_H
#include "window_state.h"

// UTF-8 without NUL. Rejects overlong forms, surrogates and truncated scalars.
static int cw_text_valid(const char *text, size_t length) {
    for (size_t i = 0; i < length;) {
        unsigned lead = (unsigned char)text[i++];
        if (!lead) return 0;
        if (lead < 0x80u) continue;
        unsigned rest = lead >= 0xc2u && lead <= 0xdfu ? 1u : lead >= 0xe0u && lead <= 0xefu ? 2u :
                        lead >= 0xf0u && lead <= 0xf4u ? 3u : 0u;
        if (!rest || rest > length - i) return 0;
        uint32_t scalar = lead & (0x3fu >> rest);
        for (unsigned j = 0; j < rest; ++j) {
            unsigned next = (unsigned char)text[i++];
            if ((next & 0xc0u) != 0x80u) return 0;
            scalar = (scalar << 6) | (next & 0x3fu);
        }
        if ((rest == 2u && scalar < 0x800u) || (rest == 3u && scalar < 0x10000u) || scalar > 0x10ffffu ||
            (scalar >= 0xd800u && scalar <= 0xdfffu)) return 0;
    }
    return 1;
}
// Length up to limit, or limit + 1 for a longer string.
static size_t cw_text_length(const char *text, size_t limit) {
    size_t length = 0;
    while (length <= limit && text[length]) ++length;
    return length;
}

static int cw_hits_valid(const int32_t *regions, size_t count) {
    if (count > CW_HIT_LIMIT || (count && !regions)) return 0;
    for (size_t i = 0; i < count; ++i) {
        const int32_t *r = regions + i * 5u;
        if (r[0] < 0 || r[1] < 0 || r[2] < 1 || r[2] > 32768 || r[3] < 1 || r[3] > 32768 ||
            r[0] > 32768 - r[2] || r[1] > 32768 - r[3] || r[4] < 0 || r[4] > CW_HIT_RESIZE_W) return 0;
    }
    return 1;
}

static void cw_tray_free(CwTray *tray) {
    if (!tray) return;
    for (size_t i = 0; i < tray->count; ++i) free(tray->items[i].label);
    free(tray->rgba);
    free(tray->tooltip);
    free(tray);
}
static char *cw_tray_copy(const char *text, size_t limit) {
    size_t length = text ? cw_text_length(text, limit) : 0;
    if (!text || length > limit || !cw_text_valid(text, length)) { cw_fail("Tray text must be bounded UTF-8"); return NULL; }
    char *copy = malloc(length + 1);
    if (!copy) { cw_fail("Cannot allocate tray text"); return NULL; }
    memcpy(copy, text, length + 1);
    return copy;
}
// A label is one nonblank line; the platforms draw tabs and breaks differently.
static char *cw_tray_label(const char *label) {
    if (!label || !label[strspn(label, " ")] || strpbrk(label, "\t\r\n")) {
        cw_fail("Expected a nonblank, single-line tray label"); return NULL;
    }
    return cw_tray_copy(label, CW_TRAY_LABEL_BYTES);
}
static uint8_t *cw_tray_pixels(int width, int height, const uint8_t *rgba, size_t length) {
    if (width < 1 || height < 1 || width > CW_TRAY_ICON_LIMIT || height > CW_TRAY_ICON_LIMIT || !rgba ||
        length != (size_t)width * (size_t)height * 4u) {
        cw_fail("Expected a non-empty RGBA8 tray icon no larger than 1024x1024"); return NULL;
    }
    uint8_t *copy = malloc(length);
    if (!copy) { cw_fail("Cannot allocate tray icon"); return NULL; }
    memcpy(copy, rgba, length);
    return copy;
}
static CwTrayItem *cw_tray_find(CwTray *tray, uint32_t id) {
    if (tray && id) for (size_t i = 0; i < tray->count; ++i) if (tray->items[i].id == id) return &tray->items[i];
    return NULL;
}
// Whether a click may still be delivered: the entry can be removed or disabled
// after the shell opened its copy of the menu.
static int cw_tray_accepts(const CwTray *tray, uint32_t command) {
    if (tray) for (size_t i = 0; i < tray->count; ++i)
        if (tray->items[i].command == command && tray->items[i].enabled) return 1;
    return 0;
}
#endif
