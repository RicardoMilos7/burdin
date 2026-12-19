// XDND v3-v5 file-drop receiver. Only local text/uri-list paths are accepted;
// the source is told Copy (never Move/Delete), and no filesystem access occurs.
#ifndef CARROT_WINDOW_X11_DROP_H
#define CARROT_WINDOW_X11_DROP_H
#include "native_file_uri.h"
typedef struct CwxDropAtoms {
    CwxAtom aware, enter, position, status, leave, drop, finished, selection, types, uri, copy, property, incr;
} CwxDropAtoms;
typedef struct CwxDrop {
    CwxWindow source, requestor;
    uint64_t generation;
    unsigned version;
    int accepted, pending, stage;
    unsigned long time;
    char *bytes;
    size_t allocation, length, path, offset;
    uint64_t deadline;
    unsigned boundaries;
    int incremental;
    CwUriBatch batch;
} CwxDrop;
static void cwx_drop_reply(CwxLoop *loop, CwxHost *host, int finished, int accepted);
static void cwx_drop_transfer_close(CwxLoop *loop, CwxDrop *drop) {
    CwxWindow requestor = drop->requestor; drop->requestor = 0;
    if (requestor) loop->api.DestroyWindow(loop->display, requestor);
    drop->pending = 0; drop->deadline = 0;
}
static void cwx_drop_reset(CwxLoop *loop, CwxHost *host) {
    CwxDrop *drop = host->drop;
    if (!drop) return;
    uint64_t generation = drop->generation;
    cwx_drop_transfer_close(loop, drop);
    if (drop->bytes) { free(drop->bytes); loop->drop_bytes -= drop->allocation; }
    memset(drop, 0, sizeof(*drop));
    drop->generation = generation == UINT64_MAX ? UINT64_MAX : generation + 1;
}
static void cwx_drop_cancel(CwxLoop *loop, CwxHost *host) {
    cw_drag_end(&host->drag);
    if (host->drop && host->drop->pending) cwx_drop_reply(loop, host, 1, 0);
    cwx_drop_reset(loop, host);
}
static void cwx_drop_inactive(CwxLoop *loop, CwxHost *host) {
    cw_drag_end(&host->drag);
    // A fully staged batch has already been accepted. Keep its outgoing frame
    // intact, but retire an unfinished selection immediately on native unmap.
    if (host->drop && host->drop->pending) cwx_drop_cancel(loop, host);
}
static void cwx_drop_retire(CwxLoop *loop, CwxHost *host) {
    cwx_drop_reset(loop, host); free(host->drop); host->drop = NULL;
}
static int cwx_drop_setup(CwxLoop *loop, CwxHost *host) {
    if (!loop->drop_atoms) {
        CwxDropAtoms *atoms = calloc(1, sizeof(*atoms));
        if (!atoms) return cw_fail("Cannot allocate X11 drop atoms");
        cwx_begin(loop);
#define CWX_ATOM(field, name) atoms->field = loop->api.InternAtom(loop->display, name, 0)
        CWX_ATOM(aware, "XdndAware"); CWX_ATOM(enter, "XdndEnter"); CWX_ATOM(position, "XdndPosition");
        CWX_ATOM(status, "XdndStatus"); CWX_ATOM(leave, "XdndLeave"); CWX_ATOM(drop, "XdndDrop");
        CWX_ATOM(finished, "XdndFinished"); CWX_ATOM(selection, "XdndSelection"); CWX_ATOM(types, "XdndTypeList");
        CWX_ATOM(uri, "text/uri-list"); CWX_ATOM(copy, "XdndActionCopy");
        CWX_ATOM(property, "_CARROT_XDND_BYTES"); CWX_ATOM(incr, "INCR");
#undef CWX_ATOM
        if (!cwx_end(loop)) { free(atoms); return 0; }
        loop->drop_atoms = atoms;
    }
    host->drop = calloc(1, sizeof(*host->drop));
    if (!host->drop) return cw_fail("Cannot allocate X11 drop state");
    cwx_begin(loop);
    unsigned long version = 5;
    loop->api.ChangeProperty(loop->display, host->window, loop->drop_atoms->aware, 4, 32, 0,
                             (const unsigned char *)&version, 1);
    return cwx_end(loop);
}
static int cwx_drop_has_type(CwxLoop *loop, CwxDrop *drop, const CwxClientEvent *event) {
    CwxDropAtoms *atoms = loop->drop_atoms;
    if (!(event->data.l[1] & 1))
        return (CwxAtom)event->data.l[2] == atoms->uri || (CwxAtom)event->data.l[3] == atoms->uri ||
               (CwxAtom)event->data.l[4] == atoms->uri;
    CwxAtom type = 0; int format = 0; unsigned long count = 0, after = 0; unsigned char *data = NULL;
    int ok = loop->api.GetWindowProperty(loop->display, drop->source, atoms->types, 0, 256, 0,
                                         4, &type, &format, &count, &after, &data) == 0;
    int found = 0;
    if (ok && type == 4 && format == 32 && !after && count <= 256 && data) {
        unsigned long *types = (unsigned long *)data;
        for (unsigned long i = 0; i < count; ++i) if (types[i] == atoms->uri) found = 1;
    }
    if (data) loop->api.Free(data);
    return found;
}
static void cwx_drop_reply(CwxLoop *loop, CwxHost *host, int finished, int accepted) {
    CwxDrop *drop = host->drop;
    CwxDropAtoms *atoms = loop->drop_atoms;
    if (!drop || !drop->source) return;
    CwxEvent reply = {0}; reply.client.type = 33; reply.client.display = loop->display;
    reply.client.window = drop->source; reply.client.format = 32;
    reply.client.message_type = finished ? atoms->finished : atoms->status;
    reply.client.data.l[0] = (long)host->window;
    reply.client.data.l[1] = finished ? (accepted ? 1 : 0) : (accepted ? 3 : 2);
    reply.client.data.l[finished ? 2 : 4] = accepted ? (long)atoms->copy : 0;
    loop->api.SendEvent(loop->display, drop->source, 0, 0, &reply);
    loop->api.Flush(loop->display);
}
// A drop is received over ordinary event-pump turns. Unlike an explicit
// clipboard snapshot, it must never wait/poll for a selection response while
// the UI is trying to render. Each gesture owns a fresh hidden requestor.
static int cwx_drop_append(CwxLoop *loop, CwxDrop *drop, const unsigned char *bytes, size_t length) {
    if (length > CW_URI_MAX_BYTES - drop->length || (length && !bytes)) return 0;
    size_t need = drop->length + length + 1;
    if (need > drop->allocation) {
        size_t capacity = drop->allocation ? drop->allocation : 4096;
        while (capacity < need) {
            if (capacity >= (CW_URI_MAX_BYTES + 1) / 2) { capacity = CW_URI_MAX_BYTES + 1; break; }
            capacity *= 2;
        }
        if (loop->drop_bytes > 4 * (size_t)CW_URI_MAX_BYTES ||
            capacity - drop->allocation > 4 * (size_t)CW_URI_MAX_BYTES - loop->drop_bytes) return 0;
        char *owned = realloc(drop->bytes, capacity);
        if (!owned) return 0;
        loop->drop_bytes += capacity - drop->allocation;
        drop->bytes = owned; drop->allocation = capacity;
    }
    if (length) memcpy(drop->bytes + drop->length, bytes, length);
    drop->length += length; drop->bytes[drop->length] = 0;
    return 1;
}
static void cwx_drop_finish(CwxLoop *loop, CwxHost *host, int valid) {
    CwxDrop *drop = host->drop;
    int accepted = valid && host->window && host->visible && cwx_accepts_input(loop, host) &&
        loop->api.GetSelectionOwner(loop->display, loop->drop_atoms->selection) == drop->source &&
        cw_decode_uri_list(drop->bytes, drop->length, &drop->batch);
    cwx_drop_transfer_close(loop, drop);
    cwx_drop_reply(loop, host, 1, accepted);
    if (!accepted) cwx_drop_reset(loop, host);
    else { drop->stage = 1; drop->path = drop->offset = 0; }
}
static void cwx_drop_begin(CwxLoop *loop, CwxHost *host) {
    CwxDrop *drop = host->drop; CwxDropAtoms *atoms = loop->drop_atoms;
    uint64_t now = cwx_milliseconds();
    if (!now || loop->api.GetSelectionOwner(loop->display, atoms->selection) != drop->source) {
        cwx_drop_reply(loop, host, 1, 0); cwx_drop_reset(loop, host); return;
    }
    drop->requestor = loop->api.CreateSimpleWindow(loop->display, loop->root, 0, 0, 1, 1, 0, 0, 0);
    if (!drop->requestor) { cwx_drop_reply(loop, host, 1, 0); cwx_drop_reset(loop, host); return; }
    drop->pending = 1; drop->deadline = now + 1500;
    loop->api.SelectInput(loop->display, drop->requestor, 131072L | 4194304L);
    loop->api.ConvertSelection(loop->display, atoms->selection, atoms->uri, atoms->property, drop->requestor, drop->time);
    loop->api.Flush(loop->display);
}
static void cwx_drop_property(CwxLoop *loop, CwxHost *host, int initial) {
    CwxDrop *drop = host->drop; CwxDropAtoms *atoms = loop->drop_atoms;
    CwxAtom actual = 0; int format = 0; unsigned long count = 0, after = 0; unsigned char *bytes = NULL;
    int ok = loop->api.GetWindowProperty(loop->display, drop->requestor, atoms->property, 0,
        (long)(CW_URI_MAX_BYTES / 4 + 1), 1, 0, &actual, &format, &count, &after, &bytes) == 0;
    if (ok && !after && initial && actual == atoms->incr) {
        ok = format == 32 && count == 1 && bytes && ((unsigned long *)bytes)[0] <= CW_URI_MAX_BYTES;
        if (bytes) loop->api.Free(bytes);
        if (ok) { drop->incremental = 1; loop->api.Flush(loop->display); }
        else cwx_drop_finish(loop, host, 0);
        return;
    }
    ok = ok && !after && actual == atoms->uri && format == 8 && cwx_drop_append(loop, drop, bytes, (size_t)count);
    if (bytes) loop->api.Free(bytes);
    if (!ok) { cwx_drop_finish(loop, host, 0); return; }
    if (!drop->incremental || !count) cwx_drop_finish(loop, host, 1);
    else loop->api.Flush(loop->display);
}
static int cwx_drop_transfer_event(CwxLoop *loop, CwxEvent *native) {
    if (native->type != 31 && native->type != 28 && native->type != 17) return 0;
    CwxWindow requestor = native->type == 31 ? native->selection.requestor :
        native->type == 28 ? native->property.window : native->destroy.window;
    for (CwxHost *host = loop->hosts; host; host = host->next) {
        CwxDrop *drop = host->drop;
        if (!drop || !drop->pending || drop->requestor != requestor) continue;
        if (native->type == 17) {
            drop->requestor = 0; cwx_drop_finish(loop, host, 0); return 1;
        }
        uint64_t now = cwx_milliseconds();
        if (!now || now >= drop->deadline || !host->window || !host->visible || !cwx_accepts_input(loop, host)) {
            cwx_drop_finish(loop, host, 0); return 1;
        }
        if (++drop->boundaries > 8192) { cwx_drop_finish(loop, host, 0); return 1; }
        if (native->type == 31) {
            if (drop->incremental) return 1; // duplicate late initial boundary
            if (native->selection.selection != loop->drop_atoms->selection ||
                native->selection.target != loop->drop_atoms->uri ||
                native->selection.property != loop->drop_atoms->property) cwx_drop_finish(loop, host, 0);
            else cwx_drop_property(loop, host, 1);
        } else if (drop->incremental && native->property.atom == loop->drop_atoms->property && native->property.state == 0)
            cwx_drop_property(loop, host, 0);
        return 1;
    }
    return 0;
}
static void cwx_drop_expire(CwxLoop *loop, uint64_t now) {
    for (CwxHost *host = loop->hosts; host; host = host->next) {
        CwxDrop *drop = host->drop;
        if (drop && drop->pending && (!now || now >= drop->deadline || !host->window || !host->visible || !cwx_accepts_input(loop, host)))
            cwx_drop_finish(loop, host, 0);
    }
}
static int cwx_drop_event(CwxLoop *loop, CwxEvent *native) {
    if (!loop->drop_atoms) return 0;
    if (cwx_drop_transfer_event(loop, native)) return 1;
    if (native->type != 33 || native->client.format != 32) return 0;
    CwxClientEvent *event = &native->client;
    CwxDropAtoms *atoms = loop->drop_atoms;
    if (event->message_type != atoms->enter && event->message_type != atoms->position &&
        event->message_type != atoms->leave && event->message_type != atoms->drop) return 0;
    CwxHost *host = cwx_find(loop, event->window);
    if (!host || !host->drop) return 1;
    CwxDrop *drop = host->drop;
    if (event->message_type == atoms->enter) {
        cwx_drop_cancel(loop, host);
        if (drop->generation == UINT64_MAX) return 1;
        drop->source = (CwxWindow)event->data.l[0];
        drop->version = ((unsigned long)event->data.l[1] >> 24) & 255u;
        drop->accepted = drop->source && drop->version >= 3 && drop->version <= 5 && cwx_drop_has_type(loop, drop, event);
        return 1;
    }
    if ((CwxWindow)event->data.l[0] != drop->source || !drop->source) return 1;
    if (event->message_type == atoms->position) {
        int accepted = drop->accepted && host->visible && cwx_accepts_input(loop, host);
        cwx_drop_reply(loop, host, 0, accepted);
        // Root coordinates, 16 bits each; the preview reports client pixels.
        int x = (int)(((unsigned long)event->data.l[2] >> 16) & 0xffffu), y = (int)((unsigned long)event->data.l[2] & 0xffffu);
        CwxWindow child = 0;
        if (accepted && loop->api.TranslateCoordinates(loop->display, loop->root, host->window, x, y, &x, &y, &child))
            cw_drag_over(&host->drag, x, y);
        else cw_drag_end(&host->drag);
        return 1;
    }
    if (event->message_type == atoms->leave) { cwx_drop_cancel(loop, host); return 1; }
    cw_drag_end(&host->drag); // the files follow once the selection arrives
    if (!drop->accepted || !host->visible || !cwx_accepts_input(loop, host) || drop->pending || drop->stage) {
        cwx_drop_reply(loop, host, 1, 0); cwx_drop_reset(loop, host); return 1;
    }
    drop->time = (unsigned long)event->data.l[2]; cwx_drop_begin(loop, host);
    return 1;
}
static int cwx_drop_next(CwxLoop *loop, CwEvent *out) {
    for (CwxHost *host = loop->hosts; host; host = host->next) {
        CwxDrop *drop = host->drop;
        if (!drop) continue;
        if (!drop->stage) continue;
        memset(out, 0, sizeof(*out)); out->window = host->token;
        if (drop->stage == 1) { out->kind = CW_DROP_BEGIN; drop->stage = 2; return 1; }
        if (drop->path == drop->batch.count) {
            out->kind = CW_DROP_END; cwx_drop_reset(loop, host); return 1;
        }
        size_t length = drop->batch.length[drop->path], remaining = length - drop->offset;
        const char *path = drop->bytes + drop->batch.start[drop->path] + drop->offset;
        size_t take = remaining < sizeof(out->text) - 1 ? remaining : sizeof(out->text) - 1;
        if (take < remaining) while (take && ((unsigned char)path[take] & 0xC0u) == 0x80u) --take;
        out->kind = CW_DROP_FILE; out->a = take < remaining; out->length = take;
        memcpy(out->text, path, take); drop->offset += take;
        if (!out->a) { ++drop->path; drop->offset = 0; }
        return 1;
    }
    return 0;
}
#endif
