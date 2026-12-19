// Private to host_wayland.h. The Wayland selection protocol requires a serial
// from this app's input, and file-descriptor transfers may outlive that event.
#ifndef CARROT_WINDOW_HOST_WAYLAND_CLIPBOARD_H
#define CARROT_WINDOW_HOST_WAYLAND_CLIPBOARD_H
#define CWW_CLIP_UTF8 "text/plain;charset=utf-8"
#define CWW_CLIP_X11_UTF8 "UTF8_STRING"
#define CWW_CLIP_PLAIN "text/plain"
#define CWW_CLIP_PNG "image/png"

static void cww_clip_send_close(CwwClipSend *send) {
    if (send->bytes) {
        close(send->fd);
        free(send->bytes);
        memset(send, 0, sizeof(*send));
    }
}

// Another client may close a transfer pipe while we write. Block SIGPIPE only
// on this thread while writing, then consume only a signal generated here.
static ssize_t cww_clip_write(int fd, const void *bytes, size_t length) {
    sigset_t pipe_only, previous, pending;
    sigemptyset(&pipe_only);
    sigaddset(&pipe_only, SIGPIPE);
    int status = pthread_sigmask(SIG_BLOCK, &pipe_only, &previous);
    if (status != 0) { errno = status; return -1; }
    if (sigpending(&pending) != 0) {
        int failure = errno;
        pthread_sigmask(SIG_SETMASK, &previous, NULL);
        errno = failure;
        return -1;
    }
    int was_pending = sigismember(&pending, SIGPIPE);
    ssize_t result = write(fd, bytes, length);
    int failure = errno;
    if (result < 0 && failure == EPIPE && !was_pending) {
        const struct timespec zero = {0, 0};
        while (sigtimedwait(&pipe_only, NULL, &zero) < 0 && errno == EINTR) {}
    }
    pthread_sigmask(SIG_SETMASK, &previous, NULL);
    errno = failure;
    return result;
}

static void cww_clip_send_pending(CwwLoop *loop) {
    for (size_t i = 0; i < CWW_CLIP_SEND_CAP; i++) {
        CwwClipSend *send = &loop->clipboard_sends[i];
        if (!send->bytes) continue;
        size_t remain = send->size - send->sent;
        ssize_t count = cww_clip_write(send->fd, send->bytes + send->sent,
                                       remain > 65536u ? 65536u : remain);
        if (count > 0) {
            send->sent += (size_t)count;
            if (send->sent == send->size) cww_clip_send_close(send);
        } else if (count == 0 || (errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR)) {
            cww_clip_send_close(send);
        }
    }
}

static void cww_retire_source(CwwLoop *loop) {
    cww_dispose(loop, loop->clipboard_source, 1);
    loop->clipboard_source = NULL;
    free(loop->clipboard_bytes);
    loop->clipboard_bytes = NULL;
    loop->clipboard_size = 0;
}
static void cww_clip_close(CwwLoop *loop) {
    cww_retire_source(loop);
    for (size_t i = 0; i < CWW_CLIP_SEND_CAP; i++) cww_clip_send_close(&loop->clipboard_sends[i]);
}

