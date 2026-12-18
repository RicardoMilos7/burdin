// Private to host_wayland.h, included after the loop and request definitions.
#ifndef CARROT_WINDOW_HOST_WAYLAND_INPUT_H
#define CARROT_WINDOW_HOST_WAYLAND_INPUT_H
typedef struct CwwArray { size_t size, alloc; void *data; } CwwArray;

static CwwWindow *cww_find_surface(CwwLoop *loop, struct CwwProxy *surface) {
    if (!surface) return NULL;
    for (CwwWindow *w = loop->windows; w; w = w->next)
        if (w->surface == surface) return w;
    return NULL;
}

static CwwWindow *cww_find_token(CwwLoop *loop, uint64_t token) {
    if (!token) return NULL;
    for (CwwWindow *w = loop->windows; w; w = w->next)
        if (w->token == token) return w;
    return NULL;
}

static int cww_motion_kind(int kind) { return kind == CW_MOTION || kind == CW_RELATIVE_MOTION; }

static void cww_discard_relative(CwwLoop *loop, uint64_t token) {
    size_t kept = 0;
    for (size_t i = 0; i < loop->input_count; i++) {
        size_t from = (loop->input_head + i) % CWW_INPUT_CAP;
        CwEvent *event = &loop->input[from];
        if (event->kind == CW_RELATIVE_MOTION && event->window == token) continue;
        if (i != kept) loop->input[(loop->input_head + kept) % CWW_INPUT_CAP] = *event;
        kept++;
    }
    loop->input_count = kept;
}

static void cww_input_enqueue(CwwLoop *loop, CwEvent event) {
    if (!event.window) return;
    if (loop->input_count && cww_motion_kind(event.kind)) {
        size_t tail = (loop->input_head + loop->input_count - 1) % CWW_INPUT_CAP;
        if (loop->input[tail].kind == event.kind && loop->input[tail].window == event.window) {
            if (event.kind == CW_RELATIVE_MOTION) {
                loop->input[tail].x += event.x;
                loop->input[tail].y += event.y;
            } else loop->input[tail] = event;
            return;
        }
    }
    if (loop->input_count == CWW_INPUT_CAP) {
        // Preserve key/button transitions if a burst arrives with pointer motion.
        if (cww_motion_kind(event.kind)) return;
        size_t index = 0;
        while (index < loop->input_count &&
               !cww_motion_kind(loop->input[(loop->input_head + index) % CWW_INPUT_CAP].kind)) index++;
        if (index == loop->input_count) { loop->input_overflow = 1; return; }
        while (++index < loop->input_count)
            loop->input[(loop->input_head + index - 1) % CWW_INPUT_CAP] =
                loop->input[(loop->input_head + index) % CWW_INPUT_CAP];
        loop->input_count--;
    }
    size_t tail = (loop->input_head + loop->input_count++) % CWW_INPUT_CAP;
    loop->input[tail] = event;
}

