// XDND v3-v5 file-drop receiver. Only local text/uri-list paths are accepted;
// the source is told Copy (never Move/Delete), and no filesystem access occurs.
#ifndef CARROT_WINDOW_X11_DROP_H
#define CARROT_WINDOW_X11_DROP_H
#include "native_file_uri.h"
typedef struct CwxDropAtoms {
    CwxAtom aware, enter, position, status, leave, drop, finished, selection, types, uri, copy;
} CwxDropAtoms;
typedef struct CwxDrop {
    CwxWindow source;
    uint64_t generation;
    unsigned version;
    int accepted, pending, stage;
    unsigned long time;
    char *bytes;
    size_t allocation, path, offset;
    CwUriBatch batch;
} CwxDrop;
static void cwx_drop_reset(CwxLoop *loop, CwxHost *host) {
    CwxDrop *drop = host->drop;
    if (!drop) return;
    uint64_t generation = drop->generation;
    if (drop->bytes) { free(drop->bytes); loop->drop_bytes -= drop->allocation; }
    memset(drop, 0, sizeof(*drop));
    drop->generation = generation == UINT64_MAX ? UINT64_MAX : generation + 1;
}
static void cwx_drop_cancel(CwxLoop *loop, CwxHost *host) { cwx_drop_reset(loop, host); }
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
static int cwx_drop_event(CwxLoop *loop, CwxEvent *native) {
    if (native->type != 33 || native->client.format != 32 || !loop->drop_atoms) return 0;
    CwxClientEvent *event = &native->client;
    CwxDropAtoms *atoms = loop->drop_atoms;
    if (event->message_type != atoms->enter && event->message_type != atoms->position &&
        event->message_type != atoms->leave && event->message_type != atoms->drop) return 0;
    CwxHost *host = cwx_find(loop, event->window);
    if (!host || !host->drop) return 1;
    CwxDrop *drop = host->drop;
    if (event->message_type == atoms->enter) {
        cwx_drop_reset(loop, host);
        if (drop->generation == UINT64_MAX) return 1;
        drop->source = (CwxWindow)event->data.l[0];
        drop->version = ((unsigned long)event->data.l[1] >> 24) & 255u;
        drop->accepted = drop->source && drop->version >= 3 && drop->version <= 5 && cwx_drop_has_type(loop, drop, event);
        return 1;
    }
    if ((CwxWindow)event->data.l[0] != drop->source || !drop->source) return 1;
    if (event->message_type == atoms->position) { cwx_drop_reply(loop, host, 0, drop->accepted && host->visible); return 1; }
    if (event->message_type == atoms->leave) { cwx_drop_reset(loop, host); return 1; }
    if (!drop->accepted || !host->visible || drop->pending || drop->stage) {
        cwx_drop_reply(loop, host, 1, 0); cwx_drop_reset(loop, host); return 1;
    }
    drop->pending = 1; drop->time = (unsigned long)event->data.l[2];
    return 1;
}
static int cwx_drop_stage(CwxLoop *loop, CwxHost *host) {
    CwxDrop *drop = host->drop;
    CwxDropAtoms *atoms = loop->drop_atoms;
    if (!drop || !drop->pending) return 0;
    if (loop->clipboard && loop->clipboard->receiving) return 0;
    drop->pending = 0;
    uint64_t generation = drop->generation;
    cwx_begin(loop);
    int accepted = loop->api.GetSelectionOwner(loop->display, atoms->selection) == drop->source;
    char *bytes = NULL; size_t length = 0;
    if (accepted) accepted = cwx_read_selection(loop, atoms->selection, atoms->uri, drop->time, &bytes, &length) == 1;
    if (drop->generation != generation) {
        // A leave/new-enter arrived while selections were serviced. Never
        // publish the old payload under a new gesture or send its completion.
        free(bytes); (void)cwx_end(loop); return 0;
    }
    accepted = accepted && host->window && host->visible && length <= 4 * CW_URI_MAX_BYTES - loop->drop_bytes &&
               cw_decode_uri_list(bytes, length, &drop->batch);
    if (accepted) {
        drop->bytes = bytes; drop->allocation = length; loop->drop_bytes += length;
        drop->stage = 1; drop->path = drop->offset = 0;
    } else free(bytes);
    cwx_drop_reply(loop, host, 1, accepted);
    int clean = cwx_end(loop);
    if (!accepted || !clean) { cwx_drop_reset(loop, host); return 0; }
    return 1;
}
static int cwx_drop_next(CwxLoop *loop, CwEvent *out) {
    for (CwxHost *host = loop->hosts; host; host = host->next) {
        CwxDrop *drop = host->drop;
        if (!drop) continue;
        if (drop->pending) (void)cwx_drop_stage(loop, host);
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
