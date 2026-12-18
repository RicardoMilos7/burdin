// XIM preedit callbacks and explicit caret hints. Opening a native window never
// mutates the application's process-global C locale or locale modifiers.
#ifndef CARROT_WINDOW_X11_IME_H
#define CARROT_WINDOW_X11_IME_H
#include <uchar.h>
#include <wchar.h>
#define CWX_IME_CHARS (CWX_TEXT_MAX / sizeof(uint32_t))
typedef struct CwxIme {
    CwxLoop *loop;
    CwxHost *host;
    CwxImCallback callbacks[4];
    uint32_t *characters;
    size_t length, capacity, caret;
    int active, focused, composing, callbacks_style;
} CwxIme;
static int cwx_scalar(uint32_t cp) { return cp && cp <= 0x10FFFFu && !(cp >= 0xD800u && cp <= 0xDFFFu); }
static size_t cwx_utf8_size(uint32_t cp) { return cp < 0x80u ? 1 : cp < 0x800u ? 2 : cp < 0x10000u ? 3 : 4; }
static size_t cwx_utf8_write(char *out, uint32_t cp) {
    size_t n = cwx_utf8_size(cp);
    if (n == 1) out[0] = (char)cp;
    else {
        for (size_t i = n - 1; i; --i) { out[i] = (char)(0x80u | (cp & 63u)); cp >>= 6; }
        out[0] = (char)((n == 2 ? 0xC0u : n == 3 ? 0xE0u : 0xF0u) | cp);
    }
    return n;
}
static int cwx_ime_live(CwxIme *ime) {
    return ime && ime->host && ime->host->ime == ime && ime->host->window &&
        ime->host->visible && ime->active && ime->focused && cwx_accepts_input(ime->loop, ime->host);
}
static void cwx_ime_clear(CwxIme *ime) {
    if (ime->characters) { ime->loop->ime_bytes -= ime->capacity * sizeof(uint32_t); free(ime->characters); }
    ime->characters = NULL; ime->length = ime->capacity = ime->caret = 0; ime->composing = 0;
}
static int cwx_preedit_emit(CwxIme *ime, int visible_caret) {
    if (!ime->host || !ime->host->window) return 0;
    size_t bytes = 0, caret = 0;
    for (size_t i = 0; i < ime->length; ++i) { if (i < ime->caret) caret += cwx_utf8_size(ime->characters[i]); bytes += cwx_utf8_size(ime->characters[i]); }
    if (bytes > CWX_TEXT_MAX) return 0;
    char *text = malloc(bytes + 1);
    if (!text) return 0;
    size_t offset = 0;
    for (size_t i = 0; i < ime->length; ++i) offset += cwx_utf8_write(text + offset, ime->characters[i]);
    text[bytes] = 0;
    int result = cwx_text_packet(ime->loop, ime->host, CW_PREEDIT, text, bytes, visible_caret ? (int)caret : -1, visible_caret ? (int)caret : -1);
    free(text); return result;
}
static void cwx_ime_bad(CwxIme *ime, const char *message) {
    cwx_ime_clear(ime); (void)cwx_preedit_emit(ime, 0);
    ime->loop->text_failed = 1; cw_fail(message);
}
static int cwx_ime_start(void *ic, char *data, void *details) {
    (void)ic; (void)details; CwxIme *ime = (CwxIme *)data;
    if (!cwx_ime_live(ime)) return 0;
    cwx_ime_clear(ime); ime->composing = 1; (void)cwx_preedit_emit(ime, 1);
    return (int)CWX_IME_CHARS;
}
static void cwx_ime_done(void *ic, char *data, void *details) {
    (void)ic; (void)details; CwxIme *ime = (CwxIme *)data;
    if (!ime || !ime->host) return;
    cwx_ime_clear(ime); (void)cwx_preedit_emit(ime, 0);
}
static int cwx_ime_decode(const CwxImText *text, uint32_t **characters, size_t *length) {
    *characters = NULL; *length = 0;
    if (!text || !text->length || !text->text.bytes) return 1;
    uint32_t *out = malloc((size_t)text->length * sizeof(*out));
    if (!out) return 0;
    mbstate_t state; memset(&state, 0, sizeof(state));
    const char *bytes = text->text.bytes;
    for (size_t i = 0; i < text->length; ++i) {
        uint32_t cp = 0;
        if (text->wide) cp = (uint32_t)text->text.characters[i];
        else {
            char32_t value = 0;
            size_t used = mbrtoc32(&value, bytes, MB_CUR_MAX, &state);
            if (used == (size_t)-1 || used == (size_t)-2 || !used) { free(out); return 0; }
            if (used != (size_t)-3) bytes += used;
            cp = (uint32_t)value;
        }
        if (!cwx_scalar(cp)) { free(out); return 0; }
        out[i] = cp;
    }
    *characters = out; *length = text->length; return 1;
}
static void cwx_ime_draw(void *ic, char *data, void *details) {
    (void)ic; CwxIme *ime = (CwxIme *)data; CwxImDraw *draw = details;
    if (!cwx_ime_live(ime) || !draw) return;
    if (draw->first < 0 || draw->removed < 0 || (size_t)draw->first > ime->length || (size_t)draw->removed > ime->length - (size_t)draw->first) {
        cwx_ime_bad(ime, "Invalid XIM preedit replacement range"); return;
    }
    // NULL text means deletion. Non-NULL text with a NULL string means a
    // feedback-only update, not deletion or insertion (Xlib R6 semantics).
    if (!draw->text || draw->text->text.bytes) {
        uint32_t *insert = NULL; size_t count = 0;
        if (!cwx_ime_decode(draw->text, &insert, &count)) { cwx_ime_bad(ime, "Invalid locale or wide-character XIM preedit text"); return; }
        size_t next = ime->length - (size_t)draw->removed + count;
        if (next > CWX_IME_CHARS) { free(insert); cwx_ime_bad(ime, "XIM preedit exceeds its character budget"); return; }
        if (next > ime->capacity) {
            size_t capacity = ime->capacity ? ime->capacity : 32;
            while (capacity < next) capacity *= 2;
            size_t added = (capacity - ime->capacity) * sizeof(uint32_t);
            if (added > CWX_TEXT_TOTAL - ime->loop->ime_bytes) { free(insert); cwx_ime_bad(ime, "XIM aggregate preedit storage exceeded"); return; }
            uint32_t *grown = realloc(ime->characters, capacity * sizeof(*grown));
            if (!grown) { free(insert); cwx_ime_bad(ime, "Cannot allocate XIM preedit storage"); return; }
            ime->loop->ime_bytes += added; ime->characters = grown; ime->capacity = capacity;
        }
        size_t first = (size_t)draw->first, removed = (size_t)draw->removed;
        if (ime->length > first + removed) memmove(ime->characters + first + count, ime->characters + first + removed, (ime->length - first - removed) * sizeof(uint32_t));
        if (count) memcpy(ime->characters + first, insert, count * sizeof(*insert));
        free(insert); ime->length = next;
    }
    if (draw->caret < 0 || (size_t)draw->caret > ime->length) { cwx_ime_bad(ime, "Invalid XIM preedit caret"); return; }
    ime->caret = (size_t)draw->caret; ime->composing = 1;
    if (!cwx_preedit_emit(ime, 1)) cwx_ime_bad(ime, "Cannot queue XIM preedit text");
}
static int cwx_ime_space(uint32_t c) { return c <= 0x20u || c == 0x85u || c == 0xA0u || c == 0x1680u || (c >= 0x2000u && c <= 0x200Au) || c == 0x2028u || c == 0x2029u || c == 0x202Fu || c == 0x205Fu || c == 0x3000u; }
static void cwx_ime_caret(void *ic, char *data, void *details) {
    (void)ic; CwxIme *ime = (CwxIme *)data; CwxImCaret *caret = details;
    if (!cwx_ime_live(ime) || !caret) return;
    size_t position = ime->caret;
    switch (caret->direction) {
    case 0: if (position < ime->length) ++position; break;
    case 1: if (position) --position; break;
    case 2: while (position < ime->length && !cwx_ime_space(ime->characters[position])) ++position;
            while (position < ime->length && cwx_ime_space(ime->characters[position])) ++position;
            break;
    case 3: while (position && cwx_ime_space(ime->characters[position - 1])) --position;
            while (position && !cwx_ime_space(ime->characters[position - 1])) --position;
            break;
    case 4: case 7: case 8: while (position && ime->characters[position - 1] != '\n') --position; break;
    case 5: case 6: case 9: while (position < ime->length && ime->characters[position] != '\n') ++position; break;
    case 10: if (caret->position >= 0 && (size_t)caret->position <= ime->length) position = (size_t)caret->position; break;
    default: break;
    }
    ime->caret = position; caret->position = (int)position;
    (void)cwx_preedit_emit(ime, caret->style != 0);
}
static void cwx_im_destroyed(void *im, char *data, void *details) {
    (void)im; (void)details; CwxLoop *loop = (CwxLoop *)data; loop->im = NULL;
    for (CwxHost *host = loop->hosts; host; host = host->next) {
        host->ic = NULL;
        if (host->ime) { host->ime->active = host->ime->focused = 0; cwx_ime_clear(host->ime); (void)cwx_preedit_emit(host->ime, 0); }
    }
}
static CwxIM cwx_ime_open(CwxLoop *loop) {
    if (!loop->api.SetIMValues) return NULL;
    CwxIM im = loop->api.OpenIM(loop->display, NULL, NULL, NULL);
    if (!im) return NULL;
    loop->im = im;
    loop->im_destroy.client_data = (char *)loop; loop->im_destroy.callback = cwx_im_destroyed;
    char *bad = loop->api.SetIMValues(im, "destroyCallback", &loop->im_destroy, NULL);
    if (loop->im != im) return NULL;
    if (bad) { loop->im = NULL; loop->api.CloseIM(im); return NULL; }
    return im;
}
static void cwx_ime_retire(CwxLoop *loop, CwxHost *host) {
    cwx_text_retire(loop, host->token);
    CwxIme *ime = host->ime;
    if (!ime) { if (host->ic) loop->api.DestroyIC(host->ic); host->ic = NULL; return; }
    ime->host = NULL;
    if (host->ic) { loop->api.UnsetICFocus(host->ic); loop->api.DestroyIC(host->ic); }
    host->ic = NULL; cwx_ime_clear(ime); free(ime); host->ime = NULL;
}
static void cwx_ime_create(CwxLoop *loop, CwxHost *host) {
    if (!loop->im) return;
    cwx_ime_retire(loop, host);
    CwxIme *ime = calloc(1, sizeof(*ime));
    if (!ime) return;
    ime->loop = loop; ime->host = host; host->ime = ime;
    unsigned long style = 0x408UL;
    if (loop->api.GetIMValues && loop->api.VaCreateNestedList) {
        CwxImStyles *styles = NULL;
        char *bad = loop->api.GetIMValues(loop->im, "queryInputStyle", &styles, NULL);
        if (!bad && styles) {
            for (unsigned i = 0; i < styles->count; ++i) if (styles->styles[i] == 0x402UL || styles->styles[i] == 0x802UL) { style = styles->styles[i]; break; }
        }
        if (styles) loop->api.Free(styles);
    }
    void *nested = NULL;
    if ((style & 0xFFUL) == 2) {
        int (*start)(void *, char *, void *) = cwx_ime_start;
        _Static_assert(sizeof(start) == sizeof(ime->callbacks[0].callback), "XIM callback function pointer ABI");
        memcpy(&ime->callbacks[0].callback, &start, sizeof(start));
        ime->callbacks[1].callback = cwx_ime_done; ime->callbacks[2].callback = cwx_ime_draw; ime->callbacks[3].callback = cwx_ime_caret;
        for (unsigned i = 0; i < 4; ++i) ime->callbacks[i].client_data = (char *)ime;
        nested = loop->api.VaCreateNestedList(0, "preeditStartCallback", &ime->callbacks[0], "preeditDoneCallback", &ime->callbacks[1], "preeditDrawCallback", &ime->callbacks[2], "preeditCaretCallback", &ime->callbacks[3], NULL);
        if (nested) host->ic = loop->api.CreateIC(loop->im, "inputStyle", style, "clientWindow", host->window,
                                                "focusWindow", host->window, "preeditAttributes", nested, NULL);
        ime->callbacks_style = host->ic != NULL;
        if (nested) loop->api.Free(nested);
    }
    if (!host->ic) host->ic = loop->api.CreateIC(loop->im, "inputStyle", 0x408UL, "clientWindow", host->window, "focusWindow", host->window, NULL);
    if (host->ic && loop->api.GetICValues) {
        long events = 0;
        if (!loop->api.GetICValues(host->ic, "filterEvents", &events, NULL)) { host->event_mask |= events; loop->api.SelectInput(loop->display, host->window, host->event_mask); }
    }
    if (host->ic && loop->api.SetICValues) (void)loop->api.SetICValues(host->ic, "r6PreeditCallback", 1, NULL);
}
static void cwx_ime_focus(CwxLoop *loop, CwxHost *host, int focused) {
    if (!host->ic || !host->ime) return;
    if (focused && host->visible && host->ime->active && cwx_accepts_input(loop, host)) { host->ime->focused = 1; loop->api.SetICFocus(host->ic); }
    else {
        host->ime->focused = 0;
        loop->api.UnsetICFocus(host->ic);
        if (loop->api.utf8ResetIC) { char *discard = loop->api.utf8ResetIC(host->ic); if (discard) loop->api.Free(discard); }
        if (host->ime->composing) { cwx_ime_clear(host->ime); (void)cwx_preedit_emit(host->ime, 0); }
    }
}
static int cwx_edit(void *state, void *owner, int active, double x, double y, double width, double height) {
    CwxLoop *loop = state; CwxHost *host = owner; (void)width;
    if (!host->window) return cw_fail("X11 editor window was destroyed");
    cwx_begin(loop);
    if (!active) {
        if (host->ime) host->ime->active = 0;
        cwx_ime_focus(loop, host, 0); return cwx_end(loop);
    }
    if (!host->visible || !cwx_accepts_input(loop, host)) { (void)cwx_end(loop); return cw_fail("Cannot activate a hidden or covered X11 editor"); }
    CwxWindow focus = 0; int revert = 0;
    loop->api.GetInputFocus(loop->display, &focus, &revert);
    if (focus != host->window) { (void)cwx_end(loop); return cw_fail("Cannot activate an unfocused X11 editor"); }
    if (!loop->im) loop->im = cwx_ime_open(loop);
    if (!host->ic && loop->im) cwx_ime_create(loop, host);
    if (!host->ic || !host->ime) { (void)cwx_end(loop); return cw_fail("No XIM input context is available (configure LC_CTYPE and an XIM service)"); }
    host->ime->active = host->ime->focused = 1; loop->api.SetICFocus(host->ic);
    int positioned = 0;
    if (loop->api.SetICValues && loop->api.VaCreateNestedList) {
        double baseline = y + height;
        CwxPoint spot = {(short)(x < SHRT_MIN ? SHRT_MIN : x > SHRT_MAX ? SHRT_MAX : x),
                         (short)(baseline < SHRT_MIN ? SHRT_MIN : baseline > SHRT_MAX ? SHRT_MAX : baseline)};
        void *nested = loop->api.VaCreateNestedList(0, "spotLocation", &spot, NULL);
        if (nested) { positioned = loop->api.SetICValues(host->ic, "preeditAttributes", nested, NULL) == NULL; loop->api.Free(nested); }
    }
    int clean = cwx_end(loop);
    if (!positioned && clean) return cw_fail("XIM text input is active but this input method rejected the caret-position hint");
    return clean;
}
static void cwx_text(CwxLoop *loop, CwxHost *host, CwxKeyEvent *key) {
    CwxKeySym symbol = 0;
    if (host->ic && host->ime && host->ime->active && host->ime->focused) {
        char small[1024]; char *bytes = small; size_t capacity = sizeof(small); int status = 0;
        int n = loop->api.utf8LookupString(host->ic, key, bytes, (int)capacity, &symbol, &status);
        if (status == -1) {
            if (n <= 0 || (size_t)n > CWX_TEXT_MAX) { cwx_ime_bad(host->ime, "XIM committed text exceeds 1 MiB"); return; }
            capacity = (size_t)n; bytes = malloc(capacity);
            if (!bytes) { cwx_ime_bad(host->ime, "Cannot allocate XIM committed text"); return; }
            n = loop->api.utf8LookupString(host->ic, key, bytes, (int)capacity, &symbol, &status);
        }
        if ((status == 2 || status == 4) && n > 0 && (size_t)n <= capacity) {
            // Return/Tab/backspace controls are keyboard commands, not duplicate text.
            if (!(n == 1 && ((unsigned char)bytes[0] < 32 || (unsigned char)bytes[0] == 127)))
                (void)cwx_text_packet(loop, host, CW_IME_COMMIT, bytes, (size_t)n, 0, 0);
        } else if (status == -1) cwx_ime_bad(host->ime, "XIM text grew beyond its requested buffer");
        if (bytes != small) free(bytes);
    } else {
        char bytes[256], utf8[512]; size_t length = 0;
        int n = loop->api.LookupString(key, bytes, (int)sizeof(bytes), &symbol, NULL);
        if (n > 0 && n < (int)sizeof(bytes)) for (int i = 0; i < n; ++i) {
            unsigned c = (unsigned char)bytes[i]; if (c < 32 || c == 127) continue;
            if (c >= 128) utf8[length++] = (char)(0xC0u | (c >> 6));
            utf8[length++] = (char)(c >= 128 ? 0x80u | (c & 63u) : c);
        }
        if (length) (void)cwx_text_packet(loop, host, CW_TEXT, utf8, length, 0, 0);
    }
}

