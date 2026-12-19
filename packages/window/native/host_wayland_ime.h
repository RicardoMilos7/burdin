// Private to host_wayland.h. xkb text remains the fallback when the compositor
// does not offer text-input-v3, or when no editor is active.
#ifndef CARROT_WINDOW_HOST_WAYLAND_IME_H
#define CARROT_WINDOW_HOST_WAYLAND_IME_H

static void cww_ime_protocol(CwwLoop *loop) {
    loop->ime_surface[0] = loop->api.surface;
    loop->ime_constructor[0] = &loop->ime_type;
    loop->ime_constructor[1] = loop->api.seat;
    const CwwMessage methods[] = {
        {"destroy", "", NULL}, {"enable", "", NULL}, {"disable", "", NULL},
        {"set_surrounding_text", "sii", NULL}, {"set_text_change_cause", "u", NULL},
        {"set_content_type", "uu", NULL}, {"set_cursor_rectangle", "iiii", NULL},
        {"commit", "", NULL}
    };
    const CwwMessage events[] = {
        {"enter", "o", loop->ime_surface}, {"leave", "o", loop->ime_surface},
        {"preedit_string", "?sii", NULL}, {"commit_string", "?s", NULL},
        {"delete_surrounding_text", "uu", NULL}, {"done", "u", NULL}
    };
    memcpy(loop->ime_methods, methods, sizeof(methods));
    memcpy(loop->ime_events, events, sizeof(events));
    loop->ime_type = (CwwInterface){"zwp_text_input_v3", 1, 8, loop->ime_methods, 6, loop->ime_events};
    loop->ime_manager_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->ime_manager_methods[1] = (CwwMessage){"get_text_input", "no", loop->ime_constructor};
    loop->ime_manager_type =
        (CwwInterface){"zwp_text_input_manager_v3", 1, 2, loop->ime_manager_methods, 0, NULL};
}
static size_t cww_text_length(const char *text, size_t limit) {
    size_t i = 0;
    if (text) while (i < limit && text[i]) i++;
    return i;
}
static int cww_utf8_index(const char *text, size_t length, int32_t offset) {
    return offset >= 0 && (size_t)offset <= length &&
           ((size_t)offset == length || ((unsigned char)text[offset] & 0xc0u) != 0x80u);
}

static void cww_ime_forget_edits(CwwLoop *loop) {
    loop->ime_preedit_length = 0;
    loop->ime_cursor_begin = loop->ime_cursor_end = 0;
    loop->ime_commit_length = 0;
    loop->ime_edit_overflow = 0;
}
static void cww_ime_cancel(CwwLoop *loop) {
    if (loop->ime_composing)
        cww_input_enqueue(loop, (CwEvent){.window = loop->ime_token, .kind = CW_PREEDIT});
    loop->ime_composing = 0;
    cww_ime_forget_edits(loop);
}
static int cww_ime_coordinate(double value, unsigned scale) {
    double logical = value * 120.0 / scale;
    if (logical <= INT_MIN) return INT_MIN;
    if (logical >= INT_MAX) return INT_MAX;
    return (int)logical;
}
static void cww_ime_sync(CwwWindow *w, int changed) {
    CwwLoop *loop = w->loop;
    if (!loop->ime || loop->ime_token != w->token) return;
    if (w->edit_active != loop->ime_enabled) {
        if (w->edit_active) {
            CWW_REQUEST0(loop, loop->ime, 1);
            if (loop->compose_state) loop->xkb.compose_reset(loop->compose_state);
        } else {
            CWW_REQUEST0(loop, loop->ime, 2);
            cww_ime_cancel(loop);
        }
        loop->ime_enabled = w->edit_active;
        changed = 1;
    }
    if (changed) {
        if (loop->ime_enabled) {
            int x = cww_ime_coordinate(w->edit_x, w->scale_120);
            int y = cww_ime_coordinate(w->edit_y, w->scale_120);
            int width = cww_ime_coordinate(w->edit_width, w->scale_120);
            int height = cww_ime_coordinate(w->edit_height, w->scale_120);
            CWW_REQUEST(loop, loop->ime, 6, x, y, width > 0 ? width : 1, height > 0 ? height : 1);
        }
        CWW_REQUEST0(loop, loop->ime, 7);
    }
}
static void cww_ime_enter(void *data, struct CwwProxy *ime, struct CwwProxy *surface) {
    (void)ime;
    CwwLoop *loop = data;
    CwwWindow *w = cww_find_surface(loop, surface);
    cww_ime_cancel(loop);
    loop->ime_enabled = 0;
    loop->ime_token = w ? w->token : 0;
    if (w) cww_ime_sync(w, 0);
}
static void cww_ime_leave(void *data, struct CwwProxy *ime, struct CwwProxy *surface) {
    (void)ime;
    CwwLoop *loop = data;
    CwwWindow *w = cww_find_surface(loop, surface);
    if (!w || loop->ime_token != w->token) return;
    cww_ime_cancel(loop);
    loop->ime_token = 0;
    loop->ime_enabled = 0;
}
static void cww_ime_preedit(void *data, struct CwwProxy *ime, const char *text,
                            int32_t begin, int32_t end) {
    (void)ime;
    CwwLoop *loop = data;
    const size_t limit = sizeof(loop->ime_preedit_text);
    size_t length = cww_text_length(text, limit);
    if (length == limit || !cw_file_utf8(text, length)) { loop->ime_edit_overflow = 1; return; }
    if (length) memcpy(loop->ime_preedit_text, text, length);
    loop->ime_preedit_length = length;
    loop->ime_cursor_begin = cww_utf8_index(loop->ime_preedit_text, length, begin) ? begin : -1;
    loop->ime_cursor_end = cww_utf8_index(loop->ime_preedit_text, length, end) ? end : -1;
}
static void cww_ime_commit(void *data, struct CwwProxy *ime, const char *text) {
    (void)ime;
    CwwLoop *loop = data;
    size_t length = cww_text_length(text, sizeof(loop->ime_commit));
    if (length == sizeof(loop->ime_commit) || !cw_file_utf8(text, length)) { loop->ime_edit_overflow = 1; return; }
    if (length) memcpy(loop->ime_commit, text, length);
    loop->ime_commit_length = length;
}
static void cww_ime_delete(void *data, struct CwwProxy *ime, uint32_t before, uint32_t after) {
    // No surrounding text is requested or sent by this transport, including
    // for password editors. A compositor must have surrounding state to delete.
    (void)data; (void)ime; (void)before; (void)after;
}
static void cww_ime_send(CwwLoop *loop, int kind, const char *text, size_t total, int a, int b) {
    for (size_t offset = 0; offset < total;) {
        CwEvent event = {.window = loop->ime_token, .kind = kind, .a = a, .b = b};
        size_t length = total - offset;
        if (length >= sizeof(event.text)) {
            length = sizeof(event.text) - 1;
            while (length && ((unsigned char)text[offset + length] & 0xc0u) == 0x80u) length--;
            if (!length) { loop->input_overflow = 1; return; }
        }
        event.code = offset + length < total ? 1u : 0u;
        event.length = length;
        memcpy(event.text, text + offset, length);
        cww_input_enqueue(loop, event);
        offset += length;
    }
}