static uint32_t cww_modifiers(CwwLoop *loop) {
    if (!loop->xkb_state) return 0;
    uint32_t result = 0;
    const char *names[] = {"Shift", "Control", "Mod1", "Mod4", "Lock", "Mod2"};
    for (unsigned i = 0; i < sizeof(names) / sizeof(*names); i++)
        if (loop->xkb.active(loop->xkb_state, names[i], 1u << 3) > 0) result |= 1u << i;
    return result;
}
static void cww_pointer_enter(void *data, struct CwwProxy *p, uint32_t serial,
                              struct CwwProxy *surface, int32_t x, int32_t y) {
    (void)p;
    CwwLoop *loop = data;
    CwwWindow *w = cww_find_surface(loop, surface);
    CwwWindow *previous = cww_find_token(loop, loop->pointer_token);
    if (previous && previous != w) cww_release_lock(previous);
    loop->pointer_enter_serial = serial;
    loop->pointer_token = w ? w->token : 0;
    if (w) (void)cww_show_cursor(w);
    double pixels = w ? (double)w->scale_120 / (120.0 * 256.0) : 1.0 / 256.0;
    loop->pointer_x = (double)x * pixels;
    loop->pointer_y = (double)y * pixels;
    cww_input_enqueue(loop, (CwEvent){.window = loop->pointer_token, .kind = CW_ENTER,
                                      .x = loop->pointer_x, .y = loop->pointer_y});
}
static void cww_pointer_leave(void *data, struct CwwProxy *p, uint32_t serial,
                              struct CwwProxy *surface) {
    (void)p; (void)serial;
    CwwLoop *loop = data;
    CwwWindow *w = cww_find_surface(loop, surface);
    if (!w || w->token != loop->pointer_token) return;
    cww_release_lock(w);
    cww_release_confinement(w);
    cww_input_enqueue(loop, (CwEvent){.window = w->token, .kind = CW_LEAVE});
    loop->pointer_token = 0;
    loop->pointer_enter_serial = 0;
}
static void cww_pointer_motion(void *data, struct CwwProxy *p, uint32_t time, int32_t x, int32_t y) {
    (void)p; (void)time;
    CwwLoop *loop = data;
    const CwwWindow *w = cww_find_token(loop, loop->pointer_token);
    if (w && w->pointer_locked) return; // Don't turn locked motion into a new position.
    double pixels = w ? (double)w->scale_120 / (120.0 * 256.0) : 1.0 / 256.0;
    loop->pointer_x = (double)x * pixels;
    loop->pointer_y = (double)y * pixels;
    cww_input_enqueue(loop, (CwEvent){.window = loop->pointer_token, .kind = CW_MOTION,
                                      .x = loop->pointer_x, .y = loop->pointer_y,
                                      .modifiers = cww_modifiers(loop)});
}
static void cww_pointer_button(void *data, struct CwwProxy *p, uint32_t serial,
                               uint32_t time, uint32_t code, uint32_t state) {
    (void)p;
    CwwLoop *loop = data;
    if (state && loop->pointer_token) {
        loop->clipboard_serial = serial;
        loop->clipboard_serial_token = loop->pointer_token;
    }
    int button;
    switch (code) {
        case 0x110: button = 1; break;
        case 0x112: button = 2; break;
        case 0x111: button = 3; break;
        case 0x113: case 0x116: button = 4; break;
        case 0x114: case 0x115: button = 5; break;
        default: return;
    }
    if (state && button == 1 && cww_frame_press(loop, serial, time)) return;
    cww_input_enqueue(loop, (CwEvent){.window = loop->pointer_token, .kind = CW_BUTTON,
                                      .a = button, .b = state != 0,
                                      .x = loop->pointer_x, .y = loop->pointer_y,
                                      .modifiers = cww_modifiers(loop)});
}
static void cww_pointer_axis(void *data, struct CwwProxy *p, uint32_t time,
                             uint32_t axis, int32_t value) {
    (void)p; (void)time;
    CwwLoop *loop = data;
    double delta = (double)value / 256.0;
    if (axis > 1 || delta == 0) return;
    cww_input_enqueue(loop, (CwEvent){.window = loop->pointer_token, .kind = CW_WHEEL, .a = 1,
                                      .x = axis == 1 ? delta : 0.0, .y = axis == 0 ? delta : 0.0,
                                      .modifiers = cww_modifiers(loop)});
}
static void cww_pointer_frame(void *data, struct CwwProxy *p) { (void)data; (void)p; }
static void cww_pointer_source(void *data, struct CwwProxy *p, uint32_t source) {
    (void)data; (void)p; (void)source;
}
static void cww_pointer_stop(void *data, struct CwwProxy *p, uint32_t time, uint32_t axis) {
    (void)data; (void)p; (void)time; (void)axis;
}
static void cww_pointer_discrete(void *data, struct CwwProxy *p, uint32_t axis, int32_t steps) {
    (void)data; (void)p; (void)axis; (void)steps; // Already emitted the pixel-delta event.
}
static const struct {
    void (*enter)(void *, struct CwwProxy *, uint32_t, struct CwwProxy *, int32_t, int32_t);
    void (*leave)(void *, struct CwwProxy *, uint32_t, struct CwwProxy *);
    void (*motion)(void *, struct CwwProxy *, uint32_t, int32_t, int32_t);
    void (*button)(void *, struct CwwProxy *, uint32_t, uint32_t, uint32_t, uint32_t);
    void (*axis)(void *, struct CwwProxy *, uint32_t, uint32_t, int32_t);
    void (*frame)(void *, struct CwwProxy *);
    void (*source)(void *, struct CwwProxy *, uint32_t);
    void (*stop)(void *, struct CwwProxy *, uint32_t, uint32_t);
    void (*discrete)(void *, struct CwwProxy *, uint32_t, int32_t);
} cww_pointer_listener = {
    cww_pointer_enter, cww_pointer_leave, cww_pointer_motion, cww_pointer_button,
    cww_pointer_axis, cww_pointer_frame, cww_pointer_source, cww_pointer_stop, cww_pointer_discrete
};

