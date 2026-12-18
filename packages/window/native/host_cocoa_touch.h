// Direct AppKit contacts only. NSTouch trackpad normals are not window pixels.
// A bundle opts in with NSIsTouchNative; no mouse-to-touch conversion, private
// event taps, or changes to the default SDL/ordinary AppKit pointer behavior.
#ifndef CARROT_WINDOW_HOST_COCOA_TOUCH_H
#define CARROT_WINDOW_HOST_COCOA_TOUCH_H
#define CW_COCOA_CONTACTS 32u
#define CW_COCOA_TOUCH_PENDING 128u

enum { CW_TOUCH_START, CW_TOUCH_MOVE, CW_TOUCH_END, CW_TOUCH_CANCEL };
typedef struct CwCocoaContact {
    CwCocoaId identity;
    CwCocoaPoint last;
    uint32_t id;
    int published, ending;
} CwCocoaContact;
typedef struct CwCocoaTouchNote {
    CwCocoaPoint point;
    uint32_t id;
    int phase;
} CwCocoaTouchNote;
struct CwCocoaTouchState {
    CwCocoaId recognizer;
    CwCocoaContact slots[CW_COCOA_CONTACTS];
    CwCocoaTouchNote pending[CW_COCOA_TOUCH_PENDING];
    size_t count;
    CwCocoaPoint last_logical;
};
typedef struct CwCocoaSuper { CwCocoaId receiver, superclass; } CwCocoaSuper;
static CwCocoaId cw_cocoa_touch_class, cw_cocoa_touch_superclass;
static void (*cw_cocoa_super_reset)(CwCocoaSuper *, CwCocoaSel);
static void *cw_cocoa_touch_foundation;
static const void *cw_cocoa_touch_run_mode;
static int32_t (*cw_cocoa_touch_run_mode_once)(const void *, double, unsigned char);
static void cw_cocoa_touch_pump(CwCocoaLoop *loop) {
    // Direct touches need not arrive via nextEvent/sendEvent. Give AppKit's
    // ready direct-input sources one nonblocking default-mode turn.
    if ((cw_cocoa_api.capabilities & CW_CAP_TOUCH) && !loop->closing && !loop->failed
        && cw_cocoa_touch_run_mode_once && cw_cocoa_touch_run_mode)
        (void)cw_cocoa_touch_run_mode_once(cw_cocoa_touch_run_mode, 0.0, 1);
}
static uint32_t cw_cocoa_last_touch;