// Kept separate from normal window initialization so applications do not
// acquire a surprise process-global locale mutation while other threads run.
#include <locale.h>
static int cwx_configure_text_locale(void) {
    static void *locale_library;
    const char *before = setlocale(LC_CTYPE, NULL);
    if (!before) return cw_fail("Cannot query the process text locale");
    char *saved = malloc(strlen(before) + 1);
    if (!saved) return cw_fail("Cannot preserve the process text locale");
    strcpy(saved, before);
    if (!setlocale(LC_CTYPE, "")) { free(saved); return cw_fail("The environment's LC_CTYPE locale is not installed"); }
    void *library = locale_library ? locale_library : dlopen("libX11.so.6", RTLD_LOCAL | RTLD_NOW);
    char *(*modifiers)(const char *) = NULL;
    if (library) { void *symbol = dlsym(library, "XSetLocaleModifiers"); memcpy(&modifiers, &symbol, sizeof(symbol)); }
    if (!modifiers || !modifiers("")) {
        (void)setlocale(LC_CTYPE, saved); free(saved);
        if (library && !locale_library) dlclose(library);
        return cw_fail("X11 rejected locale modifiers for the environment's text locale");
    }
    // Xlib owns process-global modifier state; retain its provider until exit.
    locale_library = library;
    free(saved);
    return 1;
}

#endif