static int cww_xkb_load(CwwXkb *xkb) {
    xkb->lib = dlopen("libxkbcommon.so.0", RTLD_LOCAL | RTLD_NOW);
    if (!xkb->lib) return 0;
#define CWW_XKB(member, symbol) do { \
    void *p = dlsym(xkb->lib, symbol); \
    if (!p) { dlclose(xkb->lib); memset(xkb, 0, sizeof(*xkb)); return 0; } \
    _Static_assert(sizeof(xkb->member) == sizeof(p), "xkbcommon function pointer ABI"); \
    memcpy(&xkb->member, &p, sizeof(p)); \
} while (0)
    CWW_XKB(context, "xkb_context_new");
    CWW_XKB(context_unref, "xkb_context_unref");
    CWW_XKB(keymap, "xkb_keymap_new_from_buffer");
    CWW_XKB(keymap_unref, "xkb_keymap_unref");
    CWW_XKB(state, "xkb_state_new");
    CWW_XKB(state_unref, "xkb_state_unref");
    CWW_XKB(mask, "xkb_state_update_mask");
    CWW_XKB(sym, "xkb_state_key_get_one_sym");
    CWW_XKB(utf8, "xkb_state_key_get_utf8");
    CWW_XKB(active, "xkb_state_mod_name_is_active");
    CWW_XKB(state_keymap, "xkb_state_get_keymap");
    CWW_XKB(key_repeats, "xkb_keymap_key_repeats");
    CWW_XKB(compose_table, "xkb_compose_table_new_from_locale");
    CWW_XKB(compose_table_unref, "xkb_compose_table_unref");
    CWW_XKB(compose_state, "xkb_compose_state_new");
    CWW_XKB(compose_unref, "xkb_compose_state_unref");
    CWW_XKB(compose_feed, "xkb_compose_state_feed");
    CWW_XKB(compose_status, "xkb_compose_state_get_status");
    CWW_XKB(compose_utf8, "xkb_compose_state_get_utf8");
    CWW_XKB(compose_reset, "xkb_compose_state_reset");
#undef CWW_XKB
    return 1;
}

static void cww_clear_keymap(CwwLoop *loop) {
    loop->repeat_token = 0;
    if (loop->xkb_state) loop->xkb.state_unref(loop->xkb_state);
    if (loop->compose_state) loop->xkb.compose_unref(loop->compose_state);
    loop->xkb_state = NULL;
    loop->compose_state = NULL;
}

static void cww_load_compose(CwwLoop *loop, void *context) {
    const char *locale = getenv("LC_ALL");
    if (!locale || !*locale) locale = getenv("LC_CTYPE");
    if (!locale || !*locale) locale = getenv("LANG");
    if (!locale || !*locale) locale = "C";
    void *table = loop->xkb.compose_table(context, locale, 0);
    if (table) {
        loop->compose_state = loop->xkb.compose_state(table, 0);
        loop->xkb.compose_table_unref(table);
    }
}

static void cww_keymap(void *data, struct CwwProxy *keyboard, uint32_t format, int fd, uint32_t size) {
    (void)keyboard;
    CwwLoop *loop = data;
    cww_clear_keymap(loop);
    struct stat status;
    if (format != 1 || size < 2 || size > 16u * 1024u * 1024u ||
        fstat(fd, &status) != 0 || !S_ISREG(status.st_mode) || status.st_size < (off_t)size ||
        (!loop->xkb.lib && !cww_xkb_load(&loop->xkb))) {
        close(fd);
        return;
    }
    const char *text = mmap(NULL, size, PROT_READ, MAP_PRIVATE, fd, 0);
    close(fd);
    if (text == MAP_FAILED) return;
    void *context = loop->xkb.context(0);
    if (context) {
        if (text[size - 1] == '\0') {
            void *keymap = loop->xkb.keymap(context, text, size - 1, 1, 0);
            if (keymap) {
                loop->xkb_state = loop->xkb.state(keymap);
                loop->xkb.keymap_unref(keymap);
                if (loop->xkb_state) cww_load_compose(loop, context);
            }
        }
        loop->xkb.context_unref(context);
    }
    munmap((void *)text, size);
}

