// Private to host_wayland.h. Wayland transfer data remains separate from the
// input queue until the whole file drop has been received and validated.
#ifndef CARROT_WINDOW_HOST_WAYLAND_DROP_H
#define CARROT_WINDOW_HOST_WAYLAND_DROP_H
#define CWW_FILE_MIME "text/uri-list"

static CwwOffer *cww_find_offer(CwwLoop *loop, struct CwwProxy *p) {
    if (p) for (size_t i = 0; i < CWW_OFFER_CAP; i++)
        if (loop->offers[i].proxy == p) return &loop->offers[i];
    return NULL;
}
static void cww_drop_offer(CwwLoop *loop, CwwOffer **slot) {
    CwwOffer *offer = *slot;
    *slot = NULL;
    if (offer && loop->drag_offer != offer && loop->transfer_offer != offer &&
        loop->selection_offer != offer) {
        cww_dispose(loop, offer->proxy, 2);
        memset(offer, 0, sizeof(*offer));
    }
}
static void cww_reset_drop(CwwLoop *loop) {
    if (loop->drop_fd >= 0) close(loop->drop_fd);
    loop->drop_fd = -1;
    cww_drop_offer(loop, &loop->transfer_offer);
    free(loop->drop_bytes);
    loop->drop_bytes = NULL;
    loop->drop_size = loop->drop_path = loop->drop_offset = 0;
    loop->drop_token = 0;
    loop->drop_started = 0;
    loop->drop_batch.count = 0;
}
static void cww_offer_mime(void *data, struct CwwProxy *p, const char *type) {
    (void)p;
    CwwOffer *offer = data;
    if (strcmp(type, CWW_FILE_MIME) == 0) offer->file = 1;
    else if (strcmp(type, "text/plain;charset=utf-8") == 0) offer->utf8 = 1;
    else if (strcmp(type, "UTF8_STRING") == 0) offer->utf8_string = 1;
    else if (strcmp(type, "text/plain") == 0) offer->plain = 1;
    else if (strcmp(type, "image/png") == 0) offer->png = 1;
}
static void cww_offer_actions(void *data, struct CwwProxy *p, uint32_t actions) {
    (void)p;
    ((CwwOffer *)data)->actions = actions;
}
static void cww_offer_action(void *data, struct CwwProxy *p, uint32_t action) {
    (void)p;
    ((CwwOffer *)data)->action = action;
}
static const struct {
    void (*offer)(void *, struct CwwProxy *, const char *);
    void (*actions)(void *, struct CwwProxy *, uint32_t);
    void (*action)(void *, struct CwwProxy *, uint32_t);
} cww_offer_listener = {cww_offer_mime, cww_offer_actions, cww_offer_action};

