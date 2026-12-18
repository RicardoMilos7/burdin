// Ordered native text packets. Large strings retain one queue slot rather than
// overflowing the event ring or reordering a following key/focus event.
#ifndef CARROT_WINDOW_X11_TEXT_H
#define CARROT_WINDOW_X11_TEXT_H
#define CWX_TEXT_MAX ((size_t)1024 * 1024)
#define CWX_TEXT_TOTAL (4 * CWX_TEXT_MAX)
#define CWX_LONG_TEXT (-1)
typedef struct CwxLongText {
    uint64_t window;
    int kind, a, b;
    size_t length, offset;
    char bytes[];
} CwxLongText;
static void cwx_text_free(CwxLoop *loop, CwxLongText *text) {
    loop->text_bytes -= text->length; free(text);
}
static int cwx_text_packet(CwxLoop *loop, CwxHost *host, int kind, const char *bytes, size_t length, int a, int b) {
    if (!host->window) return 0;
    if (length > CWX_TEXT_MAX || !cw_file_utf8(bytes, length)) {
        loop->text_failed = 1; return cw_fail("Invalid or oversized X11 native text");
    }
    CwEvent event = {0}; event.window = host->token; event.kind = kind; event.a = a; event.b = b;
    if (length < sizeof(event.text)) {
        event.length = length; if (length) memcpy(event.text, bytes, length);
        if (cwx_queue(loop, event)) return 1;
    } else if (loop->count < CWX_QUEUE && length <= CWX_TEXT_TOTAL - loop->text_bytes) {
        CwxLongText *text = malloc(sizeof(*text) + length);
        if (text) {
            *text = (CwxLongText){host->token, kind, a, b, length, 0}; memcpy(text->bytes, bytes, length);
            loop->text_bytes += length; event.kind = CWX_LONG_TEXT;
            _Static_assert(sizeof(text) <= sizeof(event.text), "owned text pointer fits private queue storage");
            memcpy(event.text, &text, sizeof(text));
            if (cwx_queue(loop, event)) return 1;
            cwx_text_free(loop, text);
        }
    }
    loop->text_failed = 1; return cw_fail("X11 native text queue exceeded its budget");
}
static int cwx_text_next(CwxLoop *loop, CwEvent *out) {
    if (!loop->count) return 0;
    CwEvent *event = &loop->queue[loop->read];
    if (event->kind != CWX_LONG_TEXT) *out = *event;
    else {
        CwxLongText *text = NULL; memcpy(&text, event->text, sizeof(text));
        size_t remaining = text->length - text->offset;
        size_t length = remaining < sizeof(out->text) - 1 ? remaining : sizeof(out->text) - 1;
        if (length < remaining) while (length && ((unsigned char)text->bytes[text->offset + length] & 0xC0u) == 0x80u) --length;
        *out = (CwEvent){.window = text->window, .kind = text->kind, .a = text->a, .b = text->b,
            .code = length < remaining, .length = length};
        memcpy(out->text, text->bytes + text->offset, length); text->offset += length;
        if (text->offset < text->length) return 1;
        cwx_text_free(loop, text);
    }
    loop->read = (loop->read + 1) % CWX_QUEUE; --loop->count;
    return 1;
}
static void cwx_text_retire(CwxLoop *loop, uint64_t window) {
    size_t count = loop->count, kept = 0;
    for (size_t i = 0; i < count; ++i) {
        CwEvent event = loop->queue[(loop->read + i) % CWX_QUEUE];
        if (event.window == window && (event.kind == CWX_LONG_TEXT || event.kind == CW_TEXT || event.kind == CW_PREEDIT || event.kind == CW_IME_COMMIT)) {
            if (event.kind == CWX_LONG_TEXT) { CwxLongText *text = NULL; memcpy(&text, event.text, sizeof(text)); cwx_text_free(loop, text); }
        } else loop->queue[(loop->read + kept++) % CWX_QUEUE] = event;
    }
    loop->count = kept;
}
#endif
