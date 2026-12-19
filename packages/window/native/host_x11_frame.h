// Undecorated X11 windows: a press inside a hit region hands the gesture to the
// window manager, so its snapping and limits apply. Also the tray and message
// box entries of this backend.
#ifndef CARROT_WINDOW_X11_FRAME_H
#define CARROT_WINDOW_X11_FRAME_H
static int cwx_set_hit_regions(void *state, void *owner, const int32_t *regions, size_t count) {
    (void)state;
    CwxHost *host = owner;
    if (!host->window) return cw_fail("X11 window was destroyed");
    cw_hits_set(&host->hits, regions, count);
    return 1;
}
// Returns 1 when the window manager took the press; the application then sees
// neither it nor the release. Runs inside the poll's error scope.
static int cwx_frame_press(CwxLoop *loop, CwxHost *host, double x, double y, double root_x, double root_y, unsigned long time) {
    // _NET_WM_MOVERESIZE directions in role order: move, then NW, N, NE, E, SE, S, SW, W.
    static const long directions[] = {0, 8, 0, 1, 2, 3, 4, 5, 6, 7};
    int role = host->hits.count ? cw_hits_role(&host->hits, x, y) : CW_HIT_CLIENT;
    if (role == CW_HIT_CLIENT || (role != CW_HIT_MOVE && !host->resizable)) return 0;
    CwxAtom request = loop->api.InternAtom(loop->display, "_NET_WM_MOVERESIZE", 0);
    if (!cwx_wm_supports(loop, request)) return 0;
    if (role == CW_HIT_MOVE) {
        double dx = x - host->pressed_x, dy = y - host->pressed_y;
        int twice = host->pressed_time && time - host->pressed_time <= 400 && dx * dx + dy * dy <= 25.0;
        host->pressed_time = twice ? 0 : time;
        host->pressed_x = (int)x; host->pressed_y = (int)y;
        if (twice) {
            CwxAtom state = loop->api.InternAtom(loop->display, "_NET_WM_STATE", 0);
            CwxAtom tall = loop->api.InternAtom(loop->display, "_NET_WM_STATE_MAXIMIZED_VERT", 0);
            CwxAtom wide = loop->api.InternAtom(loop->display, "_NET_WM_STATE_MAXIMIZED_HORZ", 0);
            if (host->resizable) (void)cwx_state_request(loop, host, "_NET_WM_STATE_MAXIMIZED_VERT",
                "_NET_WM_STATE_MAXIMIZED_HORZ", !cwx_atom_list(loop, host->window, state, tall, wide));
            return 1;
        }
    }
    // The press left this client with the pointer grabbed; the window manager
    // needs it for the rest of the gesture.
    loop->api.UngrabPointer(loop->display, time);
    if (loop->grabbed == host) { loop->grabbed = NULL; host->cursor_grab = 0; }
    CwxEvent event = {0};
    event.client.type = 33; event.client.window = host->window;
    event.client.message_type = request; event.client.format = 32;
    event.client.data.l[0] = (long)root_x; event.client.data.l[1] = (long)root_y;
    event.client.data.l[2] = directions[role]; event.client.data.l[3] = 1; event.client.data.l[4] = 1;
    int sent = loop->api.SendEvent(loop->display, loop->root, 0, 1572864L, &event) != 0;
    loop->api.Flush(loop->display);
    return sent;
}
static int cwx_message(void *state, void *owner, int style, const char *title, const char *text) {
    (void)state;
    const CwxHost *host = owner;
    if (!host->window) return cw_fail("X11 window was destroyed");
    return cw_linux_message(style, host->window, title, text, NULL, NULL);
}
static int cwx_tray(void *state, void *owner, const CwTray *model, int change) {
    CwxLoop *loop = state;
    const CwxHost *host = owner;
    if (change != CW_TRAY_HIDE && !host->window) return cw_fail("X11 window was destroyed");
    return cw_desktop_tray(&loop->desktop, host->token, model, change);
}
#endif
