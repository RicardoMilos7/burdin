// Private to host_wayland.h, included after the loop and request definitions.
#ifndef CARROT_WINDOW_HOST_WAYLAND_SCALE_H
#define CARROT_WINDOW_HOST_WAYLAND_SCALE_H

static const CwwMessage cww_viewport_methods[] = {
    {"destroy", "", NULL}, {"set_source", "ffff", NULL}, {"set_destination", "ii", NULL}
};
static const CwwMessage cww_fraction_methods[] = {{"destroy", "", NULL}};
static const CwwMessage cww_fraction_events[] = {{"preferred_scale", "u", NULL}};
static const CwwInterface cww_viewport_type = {"wp_viewport", 1, 3, cww_viewport_methods, 0, NULL};
static const CwwInterface cww_fraction_type = {
    "wp_fractional_scale_v1", 1, 1, cww_fraction_methods, 1, cww_fraction_events
};

static void cww_scale_protocol(CwwLoop *loop) {
    loop->viewport_constructor[0] = &cww_viewport_type;
    loop->viewport_constructor[1] = loop->api.surface;
    loop->fraction_constructor[0] = &cww_fraction_type;
    loop->fraction_constructor[1] = loop->api.surface;
    loop->viewporter_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->viewporter_methods[1] = (CwwMessage){"get_viewport", "no", loop->viewport_constructor};
    loop->fraction_manager_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->fraction_manager_methods[1] =
        (CwwMessage){"get_fractional_scale", "no", loop->fraction_constructor};
    loop->viewporter_type = (CwwInterface){"wp_viewporter", 1, 2, loop->viewporter_methods, 0, NULL};
    loop->fraction_manager_type =
        (CwwInterface){"wp_fractional_scale_manager_v1", 1, 2, loop->fraction_manager_methods, 0, NULL};
}

static int cww_pixels(int units, unsigned scale) {
    int64_t value = ((int64_t)units * scale + 60) / 120;
    return value > INT_MAX ? INT_MAX : value > 0 ? (int)value : 1;
}
static int cww_logical(int pixels, unsigned scale) {
    int64_t value = ((int64_t)pixels * 120 + scale / 2) / scale;
    return value > INT_MAX ? INT_MAX : value > 0 ? (int)value : 1;
}

static void cww_scale_geometry(CwwWindow *w) {
    CwwLoop *loop = w->loop;
    if (w->viewport)
        CWW_REQUEST(loop, w->viewport, 2, w->width, w->height);
    if (loop->api.version(w->surface) >= 3)
        CWW_REQUEST(loop, w->surface, 8, w->viewport ? 1 : (int)(w->scale_120 / 120));
}

static void cww_update_scale(CwwWindow *w) {
    unsigned scale = 120;
    if (w->viewport && w->preferred_scale_120) scale = w->preferred_scale_120;
    else if (w->viewport || w->loop->api.version(w->surface) >= 3) {
        for (size_t i = 0; i < CWW_OUTPUT_CAP; i++) {
            if (!(w->outputs & (UINT32_C(1) << i))) continue;
            unsigned output_scale = w->loop->outputs[i].scale * 120u;
            if (output_scale > scale) scale = output_scale;
        }
    }
    if (scale == w->scale_120) return;
    w->scale_120 = scale;
    cww_scale_geometry(w);
    cww_ime_sync(w, 1);
    w->scale_changed = w->resize = w->redraw = 1;
}

static void cww_output_geometry(void *data, struct CwwProxy *p, int32_t x, int32_t y,
                                int32_t width, int32_t height, int32_t subpixel,
                                const char *make, const char *model, int32_t transform) {
    (void)data; (void)p; (void)x; (void)y; (void)width; (void)height; (void)subpixel;
    (void)make; (void)model; (void)transform;
}
static void cww_output_mode(void *data, struct CwwProxy *p, uint32_t flags,
                            int32_t width, int32_t height, int32_t refresh) {
    (void)data; (void)p; (void)flags; (void)width; (void)height; (void)refresh;
}
static void cww_output_done(void *data, struct CwwProxy *p) {
    (void)p;
    CwwOutput *output = data;
    if (!output->next_scale || output->scale == output->next_scale) return;
    output->scale = output->next_scale;
    uint32_t mask = UINT32_C(1) << (unsigned)(output - output->loop->outputs);
    for (CwwWindow *w = output->loop->windows; w; w = w->next)
        if (w->outputs & mask) cww_update_scale(w);
}
static void cww_output_scale(void *data, struct CwwProxy *p, int32_t factor) {
    (void)p;
    CwwOutput *output = data;
    if (factor >= 1 && factor <= 16) output->next_scale = (unsigned)factor;
}
static const struct {
    void (*geometry)(void *, struct CwwProxy *, int32_t, int32_t, int32_t, int32_t, int32_t,
                     const char *, const char *, int32_t);
    void (*mode)(void *, struct CwwProxy *, uint32_t, int32_t, int32_t, int32_t);
    void (*done)(void *, struct CwwProxy *);
    void (*scale)(void *, struct CwwProxy *, int32_t);
} cww_output_listener = {cww_output_geometry, cww_output_mode, cww_output_done, cww_output_scale};

