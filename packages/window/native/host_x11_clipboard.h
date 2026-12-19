// ICCCM clipboard selections. Reads are explicit, bounded snapshots; writes
// acquire ownership of CLIPBOARD, never PRIMARY. No clipboard helper process.
#ifndef CARROT_WINDOW_X11_CLIPBOARD_H
#define CARROT_WINDOW_X11_CLIPBOARD_H
#include <poll.h>
#include <time.h>
extern int clock_gettime(int, struct timespec *);
#define CWX_CLIP_MAX ((size_t)1024 * 1024)
#define CWX_CLIP_CHUNK ((size_t)8192)
#define CWX_IMAGE_CHUNK ((size_t)65536)
#define CWX_SEND_BYTES (2 * CW_IMAGE_PNG_BYTES)

typedef struct CwxSend {
    struct CwxSend *next;
    CwxWindow requestor;
    CwxAtom property, type;
    char *bytes;
    size_t length, offset;
    uint64_t deadline;
} CwxSend;
typedef struct CwxClipboard {
    CwxAtom selection, targets, incr, text, property;
    CwxHost *owner;
    char *bytes;
    size_t length;
    CwxSend *sending;
    unsigned transfers;
    int receiving;
    CwxAtom png;
    int image; // bytes hold a PNG instead of text
} CwxClipboard;
static uint64_t cwx_milliseconds(void) {
    struct timespec now;
    // Linux CLOCK_MONOTONIC is 1 on all supported Linux targets.
    if (clock_gettime(1, &now)) return 0;
    return (uint64_t)now.tv_sec * 1000 + (uint64_t)now.tv_nsec / 1000000;
}
static CwxClipboard *cwx_clipboard(CwxLoop *loop) {
    if (loop->clipboard) return loop->clipboard;
    CwxClipboard *clipboard = calloc(1, sizeof(*clipboard));
    if (!clipboard) { cw_fail("Cannot allocate X11 clipboard state"); return NULL; }
    clipboard->selection = loop->api.InternAtom(loop->display, "CLIPBOARD", 0);
    clipboard->targets = loop->api.InternAtom(loop->display, "TARGETS", 0);
    clipboard->incr = loop->api.InternAtom(loop->display, "INCR", 0);
    clipboard->text = loop->api.InternAtom(loop->display, "TEXT", 0);
    clipboard->property = loop->api.InternAtom(loop->display, "_CARROT_SELECTION_BYTES", 0);
    clipboard->png = loop->api.InternAtom(loop->display, "image/png", 0);
    loop->clipboard = clipboard;
    return clipboard;
}
static void cwx_send_free(CwxSend *send) { free(send->bytes); free(send); }
static void cwx_clipboard_dispose(CwxLoop *loop) {
    CwxClipboard *clipboard = loop->clipboard;
    if (!clipboard) return;
    while (clipboard->sending) {
        CwxSend *send = clipboard->sending; clipboard->sending = send->next; cwx_send_free(send);
    }
    free(clipboard->bytes); free(clipboard); loop->clipboard = NULL;
}
static void cwx_clipboard_retire(CwxLoop *loop, CwxHost *host) {
    CwxClipboard *clipboard = loop->clipboard;
    if (!clipboard || clipboard->owner != host) return;
    clipboard->owner = NULL;
    free(clipboard->bytes); clipboard->bytes = NULL; clipboard->length = 0;
}
static void cwx_expire_sends(CwxLoop *loop) {
    CwxClipboard *clipboard = loop->clipboard;
    if (!clipboard) return;
    uint64_t now = cwx_milliseconds();
    CwxSend **link = &clipboard->sending;
    while (*link) {
        CwxSend *send = *link;
        if (now && now >= send->deadline) { *link = send->next; --clipboard->transfers; cwx_send_free(send); }
        else link = &send->next;
    }
}
// What one transfer still holds in memory, so stalled readers of large images
// cannot accumulate copies.
static size_t cwx_send_bytes(const CwxClipboard *clipboard) {
    size_t total = 0;
    for (const CwxSend *send = clipboard->sending; send; send = send->next) total += send->length;
    return total;
}
static void cwx_selection_request(CwxLoop *loop, const CwxSelectionRequest *request) {
    CwxClipboard *clipboard = loop->clipboard;
    CwxEvent notify = {0}; notify.selection.type = 31;
    notify.selection.display = loop->display; notify.selection.requestor = request->requestor;
    notify.selection.selection = request->selection; notify.selection.target = request->target;
    notify.selection.time = request->time;
    CwxAtom property = request->property ? request->property : request->target;
    CwxAtom type = clipboard && clipboard->image ? clipboard->png : loop->utf8;
    if (clipboard && clipboard->owner && clipboard->owner->window == request->owner &&
        request->selection == clipboard->selection) {
        if (request->target == clipboard->targets) {
            unsigned long targets[3] = {clipboard->targets, type, clipboard->text};
            loop->api.ChangeProperty(loop->display, request->requestor, property, 4, 32, 0,
                                     (const unsigned char *)targets, clipboard->image ? 2 : 3);
            notify.selection.property = property;
        } else if (request->target == type || (!clipboard->image && request->target == clipboard->text)) {
            if (clipboard->length <= CWX_CLIP_CHUNK) {
                loop->api.ChangeProperty(loop->display, request->requestor, property, type, 8, 0,
                                         (const unsigned char *)clipboard->bytes, (int)clipboard->length);
                notify.selection.property = property;
            } else {
                cwx_expire_sends(loop);
                if (clipboard->transfers < 16 && cwx_send_bytes(clipboard) <= CWX_SEND_BYTES - clipboard->length) {
                    CwxSend *send = calloc(1, sizeof(*send));
                    if (send) send->bytes = malloc(clipboard->length);
                    if (send && send->bytes) {
                        memcpy(send->bytes, clipboard->bytes, clipboard->length);
                        send->requestor = request->requestor; send->property = property; send->type = type;
                        send->length = clipboard->length; send->deadline = cwx_milliseconds() + 30000;
                        CwxSend **previous = &clipboard->sending;
                        while (*previous) {
                            CwxSend *old = *previous;
                            if (old->requestor == request->requestor && old->property == property) {
                                *previous = old->next; --clipboard->transfers; cwx_send_free(old);
                            } else previous = &old->next;
                        }
                        send->next = clipboard->sending; clipboard->sending = send; ++clipboard->transfers;
                        // Selecting PropertyChange affects only this X client.
                        long mask = 4194304L;
                        CwxHost *native = cwx_find(loop, request->requestor);
                        if (native) mask |= native->event_mask;
                        if (request->requestor == loop->root) mask |= loop->root_mask;
                        loop->api.SelectInput(loop->display, request->requestor, mask);
                        unsigned long length = (unsigned long)clipboard->length;
                        loop->api.ChangeProperty(loop->display, request->requestor, property, clipboard->incr, 32, 0,
                                                 (const unsigned char *)&length, 1);
                        notify.selection.property = property;
                    } else if (send) cwx_send_free(send);
                }
            }
        }
    }
    loop->api.SendEvent(loop->display, request->requestor, 0, 0, &notify);
    loop->api.Flush(loop->display);
}
static int cwx_clipboard_event(CwxLoop *loop, CwxEvent *event) {
    CwxClipboard *clipboard = loop->clipboard;
    if (!clipboard) return 0;
    if (event->type == 30) { cwx_selection_request(loop, &event->selection_request); return 1; }
    if (event->type == 29 && event->selection_clear.selection == clipboard->selection) {
        // A clear for an older owner must not erase a newly acquired value.
        if (clipboard->owner && clipboard->owner->window == event->selection_clear.window &&
            loop->api.GetSelectionOwner(loop->display, clipboard->selection) != clipboard->owner->window)
            cwx_clipboard_retire(loop, clipboard->owner);
        return 1;
    }
    if (event->type != 28 || event->property.state != 1) return 0;
    cwx_expire_sends(loop);
    CwxSend **link = &clipboard->sending;
    while (*link) {
        CwxSend *send = *link;
        if (event->property.window == send->requestor && event->property.atom == send->property) {
            size_t remaining = send->length - send->offset;
            size_t chunk = send->type == clipboard->png ? CWX_IMAGE_CHUNK : CWX_CLIP_CHUNK;
            size_t bytes = remaining < chunk ? remaining : chunk;
            loop->api.ChangeProperty(loop->display, send->requestor, send->property, send->type, 8, 0,
                                     (const unsigned char *)send->bytes + send->offset, (int)bytes);
            send->offset += bytes; send->deadline = cwx_milliseconds() + 30000;
            if (!bytes) { *link = send->next; --clipboard->transfers; cwx_send_free(send); }
            return 1;
        }
        link = &send->next;
    }
    return 0;
}
static int cwx_selection_pump_others(CwxLoop *current) {
    // Xlib selections between two loops in this process still need the owner's
    // event pump. Keep error hooks scoped to each display rather than nesting.
    if (!cwx_end(current)) { cwx_begin(current); return 0; }
    int clean = 1;
    for (CwxLoop *loop = cwx_connections; loop; loop = loop->next_connection) {
        if (loop == current) continue;
        cwx_begin(loop);
        for (unsigned budget = 0; budget < 32 && loop->count < CWX_QUEUE - 2 && loop->api.Pending(loop->display); ++budget) {
            CwxEvent event = {0}; loop->api.NextEvent(loop->display, &event);
            cwx_dispatch(loop, &event);
        }
        if (!cwx_end(loop)) clean = 0;
    }
    cwx_begin(current);
    return clean;
}
// Wait for one requested selection/property boundary while servicing ordinary
// events and our own clipboard requests. The whole operation is bounded by an
// absolute monotonic deadline; it never recursively calls the public pump.
static int cwx_selection_wait(CwxLoop *loop, CwxWindow requestor, CwxAtom selection, CwxAtom property,
                              int incremental, uint64_t deadline, CwxEvent *found) {
    for (unsigned budget = 0; budget < 8192; ++budget) {
        uint64_t now = cwx_milliseconds();
        if (!now || now >= deadline) return cw_fail("X11 selection transfer timed out");
        if (loop->api.Pending(loop->display)) {
            CwxEvent event = {0}; loop->api.NextEvent(loop->display, &event);
            if ((!incremental && event.type == 31 && event.selection.requestor == requestor &&
                 event.selection.selection == selection) ||
                (incremental && event.type == 28 && event.property.window == requestor &&
                 event.property.atom == property && event.property.state == 0)) { *found = event; return 1; }
            if (loop->count >= CWX_QUEUE - 2) return cw_fail("X11 input queue filled during selection transfer");
            cwx_dispatch(loop, &event);
        } else {
            if (!cwx_selection_pump_others(loop)) return 0;
            struct pollfd fd = {loop->api.ConnectionNumber(loop->display), POLLIN, 0};
            int wait = deadline - now < 10 ? (int)(deadline - now) : 10;
            if (poll(&fd, 1, wait) < 0) return cw_fail("Cannot wait for X11 selection data");
        }
    }
    return cw_fail("X11 selection transfer exceeded its event budget");
}
// Copies a complete selection (including INCR) into one bounded allocation.
// A temporary requestor means late replies cannot satisfy a later request.
// Each step may take 1.5 seconds. Text finishes within that time as a whole;
// an image gets ten seconds, so a silent owner still fails quickly.
static uint64_t cwx_step(uint64_t deadline) {
    uint64_t step = cwx_milliseconds() + 1500;
    return step < deadline ? step : deadline;
}
static int cwx_read_selection(CwxLoop *loop, CwxAtom selection, CwxAtom target, unsigned long time,
                              size_t limit, char **bytes, size_t *length) {
    CwxClipboard *clipboard = cwx_clipboard(loop);
    if (!clipboard || clipboard->receiving) { cw_fail("X11 selection request is already in progress"); return -1; }
    clipboard->receiving = 1; *bytes = NULL; *length = 0;
    CwxWindow requestor = loop->api.CreateSimpleWindow(loop->display, loop->root, 0, 0, 1, 1, 0, 0, 0);
    if (!requestor) { clipboard->receiving = 0; cw_fail("Cannot create X11 selection requestor"); return -1; }
    loop->api.SelectInput(loop->display, requestor, 4194304L);
    loop->api.ConvertSelection(loop->display, selection, target, clipboard->property, requestor, time);
    loop->api.Flush(loop->display);
    uint64_t deadline = cwx_milliseconds() + (limit > CWX_CLIP_MAX ? 10000 : 1500);
    CwxEvent event;
    int result = -1;
    if (!cwx_selection_wait(loop, requestor, selection, clipboard->property, 0, cwx_step(deadline), &event)) goto done;
    if (!event.selection.property) { result = 0; goto done; }
    if (event.selection.property != clipboard->property || event.selection.target != target) {
        cw_fail("Unexpected X11 selection property or target"); goto done;
    }
    char *snapshot = malloc(limit + 1);
    if (!snapshot) { cw_fail("Cannot allocate X11 selection snapshot"); goto done; }
    int incremental = 0, first = 1;
    for (;;) {
        CwxAtom actual = 0; int format = 0;
        unsigned long items = 0, after = 0; unsigned char *data = NULL;
        int ok = loop->api.GetWindowProperty(loop->display, requestor, clipboard->property, 0,
                    (long)(limit / 4 + 1), 1, 0, &actual, &format, &items, &after, &data) == 0;
        if (!ok || after) { if (data) loop->api.Free(data); cw_fail("Invalid or oversized X11 selection property"); break; }
        if (first && actual == clipboard->incr) {
            int valid = format == 32 && items == 1 && data && ((unsigned long *)data)[0] <= limit;
            if (data) loop->api.Free(data);
            if (!valid) { cw_fail("Invalid or oversized X11 incremental selection"); break; }
            incremental = 1; first = 0;
            loop->api.Flush(loop->display);
            if (!cwx_selection_wait(loop, requestor, selection, clipboard->property, 1, cwx_step(deadline), &event)) break;
            continue;
        }
        first = 0;
        if (format != 8 || actual != target || items > limit - *length || (items && !data)) {
            if (data) loop->api.Free(data);
            cw_fail("X11 selection has an unsupported type or size"); break;
        }
        if (items) memcpy(snapshot + *length, data, (size_t)items);
        *length += (size_t)items;
        if (data) loop->api.Free(data);
        if (!incremental || !items) { snapshot[*length] = 0; *bytes = snapshot; snapshot = NULL; result = 1; break; }
        loop->api.Flush(loop->display);
        if (!cwx_selection_wait(loop, requestor, selection, clipboard->property, 1, cwx_step(deadline), &event)) break;
    }
    free(snapshot);
done:
    loop->api.DestroyWindow(loop->display, requestor);
    clipboard->receiving = 0;
    return result;
}
static int cwx_clipboard_get(void *state, void *owner, char *out, size_t capacity, size_t *written) {
    CwxLoop *loop = state; CwxHost *host = owner;
    if (!host->window || !written) { cw_fail("Invalid X11 clipboard owner/output"); return -1; }
    *written = 0; cwx_begin(loop);
    CwxClipboard *clipboard = cwx_clipboard(loop);
    if (!clipboard) { (void)cwx_end(loop); return -1; }
    CwxWindow native_owner = loop->api.GetSelectionOwner(loop->display, clipboard->selection);
    int result = 0;
    if (native_owner && clipboard->owner && native_owner == clipboard->owner->window) {
        if (clipboard->image) return cwx_end(loop) ? 0 : -1;
        if (!out || capacity <= clipboard->length) { cw_fail("Invalid X11 clipboard output capacity"); result = -1; }
        else { memcpy(out, clipboard->bytes, clipboard->length); *written = clipboard->length; result = 1; }
    } else if (native_owner) {
        if (!out || capacity < CWX_CLIP_MAX + 1) { cw_fail("Invalid X11 clipboard output capacity"); result = -1; }
        else {
            char *snapshot = NULL; size_t length = 0;
            result = cwx_read_selection(loop, clipboard->selection, loop->utf8, 0, CWX_CLIP_MAX, &snapshot, &length);
            if (result > 0) { memcpy(out, snapshot, length); *written = length; }
            free(snapshot);
        }
    }
    int clean = cwx_end(loop);
    return clean ? result : -1;
}
static int cwx_clipboard_own(CwxLoop *loop, CwxHost *host, const void *text, size_t length, int image) {
    char *snapshot = malloc(length + 1);
    if (!snapshot) return cw_fail("Cannot allocate X11 clipboard ownership snapshot");
    memcpy(snapshot, text, length); snapshot[length] = 0;
    cwx_begin(loop); CwxClipboard *clipboard = cwx_clipboard(loop);
    if (!clipboard) { free(snapshot); (void)cwx_end(loop); return 0; }
    loop->api.SetSelectionOwner(loop->display, clipboard->selection, host->window, 0);
    int accepted = loop->api.GetSelectionOwner(loop->display, clipboard->selection) == host->window;
    int clean = cwx_end(loop);
    if (!accepted || !clean) { free(snapshot); return cw_fail("Cannot acquire X11 CLIPBOARD ownership"); }
    free(clipboard->bytes); clipboard->bytes = snapshot; clipboard->length = length; clipboard->owner = host;
    clipboard->image = image;
    return 1;
}
static int cwx_clipboard_set(void *state, void *owner, const char *text, size_t length) {
    CwxHost *host = owner;
    if (!host->window || !text || length > CWX_CLIP_MAX || memchr(text, 0, length)) return cw_fail("Invalid X11 clipboard text");
    return cwx_clipboard_own(state, host, text, length, 0);
}
static int cwx_image_set(void *state, void *owner, int width, int height, const uint8_t *rgba, size_t rgba_length,
                         const uint8_t *png, size_t png_length) {
    (void)width; (void)height; (void)rgba; (void)rgba_length;
    CwxHost *host = owner;
    if (!host->window) return cw_fail("X11 window was destroyed");
    return cwx_clipboard_own(state, host, png, png_length, 1);
}
static int cwx_image_get(void *state, void *owner, CwImage *out) {
    CwxLoop *loop = state; CwxHost *host = owner;
    if (!host->window) { cw_fail("X11 window was destroyed"); return -1; }
    cwx_begin(loop);
    CwxClipboard *clipboard = cwx_clipboard(loop);
    if (!clipboard) { (void)cwx_end(loop); return -1; }
    CwxWindow native_owner = loop->api.GetSelectionOwner(loop->display, clipboard->selection);
    char *snapshot = NULL;
    size_t length = 0;
    int result = 0;
    if (native_owner && clipboard->owner && native_owner == clipboard->owner->window)
        result = clipboard->image ? cw_png_image((const uint8_t *)clipboard->bytes, clipboard->length, out) : 0;
    else if (native_owner) {
        result = cwx_read_selection(loop, clipboard->selection, clipboard->png, 0, CW_IMAGE_PNG_BYTES, &snapshot, &length);
        if (result > 0) result = cw_png_image((const uint8_t *)snapshot, length, out);
    }
    free(snapshot);
    if (cwx_end(loop)) return result;
    free(out->bytes);
    *out = (CwImage){0};
    return -1;
}
#endif
