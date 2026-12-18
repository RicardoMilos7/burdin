// Optional AppKit services. Included after the core host, before its vtable.
#ifndef CARROT_WINDOW_HOST_COCOA_SERVICES_H
#define CARROT_WINDOW_HOST_COCOA_SERVICES_H
static int cw_cocoa_clipboard_copy(const char *text, size_t length, char *out, size_t capacity, size_t *written) {
    if (!written || !out || (!text && length) || length > CW_COCOA_TEXT_LIMIT || length >= capacity || (length && memchr(text, 0, length)))
        return cw_fail("AppKit clipboard text exceeds bounds or contains NUL");
    if (length) memcpy(out, text, length);
    out[length] = 0; *written = length;
    return 1;
}
static int cw_cocoa_clipboard_get(void *opaque, void *owner, char *out, size_t capacity, size_t *written) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !out || !written || !capacity || !cw_cocoa_main()) {
        cw_fail("Invalid AppKit clipboard snapshot request"); return -1;
    }
    *written = 0;
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId type = cw_cocoa_string("public.utf8-plain-text", sizeof("public.utf8-plain-text") - 1u);
    CwCocoaId pasteboard = cw_cocoa_id(cw_cocoa_runtime.get_class("NSPasteboard"), "generalPasteboard");
    CwCocoaId value = cw_cocoa_id1(pasteboard, "stringForType:", type);
    cw_cocoa_void(type, "release");
    if (!value) { cw_cocoa_void(pool, "drain"); return 0; }
    const char *text = CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(value, cw_cocoa_sel("UTF8String"));
    size_t length = (size_t)CW_COCOA_SEND(unsigned long (*)(CwCocoaId, CwCocoaSel, unsigned long))(
        value, cw_cocoa_sel("lengthOfBytesUsingEncoding:"), 4ul);
    int result = cw_cocoa_clipboard_copy(text, length, out, capacity, written);
    cw_cocoa_void(pool, "drain");
    return result ? 1 : -1;
}
static int cw_cocoa_clipboard_set(void *opaque, void *owner, const char *text, size_t length) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !text || length > CW_COCOA_TEXT_LIMIT || memchr(text, 0, length) || !cw_cocoa_main())
        return cw_fail("Invalid AppKit clipboard write request");
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId value = cw_cocoa_string(text, length);
    if (!value) { cw_cocoa_void(pool, "drain"); return cw_fail("AppKit clipboard text is not valid UTF-8"); }
    CwCocoaId type = cw_cocoa_string("public.utf8-plain-text", sizeof("public.utf8-plain-text") - 1u);
    CwCocoaId pasteboard = cw_cocoa_id(cw_cocoa_runtime.get_class("NSPasteboard"), "generalPasteboard");
    (void)cw_cocoa_number(pasteboard, "clearContents");
    unsigned char success = CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId, CwCocoaId))(
        pasteboard, cw_cocoa_sel("setString:forType:"), value, type);
    cw_cocoa_void(type, "release"); cw_cocoa_void(value, "release"); cw_cocoa_void(pool, "drain");
    return success ? 1 : cw_fail("AppKit could not write the clipboard text format");
}
static int cw_cocoa_edit(void *opaque, void *owner, int active, double x, double y, double width, double height) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !isfinite(x) || !isfinite(y) || !isfinite(width) || !isfinite(height)
        || width < 0.0 || height < 0.0 || !cw_cocoa_main()) return cw_fail("Invalid AppKit input-method caret rectangle");
    CwCocoaRect physical = {{x, y}, {width, height}};
    host->caret = cw_cocoa_convert_rect(host->view, "convertRectFromBacking:", physical);
    host->editing = active != 0;
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId context = cw_cocoa_id(host->view, "inputContext");
    if (active) {
        CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(host->window, cw_cocoa_sel("makeFirstResponder:"), host->view);
        cw_cocoa_void(context, "activate");
        cw_cocoa_void(context, "invalidateCharacterCoordinates");
    } else {
        cw_cocoa_void(context, "discardMarkedText");
        if (host->marked) cw_cocoa_unmark(host->view, cw_cocoa_sel("unmarkText"));
        cw_cocoa_void(context, "deactivate");
    }
    cw_cocoa_void(pool, "drain");
    return 1;
}
static int cw_cocoa_metal(void *opaque, void *owner, int acquire, uint64_t *out) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !out || !cw_cocoa_main()) return cw_fail("Invalid AppKit Metal lease request");
    *out = 0;
    CwCocoaId pool = cw_cocoa_pool();
    if (!acquire) {
        if (host->metal) {
            cw_cocoa_object(host->view, "setLayer:", NULL);
            cw_cocoa_bool(host->view, "setWantsLayer:", 0);
            cw_cocoa_void(host->metal, "release"); host->metal = NULL;
            cw_cocoa_bool(host->view, "setNeedsDisplay:", 1);
        }
        cw_cocoa_void(pool, "drain");
        return 1;
    }
    if (!host->metal) {
        CwCocoaRuntime *r = &cw_cocoa_runtime;
        if (!r->quartz) r->quartz = dlopen("/System/Library/Frameworks/QuartzCore.framework/QuartzCore", RTLD_LOCAL | RTLD_NOW);
        CwCocoaId layer_class = r->quartz ? r->get_class("CAMetalLayer") : NULL;
        if (!layer_class) { cw_cocoa_void(pool, "drain"); return cw_fail("Could not load Apple's CAMetalLayer"); }
        host->metal = cw_cocoa_id(layer_class, "new");
        if (!host->metal) { cw_cocoa_void(pool, "drain"); return cw_fail("Could not allocate CAMetalLayer"); }
        cw_cocoa_bool(host->view, "setWantsLayer:", 1);
        cw_cocoa_object(host->view, "setLayer:", host->metal);
    }
    CwCocoaRect bounds = cw_cocoa_rect(host->view, "bounds");
    CwCocoaRect backing = cw_cocoa_convert_rect(host->view, "convertRectToBacking:", bounds);
    double scale = cw_cocoa_double(host->window, "backingScaleFactor");
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, double))(host->metal, cw_cocoa_sel("setContentsScale:"), scale);
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(host->metal, cw_cocoa_sel("setDrawableSize:"), backing.size);
    *out = (uint64_t)(uintptr_t)host->metal;
    cw_cocoa_void(pool, "drain");
    return 1;
}
#endif