static void cww_remove_output(CwwLoop *loop, size_t i) {
    CwwOutput *output = &loop->outputs[i];
    if (!output->proxy) return;
    if (loop->api.version(output->proxy) >= 3) cww_dispose(loop, output->proxy, 0);
    else loop->api.destroy(output->proxy);
    memset(output, 0, sizeof(*output));
    uint32_t mask = UINT32_C(1) << i;
    for (CwwWindow *w = loop->windows; w; w = w->next) {
        if (w->outputs & mask) {
            w->outputs &= ~mask;
            cww_update_scale(w);
        }
    }
}

static void cww_add_output(CwwLoop *loop, struct CwwProxy *registry, uint32_t name, uint32_t version) {
    for (size_t i = 0; i < CWW_OUTPUT_CAP; i++) {
        CwwOutput *output = &loop->outputs[i];
        if (output->proxy) continue;
        if (version > 3) version = 3;
        const CwwInterface *type = loop->api.output;
        output->proxy = loop->api.marshal(registry, 0, type, version, 0, name, type->name, version, NULL);
        if (!output->proxy) return;
        output->loop = loop;
        output->name = name;
        output->scale = 1;
        if (loop->api.listen(output->proxy, (void (**)(void))&cww_output_listener, output) < 0)
            cww_remove_output(loop, i);
        return;
    }
}

static void cww_wl_surface_enter(void *data, struct CwwProxy *p, struct CwwProxy *output) {
    (void)p;
    CwwWindow *w = data;
    if (!output) return;
    for (size_t i = 0; i < CWW_OUTPUT_CAP; i++) {
        if (w->loop->outputs[i].proxy == output) {
            w->outputs |= UINT32_C(1) << i;
            cww_update_scale(w);
            break;
        }
    }
}
static void cww_wl_surface_leave(void *data, struct CwwProxy *p, struct CwwProxy *output) {
    (void)p;
    CwwWindow *w = data;
    if (!output) return;
    for (size_t i = 0; i < CWW_OUTPUT_CAP; i++) {
        if (w->loop->outputs[i].proxy == output) {
            w->outputs &= ~(UINT32_C(1) << i);
            cww_update_scale(w);
            break;
        }
    }
}
static const struct {
    void (*enter)(void *, struct CwwProxy *, struct CwwProxy *);
    void (*leave)(void *, struct CwwProxy *, struct CwwProxy *);
} cww_wl_surface_listener = {cww_wl_surface_enter, cww_wl_surface_leave};

static void cww_preferred_scale(void *data, struct CwwProxy *p, uint32_t scale) {
    (void)p;
    CwwWindow *w = data;
    if (scale < 1 || scale > 1920) return;
    w->preferred_scale_120 = scale;
    cww_update_scale(w);
}
static const struct {
    void (*preferred)(void *, struct CwwProxy *, uint32_t);
} cww_fraction_listener = {cww_preferred_scale};

static void cww_attach_fractional_scale(CwwWindow *w) {
    CwwLoop *loop = w->loop;
    if (!loop->viewporter || !loop->fraction_manager) return;
    w->viewport = loop->api.marshal(loop->viewporter, 1, &cww_viewport_type, 1, 0, NULL, w->surface);
    if (w->viewport)
        w->fraction = loop->api.marshal(loop->fraction_manager, 1, &cww_fraction_type, 1, 0, NULL, w->surface);
    if (!w->fraction ||
        loop->api.listen(w->fraction, (void (**)(void))&cww_fraction_listener, w) < 0) {
        cww_dispose(loop, w->fraction, 0);
        cww_dispose(loop, w->viewport, 0);
        w->fraction = w->viewport = NULL;
    }
}
#endif
