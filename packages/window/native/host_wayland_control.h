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

static void cww_cursor_protocol(CwwLoop *loop) {
    loop->cursor_constructor[0] = &cww_cursor_device_type;
    loop->cursor_constructor[1] = loop->api.pointer;
    loop->cursor_manager_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->cursor_manager_methods[1] = (CwwMessage){"get_pointer", "no", loop->cursor_constructor};
    loop->cursor_manager_methods[2] = (CwwMessage){"get_tablet_tool_v2", "no", NULL};
    loop->cursor_manager_type = (CwwInterface){
        "wp_cursor_shape_manager_v1", 1, 3, loop->cursor_manager_methods, 0, NULL
    };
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

static void cww_clear_pointer_cursor(CwwLoop *loop) {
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
    if (grab) return cw_fail("Wayland pointer lock and confinement are not implemented");
    if (!cww_shape(icon)) return cw_fail("Invalid Wayland cursor icon");
    CwwWindow *w = owner;
    int old_icon = w->cursor_icon, old_visible = w->cursor_visible;
    w->cursor_icon = icon;
    w->cursor_visible = visible != 0;
    if (cww_show_cursor(w)) return 1;
    w->cursor_icon = old_icon;
    w->cursor_visible = old_visible;
    return 0;
}

static int cww_manage(void *ctx, void *owner, int action, int a, int b) {
    CwwLoop *loop = ctx;
    CwwWindow *w = owner;
    (void)b;
    if (action == 2) {
        if (a == 0) CWW_REQUEST0(loop, w->toplevel, 12);
        else if (a == 1) CWW_REQUEST(loop, w->toplevel, 11, NULL);
        else return cw_fail("Wayland does not support exclusive display modes");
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
