// Optional xdg-foreign parenting for asynchronous Linux portal dialogs.
#ifndef CARROT_WINDOW_HOST_WAYLAND_PORTAL_H
#define CARROT_WINDOW_HOST_WAYLAND_PORTAL_H
static const CwwMessage cww_exported_methods[] = {{"destroy", "", NULL}};
static const CwwMessage cww_exported_events[] = {{"handle", "s", NULL}};
static const CwwInterface cww_exported_type = {
    "zxdg_exported_v2", 1, 1, cww_exported_methods, 1, cww_exported_events
};

static void cww_export_protocol(CwwLoop *loop) {
    loop->export_constructor[0] = &cww_exported_type;
    loop->export_constructor[1] = loop->api.surface;
    loop->export_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->export_methods[1] = (CwwMessage){"export_toplevel", "no", loop->export_constructor};
    loop->export_type = (CwwInterface){"zxdg_exporter_v2", 1, 2, loop->export_methods, 0, NULL};
}
static void cww_export_handle(void *data, struct CwwProxy *p, const char *handle) {
    (void)p;
    CwwWindow *w = data;
    const char prefix[] = "wayland:";
    size_t max = sizeof(w->portal_parent) - sizeof(prefix);
    size_t length = cww_text_length(handle, max + 1);
    w->portal_parent[0] = 0;
    if (!length || length > max || !cw_file_utf8(handle, length)) return;
    for (size_t i = 0; i < length; i++)
        if ((unsigned char)handle[i] < 0x20u || (unsigned char)handle[i] == 0x7fu) return;
    memcpy(w->portal_parent, prefix, sizeof(prefix) - 1);
    memcpy(w->portal_parent + sizeof(prefix) - 1, handle, length);
    w->portal_parent[length + sizeof(prefix) - 1] = 0;
}
static const struct {
    void (*handle)(void *, struct CwwProxy *, const char *);
} cww_export_listener = {cww_export_handle};

static void cww_export_window(CwwWindow *w) {
    CwwLoop *loop = w->loop;
    if (!loop->exporter || w->exported) return;
    w->exported = loop->api.marshal(loop->exporter, 1, &cww_exported_type, 1, 0, NULL, w->surface);
    if (w->exported && loop->api.listen(w->exported, (void (**)(void))&cww_export_listener, w) < 0) {
        cww_dispose(loop, w->exported, 0);
        w->exported = NULL;
    }
}

static int cww_dialog(void *ctx, void *owner, uint32_t request, int kind,
                      const char *filters, size_t length, const char *location) {
    CwwLoop *loop = ctx;
    CwwWindow *w = owner;
    if (!w->visible) return cw_fail("Show the Wayland window before requesting a file chooser");
    // Empty parenting is the portable portal fallback on compositors that do
    // not expose xdg-foreign, or if its asynchronous handle is not ready yet.
    return cw_portal_dialog(&loop->portal, w->token, w->portal_parent, request, kind, filters, length, location);
}
#endif
