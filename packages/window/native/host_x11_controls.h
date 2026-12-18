// Per-window X11 cursors and EWMH requests. Unsupported WM protocols and
// relative pointer locks fail explicitly; no global cursor warping is used.
#ifndef CARROT_WINDOW_X11_CONTROLS_H
#define CARROT_WINDOW_X11_CONTROLS_H
static void cwx_cursor_release(CwxLoop *loop, CwxHost *host) {
    if (loop->grabbed == host) { loop->api.UngrabPointer(loop->display, 0); loop->api.Flush(loop->display); loop->grabbed = NULL; }
    host->cursor_grab = 0;
}
static int cwx_accepts_input(CwxLoop *loop, CwxHost *host) {
    if (!host) return 0;
    for (CwxHost *child = loop->hosts; child; child = child->next)
        if (child->window && child->visible && child->modal_parent == host->token) return 0;
    return 1;
}
static unsigned cwx_font_cursor(int icon) {
    static const unsigned shapes[22] = {68, 60, 152, 34, 52, 0, 150, 0, 0, 0, 138, 16, 96, 70, 136, 134, 14, 12, 116, 108, 0, 0};
    return icon >= 0 && icon <= 21 ? shapes[icon] : 0;
}
static unsigned long cwx_cursor_shape(CwxLoop *loop, int icon) {
    static const char *names[22] = {"default", "pointer", "text", "crosshair", "move", "not-allowed", "wait", "progress", "grab", "grabbing", "n-resize", "s-resize", "e-resize", "w-resize", "ne-resize", "nw-resize", "se-resize", "sw-resize", "ns-resize", "ew-resize", "zoom-in", "zoom-out"};
    if (!loop->tried_cursor) {
        loop->tried_cursor = 1; loop->cursor_library = dlopen("libXcursor.so.1", RTLD_LOCAL | RTLD_NOW);
        if (loop->cursor_library) {
            void *symbol = dlsym(loop->cursor_library, "XcursorLibraryLoadCursor");
            memcpy(&loop->load_cursor, &symbol, sizeof(symbol));
        }
    }
    if (loop->load_cursor) {
        unsigned long cursor = loop->load_cursor(loop->display, names[icon]);
        if (cursor) return cursor;
    }
    unsigned shape = cwx_font_cursor(icon);
    return shape ? loop->api.CreateFontCursor(loop->display, shape) : 0;
}
static int cwx_cursor(void *state, void *owner, int icon, int visible, int grab) {
    CwxLoop *loop = state; CwxHost *host = owner;
    if (!host->window || icon < 0 || icon > 21 || grab < 0 || grab > 2) return cw_fail("Invalid X11 cursor request");
    if (grab == 2) return cw_fail("X11 relative pointer locking is not implemented");
    if (grab && (!host->visible || !cwx_accepts_input(loop, host))) return cw_fail("Cannot confine an inactive X11 window");
    if (grab) {
        CwxWindow focus = 0; int revert = 0; loop->api.GetInputFocus(loop->display, &focus, &revert);
        if (focus != host->window) return cw_fail("Cannot confine an unfocused X11 window");
        if (loop->grabbed && loop->grabbed != host) return cw_fail("Another native window owns the X11 pointer grab");
    }
    if (icon == host->cursor_icon && visible == host->cursor_visible && grab == host->cursor_grab) return 1;
    cwx_begin(loop);
    unsigned long cursor = 0;
    int created_hidden = 0;
    if (visible && icon) {
        cursor = cwx_cursor_shape(loop, icon);
        if (!cursor) { (void)cwx_end(loop); return cw_fail("Requested X11 cursor shape is unavailable"); }
    } else if (!visible && !loop->hidden_cursor) {
        char zero = 0; CwxColor black = {0};
        unsigned long bitmap = loop->api.CreateBitmapFromData(loop->display, host->window, &zero, 1, 1);
        if (bitmap) {
            loop->hidden_cursor = loop->api.CreatePixmapCursor(loop->display, bitmap, bitmap, &black, &black, 0, 0);
            loop->api.FreePixmap(loop->display, bitmap);
            created_hidden = loop->hidden_cursor != 0;
        }
        if (!loop->hidden_cursor) { (void)cwx_end(loop); return cw_fail("Cannot create an invisible X11 cursor"); }
    }
    if (grab && loop->grabbed != host) {
        int result = loop->api.GrabPointer(loop->display, host->window, 1, 4u | 8u | 16u | 32u | 64u,
                                           1, 1, host->window, 0, 0);
        if (result != 0) { if (cursor) loop->api.FreeCursor(loop->display, cursor); (void)cwx_end(loop); return cw_fail("X11 pointer confinement was denied"); }
        loop->grabbed = host;
    }
    if (!grab) cwx_cursor_release(loop, host);
    if (!visible) loop->api.DefineCursor(loop->display, host->window, loop->hidden_cursor);
    else if (!icon) loop->api.UndefineCursor(loop->display, host->window);
    else loop->api.DefineCursor(loop->display, host->window, cursor);
    if (!cwx_end(loop)) {
        cwx_begin(loop);
        if (cursor) loop->api.FreeCursor(loop->display, cursor);
        if (created_hidden) { loop->api.FreeCursor(loop->display, loop->hidden_cursor); loop->hidden_cursor = 0; }
        cwx_cursor_release(loop, host);
        (void)cwx_end(loop);
        return 0;
    }
    if (host->cursor) {
        cwx_begin(loop); loop->api.FreeCursor(loop->display, host->cursor); (void)cwx_end(loop);
    }
    host->cursor = cursor; host->cursor_icon = icon; host->cursor_visible = visible; host->cursor_grab = grab;
    return 1;
}
static int cwx_atom_list(CwxLoop *loop, CwxWindow window, CwxAtom property, CwxAtom first, CwxAtom second) {
    CwxAtom type = 0; int format = 0; unsigned long count = 0, after = 0; unsigned char *data = NULL;
    int ok = loop->api.GetWindowProperty(loop->display, window, property, 0, 4096, 0, 4, &type, &format, &count, &after, &data) == 0;
    int a = 0, b = !second;
    if (ok && type == 4 && format == 32 && !after && count <= 4096 && data) {
        unsigned long *atoms = (unsigned long *)data;
        for (unsigned long i = 0; i < count; ++i) { if (atoms[i] == first) a = 1; if (atoms[i] == second) b = 1; }
    }
    if (data) loop->api.Free(data);
    return a && b;
}
static int cwx_wm_supports(CwxLoop *loop, CwxAtom atom) {
    CwxAtom supported = loop->api.InternAtom(loop->display, "_NET_SUPPORTED", 0);
    return cwx_atom_list(loop, loop->root, supported, atom, 0);
}
// Before the first MapWindow, EWMH initial state is a property, not a
// ClientMessage to an as-yet unmanaged window. Check WM protocol support first.
static int cwx_initial_state(CwxLoop *loop, CwxHost *host, unsigned flags) {
    flags &= 16u | 32u | CW_INITIAL_FULLSCREEN;
    if (!flags && !host->initial_states) return 1;
    CwxAtom property = loop->api.InternAtom(loop->display, "_NET_WM_STATE", 0);
    if (!flags) {
        loop->api.DeleteProperty(loop->display, host->window, property);
        host->initial_states = 0;
        return 1;
    }
    CwxAtom states[4];
    int count = 0;
    if (!cwx_wm_supports(loop, property)) return cw_fail("X11 window manager lacks initial state support");
    if (flags & 16u) {
        states[count++] = loop->api.InternAtom(loop->display, "_NET_WM_STATE_MAXIMIZED_VERT", 0);
        states[count++] = loop->api.InternAtom(loop->display, "_NET_WM_STATE_MAXIMIZED_HORZ", 0);
    }
    if (flags & 32u) states[count++] = loop->api.InternAtom(loop->display, "_NET_WM_STATE_ABOVE", 0);
    if (flags & CW_INITIAL_FULLSCREEN)
        states[count++] = loop->api.InternAtom(loop->display, "_NET_WM_STATE_FULLSCREEN", 0);
    for (int i = 0; i < count; ++i)
        if (!cwx_wm_supports(loop, states[i])) return cw_fail("X11 window manager lacks the requested initial state");
    loop->api.ChangeProperty(loop->display, host->window, property, 4, 32, 0,
                             (const unsigned char *)states, count);
    host->initial_states = flags;
    return 1;
}
static int cwx_set_initial(CwxLoop *loop, CwxHost *host, unsigned flag, int enabled) {
    unsigned next = enabled ? (host->initial_states | flag) : (host->initial_states & ~flag);
    if ((next & CW_INITIAL_FULLSCREEN) && (next & 16u))
        return cw_fail("Initial X11 fullscreen and maximization are mutually exclusive");
    if (flag == 16u && enabled && !host->resizable)
        return cw_fail("Initial X11 maximization requires a resizable window");
    return next == host->initial_states || cwx_initial_state(loop, host, next);
}