static void cww_keyboard_enter(void *data, struct CwwProxy *keyboard, uint32_t serial,
                               struct CwwProxy *surface, const CwwArray *keys) {
    (void)keyboard; (void)serial; (void)keys;
    CwwLoop *loop = data;
    CwwWindow *w = cww_find_surface(loop, surface);
    loop->keyboard_token = w ? w->token : 0;
}
static void cww_keyboard_leave(void *data, struct CwwProxy *keyboard, uint32_t serial,
                               struct CwwProxy *surface) {
    (void)keyboard; (void)serial;
    CwwLoop *loop = data;
    CwwWindow *w = cww_find_surface(loop, surface);
    if (w && w->token == loop->keyboard_token) {
        cww_release_lock(w);
        loop->keyboard_token = loop->repeat_token = 0;
        if (loop->clipboard_serial_token == w->token) loop->clipboard_serial_token = 0;
        if (loop->compose_state) loop->xkb.compose_reset(loop->compose_state);
    }
}
static int cww_key_text(CwwLoop *loop, uint32_t code, uint32_t key, char *out, size_t capacity) {
    if (loop->compose_state && code) {
        loop->xkb.compose_feed(loop->compose_state, code);
        int status = loop->xkb.compose_status(loop->compose_state);
        if (status == 1) return 0; // Composing: wait for the next keysym.
        if (status == 2) {
            int length = loop->xkb.compose_utf8(loop->compose_state, out, capacity);
            loop->xkb.compose_reset(loop->compose_state);
            return length;
        }
        if (status == 3) {
            loop->xkb.compose_reset(loop->compose_state);
            return 0;
        }
    }
    return loop->xkb.utf8(loop->xkb_state, key + 8u, out, capacity);
}

static uint64_t cww_monotonic_ns(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0 || ts.tv_sec < 0 ||
        (uint64_t)ts.tv_sec > UINT64_MAX / UINT64_C(1000000000) - 1) return 0;
    return (uint64_t)ts.tv_sec * UINT64_C(1000000000) + (uint64_t)ts.tv_nsec;
}
static void cww_emit_key(CwwLoop *loop, uint32_t key, uint32_t state, int repeat) {
    uint32_t code = 0, modifiers = cww_modifiers(loop);
    if (loop->xkb_state) code = loop->xkb.sym(loop->xkb_state, key + 8u);
    cww_input_enqueue(loop, (CwEvent){.window = loop->keyboard_token, .kind = CW_KEY,
                                      .a = state != 0, .b = repeat, .scan = key, .code = code,
                                      .modifiers = modifiers});
    if (state && loop->xkb_state && !(modifiers & (2u | 4u | 8u)) &&
        !(loop->ime_enabled && loop->ime_token == loop->keyboard_token)) {
        CwEvent event = {.window = loop->keyboard_token, .kind = CW_TEXT, .modifiers = modifiers};
        int length = cww_key_text(loop, code, key, event.text, sizeof(event.text));
        if (length > 0 && (size_t)length < sizeof(event.text) &&
            (unsigned char)event.text[0] >= 0x20 && (unsigned char)event.text[0] != 0x7f) {
            event.length = (size_t)length;
            cww_input_enqueue(loop, event);
        }
    }
}

static void cww_repeat_key(CwwLoop *loop, uint64_t now) {
    if (!now || !loop->repeat_token || loop->keyboard_token != loop->repeat_token ||
        loop->repeat_rate <= 0 || now < loop->repeat_at) return;
    cww_emit_key(loop, loop->repeat_scan, 1, 1);
    uint64_t interval = UINT64_C(1000000000) / (uint32_t)loop->repeat_rate;
    // Do not catch up missed repeats after sleep/resize or a slow app frame.
    loop->repeat_at = now <= UINT64_MAX - interval ? now + interval : UINT64_MAX;
}

