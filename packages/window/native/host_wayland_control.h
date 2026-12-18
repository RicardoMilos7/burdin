// Private to host_wayland.h. xdg-shell places windows under compositor policy.
#ifndef CARROT_WINDOW_HOST_WAYLAND_CONTROL_H
#define CARROT_WINDOW_HOST_WAYLAND_CONTROL_H
typedef struct CwwCursorImage {
    uint32_t width, height, hotspot_x, hotspot_y, delay;
} CwwCursorImage;
typedef struct CwwCursor {
    unsigned int image_count;
    CwwCursorImage **images;
    char *name;
} CwwCursor;

static const CwwMessage cww_cursor_device_methods[] = {
    {"destroy", "", NULL}, {"set_shape", "uu", NULL}
};
static const CwwInterface cww_cursor_device_type = {
    "wp_cursor_shape_device_v1", 1, 2, cww_cursor_device_methods, 0, NULL
};

static const CwwMessage cww_dialog_methods[] = {
    {"destroy", "", NULL}, {"set_modal", "", NULL}, {"unset_modal", "", NULL}
};
static const CwwInterface cww_dialog_type = {"xdg_dialog_v1", 1, 3, cww_dialog_methods, 0, NULL};
static const CwwMessage cww_confined_methods[] = {{"destroy", "", NULL}, {"set_region", "?o", NULL}};
static const CwwMessage cww_confined_events[] = {{"confined", "", NULL}, {"unconfined", "", NULL}};
static const CwwInterface cww_confined_type = {
    "zwp_confined_pointer_v1", 1, 2, cww_confined_methods, 2, cww_confined_events
};

static void cww_cursor_protocol(CwwLoop *loop) {
    loop->cursor_constructor[0] = &cww_cursor_device_type;
    loop->cursor_constructor[1] = loop->api.pointer;
    loop->cursor_manager_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->cursor_manager_methods[1] = (CwwMessage){"get_pointer", "no", loop->cursor_constructor};
    loop->cursor_manager_methods[2] = (CwwMessage){"get_tablet_tool_v2", "no", NULL};
    loop->cursor_manager_type = (CwwInterface){
        "wp_cursor_shape_manager_v1", 1, 3, loop->cursor_manager_methods, 0, NULL
    };
    loop->dialog_constructor[0] = &cww_dialog_type;
    loop->dialog_constructor[1] = &loop->toplevel_type;
    loop->dialog_manager_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->dialog_manager_methods[1] = (CwwMessage){"get_xdg_dialog", "no", loop->dialog_constructor};
    loop->dialog_manager_type =
        (CwwInterface){"xdg_wm_dialog_v1", 1, 2, loop->dialog_manager_methods, 0, NULL};
    loop->confined_constructor[0] = &cww_confined_type;
    loop->confined_constructor[1] = loop->api.surface;
    loop->confined_constructor[2] = loop->api.pointer;
    loop->confined_constructor[3] = loop->api.region;
    loop->confined_constructor[4] = NULL;
    loop->constraints_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->constraints_methods[1] = (CwwMessage){"lock_pointer", "noo?ou", NULL};
    loop->constraints_methods[2] = (CwwMessage){"confine_pointer", "noo?ou", loop->confined_constructor};
    loop->constraints_type =
        (CwwInterface){"zwp_pointer_constraints_v1", 1, 3, loop->constraints_methods, 0, NULL};
}

static int cww_cursor_theme(CwwLoop *loop) {
    if (loop->cursor_theme) return 1;
    if (!loop->cursor_lib) {
        loop->cursor_lib = dlopen("libwayland-cursor.so.0", RTLD_LOCAL | RTLD_NOW);
        if (!loop->cursor_lib) return 0;
#define CWW_CURSOR_FN(member, symbol) do { \
    void *p = dlsym(loop->cursor_lib, symbol); \
    if (!p) { dlclose(loop->cursor_lib); loop->cursor_lib = NULL; return 0; } \
    _Static_assert(sizeof(loop->member) == sizeof(p), "Wayland cursor function pointer ABI"); \
    memcpy(&loop->member, &p, sizeof(p)); \
} while (0)
        CWW_CURSOR_FN(load_cursor_theme, "wl_cursor_theme_load");
        CWW_CURSOR_FN(destroy_cursor_theme, "wl_cursor_theme_destroy");
        CWW_CURSOR_FN(get_cursor, "wl_cursor_theme_get_cursor");
        CWW_CURSOR_FN(cursor_image_get_buffer, "wl_cursor_image_get_buffer");
#undef CWW_CURSOR_FN
    }
    loop->cursor_theme = loop->load_cursor_theme(NULL, 24, loop->shm);
    return loop->cursor_theme != NULL;
}