static int cw_cocoa_touch_stage(CwCocoaWindow *host, CwCocoaTouchState *state, CwCocoaContact *slot,
                                int phase, CwCocoaPoint point) {
    if (!host->live || phase < CW_TOUCH_START || phase > CW_TOUCH_CANCEL || slot->ending) return 0;
    if ((phase == CW_TOUCH_START) != (slot->id == 0)) return 0; // no orphan move/end, no duplicate begin
    if (!isfinite(point.x) || !isfinite(point.y) || fabs(point.x) > 1e7 || fabs(point.y) > 1e7) {
        if (phase < CW_TOUCH_END) return 0;
        point = slot->last; // terminal phase must still clean up
    }
    if (phase == CW_TOUCH_MOVE && point.x == slot->last.x && point.y == slot->last.y) return 0;
    if (state->count == CW_COCOA_TOUCH_PENDING) return cw_cocoa_error(host->loop, "AppKit direct-touch staging limit reached");
    if (phase == CW_TOUCH_START) {
        if (cw_cocoa_last_touch == UINT32_MAX) return cw_cocoa_error(host->loop, "AppKit contact IDs exhausted");
        slot->id = ++cw_cocoa_last_touch;
    }
    slot->last = point;
    slot->ending = phase >= CW_TOUCH_END;
    state->pending[state->count++] = (CwCocoaTouchNote){point, slot->id, phase};
    return 1;
}
static void cw_cocoa_touch_release(CwCocoaContact *slot) {
    if (slot->identity) cw_cocoa_void(slot->identity, "release");
    *slot = (CwCocoaContact){0};
}
static void cw_cocoa_touch_send(CwCocoaWindow *host, CwCocoaTouchNote note) {
    CwEvent event = {0}; event.kind = CW_TOUCH; event.a = note.phase; event.code = note.id;
    event.x = note.point.x; event.y = note.point.y;
    cw_cocoa_queue(host, event);
}
static int cw_cocoa_touch_publish(CwCocoaWindow *host, CwCocoaTouchState *state) {
    if (!host->live || host->loop->closing || !cw_cocoa_reserve(host->loop, state->count)) return 0;
    for (size_t i = 0; i < state->count; ++i) {
        CwCocoaTouchNote note = state->pending[i];
        cw_cocoa_touch_send(host, note);
        for (size_t j = 0; j < CW_COCOA_CONTACTS; ++j) {
            CwCocoaContact *slot = &state->slots[j];
            if (slot->id != note.id) continue;
            if (note.phase == CW_TOUCH_START) slot->published = 1;
            if (note.phase >= CW_TOUCH_END) cw_cocoa_touch_release(slot);
            break;
        }
    }
    state->count = 0;
    return 1;
}
static void cw_cocoa_touch_cancel(CwCocoaWindow *host, int notify) {
    CwCocoaTouchState *state = host->touch;
    if (!state) return;
    size_t published = 0;
    for (size_t i = 0; i < CW_COCOA_CONTACTS; ++i) if (state->slots[i].published) ++published;
    int send = notify && host->live && !host->loop->closing && cw_cocoa_reserve(host->loop, published);
    // Never end a contact whose Started event lost gesture arbitration. A
    // published contact gets exactly one Cancelled, including pending ends.
    for (size_t i = 0; i < CW_COCOA_CONTACTS; ++i) {
        CwCocoaContact *slot = &state->slots[i];
        if (send && slot->published) cw_cocoa_touch_send(host, (CwCocoaTouchNote){slot->last, slot->id, CW_TOUCH_CANCEL});
        cw_cocoa_touch_release(slot);
    }
    state->count = 0;
    state->last_logical = (CwCocoaPoint){0};
}
static int cw_cocoa_touch_active(const CwCocoaTouchState *state) {
    for (size_t i = 0; i < CW_COCOA_CONTACTS; ++i) if (state->slots[i].id && !state->slots[i].ending) return 1;
    return 0;
}
static void cw_cocoa_touch_state(CwCocoaId self, long state) {
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, long))(self, cw_cocoa_sel("setState:"), state);
}
static void cw_cocoa_touch_reset(CwCocoaId self, CwCocoaSel command) {
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (host) cw_cocoa_touch_cancel(host, 1);
    CwCocoaSuper super = {self, cw_cocoa_touch_superclass};
    cw_cocoa_super_reset(&super, command);
}
static void cw_cocoa_touch_action(CwCocoaId self, CwCocoaSel command, CwCocoaId sender) {
    (void)command; (void)sender;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (host && host->touch && host->touch->count) (void)cw_cocoa_touch_publish(host, host->touch);
}
static unsigned char cw_cocoa_touch_no_mouse(CwCocoaId self, CwCocoaSel command, CwCocoaId recognizer, CwCocoaId event) {
    (void)self; (void)command; (void)recognizer; (void)event;
    return 0;
}
static unsigned char cw_cocoa_touch_is_direct(CwCocoaId touch) {
    return cw_cocoa_responds(touch, "type") && cw_cocoa_number(touch, "type") == 0ul;
}
static unsigned char cw_cocoa_touch_direct_only(CwCocoaId self, CwCocoaSel command, CwCocoaId recognizer, CwCocoaId touch) {
    (void)command; (void)recognizer;
    return cw_cocoa_host(self) && cw_cocoa_touch_is_direct(touch);
}
static CwCocoaPoint cw_cocoa_touch_location(CwCocoaId self, CwCocoaSel command, CwCocoaId view) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host || !host->touch) return (CwCocoaPoint){0};
    CwCocoaPoint point = host->touch->last_logical;
    return view == host->view ? point : CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel, CwCocoaPoint, CwCocoaId))(
        host->view, cw_cocoa_sel("convertPoint:toView:"), point, view);
}
static void cw_cocoa_touch_cancel_recognizer(CwCocoaWindow *host) {
    if (!host->touch) return;
    CwCocoaId recognizer = host->touch->recognizer;
    long previous = (long)cw_cocoa_number(recognizer, "state");
    cw_cocoa_touch_cancel(host, 1);
    if (previous == 1 || previous == 2) cw_cocoa_touch_state(recognizer, 4l); // NSGestureRecognizerStateCancelled
}
static void cw_cocoa_touch_feed(CwCocoaId self, CwCocoaId contacts, int phase) {
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host || !host->touch) return;
    if (phase == CW_TOUCH_CANCEL) {
        long previous = (long)cw_cocoa_number(self, "state");
        cw_cocoa_touch_cancel_recognizer(host);
        if (previous == 0) cw_cocoa_touch_state(self, 5l); // NSGestureRecognizerStateFailed
        return;
    }
    CwCocoaTouchState *state = host->touch;
    CwCocoaId samples = contacts ? cw_cocoa_id(contacts, "objectEnumerator") : NULL;
    unsigned successes = 0;
    for (size_t j = 0; samples && j < CW_COCOA_CONTACTS * 2u; ++j) {
        CwCocoaId touch = cw_cocoa_id(samples, "nextObject");
        if (!touch) break;
        if (!cw_cocoa_touch_is_direct(touch) || !cw_cocoa_responds(touch, "locationInView:")) continue;
        CwCocoaId identity = cw_cocoa_id(touch, "identity");
        if (!identity) continue;
        CwCocoaContact *slot = NULL, *empty = NULL;
        for (size_t i = 0; i < CW_COCOA_CONTACTS; ++i) {
            CwCocoaContact *candidate = &state->slots[i];
            if (!candidate->id) { if (!empty) empty = candidate; continue; }
            if (candidate->identity == identity || CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(
                candidate->identity, cw_cocoa_sel("isEqual:"), identity)) { slot = candidate; break; }
        }
        if (phase == CW_TOUCH_START) {
            if (slot || !empty) continue;
            slot = empty;
            slot->identity = cw_cocoa_id(identity, "copy");
            if (!slot->identity) continue;
        } else if (!slot) continue;
        CwCocoaPoint point = CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(
            touch, cw_cocoa_sel("locationInView:"), host->view);
        CwCocoaPoint backing = CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel, CwCocoaPoint))(
            host->view, cw_cocoa_sel("convertPointToBacking:"), point);
        if (cw_cocoa_touch_stage(host, state, slot, phase, backing)) {
            if (isfinite(point.x) && isfinite(point.y)) state->last_logical = point;
            ++successes;
        } else if (phase == CW_TOUCH_START) cw_cocoa_touch_release(slot);
    }
    if (host->loop->failed) { cw_cocoa_touch_cancel_recognizer(host); return; }
    if (!successes) return;
    long previous = (long)cw_cocoa_number(self, "state");
    if (previous == 0 && phase == CW_TOUCH_START) cw_cocoa_touch_state(self, 1l);
    else if (previous == 1 || previous == 2) cw_cocoa_touch_state(self, cw_cocoa_touch_active(state) ? 2l : 3l);
}
static int cw_cocoa_touch_event_phase(CwCocoaSel command) {
    if (command == cw_cocoa_sel("touchesBeganWithEvent:") || command == cw_cocoa_sel("touchesBegan:withEvent:")) return CW_TOUCH_START;
    if (command == cw_cocoa_sel("touchesMovedWithEvent:") || command == cw_cocoa_sel("touchesMoved:withEvent:")) return CW_TOUCH_MOVE;
    if (command == cw_cocoa_sel("touchesEndedWithEvent:") || command == cw_cocoa_sel("touchesEnded:withEvent:")) return CW_TOUCH_END;
    return CW_TOUCH_CANCEL;
}
static void cw_cocoa_touch_event(CwCocoaId self, CwCocoaSel command, CwCocoaId event) {
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host || !host->touch) return;
    int phase = cw_cocoa_touch_event_phase(command);
    static const unsigned long phases[] = {1ul << 0, 1ul << 1, 1ul << 3, 1ul << 4};
    CwCocoaId touches = NULL;
    if (phase != CW_TOUCH_CANCEL) touches = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned long, CwCocoaId))(
        event, cw_cocoa_sel("touchesMatchingPhase:inView:"), phases[phase], host->view);
    cw_cocoa_touch_feed(self, touches, phase);
}
static void cw_cocoa_touch_set(CwCocoaId self, CwCocoaSel command, CwCocoaId contacts, CwCocoaId event) {
    (void)event;
    cw_cocoa_touch_feed(self, contacts, cw_cocoa_touch_event_phase(command));
}
static unsigned char cw_cocoa_touch_instances(CwCocoaId type, const char *name) {
    return type && CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaSel))(
        type, cw_cocoa_sel("instancesRespondToSelector:"), cw_cocoa_sel(name));
}
static int cw_cocoa_touch_opt_in(void) {
    CwCocoaId bundle = cw_cocoa_id(cw_cocoa_runtime.get_class("NSBundle"), "mainBundle");
    CwCocoaId key = cw_cocoa_string("NSIsTouchNative", sizeof("NSIsTouchNative") - 1u);
    if (!key) return 0;
    CwCocoaId enabled = cw_cocoa_id1(bundle, "objectForInfoDictionaryKey:", key);
    cw_cocoa_void(key, "release");
    return cw_cocoa_responds(enabled, "boolValue") && cw_cocoa_boolean(enabled, "boolValue");
}
static int cw_cocoa_touch_open(void) {
    if (!cw_cocoa_touch_opt_in()) return 0;
    if (cw_cocoa_touch_class) return 1;
    if (!cw_cocoa_touch_foundation)
        cw_cocoa_touch_foundation = dlopen("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation", RTLD_LOCAL | RTLD_NOW);
    if (!cw_cocoa_touch_foundation) return 0;
    const void *const *mode = dlsym(cw_cocoa_touch_foundation, "kCFRunLoopDefaultMode");
    void *run = dlsym(cw_cocoa_touch_foundation, "CFRunLoopRunInMode");
    if (!mode || !*mode || !run) return 0;
    _Static_assert(sizeof(cw_cocoa_touch_run_mode_once) == sizeof(run), "CoreFoundation symbol pointer ABI");
    memcpy(&cw_cocoa_touch_run_mode_once, &run, sizeof(cw_cocoa_touch_run_mode_once));
    cw_cocoa_touch_run_mode = *mode;
    CwCocoaRuntime *r = &cw_cocoa_runtime;
    CwCocoaId base = r->get_class("NSGestureRecognizer");
    CwCocoaId touch = r->get_class("NSTouch");
    if (!cw_cocoa_touch_instances(base, "setAllowedTouchTypes:") || !cw_cocoa_touch_instances(base, "setState:")
        || !cw_cocoa_touch_instances(touch, "type") || !cw_cocoa_touch_instances(touch, "locationInView:")) return 0;
    void *super = dlsym(r->objc, "objc_msgSendSuper");
    if (!super) return 0;
    _Static_assert(sizeof(cw_cocoa_super_reset) == sizeof(super), "Objective-C super symbol pointer ABI");
    memcpy(&cw_cocoa_super_reset, &super, sizeof(cw_cocoa_super_reset));
    CwCocoaId type = r->allocate_class(base, "CarrotWindowHostDirectTouchV1", 0);
    if (!type) return 0;
    CwCocoaId protocol = r->get_protocol("NSGestureRecognizerDelegate");
    if (!protocol || !r->add_protocol(type, protocol) || !r->add_ivar(type, "_carrotHost", sizeof(void *), 3, "^v")) goto failed;
#define CW_TOUCH_METHOD(name, f, encoding) if (!cw_cocoa_method(type, name, (void (*)(void))(f), encoding)) goto failed
    CW_TOUCH_METHOD("reset", cw_cocoa_touch_reset, "v@:");
    CW_TOUCH_METHOD("carrotDirectTouch:", cw_cocoa_touch_action, "v@:@");
    CW_TOUCH_METHOD("gestureRecognizer:shouldAttemptToRecognizeWithEvent:", cw_cocoa_touch_no_mouse, "c@:@@");
    CW_TOUCH_METHOD("gestureRecognizer:shouldReceiveTouch:", cw_cocoa_touch_direct_only, "c@:@@");
    CW_TOUCH_METHOD("locationInView:", cw_cocoa_touch_location, "{CGPoint=dd}@:@");
    CW_TOUCH_METHOD("touchesBeganWithEvent:", cw_cocoa_touch_event, "v@:@");
    CW_TOUCH_METHOD("touchesMovedWithEvent:", cw_cocoa_touch_event, "v@:@");
    CW_TOUCH_METHOD("touchesEndedWithEvent:", cw_cocoa_touch_event, "v@:@");
    CW_TOUCH_METHOD("touchesCancelledWithEvent:", cw_cocoa_touch_event, "v@:@");
    // Only install the set-based variants when the system's public superclass
    // actually provides them; older AppKit sends WithEvent: callbacks instead.
    if (cw_cocoa_touch_instances(base, "touchesBegan:withEvent:")) {
        CW_TOUCH_METHOD("touchesBegan:withEvent:", cw_cocoa_touch_set, "v@:@@");
        CW_TOUCH_METHOD("touchesMoved:withEvent:", cw_cocoa_touch_set, "v@:@@");
        CW_TOUCH_METHOD("touchesEnded:withEvent:", cw_cocoa_touch_set, "v@:@@");
        CW_TOUCH_METHOD("touchesCancelled:withEvent:", cw_cocoa_touch_set, "v@:@@");
    }
#undef CW_TOUCH_METHOD
    cw_cocoa_touch_superclass = base;
    r->register_class(type); cw_cocoa_touch_class = type;
    return 1;
failed:
    r->dispose_class(type);
    return 0;
}
static void cw_cocoa_touch_attach(CwCocoaWindow *host) {
    if (!(cw_cocoa_api.capabilities & CW_CAP_TOUCH)) return;
    CwCocoaTouchState *state = calloc(1, sizeof(*state));
    if (!state) return;
    CwCocoaId recognizer = cw_cocoa_id(cw_cocoa_touch_class, "new");
    if (!recognizer) { free(state); return; }
    state->recognizer = recognizer;
    host->touch = state;
    cw_cocoa_runtime.set_ivar(recognizer, "_carrotHost", host);
    cw_cocoa_object(recognizer, "setTarget:", recognizer);
    cw_cocoa_object(recognizer, "setDelegate:", recognizer);
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSel))(
        recognizer, cw_cocoa_sel("setAction:"), cw_cocoa_sel("carrotDirectTouch:"));
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, unsigned long))(
        recognizer, cw_cocoa_sel("setAllowedTouchTypes:"), 1ul); // NSTouchTypeMaskDirect
    cw_cocoa_bool(recognizer, "setDelaysPrimaryMouseButtonEvents:", 0);
    cw_cocoa_bool(recognizer, "setDelaysSecondaryMouseButtonEvents:", 0);
    cw_cocoa_bool(recognizer, "setDelaysOtherMouseButtonEvents:", 0);
    if (cw_cocoa_responds(recognizer, "setCancellableByScrollGesture:")) cw_cocoa_bool(recognizer, "setCancellableByScrollGesture:", 1);
    cw_cocoa_object(host->view, "addGestureRecognizer:", recognizer);
}
static void cw_cocoa_touch_detach(CwCocoaWindow *host) {
    CwCocoaTouchState *state = host->touch;
    if (!state) return;
    CwCocoaId recognizer = state->recognizer;
    cw_cocoa_touch_cancel(host, 0);
    host->touch = NULL;
    cw_cocoa_runtime.set_ivar(recognizer, "_carrotHost", NULL);
    cw_cocoa_object(recognizer, "setTarget:", NULL);
    cw_cocoa_object(recognizer, "setDelegate:", NULL);
    cw_cocoa_object(host->view, "removeGestureRecognizer:", recognizer);
    cw_cocoa_void(recognizer, "release");
    free(state);
}
#endif