static void cww_data_offer(void *data, struct CwwProxy *device, struct CwwProxy *p) {
    (void)device;
    CwwLoop *loop = data;
    if (!p) return;
    for (size_t i = 0; i < CWW_OFFER_CAP; i++) {
        CwwOffer *offer = &loop->offers[i];
        if (offer->proxy) continue;
        offer->proxy = p;
        if (loop->api.listen(p, (void (**)(void))&cww_offer_listener, offer) < 0) {
            cww_dispose(loop, p, 2);
            offer->proxy = NULL;
        }
        return;
    }
    cww_dispose(loop, p, 2);
}
// Surface coordinates are 24.8 fixed point in logical units.
static void cww_drag_at(CwwLoop *loop, int32_t x, int32_t y) {
    CwwWindow *w = cww_find_token(loop, loop->drag_token);
    if (!w) return;
    double pixels = (double)w->scale_120 / (120.0 * 256.0);
    cw_drag_over(&w->drag, (double)x * pixels, (double)y * pixels);
}
static void cww_drag_done(CwwLoop *loop) {
    CwwWindow *w = cww_find_token(loop, loop->drag_token);
    if (w) cw_drag_end(&w->drag);
}
static void cww_drag_enter(void *data, struct CwwProxy *device, uint32_t serial,
                           struct CwwProxy *surface, int32_t x, int32_t y, struct CwwProxy *offer) {
    (void)device;
    CwwLoop *loop = data;
    CwwWindow *w = cww_find_surface(loop, surface);
    cww_drag_done(loop);
    cww_drop_offer(loop, &loop->drag_offer);
    loop->drag_offer = cww_find_offer(loop, offer);
    loop->drag_token = w ? w->token : 0;
    if (!loop->drag_offer) return;
    int accept = loop->drag_offer->file && loop->drag_token && !loop->drop_token;
    if (loop->api.version(offer) >= 3) {
        if (loop->drag_offer->actions && !(loop->drag_offer->actions & 1u)) accept = 0;
        CWW_REQUEST(loop, offer, 4, accept ? 1u : 0u, accept ? 1u : 0u);
    }
    CWW_REQUEST(loop, offer, 0, serial, accept ? CWW_FILE_MIME : NULL);
    if (!accept) loop->drag_token = 0;
    cww_drag_at(loop, x, y);
}
static void cww_drag_leave(void *data, struct CwwProxy *device) {
    (void)device;
    CwwLoop *loop = data;
    cww_drag_done(loop);
    cww_drop_offer(loop, &loop->drag_offer);
    loop->drag_token = 0;
}
static void cww_drag_motion(void *data, struct CwwProxy *device, uint32_t time, int32_t x, int32_t y) {
    (void)device; (void)time;
    cww_drag_at(data, x, y);
}
static int cww_pipe(int fds[2]) {
    if (pipe(fds) != 0) return 0;
    if (fcntl(fds[0], F_SETFD, FD_CLOEXEC) < 0 || fcntl(fds[1], F_SETFD, FD_CLOEXEC) < 0 ||
        fcntl(fds[0], F_SETFL, O_NONBLOCK) < 0) {
        close(fds[0]); close(fds[1]);
        return 0;
    }
    return 1;
}
static void cww_data_drop(void *data, struct CwwProxy *device) {
    (void)device;
    CwwLoop *loop = data;
    CwwOffer *offer = loop->drag_offer;
    cww_drag_done(loop); // no leave follows a drop
    if (!offer || !loop->drag_token || loop->drop_token ||
        (loop->api.version(offer->proxy) >= 3 && offer->action != 1u)) return;
    char *bytes = malloc(CW_URI_MAX_BYTES + 1u);
    if (!bytes) return;
    int fds[2];
    if (!cww_pipe(fds)) { free(bytes); return; }
    loop->drop_token = loop->drag_token;
    loop->transfer_offer = offer;
    loop->drop_fd = fds[0];
    loop->drop_bytes = bytes;
    CWW_REQUEST(loop, offer->proxy, 1, CWW_FILE_MIME, fds[1]);
    close(fds[1]);
}
static void cww_data_selection(void *data, struct CwwProxy *device, struct CwwProxy *offer) {
    (void)device;
    CwwLoop *loop = data;
    CwwOffer *next = cww_find_offer(loop, offer);
    if (loop->selection_offer != next) {
        cww_drop_offer(loop, &loop->selection_offer);
        loop->selection_offer = next;
    }
}
static const struct {
    void (*offer)(void *, struct CwwProxy *, struct CwwProxy *);
    void (*enter)(void *, struct CwwProxy *, uint32_t, struct CwwProxy *, int32_t, int32_t, struct CwwProxy *);
    void (*leave)(void *, struct CwwProxy *);
    void (*motion)(void *, struct CwwProxy *, uint32_t, int32_t, int32_t);
    void (*drop)(void *, struct CwwProxy *);
    void (*selection)(void *, struct CwwProxy *, struct CwwProxy *);
} cww_data_listener = {
    cww_data_offer, cww_drag_enter, cww_drag_leave, cww_drag_motion, cww_data_drop, cww_data_selection
};
static void cww_clear_data_device(CwwLoop *loop) {
    cww_clip_close(loop);
    loop->clipboard_serial_token = 0;
    cww_reset_drop(loop);
    cww_drag_leave(loop, NULL);
    cww_drop_offer(loop, &loop->selection_offer);
    for (size_t i = 0; i < CWW_OFFER_CAP; i++) {
        cww_dispose(loop, loop->offers[i].proxy, 2);
        memset(&loop->offers[i], 0, sizeof(loop->offers[i]));
    }
    if (loop->data_device) {
        if (loop->api.version(loop->data_device) >= 2) cww_dispose(loop, loop->data_device, 2);
        else loop->api.destroy(loop->data_device);
        loop->data_device = NULL;
    }
}
static void cww_bind_data_device(CwwLoop *loop) {
    if (loop->data_device || !loop->data_manager || !loop->seat) return;
    uint32_t version = loop->api.version(loop->data_manager);
    loop->data_device = loop->api.marshal(loop->data_manager, 1, loop->api.data_device,
                                           version, 0, NULL, loop->seat);
    if (loop->data_device && loop->api.listen(loop->data_device, (void (**)(void))&cww_data_listener, loop) < 0)
        cww_clear_data_device(loop);
}
static void cww_finish_transfer(CwwLoop *loop) {
    CwwOffer *offer = loop->transfer_offer;
    int valid = cw_decode_uri_list(loop->drop_bytes, loop->drop_size, &loop->drop_batch);
    if (valid && offer && loop->api.version(offer->proxy) >= 3 && offer->action == 1u)
        CWW_REQUEST0(loop, offer->proxy, 3);
    close(loop->drop_fd);
    loop->drop_fd = -1;
    cww_drop_offer(loop, &loop->transfer_offer);
    if (!valid) cww_reset_drop(loop);
}
static int cww_read_drop(CwwLoop *loop) {
    if (loop->drop_fd < 0) return 0;
    // At most four 32 KiB reads per poll; transfer work cannot starve the UI.
    for (unsigned i = 0; i < 4; i++) {
        size_t remain = CW_URI_MAX_BYTES + 1u - loop->drop_size;
        if (remain > 32768u) remain = 32768u;
        ssize_t count = read(loop->drop_fd, loop->drop_bytes + loop->drop_size, remain);
        if (count > 0) {
            loop->drop_size += (size_t)count;
            if (loop->drop_size > CW_URI_MAX_BYTES) { cww_reset_drop(loop); break; }
        } else if (count == 0) {
            cww_finish_transfer(loop);
            break;
        } else if (errno == EAGAIN || errno == EWOULDBLOCK) break;
        else if (errno != EINTR) { cww_reset_drop(loop); break; }
    }
    return loop->drop_batch.count != 0;
}
static int cww_emit_drop(CwwLoop *loop, CwEvent *out) {
    if (!loop->drop_batch.count && !cww_read_drop(loop)) return 0;
    CwEvent event = {.window = loop->drop_token};
    if (!loop->drop_started) {
        loop->drop_started = 1;
        event.kind = CW_DROP_BEGIN;
    } else if (loop->drop_path == loop->drop_batch.count) {
        event.kind = CW_DROP_END;
        cww_reset_drop(loop);
    } else {
        const char *path = loop->drop_bytes + loop->drop_batch.start[loop->drop_path];
        size_t length = loop->drop_batch.length[loop->drop_path] - loop->drop_offset;
        const char *bytes = path + loop->drop_offset;
        if (length >= sizeof(event.text)) {
            length = sizeof(event.text) - 1;
            while (((unsigned char)bytes[length] & 0xc0u) == 0x80u) length--;
            event.a = 1;
            loop->drop_offset += length;
        } else {
            loop->drop_path++;
            loop->drop_offset = 0;
        }
        event.kind = CW_DROP_FILE;
        event.length = length;
        memcpy(event.text, bytes, length);
    }
    *out = event;
    return 1;
}
#undef CWW_FILE_MIME
#endif