static void cww_release_confinement(CwwWindow *w) {
    if (!w->confinement) return;
    cww_dispose(w->loop, w->confinement, 0);
    w->confinement = NULL;
}
static void cww_confined(void *data, struct CwwProxy *p) { (void)data; (void)p; }
static void cww_unconfined(void *data, struct CwwProxy *p) { (void)data; (void)p; }
static const struct {
    void (*confined)(void *, struct CwwProxy *);
    void (*unconfined)(void *, struct CwwProxy *);
} cww_confined_listener = {cww_confined, cww_unconfined};

static int cww_confine(CwwWindow *w) {
    CwwLoop *loop = w->loop;
    if (!w->cursor_grab) { cww_release_confinement(w); return 1; }
    if (w->confinement || !w->visible || !loop->pointer || loop->pointer_token != w->token) return 1;
    if (!loop->constraints) return cw_fail("Wayland compositor lacks the pointer constraints protocol");
    w->confinement = loop->api.marshal(loop->constraints, 2, &cww_confined_type, 1, 0,
                                         NULL, w->surface, loop->pointer, NULL, 2u);
    if (!w->confinement ||
        loop->api.listen(w->confinement, (void (**)(void))&cww_confined_listener, w) < 0) {
        cww_release_confinement(w);
        return cw_fail("Could not request Wayland pointer confinement");
    }
    return 1;
}
static void cww_clear_pointer_cursor(CwwLoop *loop) {
    for (CwwWindow *w = loop->windows; w; w = w->next) cww_release_confinement(w);
    cww_dispose(loop, loop->cursor_device, 0);
    loop->cursor_device = NULL;
    loop->pointer_enter_serial = 0;
}
static void cww_clear_cursor(CwwLoop *loop) {
    cww_clear_pointer_cursor(loop);
    cww_dispose(loop, loop->cursor_surface, 0);
    loop->cursor_surface = NULL;
    if (loop->cursor_theme) loop->destroy_cursor_theme(loop->cursor_theme);
    if (loop->cursor_lib) dlclose(loop->cursor_lib);
    loop->cursor_theme = loop->cursor_lib = NULL;
    cww_dispose(loop, loop->cursor_manager, 0);
    loop->cursor_manager = NULL;
}

static unsigned cww_shape(int icon) {
    static const unsigned shapes[] = {
        1, 4, 9, 8, 13, 15, 6, 5, 16, 17, 19, 22, 18, 25, 20, 21, 23, 24, 27, 26, 33, 34
    };
    return icon >= 0 && (size_t)icon < sizeof(shapes) / sizeof(*shapes) ? shapes[icon] : 0;
}

static int cww_show_cursor(CwwWindow *w) {
    CwwLoop *loop = w->loop;
    if (!loop->pointer || loop->pointer_token != w->token) return 1;
    if (!cww_confine(w)) return 0;
    if (!w->cursor_visible) {
        CWW_REQUEST(loop, loop->pointer, 0, loop->pointer_enter_serial, NULL, 0, 0);
        return 1;
    }
    if (loop->cursor_manager && !loop->cursor_device)
        loop->cursor_device = loop->api.marshal(loop->cursor_manager, 1, &cww_cursor_device_type,
                                                 1, 0, NULL, loop->pointer);
    if (loop->cursor_device) {
        CWW_REQUEST(loop, loop->cursor_device, 1, loop->pointer_enter_serial, cww_shape(w->cursor_icon));
        return 1;
    }
    if (!cww_cursor_theme(loop)) return cw_fail("Wayland compositor lacks cursor shape and theme support");
    static const char *names[] = {
        "left_ptr", "hand2", "xterm", "crosshair", "fleur", "not-allowed", "watch", "left_ptr_watch",
        "grab", "grabbing", "top_side", "bottom_side", "right_side", "left_side", "top_right_corner",
        "top_left_corner", "bottom_right_corner", "bottom_left_corner", "sb_v_double_arrow",
        "sb_h_double_arrow", "zoom-in", "zoom-out"
    };
    CwwCursor *cursor = loop->get_cursor(loop->cursor_theme, names[w->cursor_icon]);
    if (!cursor || !cursor->image_count || !cursor->images || !cursor->images[0])
        return cw_fail("Requested cursor is missing from the Wayland cursor theme");
    CwwCursorImage *image = cursor->images[0];
    struct CwwProxy *buffer = loop->cursor_image_get_buffer(image);
    if (!loop->cursor_surface) {
        uint32_t version = loop->api.version(loop->compositor);
        loop->cursor_surface = loop->api.marshal(loop->compositor, 0, loop->api.surface, version, 0, NULL);
    }
    if (!buffer || !loop->cursor_surface || image->width > INT32_MAX || image->height > INT32_MAX ||
        image->hotspot_x > INT32_MAX || image->hotspot_y > INT32_MAX)
        return cw_fail("Invalid Wayland cursor theme image or surface");
    CWW_REQUEST(loop, loop->pointer, 0, loop->pointer_enter_serial, loop->cursor_surface,
                (int32_t)image->hotspot_x, (int32_t)image->hotspot_y);
    CWW_REQUEST(loop, loop->cursor_surface, 1, buffer, 0, 0);
    CWW_REQUEST(loop, loop->cursor_surface, 2, 0, 0, (int32_t)image->width, (int32_t)image->height);
    CWW_REQUEST0(loop, loop->cursor_surface, 6);
    return 1;
}

