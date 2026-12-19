// Undecorated Wayland windows: a press inside a hit region becomes an
// interactive xdg_toplevel move or resize. Also the tray and message box
// entries of this backend.
#ifndef CARROT_WINDOW_HOST_WAYLAND_FRAME_H
#define CARROT_WINDOW_HOST_WAYLAND_FRAME_H
static int cww_set_hit_regions(void *ctx, void *owner, const int32_t *regions, size_t count) {
    (void)ctx;
    cw_hits_set(&((CwwWindow *)owner)->hits, regions, count);
    return 1;
}
// Returns 1 when the compositor took the press; it then ends this client's
// pointer focus, so the application sees neither the press nor the release.
static int cww_frame_press(CwwLoop *loop, uint32_t serial, uint32_t time) {
    // xdg_toplevel.resize_edge in role order: none, move, then NW, N, NE, E, SE, S, SW, W.
    static const uint32_t edges[] = {0, 0, 5, 1, 9, 8, 10, 2, 6, 4};
    CwwWindow *w = cww_find_token(loop, loop->pointer_token);
    if (!w || !w->toplevel || !loop->seat || !w->hits.count) return 0;
    // Regions use surface units, like geometry(); the pointer is in pixels.
    double units = 120.0 / (double)w->scale_120;
    int role = cw_hits_role(&w->hits, loop->pointer_x * units, loop->pointer_y * units);
    if (role == CW_HIT_CLIENT || (role != CW_HIT_MOVE && !w->resizable)) return 0;
    if (role != CW_HIT_MOVE) {
        CWW_REQUEST(loop, w->toplevel, 6, loop->seat, serial, edges[role]);
        return 1;
    }
    double dx = loop->pointer_x - w->pressed_x, dy = loop->pointer_y - w->pressed_y;
    int twice = w->pressed && time - w->pressed_time <= 400u && dx * dx + dy * dy <= 25.0;
    w->pressed = !twice;
    w->pressed_time = time;
    w->pressed_x = loop->pointer_x;
    w->pressed_y = loop->pointer_y;
    if (!twice) CWW_REQUEST(loop, w->toplevel, 5, loop->seat, serial);
    else if (w->resizable) CWW_REQUEST0(loop, w->toplevel, w->maximized ? 10 : 9);
    return 1;
}
static void cww_message_service(void *data) {
    CwwLoop *loop = data;
    (void)cww_pump(loop);
    cww_clip_send_pending(loop);
    if (!loop->input_overflow) return;
    // Input to a window behind its message box has no meaning left.
    loop->input_overflow = 0;
    loop->input_head = loop->input_count = 0;
}
static int cww_message(void *ctx, void *owner, int style, const char *title, const char *text) {
    (void)owner;
    return cw_linux_message(style, 0, title, text, cww_message_service, ctx);
}
static int cww_tray(void *ctx, void *owner, const CwTray *model, int change) {
    CwwLoop *loop = ctx;
    return cw_desktop_tray(&loop->desktop, ((const CwwWindow *)owner)->token, model, change);
}
#endif