static void cww_keyboard_key(void *data, struct CwwProxy *keyboard, uint32_t serial,
                             uint32_t time, uint32_t key, uint32_t state) {
    (void)keyboard; (void)time;
    CwwLoop *loop = data;
    if (key > UINT32_MAX - 8u || state > 1 || !loop->keyboard_token) return;
    if (state) {
        loop->clipboard_serial = serial;
        loop->clipboard_serial_token = loop->keyboard_token;
        if (loop->repeat_rate > 0 && loop->xkb_state &&
            loop->xkb.key_repeats(loop->xkb.state_keymap(loop->xkb_state), key + 8u)) {
            uint64_t now = cww_monotonic_ns();
            uint64_t delay = (uint32_t)loop->repeat_delay * UINT64_C(1000000);
            loop->repeat_scan = key;
            loop->repeat_token = now ? loop->keyboard_token : 0;
            loop->repeat_at = now <= UINT64_MAX - delay ? now + delay : UINT64_MAX;
        }
    } else if (loop->repeat_scan == key) {
        loop->repeat_token = 0;
    }
    cww_emit_key(loop, key, state, 0);
}
static void cww_keyboard_modifiers(void *data, struct CwwProxy *keyboard, uint32_t serial,
                                   uint32_t depressed, uint32_t latched, uint32_t locked, uint32_t group) {
    (void)keyboard; (void)serial;
    CwwLoop *loop = data;
    if (loop->xkb_state) loop->xkb.mask(loop->xkb_state, depressed, latched, locked, 0, 0, group);
}
static void cww_keyboard_repeat(void *data, struct CwwProxy *keyboard, int32_t rate, int32_t delay) {
    (void)keyboard;
    CwwLoop *loop = data;
    loop->repeat_rate = rate > 0 ? (rate > 250 ? 250 : rate) : 0;
    loop->repeat_delay = delay > 0 ? delay : 0;
    if (!loop->repeat_rate) loop->repeat_token = 0;
}
static const struct {
    void (*keymap)(void *, struct CwwProxy *, uint32_t, int, uint32_t);
    void (*enter)(void *, struct CwwProxy *, uint32_t, struct CwwProxy *, const CwwArray *);
    void (*leave)(void *, struct CwwProxy *, uint32_t, struct CwwProxy *);
    void (*key)(void *, struct CwwProxy *, uint32_t, uint32_t, uint32_t, uint32_t);
    void (*modifiers)(void *, struct CwwProxy *, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
    void (*repeat)(void *, struct CwwProxy *, int32_t, int32_t);
} cww_keyboard_listener = {
    cww_keymap, cww_keyboard_enter, cww_keyboard_leave, cww_keyboard_key,
    cww_keyboard_modifiers, cww_keyboard_repeat
};

static void cww_drop_input_device(CwwLoop *loop, struct CwwProxy **slot, uint32_t release, uint64_t *token) {
    if (*slot) {
        if (loop->api.version(*slot) >= 3) cww_dispose(loop, *slot, release);
        else loop->api.destroy(*slot);
        *slot = NULL;
    }
    *token = 0;
}
#include "host_wayland_touch.h"

static void cww_seat_capabilities(void *data, struct CwwProxy *seat, uint32_t flags) {
    CwwLoop *loop = data;
    uint32_t version = loop->api.version(seat);
    if ((flags & 1u) && !loop->pointer) {
        loop->pointer = loop->api.marshal(seat, 0, loop->api.pointer, version, 0, NULL);
        if (loop->pointer &&
            loop->api.listen(loop->pointer, (void (**)(void))&cww_pointer_listener, loop) < 0)
            cww_drop_input_device(loop, &loop->pointer, 1, &loop->pointer_token);
    } else if (!(flags & 1u)) {
        if (loop->pointer_token)
            cww_input_enqueue(loop, (CwEvent){.window = loop->pointer_token, .kind = CW_LEAVE});
        cww_clear_pointer_cursor(loop);
        cww_drop_input_device(loop, &loop->pointer, 1, &loop->pointer_token);
    }
    if ((flags & 2u) && !loop->keyboard) {
        loop->keyboard = loop->api.marshal(seat, 1, loop->api.keyboard, version, 0, NULL);
        if (loop->keyboard &&
            loop->api.listen(loop->keyboard, (void (**)(void))&cww_keyboard_listener, loop) < 0)
            cww_drop_input_device(loop, &loop->keyboard, 0, &loop->keyboard_token);
    } else if (!(flags & 2u)) {
        cww_drop_input_device(loop, &loop->keyboard, 0, &loop->keyboard_token);
        cww_clear_keymap(loop);
    }
    if ((flags & 4u) && !loop->touch) {
        loop->touch = loop->api.marshal(seat, 2, loop->api.touch, version, 0, NULL);
        if (loop->touch && loop->api.listen(loop->touch, (void (**)(void))&cww_touch_listener, loop) < 0)
            cww_drop_touch_device(loop, 0);
    } else if (!(flags & 4u)) cww_drop_touch_device(loop, 1);
}
static void cww_seat_name(void *data, struct CwwProxy *seat, const char *name) {
    (void)data; (void)seat; (void)name;
}
static const struct {
    void (*capabilities)(void *, struct CwwProxy *, uint32_t);
    void (*name)(void *, struct CwwProxy *, const char *);
} cww_seat_listener = {cww_seat_capabilities, cww_seat_name};

static void cww_clear_seat(CwwLoop *loop) {
    cww_clear_data_device(loop);
    cww_drop_touch_device(loop, 1);
    cww_clear_ime(loop);
    cww_clear_pointer_cursor(loop);
    cww_drop_input_device(loop, &loop->pointer, 1, &loop->pointer_token);
    cww_drop_input_device(loop, &loop->keyboard, 0, &loop->keyboard_token);
    if (loop->seat) {
        if (loop->api.version(loop->seat) >= 5) cww_dispose(loop, loop->seat, 3);
        else loop->api.destroy(loop->seat);
    }
    loop->seat = NULL;
    loop->seat_name = 0;
    cww_clear_keymap(loop);
}
#endif