static void cww_clip_target(void *data, struct CwwProxy *p, const char *type) {
    (void)data; (void)p; (void)type;
}
static void cww_clip_send(void *data, struct CwwProxy *p, const char *type, int32_t fd) {
    CwwLoop *loop = data;
    if (p != loop->clipboard_source || !type || !loop->clipboard_size ||
        (loop->clipboard_image ? strcmp(type, CWW_CLIP_PNG) != 0 :
         strcmp(type, CWW_CLIP_UTF8) && strcmp(type, CWW_CLIP_X11_UTF8) && strcmp(type, CWW_CLIP_PLAIN))) {
        close(fd);
        return;
    }
    for (size_t i = 0; i < CWW_CLIP_SEND_CAP; i++) {
        CwwClipSend *send = &loop->clipboard_sends[i];
        if (send->bytes) continue;
        int flags = fcntl(fd, F_GETFL);
        if (flags < 0 || fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0 ||
            fcntl(fd, F_SETFD, FD_CLOEXEC) < 0) break;
        send->bytes = malloc(loop->clipboard_size);
        if (!send->bytes) break;
        memcpy(send->bytes, loop->clipboard_bytes, loop->clipboard_size);
        send->fd = fd;
        send->size = loop->clipboard_size;
        return;
    }
    close(fd);
}
static void cww_clip_cancelled(void *data, struct CwwProxy *p) {
    CwwLoop *loop = data;
    if (p == loop->clipboard_source) cww_retire_source(loop);
}
static void cww_clip_noop(void *data, struct CwwProxy *p) { (void)data; (void)p; }
static void cww_clip_action(void *data, struct CwwProxy *p, uint32_t action) {
    (void)data; (void)p; (void)action;
}
static const struct {
    void (*target)(void *, struct CwwProxy *, const char *);
    void (*send)(void *, struct CwwProxy *, const char *, int32_t);
    void (*cancelled)(void *, struct CwwProxy *);
    void (*dnd_drop_performed)(void *, struct CwwProxy *);
    void (*dnd_finished)(void *, struct CwwProxy *);
    void (*action)(void *, struct CwwProxy *, uint32_t);
} cww_clip_listener = {
    cww_clip_target, cww_clip_send, cww_clip_cancelled, cww_clip_noop, cww_clip_noop, cww_clip_action
};

static int cww_clip_own(CwwLoop *loop, const CwwWindow *w, const void *text, size_t length, int image) {
    if (!loop->data_device || loop->clipboard_serial_token != w->token)
        return cw_fail("Wayland clipboard ownership requires an input event on this window");
    char *bytes = malloc(length ? length : 1);
    if (!bytes) return cw_fail("Could not allocate Wayland clipboard selection");
    if (length) memcpy(bytes, text, length);
    struct CwwProxy *source = loop->api.marshal(loop->data_manager, 0, loop->api.data_source,
                                                 loop->api.version(loop->data_manager), 0, NULL);
    if (!source || loop->api.listen(source, (void (**)(void))&cww_clip_listener, loop) < 0) {
        cww_dispose(loop, source, 1);
        free(bytes);
        return cw_fail("Could not create Wayland clipboard source");
    }
    if (image) CWW_REQUEST(loop, source, 0, CWW_CLIP_PNG);
    else {
        CWW_REQUEST(loop, source, 0, CWW_CLIP_UTF8);
        CWW_REQUEST(loop, source, 0, CWW_CLIP_X11_UTF8);
        CWW_REQUEST(loop, source, 0, CWW_CLIP_PLAIN);
    }
    CWW_REQUEST(loop, loop->data_device, 1, source, loop->clipboard_serial);
    cww_retire_source(loop);
    loop->clipboard_source = source;
    loop->clipboard_bytes = bytes;
    loop->clipboard_size = length;
    loop->clipboard_image = image;
    return 1;
}
static int cww_clipboard_set(void *ctx, void *owner, const char *text, size_t length) {
    if (length > CW_URI_MAX_BYTES || (!text && length) || !cw_file_utf8(text, length))
        return cw_fail("Wayland clipboard text is invalid or too large");
    return cww_clip_own(ctx, owner, text, length, 0);
}
static int cww_image_set(void *ctx, void *owner, int width, int height, const uint8_t *rgba, size_t rgba_length,
                         const uint8_t *png, size_t png_length) {
    (void)width; (void)height; (void)rgba; (void)rgba_length;
    return cww_clip_own(ctx, owner, png, png_length, 1);
}

