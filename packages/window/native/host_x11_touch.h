// Optional XInput2 transport scoped to our native windows. No passive/global
// grabs or raw-device reads. Older providers keep the existing core pointer.
#ifndef CARROT_WINDOW_X11_TOUCH_H
#define CARROT_WINDOW_X11_TOUCH_H
#include <math.h>
#define CWX_CONTACTS 64u
#define CWX_XI_DEVICES 64u
typedef struct CwxContact {
    int active, source;
    uint32_t detail, id;
    uint64_t window;
    double x, y;
} CwxContact;
typedef struct CwxXiScrollState {
    int source, valid[2], number[2], seeded[2], emulates_touch;
    double increment[2], previous[2];
} CwxXiScrollState;
typedef struct CwxXi {
    void *library;
    int opcode, enabled, touch;
    uint32_t next;
    int (*version)(CwxDisplay *, int *, int *);
    int (*select)(CwxDisplay *, CwxWindow, CwxXiMask *, int);
    CwxXiDevice *(*query)(CwxDisplay *, int, int *);
    void (*free_devices)(CwxXiDevice *);
    CwxContact contacts[CWX_CONTACTS];
    CwxXiScrollState devices[CWX_XI_DEVICES];
    size_t replace;
} CwxXi;
static void cwx_touch_close(CwxLoop *loop) {
    if (!loop->xi) return;
    // Xlib's extension close hooks have already run with libXi still loaded.
    if (loop->xi->library) dlclose(loop->xi->library);
    free(loop->xi); loop->xi = NULL;
}
static void cwx_touch_open(CwxLoop *loop) {
    CwxXi *xi = calloc(1, sizeof(*xi));
    if (!xi) return;
    xi->library = dlopen("libXi.so.6", RTLD_LOCAL | RTLD_NOW);
    if (!xi->library) { free(xi); return; }
#define CWX_XI_LOAD(field, name) do { void *symbol = dlsym(xi->library, name); memcpy(&xi->field, &symbol, sizeof(symbol)); } while (0)
    CWX_XI_LOAD(version, "XIQueryVersion"); CWX_XI_LOAD(select, "XISelectEvents");
    CWX_XI_LOAD(query, "XIQueryDevice"); CWX_XI_LOAD(free_devices, "XIFreeDeviceInfo");
#undef CWX_XI_LOAD
    loop->xi = xi;
    if (!xi->version || !xi->select || !xi->query || !xi->free_devices) return;
    cwx_begin(loop);
    int event = 0, error = 0, major = 2, minor = 2;
    int ok = loop->api.QueryExtension(loop->display, "XInputExtension", &xi->opcode, &event, &error) &&
             xi->version(loop->display, &major, &minor) == 0 && major >= 2;
    int clean = cwx_end(loop);
    if (!ok || !clean) return;
    xi->enabled = 1; xi->touch = major > 2 || minor >= 2;
    // Hierarchy/class updates invalidate per-source axis metadata and contacts.
    unsigned char mask[2] = {0}; mask[1 / 8] |= 1u << (1 % 8); mask[11 / 8] |= 1u << (11 % 8);
    CwxXiMask changed = {0, (int)sizeof(mask), mask};
    cwx_begin(loop); (void)xi->select(loop->display, loop->root, &changed, 1); (void)cwx_end(loop);
}
static void cwx_touch_setup(CwxLoop *loop, CwxHost *host) {
    CwxXi *xi = loop->xi;
    if (!xi || !xi->enabled) return;
    unsigned char mask[3] = {0};
    for (unsigned type = 4; type <= 6; ++type) mask[type / 8] |= (unsigned char)(1u << (type % 8));
    if (xi->touch) for (unsigned type = 18; type <= 20; ++type) mask[type / 8] |= (unsigned char)(1u << (type % 8));
    CwxXiMask selection = {1, (int)sizeof(mask), mask};
    cwx_begin(loop);
    int ok = xi->select(loop->display, host->window, &selection, 1) == 0;
    int clean = cwx_end(loop);
    if (!ok || !clean) return; // core masks are unchanged on old/failed providers
    host->event_mask &= ~(4L | 8L | 64L);
    host->xi_pointer = 1;
    cwx_begin(loop); loop->api.SelectInput(loop->display, host->window, host->event_mask); (void)cwx_end(loop);
}
static CwxHost *cwx_touch_host(CwxLoop *loop, uint64_t token) {
    for (CwxHost *host = loop->hosts; host; host = host->next) if (host->token == token && host->window) return host;
    return NULL;
}
static void cwx_contact_cancel(CwxLoop *loop, CwxContact *contact) {
    if (!contact->active) return;
    CwxHost *host = cwx_touch_host(loop, contact->window);
    if (host) (void)cwx_queue(loop, (CwEvent){.window = contact->window, .kind = CW_TOUCH, .a = 3,
        .code = contact->id, .x = contact->x, .y = contact->y});
    contact->active = 0;
}
static void cwx_touch_cancel(CwxLoop *loop, CwxHost *host) {
    if (!loop->xi) return;
    for (size_t i = 0; i < CWX_CONTACTS; ++i)
        if (loop->xi->contacts[i].active && loop->xi->contacts[i].window == host->token)
            cwx_contact_cancel(loop, &loop->xi->contacts[i]);
}
static CwxXiScrollState *cwx_xi_source(CwxLoop *loop, int source) {
    CwxXi *xi = loop->xi;
    for (size_t i = 0; i < CWX_XI_DEVICES; ++i) if (xi->devices[i].source == source && source > 0) return &xi->devices[i];
    CwxXiScrollState *state = &xi->devices[xi->replace++ % CWX_XI_DEVICES];
    memset(state, 0, sizeof(*state)); state->source = source;
    if (source <= 0 || !xi->query) return state;
    int count = 0; CwxXiDevice *devices = xi->query(loop->display, source, &count);
    if (devices && count > 0 && count <= 256) for (int d = 0; d < count; ++d) {
        CwxXiDevice *device = &devices[d];
        if (device->device != source || device->count < 0 || device->count > 256 || !device->classes) continue;
        for (int c = 0; c < device->count; ++c) {
            CwxXiClass *info = device->classes[c];
            if (!info || info->type != 3) continue;
            CwxXiScroll *scroll = (CwxXiScroll *)info;
            if ((scroll->direction != 1 && scroll->direction != 2) || scroll->number < 0 || scroll->number >= 256 ||
                !isfinite(scroll->increment) || scroll->increment == 0.0) continue;
            unsigned axis = scroll->direction == 1 ? 0u : 1u;
            state->valid[axis] = 1; state->number[axis] = scroll->number; state->increment[axis] = scroll->increment;
            for (int v = 0; v < device->count; ++v) {
                CwxXiClass *candidate = device->classes[v];
                if (candidate && candidate->type == 2) {
                    CwxXiValuator *value = (CwxXiValuator *)candidate;
                    if (value->number == scroll->number && isfinite(value->value)) { state->previous[axis] = value->value; state->seeded[axis] = 1; }
                }
            }
        }
    }
    if (devices) xi->free_devices(devices);
    return state;
}
static void cwx_xi_motion(CwxLoop *loop, CwxHost *host, CwxXiDeviceEvent *native, CwxXiScrollState *source) {
    CwEvent motion = {.window = host->token, .kind = CW_MOTION, .x = native->x, .y = native->y};
    (void)cwx_queue(loop, motion);
    if (native->valuators.length < 0 || native->valuators.length > 32 || !native->valuators.mask || !native->valuators.values) return;
    CwEvent wheel = {.window = host->token, .kind = CW_WHEEL, .modifiers = cwx_modifiers((unsigned)native->mods.effective)};
    size_t index = 0;
    for (int axis = 0; axis < native->valuators.length * 8; ++axis) {
        if (!(native->valuators.mask[axis / 8] & (1u << (axis % 8)))) continue;
        double value = native->valuators.values[index++];
        for (unsigned direction = 0; direction < 2; ++direction) if (source->valid[direction] && axis == source->number[direction] && isfinite(value)) {
            double delta = source->seeded[direction] ? (value - source->previous[direction]) / source->increment[direction] : 0.0;
            source->previous[direction] = value; source->seeded[direction] = 1;
            if (!isfinite(delta) || delta < -10000.0 || delta > 10000.0) continue;
            if (direction) wheel.y = -delta; else wheel.x = delta;
        }
    }
    if (wheel.x != 0.0 || wheel.y != 0.0) (void)cwx_queue(loop, wheel);
}
static void cwx_xi_decode(CwxLoop *loop, CwxXiDeviceEvent *native) {
    CwxXi *xi = loop->xi;
    CwxHost *host = cwx_find(loop, native->event);
    if (native->source <= 0 || !host || !host->visible || !cwx_accepts_input(loop, host) || !host->xi_pointer ||
        !(native->x >= INT_MIN && native->x <= INT_MAX && native->y >= INT_MIN && native->y <= INT_MAX)) return;
    CwxXiScrollState *source = cwx_xi_source(loop, native->source);
    if (native->evtype >= 18 && native->evtype <= 20) {
        if (!xi->touch) return;
        CwxContact *contact = NULL, *empty = NULL;
        for (size_t i = 0; i < CWX_CONTACTS; ++i) {
            CwxContact *candidate = &xi->contacts[i];
            if (!candidate->active && !empty) empty = candidate;
            if (candidate->active && candidate->source == native->source && candidate->detail == (uint32_t)native->detail) contact = candidate;
        }
        if (native->evtype == 18) {
            if (contact) cwx_contact_cancel(loop, contact);
            else contact = empty;
            if (!contact || xi->next == UINT32_MAX) { cw_fail("X11 touch contact budget exhausted"); return; }
            *contact = (CwxContact){1, native->source, (uint32_t)native->detail, ++xi->next, host->token, native->x, native->y};
            if (native->flags & (1 << 17)) source->emulates_touch = 1;
        } else if (!contact || contact->window != host->token) return;
        contact->x = native->x; contact->y = native->y;
        (void)cwx_queue(loop, (CwEvent){.window = contact->window, .kind = CW_TOUCH,
            .a = native->evtype == 18 ? 0 : native->evtype == 19 ? 1 : 2,
            .code = contact->id, .x = contact->x, .y = contact->y});
        if (native->evtype == 20) contact->active = 0;
        return;
    }
    int emulated = (native->flags & (1 << 16)) != 0;
    if (source->emulates_touch && emulated && (native->evtype == 6 || native->detail == 1)) return;
    if (native->evtype == 6) { cwx_xi_motion(loop, host, native, source); return; }
    if (native->detail < 1 || native->detail > 65535) return;
    unsigned button = (unsigned)native->detail;
    CwEvent event = {.window = host->token, .modifiers = cwx_modifiers((unsigned)native->mods.effective)};
    if (button >= 4 && button <= 7) {
        if (native->evtype == 5 || (emulated && source->valid[button <= 5 ? 1 : 0])) return;
        event.kind = CW_WHEEL;
        if (button <= 5) event.y = button == 4 ? 1.0 : -1.0;
        else event.x = button == 6 ? -1.0 : 1.0;
    } else if (native->evtype == 4 && button == 1 &&
               cwx_frame_press(loop, host, native->x, native->y, native->root_x, native->root_y, native->time)) return;
    else { event.kind = CW_BUTTON; event.a = button == 8 ? 4 : button == 9 ? 5 : (int)button; event.b = native->evtype == 4; }
    (void)cwx_queue(loop, event);
}
static int cwx_touch_event(CwxLoop *loop, CwxEvent *event) {
    CwxXi *xi = loop->xi;
    if (!xi || !xi->enabled || event->type != 35 || event->cookie.extension != xi->opcode) return 0;
    if (!loop->api.GetEventData(loop->display, &event->cookie)) return 1;
    if (event->cookie.evtype == 1 || event->cookie.evtype == 11) {
        for (size_t i = 0; i < CWX_CONTACTS; ++i) cwx_contact_cancel(loop, &xi->contacts[i]);
        memset(xi->devices, 0, sizeof(xi->devices));
    } else if (event->cookie.data && (event->cookie.evtype == 4 || event->cookie.evtype == 5 || event->cookie.evtype == 6 ||
               (event->cookie.evtype >= 18 && event->cookie.evtype <= 20))) {
        CwxXiDeviceEvent *native = event->cookie.data;
        if (native->extension == xi->opcode && native->evtype == event->cookie.evtype) cwx_xi_decode(loop, native);
    }
    loop->api.FreeEventData(loop->display, &event->cookie);
    return 1;
}
#endif
