// GameController is optional, system-provided, and uses polling on the owner
// thread. Installed/paired controllers only: no discovery, handlers, permissions
// or third-party gamepad runtime. Extended profiles map to the common ABI.
#ifndef CARROT_WINDOW_HOST_COCOA_GAMEPAD_H
#define CARROT_WINDOW_HOST_COCOA_GAMEPAD_H
#define CW_COCOA_PADS 16u
#define CW_COCOA_PAD_BUTTONS 17u
#define CW_COCOA_PAD_AXES 6u

typedef struct CwCocoaPadSample {
    uint32_t pressed;
    double buttons[CW_COCOA_PAD_BUTTONS], axes[CW_COCOA_PAD_AXES];
} CwCocoaPadSample;
typedef struct CwCocoaPad {
    CwCocoaId controller;
    uint32_t id;
    uint64_t owner;
    CwCocoaPadSample previous;
    char name[128];
    int seen;
} CwCocoaPad;
struct CwCocoaGamepads {
    CwCocoaId controller_class;
    uint64_t focus;
    double last_poll;
    CwCocoaPad slots[CW_COCOA_PADS];
};
static void *cw_cocoa_gamecontroller_library;
static uint32_t cw_cocoa_last_gamepad;

static unsigned char cw_cocoa_responds(CwCocoaId receiver, const char *name) {
    return receiver && CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaSel))(
        receiver, cw_cocoa_sel("respondsToSelector:"), cw_cocoa_sel(name));
}
static double cw_cocoa_pad_normal(double value, int trigger) {
    return isfinite(value) ? fmin(fmax(value, trigger ? 0.0 : -1.0), 1.0) : 0.0;
}
static CwCocoaWindow *cw_cocoa_pad_owner(CwCocoaLoop *loop, uint64_t token) {
    if (!token) return NULL;
    for (CwCocoaWindow *host = loop->windows; host; host = host->next)
        if (host->live && host->token == token) return host;
    return NULL;
}
static int cw_cocoa_pad_disconnect(CwCocoaLoop *loop, CwCocoaPad *pad) {
    CwCocoaWindow *old = cw_cocoa_pad_owner(loop, pad->owner);
    if (old && !loop->closing) {
        if (!cw_cocoa_reserve(loop, 1)) return 0;
        CwEvent event = {0}; event.kind = CW_GAMEPAD; event.a = 1; event.code = pad->id;
        cw_cocoa_queue(old, event);
    }
    pad->owner = 0;
    pad->previous = (CwCocoaPadSample){0};
    return 1;
}
static int cw_cocoa_pad_sample(CwCocoaLoop *loop, CwCocoaWindow *host, CwCocoaPad *pad, const CwCocoaPadSample *sample) {
    uint64_t owner = host ? host->token : 0;
    if (pad->owner != owner && !cw_cocoa_pad_disconnect(loop, pad)) return 0;
    if (!host) return 1;
    int connect = !pad->owner;
    size_t events = (size_t)connect;
    for (uint32_t i = 0; i < CW_COCOA_PAD_BUTTONS; ++i)
        if (((sample->pressed ^ pad->previous.pressed) & (1u << i)) || sample->buttons[i] != pad->previous.buttons[i]) ++events;
    for (uint32_t i = 0; i < CW_COCOA_PAD_AXES; ++i) if (sample->axes[i] != pad->previous.axes[i]) ++events;
    if (!events) return 1;
    if (!cw_cocoa_reserve(loop, events)) return 0;
    CwEvent event = {0}; event.kind = CW_GAMEPAD; event.code = pad->id;
    if (connect) {
        event.length = strlen(pad->name);
        memcpy(event.text, pad->name, event.length);
        cw_cocoa_queue(host, event);
        event.length = 0;
    }
    event.a = 2;
    for (uint32_t i = 0; i < CW_COCOA_PAD_BUTTONS; ++i) {
        uint32_t bit = 1u << i;
        if (!((sample->pressed ^ pad->previous.pressed) & bit) && sample->buttons[i] == pad->previous.buttons[i]) continue;
        event.scan = i; event.b = !!(sample->pressed & bit); event.x = sample->buttons[i];
        cw_cocoa_queue(host, event);
    }
    event.a = 3; event.b = 0;
    for (uint32_t i = 0; i < CW_COCOA_PAD_AXES; ++i) {
        if (sample->axes[i] == pad->previous.axes[i]) continue;
        event.scan = i; event.x = sample->axes[i]; cw_cocoa_queue(host, event);
    }
    pad->owner = owner;
    pad->previous = *sample;
    return 1;
}
static double cw_cocoa_pad_value(CwCocoaId element) {
    // GameController element values are float (not CGFloat/double).
    return element ? (double)CW_COCOA_SEND(float (*)(CwCocoaId, CwCocoaSel))(element, cw_cocoa_sel("value")) : 0.0;
}
static CwCocoaPadSample cw_cocoa_pad_read(CwCocoaId profile) {
    static const char *const buttons[13] = {
        "buttonA", "buttonB", "buttonX", "buttonY", "leftShoulder", "rightShoulder",
        "leftTrigger", "rightTrigger", "buttonOptions", "buttonMenu", "buttonHome",
        "leftThumbstickButton", "rightThumbstickButton",
    };
    static const char *const dpad[4] = {"up", "down", "left", "right"};
    CwCocoaPadSample sample = {0};
    CwCocoaId directions = cw_cocoa_id(profile, "dpad");
    for (uint32_t i = 0; i < CW_COCOA_PAD_BUTTONS; ++i) {
        CwCocoaId button = i < 13u ? ((i < 8u || cw_cocoa_responds(profile, buttons[i])) ? cw_cocoa_id(profile, buttons[i]) : NULL)
            : cw_cocoa_id(directions, dpad[i - 13u]);
        if (!button) continue;
        if (cw_cocoa_boolean(button, "isPressed")) sample.pressed |= 1u << i;
        sample.buttons[i] = cw_cocoa_pad_normal(cw_cocoa_pad_value(button), 1);
    }
    static const char *const sticks[2] = {"leftThumbstick", "rightThumbstick"};
    for (size_t i = 0; i < 2; ++i) {
        CwCocoaId stick = cw_cocoa_id(profile, sticks[i]);
        sample.axes[i * 2] = cw_cocoa_pad_normal(cw_cocoa_pad_value(cw_cocoa_id(stick, "xAxis")), 0);
        sample.axes[i * 2 + 1] = cw_cocoa_pad_normal(cw_cocoa_pad_value(cw_cocoa_id(stick, "yAxis")), 0);
    }
    sample.axes[4] = sample.buttons[6]; sample.axes[5] = sample.buttons[7];
    return sample;
}
static void cw_cocoa_pad_name(CwCocoaPad *pad, CwCocoaId controller) {
    CwCocoaId vendor = cw_cocoa_responds(controller, "vendorName") ? cw_cocoa_id(controller, "vendorName") : NULL;
    const char *name = vendor ? CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(vendor, cw_cocoa_sel("UTF8String")) : NULL;
    if (!name || !*name) name = "Game Controller";
    size_t length = cw_cocoa_utf8_prefix(name, strlen(name), sizeof(pad->name) - 1u);
    memcpy(pad->name, name, length); pad->name[length] = 0;
}
static int cw_cocoa_gamepads_open(CwCocoaLoop *loop) {
    if (!cw_cocoa_gamecontroller_library)
        cw_cocoa_gamecontroller_library = dlopen("/System/Library/Frameworks/GameController.framework/GameController", RTLD_LOCAL | RTLD_NOW);
    if (!cw_cocoa_gamecontroller_library) return 0;
    CwCocoaId type = cw_cocoa_runtime.get_class("GCController");
    if (!cw_cocoa_responds(type, "controllers")
        || !CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaSel))(
            type, cw_cocoa_sel("instancesRespondToSelector:"), cw_cocoa_sel("extendedGamepad"))) return 0;
    CwCocoaGamepads *pads = calloc(1, sizeof(*pads));
    if (!pads) return 0;
    pads->controller_class = type;
    pads->last_poll = -1.0;
    loop->gamepads = pads;
    return 1;
}
static void cw_cocoa_gamepads_close(CwCocoaLoop *loop) {
    if (!loop->gamepads) return;
    for (size_t i = 0; i < CW_COCOA_PADS; ++i)
        if (loop->gamepads->slots[i].controller) cw_cocoa_void(loop->gamepads->slots[i].controller, "release");
    free(loop->gamepads); loop->gamepads = NULL;
}
static void cw_cocoa_gamepads_poll(CwCocoaLoop *loop) {
    CwCocoaGamepads *pads = loop->gamepads;
    if (!pads || loop->failed || loop->closing) return;
    CwCocoaId key = cw_cocoa_boolean(loop->app, "isActive") ? cw_cocoa_id(loop->app, "keyWindow") : NULL;
    CwCocoaWindow *host = loop->windows;
    while (host && (!host->live || host->window != key)) host = host->next;
    uint64_t focus = host ? host->token : 0;
    CwCocoaId process = cw_cocoa_id(cw_cocoa_runtime.get_class("NSProcessInfo"), "processInfo");
    double now = cw_cocoa_double(process, "systemUptime");
    if (focus == pads->focus && now >= pads->last_poll && now - pads->last_poll < 0.004) return;
    pads->last_poll = now;
    pads->focus = focus;
    CwCocoaId controllers = cw_cocoa_id(pads->controller_class, "controllers");
    unsigned long count = cw_cocoa_number(controllers, "count");
    if (count > 64ul) count = 64ul;
    for (size_t i = 0; i < CW_COCOA_PADS; ++i) pads->slots[i].seen = 0;
    for (unsigned long i = 0; i < count; ++i) {
        CwCocoaId controller = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned long))(
            controllers, cw_cocoa_sel("objectAtIndex:"), i);
        if (!cw_cocoa_responds(controller, "extendedGamepad")) continue;
        if (cw_cocoa_responds(controller, "isSnapshot") && cw_cocoa_boolean(controller, "isSnapshot")) continue;
        CwCocoaId profile = cw_cocoa_id(controller, "extendedGamepad");
        if (!profile) continue;
        CwCocoaPad *pad = NULL, *empty = NULL;
        for (size_t j = 0; j < CW_COCOA_PADS; ++j) {
            if (pads->slots[j].controller == controller) { pad = &pads->slots[j]; break; }
            if (!empty && !pads->slots[j].controller) empty = &pads->slots[j];
        }
        if (!pad) {
            if (!empty || cw_cocoa_last_gamepad == UINT32_MAX) continue;
            pad = empty;
            pad->controller = cw_cocoa_id(controller, "retain");
            pad->id = ++cw_cocoa_last_gamepad;
            cw_cocoa_pad_name(pad, controller);
        }
        pad->seen = 1;
        CwCocoaPadSample sample = host ? cw_cocoa_pad_read(profile) : (CwCocoaPadSample){0};
        if (!cw_cocoa_pad_sample(loop, host, pad, &sample)) return;
    }
    for (size_t i = 0; i < CW_COCOA_PADS; ++i) {
        CwCocoaPad *pad = &pads->slots[i];
        if (!pad->controller || pad->seen) continue;
        if (!cw_cocoa_pad_disconnect(loop, pad)) return;
        cw_cocoa_void(pad->controller, "release");
        *pad = (CwCocoaPad){0};
    }
}
#endif