// Read one image. The owner gets 1.5 seconds for each step and ten in all, so
// a silent or vanished one cannot hold the caller.
static int cww_image_get(void *ctx, void *owner, CwImage *image) {
    CwwLoop *loop = ctx;
    const CwwWindow *window = owner;
    if (loop->keyboard_token != window->token || !loop->selection_offer || !loop->selection_offer->png) return 0;
    int fds[2];
    if (!cww_pipe(fds)) { cw_fail("Could not create Wayland clipboard pipe"); return -1; }
    CWW_REQUEST(loop, loop->selection_offer->proxy, 1, CWW_CLIP_PNG, fds[1]);
    close(fds[1]);
    uint8_t *bytes = NULL;
    size_t size = 0, capacity = 0;
    uint64_t start = cww_monotonic_ns() / 1000000u, step = start;
    const char *error = "Wayland clipboard owner timed out";
    int complete = 0;
    while (!complete) {
        uint64_t now = cww_monotonic_ns() / 1000000u;
        if (now - step >= 1500u || now - start >= 10000u) break;
        if (!cww_pump(loop)) { error = "Wayland disconnected during clipboard transfer"; break; }
        cww_clip_send_pending(loop);
        if (capacity - size < 65536u) {
            capacity = capacity ? capacity * 2 : 262144u;
            uint8_t *grown = realloc(bytes, capacity);
            if (!grown) { error = "Cannot allocate Wayland clipboard image"; break; }
            bytes = grown;
        }
        ssize_t count = read(fds[0], bytes + size, capacity - size);
        if (count > 0) {
            size += (size_t)count;
            step = now;
            if (size > CW_IMAGE_PNG_BYTES) { error = "Wayland clipboard image exceeds 64 MiB"; break; }
        } else if (count == 0) complete = 1;
        else if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
            struct pollfd waits[] = {
                {.fd = fds[0], .events = POLLIN},
                {.fd = loop->api.fd(loop->display), .events = POLLIN}
            };
            if (poll(waits, 2, 4) < 0 && errno != EINTR) { error = "Wayland clipboard pipe failed"; break; }
        } else { error = "Wayland clipboard pipe failed"; break; }
    }
    close(fds[0]);
    int result = -1;
    if (complete) result = cw_png_image(bytes, size, image);
    else cw_fail(error);
    free(bytes);
    return result;
}

// Do not block indefinitely on a selection owner. There is one bounded
// synchronous snapshot because the public API reads clipboard text on demand.
static int cww_clipboard_get(void *ctx, void *owner, char *out, size_t capacity, size_t *written) {
    CwwLoop *loop = ctx;
    CwwWindow *window = owner;
    if (!out || !written || capacity < CW_URI_MAX_BYTES + 1u) {
        cw_fail("Invalid Wayland clipboard destination");
        return -1;
    }
    *written = 0;
    if (loop->keyboard_token != window->token || !loop->selection_offer) return 0;
    CwwOffer *offer = loop->selection_offer;
    const char *mime = offer->utf8 ? CWW_CLIP_UTF8 : offer->utf8_string ? CWW_CLIP_X11_UTF8 :
                       offer->plain ? CWW_CLIP_PLAIN : NULL;
    if (!mime) return 0;
    int fds[2];
    if (!cww_pipe(fds)) { cw_fail("Could not create Wayland clipboard pipe"); return -1; }
    CWW_REQUEST(loop, offer->proxy, 1, mime, fds[1]);
    close(fds[1]);
    int result = -1;
    size_t size = 0;
    const char *error = "Wayland clipboard owner timed out";
    for (unsigned attempt = 0; attempt < 48; attempt++) {
        if (!cww_pump(loop)) { error = "Wayland disconnected during clipboard transfer"; break; }
        cww_clip_send_pending(loop);
        ssize_t count = read(fds[0], out + size, CW_URI_MAX_BYTES + 1u - size);
        if (count > 0) {
            size += (size_t)count;
            if (size > CW_URI_MAX_BYTES) { error = "Wayland clipboard exceeds 1 MiB"; break; }
        } else if (count == 0) {
            if (cw_file_utf8(out, size)) { *written = size; result = 1; }
            else error = "Wayland clipboard is not valid UTF-8";
            break;
        } else if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
            struct pollfd waits[] = {
                {.fd = fds[0], .events = POLLIN},
                {.fd = loop->api.fd(loop->display), .events = POLLIN}
            };
            if (poll(waits, 2, 4) < 0 && errno != EINTR) { error = "Wayland clipboard pipe failed"; break; }
        } else { error = "Wayland clipboard pipe failed"; break; }
    }
    close(fds[0]);
    if (result < 0) cw_fail(error);
    return result;
}
#undef CWW_CLIP_UTF8
#undef CWW_CLIP_X11_UTF8
#undef CWW_CLIP_PLAIN
#undef CWW_CLIP_PNG
#endif
