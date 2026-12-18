// Private to host_wayland_input.h, after the window and input queue helpers.
#ifndef CARROT_WINDOW_HOST_WAYLAND_TOUCH_H
#define CARROT_WINDOW_HOST_WAYLAND_TOUCH_H

static CwwTouch *cww_find_touch(CwwLoop *loop, int32_t raw) {
    for (size_t i = 0; i < CWW_TOUCH_CAP; i++)
        if (loop->touches[i].used && loop->touches[i].raw == raw) return &loop->touches[i];
    return NULL;
}
static void cww_touch_position(CwwLoop *loop, CwwTouch *touch, int32_t x, int32_t y) {
    for (const CwwWindow *w = loop->windows; w; w = w->next) {
        if (w->token == touch->window) {
            double scale = (double)w->scale_120 / (120.0 * 256.0);
            touch->x = (double)x * scale;
            touch->y = (double)y * scale;
            break;
        }
    }
}
static void cww_send_touch(CwwLoop *loop, const CwwTouch *touch, int phase) {
    cww_input_enqueue(loop, (CwEvent){.window = touch->window, .kind = CW_TOUCH,
                                      .a = phase, .code = touch->id, .x = touch->x, .y = touch->y});
}
static void cww_cancel_touches(CwwLoop *loop, uint64_t window, int notify) {
    for (size_t i = 0; i < CWW_TOUCH_CAP; i++) {
        CwwTouch *touch = &loop->touches[i];
        if (!touch->used || (window && touch->window != window)) continue;
        if (notify) cww_send_touch(loop, touch, 3);
        touch->used = 0;
    }
}
static void cww_touch_down(void *data, struct CwwProxy *p, uint32_t serial, uint32_t time,
                           struct CwwProxy *surface, int32_t raw, int32_t x, int32_t y) {
    (void)p; (void)time;
    CwwLoop *loop = data;
    CwwWindow *w = cww_find_surface(loop, surface);
    if (!w || !w->visible || cww_find_touch(loop, raw)) return;
    if (loop->touch_next == UINT32_MAX) { loop->input_overflow = 1; return; }
    for (size_t i = 0; i < CWW_TOUCH_CAP; i++) {
        CwwTouch *touch = &loop->touches[i];
        if (touch->used) continue;
        *touch = (CwwTouch){.used = 1, .raw = raw, .window = w->token, .id = ++loop->touch_next};
        cww_touch_position(loop, touch, x, y);
        cww_send_touch(loop, touch, 0);
        loop->clipboard_serial = serial;
        loop->clipboard_serial_token = w->token;
        return;
    }
}
static void cww_touch_up(void *data, struct CwwProxy *p, uint32_t serial, uint32_t time, int32_t raw) {
    (void)p; (void)serial; (void)time;
    CwwLoop *loop = data;
    CwwTouch *touch = cww_find_touch(loop, raw);
    if (!touch) return;
    cww_send_touch(loop, touch, 2);
    touch->used = 0;
}
static void cww_touch_motion(void *data, struct CwwProxy *p, uint32_t time, int32_t raw, int32_t x, int32_t y) {
    (void)p; (void)time;
    CwwLoop *loop = data;
    CwwTouch *touch = cww_find_touch(loop, raw);
    if (!touch) return;
    cww_touch_position(loop, touch, x, y);
    cww_send_touch(loop, touch, 1);
}
static void cww_touch_frame(void *data, struct CwwProxy *p) { (void)data; (void)p; }
static void cww_touch_cancel(void *data, struct CwwProxy *p) {
    (void)p;
    cww_cancel_touches(data, 0, 1);
}
static const struct {
    void (*down)(void *, struct CwwProxy *, uint32_t, uint32_t, struct CwwProxy *, int32_t, int32_t, int32_t);
    void (*up)(void *, struct CwwProxy *, uint32_t, uint32_t, int32_t);
    void (*motion)(void *, struct CwwProxy *, uint32_t, int32_t, int32_t, int32_t);
    void (*frame)(void *, struct CwwProxy *);
    void (*cancel)(void *, struct CwwProxy *);
} cww_touch_listener = {cww_touch_down, cww_touch_up, cww_touch_motion, cww_touch_frame, cww_touch_cancel};

static void cww_drop_touch_device(CwwLoop *loop, int notify) {
    cww_cancel_touches(loop, 0, notify);
    if (!loop->touch) return;
    if (loop->api.version(loop->touch) >= 3) cww_dispose(loop, loop->touch, 0);
    else loop->api.destroy(loop->touch);
    loop->touch = NULL;
}
#endif