static void cww_ime_done(void *data, struct CwwProxy *ime, uint32_t serial) {
    (void)ime; (void)serial;
    CwwLoop *loop = data;
    if (!loop->ime_enabled || !loop->ime_token) {
        cww_ime_forget_edits(loop);
        return;
    }
    if (loop->ime_edit_overflow) {
        cww_ime_cancel(loop);
        loop->input_overflow = 1;
        return;
    }
    if (loop->ime_composing && (loop->ime_commit_length || !loop->ime_preedit_length))
        cww_input_enqueue(loop, (CwEvent){.window = loop->ime_token, .kind = CW_PREEDIT});
    cww_ime_send(loop, CW_IME_COMMIT, loop->ime_commit, loop->ime_commit_length, 0, 0);
    loop->ime_composing = loop->ime_preedit_length > 0;
    if (loop->ime_composing) {
        cww_ime_send(loop, CW_PREEDIT, loop->ime_preedit_text, loop->ime_preedit_length,
                     loop->ime_cursor_begin, loop->ime_cursor_end);
    }
    cww_ime_forget_edits(loop);
}
static const struct {
    void (*enter)(void *, struct CwwProxy *, struct CwwProxy *);
    void (*leave)(void *, struct CwwProxy *, struct CwwProxy *);
    void (*preedit)(void *, struct CwwProxy *, const char *, int32_t, int32_t);
    void (*commit)(void *, struct CwwProxy *, const char *);
    void (*delete_text)(void *, struct CwwProxy *, uint32_t, uint32_t);
    void (*done)(void *, struct CwwProxy *, uint32_t);
} cww_ime_listener = {
    cww_ime_enter, cww_ime_leave, cww_ime_preedit, cww_ime_commit, cww_ime_delete, cww_ime_done
};
static void cww_bind_ime(CwwLoop *loop) {
    if (loop->ime || !loop->seat || !loop->ime_manager) return;
    loop->ime = loop->api.marshal(loop->ime_manager, 1, &loop->ime_type, 1, 0, NULL, loop->seat);
    if (loop->ime && loop->api.listen(loop->ime, (void (**)(void))&cww_ime_listener, loop) < 0) {
        cww_dispose(loop, loop->ime, 0);
        loop->ime = NULL;
    }
}
static void cww_clear_ime(CwwLoop *loop) {
    if (loop->ime) {
        cww_ime_cancel(loop);
        cww_dispose(loop, loop->ime, 0);
        loop->ime = NULL;
    }
    loop->ime_token = 0;
    loop->ime_enabled = 0;
}
static int cww_edit(void *ctx, void *owner, int active,
                    double x, double y, double width, double height) {
    (void)ctx;
    if (!(x >= INT_MIN && x <= INT_MAX && y >= INT_MIN && y <= INT_MAX &&
          width >= 0.0 && width <= INT_MAX && height >= 0.0 && height <= INT_MAX))
        return cw_fail("Invalid Wayland IME caret rectangle");
    CwwWindow *w = owner;
    int changed = w->edit_x != x || w->edit_y != y ||
                  w->edit_width != width || w->edit_height != height;
    w->edit_x = x;
    w->edit_y = y;
    w->edit_width = width;
    w->edit_height = height;
    w->edit_active = active != 0;
    cww_ime_sync(w, changed);
    return 1;
}
#endif