static int cww_cursor(void *ctx, void *owner, int icon, int visible, int grab) {
    (void)ctx;
    if (grab < 0 || grab > 1) return cw_fail("Wayland raw pointer lock is not implemented");
    if (!cww_shape(icon)) return cw_fail("Invalid Wayland cursor icon");
    CwwWindow *w = owner;
    if (grab && !w->loop->constraints) return cw_fail("Wayland compositor lacks the pointer constraints protocol");
    int old_icon = w->cursor_icon, old_visible = w->cursor_visible, old_grab = w->cursor_grab;
    w->cursor_icon = icon;
    w->cursor_visible = visible != 0;
    w->cursor_grab = grab;
    if (!grab) cww_release_confinement(w);
    if (cww_show_cursor(w)) return 1;
    w->cursor_icon = old_icon;
    w->cursor_visible = old_visible;
    w->cursor_grab = old_grab;
    if (!old_grab) cww_release_confinement(w);
    else (void)cww_confine(w);
    return 0;
}

static void cww_apply_fullscreen(CwwLoop *loop, CwwWindow *w) {
    if (w->fullscreen_request == 1) CWW_REQUEST(loop, w->toplevel, 11, NULL);
    else if (w->fullscreen_request == 2) CWW_REQUEST0(loop, w->toplevel, 12);
}
static int cww_manage(void *ctx, void *owner, int action, int a, int b) {
    CwwLoop *loop = ctx;
    CwwWindow *w = owner;
    if (action == CW_MANAGE_MINIMIZE) {
        if (a || b || !w->visible || !w->configured || !w->toplevel)
            return cw_fail("Minimize requires a visible, configured Wayland toplevel");
        CWW_REQUEST0(loop, w->toplevel, 13); // xdg_toplevel.set_minimized
        // There is no minimized state event or inverse request in xdg-shell.
        return 1;
    }
    if (action == 6) {
        uint64_t parent_token = (uint32_t)a | ((uint64_t)(uint32_t)b << 32);
        if (!parent_token) {
            CWW_REQUEST(loop, w->toplevel, 1, NULL);
            if (w->dialog) CWW_REQUEST0(loop, w->dialog, 2);
            return 1;
        }
        CwwWindow *parent = loop->windows;
        while (parent && parent->token != parent_token) parent = parent->next;
        if (!parent || parent == w || !loop->dialog_manager)
            return cw_fail("Wayland modality needs an owner and the compositor dialog protocol");
        if (!w->dialog)
            w->dialog = loop->api.marshal(loop->dialog_manager, 1, &cww_dialog_type, 1, 0,
                                            NULL, w->toplevel);
        if (!w->dialog) return cw_fail("Could not create Wayland modal dialog role");
        CWW_REQUEST(loop, w->toplevel, 1, parent->toplevel);
        CWW_REQUEST0(loop, w->dialog, 1);
        return 1;
    }
    if (action == 2) {
        if (a != 0 && a != 1) return cw_fail("Wayland does not support exclusive display modes");
        w->fullscreen_request = a ? 1 : 2;
        if (w->visible) cww_apply_fullscreen(loop, w);
    } else if (action == 3) {
        if (a) CWW_REQUEST0(loop, w->toplevel, 9);
        else CWW_REQUEST0(loop, w->toplevel, 10);
    } else {
        return cw_fail("Requested global placement, focus or modality is unavailable on this Wayland host");
    }
    if (w->visible) CWW_REQUEST0(loop, w->surface, 6);
    return 1;
}
#endif