static int cwx_state_request(CwxLoop *loop, CwxHost *host, const char *name, const char *other, int enabled) {
    CwxAtom state = loop->api.InternAtom(loop->display, "_NET_WM_STATE", 0);
    CwxAtom first = loop->api.InternAtom(loop->display, name, 0);
    CwxAtom second = other ? loop->api.InternAtom(loop->display, other, 0) : 0;
    if (!cwx_wm_supports(loop, state) || !cwx_wm_supports(loop, first) || (second && !cwx_wm_supports(loop, second)))
        return cw_fail("X11 window manager does not advertise the requested state protocol");
    CwxEvent event = {0}; event.client.type = 33; event.client.window = host->window;
    event.client.message_type = state; event.client.format = 32;
    event.client.data.l[0] = enabled ? 1 : 0; event.client.data.l[1] = (long)first;
    event.client.data.l[2] = (long)second; event.client.data.l[3] = 1;
    return loop->api.SendEvent(loop->display, loop->root, 0, 1572864L, &event) != 0;
}
static int cwx_manage(void *state, void *owner, int action, int a, int b) {
    CwxLoop *loop = state; CwxHost *host = owner;
    if (!host->window || action < 1 || action > CW_MANAGE_DECORATIONS) return cw_fail("Invalid X11 window management request");
    if (action == CW_MANAGE_MINIMIZE &&
        (a || b || !host->visible || !host->ever_mapped || host->modal_parent || !cwx_accepts_input(loop, host)))
        return cw_fail("Minimize requires a visible, unblocked X11 toplevel");
    cwx_begin(loop); int ok = 0;
    if (action == 1 || action == 5) {
        CwxAtom atom = loop->api.InternAtom(loop->display, action == 1 ? "_NET_MOVERESIZE_WINDOW" : "_NET_ACTIVE_WINDOW", 0);
        if (cwx_wm_supports(loop, atom)) {
            CwxEvent event = {0}; event.client.type = 33; event.client.window = host->window;
            event.client.message_type = atom; event.client.format = 32;
            event.client.data.l[0] = action == 1 ? 1 | (1 << 8) | (1 << 9) | (1 << 12) : 1;
            if (action == 1) { event.client.data.l[1] = a; event.client.data.l[2] = b; }
            ok = loop->api.SendEvent(loop->display, loop->root, 0, 1572864L, &event) != 0;
        } else cw_fail("X11 window manager does not advertise the requested management protocol");
    } else if (action == 2) {
        if (a != 0 && a != 1) cw_fail("X11 exclusive video mode switching is not implemented");
        else if (!host->ever_mapped) ok = cwx_set_initial(loop, host, CW_INITIAL_FULLSCREEN, a);
        else ok = cwx_state_request(loop, host, "_NET_WM_STATE_FULLSCREEN", NULL, a);
    } else if (action == 3) {
        if (!host->ever_mapped) ok = cwx_set_initial(loop, host, 16u, a != 0);
        else ok = cwx_state_request(loop, host, "_NET_WM_STATE_MAXIMIZED_VERT", "_NET_WM_STATE_MAXIMIZED_HORZ", a != 0);
    } else if (action == 4) {
        if (!host->ever_mapped) ok = cwx_set_initial(loop, host, 32u, a != 0);
        else ok = cwx_state_request(loop, host, "_NET_WM_STATE_ABOVE", NULL, a != 0);
    } else if (action == CW_MANAGE_MINIMIZE) {
        // ICCCM NormalState -> IconicState. Only the WM may decide whether
        // to iconify the existing window; do not unmap it ourselves.
        CwxEvent event = {0}; event.client.type = 33; event.client.window = host->window;
        event.client.message_type = loop->api.InternAtom(loop->display, "WM_CHANGE_STATE", 0);
        event.client.format = 32; event.client.data.l[0] = 3; // IconicState
        if (!(ok = event.client.message_type && loop->api.SendEvent(loop->display, loop->root, 0,
                   (1L << 20) | (1L << 19), &event))) cw_fail("Cannot dispatch X11 minimize request");
    } else if (action == CW_MANAGE_MIN_SIZE || action == CW_MANAGE_MAX_SIZE) {
        // Store and update WM_NORMAL_HINTS on X11.
        if (action == CW_MANAGE_MIN_SIZE) { host->min_width = a; host->min_height = b; }
        else { host->max_width = a; host->max_height = b; }
        long hints[18] = {0};
        if (host->min_width > 0 && host->min_height > 0) {
            hints[0] |= 16L; hints[5] = host->min_width; hints[6] = host->min_height;
        }
        if (host->max_width > 0 && host->max_height > 0) {
            hints[0] |= 32L; hints[7] = host->max_width; hints[8] = host->max_height;
        }
        loop->api.ChangeProperty(loop->display, host->window, 40, 41, 32, 0, (const unsigned char *)hints, 18);
        ok = 1;
    } else if (action == CW_MANAGE_RESTORE) {
        ok = cwx_state_request(loop, host, "_NET_WM_STATE_FULLSCREEN", NULL, 0);
        if (ok) ok = cwx_state_request(loop, host, "_NET_WM_STATE_MAXIMIZED_VERT", "_NET_WM_STATE_MAXIMIZED_HORZ", 0);
        if (ok && host->visible) loop->api.MapWindow(loop->display, host->window);
    } else if (action == CW_MANAGE_DECORATIONS) {
        CwxAtom motif = loop->api.InternAtom(loop->display, "_MOTIF_WM_HINTS", 0);
        unsigned long mhints[5] = {2UL, 0UL, a ? 1UL : 0UL, 0UL, 0UL};
        loop->api.ChangeProperty(loop->display, host->window, motif, motif, 32, 0, (const unsigned char *)mhints, 5);
        ok = 1;
    } else {
        uint64_t parent = (uint32_t)a | ((uint64_t)(uint32_t)b << 32);
        CwxHost *ancestor = NULL;
        for (CwxHost *window = loop->hosts; window; window = window->next) if (window->token == parent && window->window) ancestor = window;
        int valid = !parent || (ancestor && ancestor != host);
        for (unsigned budget = 0; valid && ancestor; ++budget) {
            if (ancestor == host || budget > 1024) { valid = 0; break; }
            uint64_t next = ancestor->modal_parent; ancestor = NULL;
            for (CwxHost *window = loop->hosts; next && window; window = window->next) if (window->token == next) ancestor = window;
        }
        if (valid) {
            ok = cwx_state_request(loop, host, "_NET_WM_STATE_MODAL", NULL, parent != 0);
            if (ok) {
                if (parent) {
                    CwxHost *native = loop->hosts; while (native && native->token != parent) native = native->next;
                    ok = native && loop->api.SetTransientForHint(loop->display, host->window, native->window);
                } else loop->api.DeleteProperty(loop->display, host->window, loop->api.InternAtom(loop->display, "WM_TRANSIENT_FOR", 0));
                if (ok) {
                    host->modal_parent = parent;
                    if (parent) for (CwxHost *native = loop->hosts; native; native = native->next)
                        if (native->token == parent && host->visible) {
                            cwx_ime_focus(loop, native, 0); cwx_touch_cancel(loop, native); cwx_cursor_release(loop, native);
                        }
                }
            }
        } else cw_fail("Cyclic, closed or foreign X11 modal parent");
    }
    int clean = cwx_end(loop);
    return clean && ok;
}
static void cwx_control_metrics(CwxLoop *loop, CwxHost *host, CwMetrics *out) {
    cwx_begin(loop);
    CwxAtom state = loop->api.InternAtom(loop->display, "_NET_WM_STATE", 0);
    CwxAtom vert = loop->api.InternAtom(loop->display, "_NET_WM_STATE_MAXIMIZED_VERT", 0);
    CwxAtom horz = loop->api.InternAtom(loop->display, "_NET_WM_STATE_MAXIMIZED_HORZ", 0);
    out->maximized = cwx_atom_list(loop, host->window, state, vert, horz);
    (void)cwx_end(loop);
}
#endif
