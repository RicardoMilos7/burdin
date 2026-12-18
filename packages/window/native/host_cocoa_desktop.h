// AppKit tray icon, image clipboard, message box, hit regions and theme changes.
// Included after the core host, before its vtable.
#ifndef CARROT_WINDOW_HOST_COCOA_DESKTOP_H
#define CARROT_WINDOW_HOST_COCOA_DESKTOP_H

enum { CW_COCOA_TRAY_POINTS = 18 }; // the menu bar's icon size; drawn at twice that for Retina

// New frame for a pointer that moved (dx, dy) screen points since the press.
// Screen coordinates grow upward. The edge opposite the grabbed one stays put.
static CwCocoaRect cw_cocoa_resized_frame(CwCocoaRect frame, int role, double dx, double dy,
                                          CwCocoaSize minimum, CwCocoaSize maximum) {
    int west = role == CW_HIT_RESIZE_W || role == CW_HIT_RESIZE_NW || role == CW_HIT_RESIZE_SW;
    int east = role == CW_HIT_RESIZE_E || role == CW_HIT_RESIZE_NE || role == CW_HIT_RESIZE_SE;
    int north = role == CW_HIT_RESIZE_N || role == CW_HIT_RESIZE_NW || role == CW_HIT_RESIZE_NE;
    int south = role == CW_HIT_RESIZE_S || role == CW_HIT_RESIZE_SW || role == CW_HIT_RESIZE_SE;
    CwCocoaRect out = frame;
    if (west || east) out.size.width = fmin(fmax(frame.size.width + (east ? dx : -dx), minimum.width), maximum.width);
    if (north || south) out.size.height = fmin(fmax(frame.size.height + (north ? dy : -dy), minimum.height), maximum.height);
    if (west) out.origin.x = frame.origin.x + frame.size.width - out.size.width;
    if (south) out.origin.y = frame.origin.y + frame.size.height - out.size.height;
    return out;
}
static CwCocoaPoint cw_cocoa_pointer(void) {
    return CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel))(
        cw_cocoa_runtime.get_class("NSEvent"), cw_cocoa_sel("mouseLocation"));
}
// System Settings decides what a double click on a title bar does.
static void cw_cocoa_title_action(CwCocoaWindow *host) {
    CwCocoaId key = cw_cocoa_string("AppleActionOnDoubleClick", sizeof("AppleActionOnDoubleClick") - 1u);
    CwCocoaId value = cw_cocoa_id1(cw_cocoa_id(cw_cocoa_runtime.get_class("NSUserDefaults"), "standardUserDefaults"), "stringForKey:", key);
    cw_cocoa_void(key, "release");
    const char *action = value ? CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(value, cw_cocoa_sel("UTF8String")) : NULL;
    unsigned long style = cw_cocoa_number(host->window, "styleMask");
    if (action && !strcmp(action, "None")) return;
    if (action && !strcmp(action, "Minimize")) {
        if (cw_cocoa_boolean(host->window, "isMiniaturizable")) cw_cocoa_object(host->window, "miniaturize:", NULL);
    } else if (style & 8ul) cw_cocoa_object(host->window, "zoom:", NULL);
}
// Whether a hit region took this left-button event. A taken press belongs to the
// window manager, so the application sees neither it nor its release.
static int cw_cocoa_hit_mouse(CwCocoaWindow *host, CwCocoaSel command, CwCocoaId input) {
    if (command == cw_cocoa_sel("mouseUp:")) {
        int taken = host->hit_role != CW_HIT_CLIENT;
        host->hit_role = CW_HIT_CLIENT;
        return taken;
    }
    if (command == cw_cocoa_sel("mouseDragged:")) {
        if (host->hit_role < CW_HIT_RESIZE_NW) return host->hit_role == CW_HIT_MOVE;
        CwCocoaPoint at = cw_cocoa_pointer();
        CwCocoaRect content = cw_cocoa_convert_rect(host->window, "contentRectForFrameRect:", host->hit_frame);
        double left = host->hit_frame.size.width - content.size.width, top = host->hit_frame.size.height - content.size.height;
        CwCocoaRect frame = cw_cocoa_resized_frame(host->hit_frame, host->hit_role,
            at.x - host->hit_start.x, at.y - host->hit_start.y,
            (CwCocoaSize){host->minimum.width + left, host->minimum.height + top},
            (CwCocoaSize){host->maximum.width + left, host->maximum.height + top});
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaRect, unsigned char))(
            host->window, cw_cocoa_sel("setFrame:display:"), frame, 1);
        return 1;
    }
    if (command != cw_cocoa_sel("mouseDown:")) return 0;
    host->hit_role = CW_HIT_CLIENT; // AppKit may keep the release that ended a window drag
    if (!host->hits.count || (cw_cocoa_number(host->window, "styleMask") & (1ul << 14))) return 0;
    CwCocoaPoint point = CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel))(input, cw_cocoa_sel("locationInWindow"));
    point = CW_COCOA_SEND(CwCocoaPoint (*)(CwCocoaId, CwCocoaSel, CwCocoaPoint, CwCocoaId))(
        host->view, cw_cocoa_sel("convertPoint:fromView:"), point, NULL);
    int role = cw_hits_role(&host->hits, point.x, point.y);
    if (role == CW_HIT_CLIENT) return 0;
    host->hit_role = role;
    if (role == CW_HIT_MOVE) {
        if (cw_cocoa_number(input, "clickCount") == 2ul) cw_cocoa_title_action(host);
        else cw_cocoa_object(host->window, "performWindowDragWithEvent:", input);
    } else if (cw_cocoa_number(host->window, "styleMask") & 8ul) {
        host->hit_start = cw_cocoa_pointer();
        host->hit_frame = cw_cocoa_rect(host->window, "frame");
    } else host->hit_role = CW_HIT_MOVE; // a window that cannot resize only swallows the press
    return 1;
}
static int cw_cocoa_set_hit_regions(void *opaque, void *owner, const int32_t *regions, size_t count) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !cw_cocoa_main()) return cw_fail("Invalid AppKit hit-region request");
    cw_hits_set(&host->hits, regions, count);
    return 1;
}

// Compared once per pump: the effective appearance follows the system setting
// through the run loop that nextEventMatchingMask drives.
static void cw_cocoa_theme_set(CwCocoaLoop *loop, int dark) {
    if (dark < 0) return;
    for (CwCocoaWindow *host = loop->windows; host; host = host->next) {
        if (host->dark == dark) continue;
        int known = host->dark >= 0;
        host->dark = dark;
        if (known) cw_cocoa_queue(host, (CwEvent){.kind = CW_THEME, .a = dark});
    }
}
static int cw_cocoa_drag_next(CwCocoaLoop *loop, CwEvent *out) {
    for (CwCocoaWindow *host = loop->windows; host; host = host->next)
        if (cw_drag_next(&host->drag, host->token, out)) return 1;
    return 0;
}

static CwCocoaId cw_cocoa_tray_image(const CwTray *model) {
    long side = CW_COCOA_TRAY_POINTS * 2l;
    CwCocoaId bitmap = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned char **, long, long, long, long, unsigned char, unsigned char, CwCocoaId, unsigned long, long, long))(
        cw_cocoa_id(cw_cocoa_runtime.get_class("NSBitmapImageRep"), "alloc"),
        cw_cocoa_sel("initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bitmapFormat:bytesPerRow:bitsPerPixel:"),
        NULL, side, side, 8l, 4l, 1, 0, cw_cocoa_runtime.rgb, 2ul, side * 4l, 32l);
    uint8_t *pixels = bitmap ? CW_COCOA_SEND(uint8_t *(*)(CwCocoaId, CwCocoaSel))(bitmap, cw_cocoa_sel("bitmapData")) : NULL;
    CwCocoaSize points = {CW_COCOA_TRAY_POINTS, CW_COCOA_TRAY_POINTS};
    CwCocoaId image = pixels ? CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(
        cw_cocoa_id(cw_cocoa_runtime.get_class("NSImage"), "alloc"), cw_cocoa_sel("initWithSize:"), points) : NULL;
    if (image) {
        cw_tray_square(model, (int)side, pixels);
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(bitmap, cw_cocoa_sel("setSize:"), points);
        cw_cocoa_object(image, "addRepresentation:", bitmap);
    }
    if (bitmap) cw_cocoa_void(bitmap, "release");
    return image;
}
// Built before the next event is dispatched, so adding many items costs one menu.
static void cw_cocoa_tray_menu(CwCocoaWindow *host) {
    if (!host->tray || !host->tray_dirty) return;
    host->tray_dirty = 0;
    const CwTray *model = host->tray_model;
    if (!model->count) { cw_cocoa_object(host->tray, "setMenu:", NULL); return; }
    CwCocoaId menu = cw_cocoa_id(cw_cocoa_runtime.get_class("NSMenu"), "new");
    cw_cocoa_bool(menu, "setAutoenablesItems:", 0);
    CwCocoaId none = cw_cocoa_string("", 0);
    for (size_t i = 0; i < model->count; ++i) {
        const CwTrayItem *item = &model->items[i];
        CwCocoaId label = cw_cocoa_string(item->label, strlen(item->label));
        CwCocoaId entry = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, CwCocoaId, CwCocoaSel, CwCocoaId))(
            cw_cocoa_id(cw_cocoa_runtime.get_class("NSMenuItem"), "alloc"), cw_cocoa_sel("initWithTitle:action:keyEquivalent:"),
            label, cw_cocoa_sel("carrotTrayChosen:"), none);
        cw_cocoa_object(entry, "setTarget:", host->delegate);
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, long))(entry, cw_cocoa_sel("setTag:"), (long)item->serial);
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, long))(entry, cw_cocoa_sel("setState:"), item->checked > 0 ? 1l : 0l);
        cw_cocoa_bool(entry, "setEnabled:", item->enabled);
        cw_cocoa_object(menu, "addItem:", entry);
        cw_cocoa_void(entry, "release");
        cw_cocoa_void(label, "release");
    }
    cw_cocoa_object(host->tray, "setMenu:", menu);
    cw_cocoa_void(none, "release");
    cw_cocoa_void(menu, "release");
}
static void cw_cocoa_tray_choose(CwCocoaWindow *host, uint32_t serial) {
    const CwTray *model = host->tray_model;
    if (model) for (size_t i = 0; i < model->count; ++i) if (model->items[i].serial == serial && model->items[i].enabled) {
        cw_cocoa_queue(host, (CwEvent){.kind = CW_TRAY_COMMAND, .code = model->items[i].command});
        return;
    }
}
static void cw_cocoa_tray_chosen(CwCocoaId self, CwCocoaSel command, CwCocoaId sender) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (host) cw_cocoa_tray_choose(host, (uint32_t)cw_cocoa_number(sender, "tag"));
}
static void cw_cocoa_tray_retire(CwCocoaWindow *host) {
    CwCocoaId item = host->tray;
    host->tray = NULL; host->tray_model = NULL;
    if (!item) return;
    cw_cocoa_object(item, "setMenu:", NULL);
    cw_cocoa_object(cw_cocoa_id(cw_cocoa_runtime.get_class("NSStatusBar"), "systemStatusBar"), "removeStatusItem:", item);
    cw_cocoa_void(item, "release");
}
static int cw_cocoa_tray(void *opaque, void *owner, const CwTray *model, int change) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || (!model && change != CW_TRAY_HIDE) || !cw_cocoa_main())
        return cw_fail("Invalid AppKit tray request");
    CwCocoaId pool = cw_cocoa_pool();
    int result = 1;
    if (change == CW_TRAY_HIDE || change == CW_TRAY_SHOW) cw_cocoa_tray_retire(host);
    if (change == CW_TRAY_SHOW) {
        CwCocoaId item = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, double))(
            cw_cocoa_id(cw_cocoa_runtime.get_class("NSStatusBar"), "systemStatusBar"), cw_cocoa_sel("statusItemWithLength:"), -2.0);
        if (item) {
            host->tray = cw_cocoa_id(item, "retain");
            host->tray_model = model;
        }
    }
    if (change == CW_TRAY_SHOW || change == CW_TRAY_MENU) host->tray_dirty = 1;
    if (change != CW_TRAY_HIDE && !host->tray) result = cw_fail("AppKit did not create a status item");
    CwCocoaId button = host->tray ? cw_cocoa_id(host->tray, "button") : NULL;
    if (result && (change == CW_TRAY_SHOW || change == CW_TRAY_ICON)) {
        CwCocoaId image = cw_cocoa_tray_image(model);
        if (image) {
            cw_cocoa_object(button, "setImage:", image);
            cw_cocoa_void(image, "release");
        } else result = cw_fail("Could not create the AppKit tray image");
    }
    if (result && (change == CW_TRAY_SHOW || change == CW_TRAY_TOOLTIP)) {
        CwCocoaId tip = model->tooltip[0] ? cw_cocoa_string(model->tooltip, strlen(model->tooltip)) : NULL;
        cw_cocoa_object(button, "setToolTip:", tip);
        if (tip) cw_cocoa_void(tip, "release");
    }
    if (!result && change == CW_TRAY_SHOW) cw_cocoa_tray_retire(host);
    cw_cocoa_void(pool, "drain");
    return result;
}

static CwCocoaId cw_cocoa_pasteboard_data(CwCocoaId pasteboard, const char *name) {
    CwCocoaId type = cw_cocoa_string(name, strlen(name));
    CwCocoaId data = cw_cocoa_id1(pasteboard, "dataForType:", type);
    cw_cocoa_void(type, "release");
    return data;
}
static int cw_cocoa_image_get(void *opaque, void *owner, CwImage *out) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !out || !cw_cocoa_main()) {
        cw_fail("Invalid AppKit image clipboard request"); return -1;
    }
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId pasteboard = cw_cocoa_id(cw_cocoa_runtime.get_class("NSPasteboard"), "generalPasteboard");
    CwCocoaId data = cw_cocoa_pasteboard_data(pasteboard, "public.png");
    int result = 1;
    if (!data) {
        // Screenshots and older applications publish only TIFF.
        CwCocoaId tiff = cw_cocoa_pasteboard_data(pasteboard, "public.tiff");
        result = 0;
        if (tiff) {
            result = -1;
            CwCocoaId bitmap = cw_cocoa_number(tiff, "length") > CW_IMAGE_PIXEL_BYTES ? NULL :
                cw_cocoa_id1(cw_cocoa_runtime.get_class("NSBitmapImageRep"), "imageRepWithData:", tiff);
            long width = bitmap ? (long)cw_cocoa_number(bitmap, "pixelsWide") : 0, height = bitmap ? (long)cw_cocoa_number(bitmap, "pixelsHigh") : 0;
            if (width > 0 && height > 0 && (size_t)width <= CW_IMAGE_PIXEL_BYTES / 4u / (size_t)height)
                data = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned long, CwCocoaId))(
                    bitmap, cw_cocoa_sel("representationUsingType:properties:"), 4ul,
                    cw_cocoa_id(cw_cocoa_runtime.get_class("NSDictionary"), "dictionary"));
            if (!data) cw_fail("The AppKit clipboard image is damaged or too large");
        }
    }
    if (data) result = cw_png_image(
        CW_COCOA_SEND(const uint8_t *(*)(CwCocoaId, CwCocoaSel))(data, cw_cocoa_sel("bytes")),
        (size_t)cw_cocoa_number(data, "length"), out);
    cw_cocoa_void(pool, "drain");
    return result;
}
static int cw_cocoa_image_set(void *opaque, void *owner, int width, int height, const uint8_t *rgba, size_t rgba_length,
                              const uint8_t *png, size_t png_length) {
    (void)width; (void)height; (void)rgba; (void)rgba_length;
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !cw_cocoa_main()) return cw_fail("Invalid AppKit image clipboard request");
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId data = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, const void *, unsigned long))(
        cw_cocoa_runtime.get_class("NSData"), cw_cocoa_sel("dataWithBytes:length:"), png, (unsigned long)png_length);
    unsigned char success = 0;
    if (data) {
        CwCocoaId type = cw_cocoa_string("public.png", sizeof("public.png") - 1u);
        CwCocoaId pasteboard = cw_cocoa_id(cw_cocoa_runtime.get_class("NSPasteboard"), "generalPasteboard");
        (void)cw_cocoa_number(pasteboard, "clearContents");
        success = CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId, CwCocoaId))(
            pasteboard, cw_cocoa_sel("setData:forType:"), data, type);
        cw_cocoa_void(type, "release");
    }
    cw_cocoa_void(pool, "drain");
    return success ? 1 : cw_fail("AppKit could not write the clipboard image");
}

typedef struct CwCocoaAlertBlock {
    void *isa;
    int flags, reserved;
    void (*invoke)(struct CwCocoaAlertBlock *, long);
    const CwCocoaBlockDescriptor *descriptor;
} CwCocoaAlertBlock;
static void cw_cocoa_alert_done(CwCocoaAlertBlock *block, long response) {
    (void)block;
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, long))(cw_cocoa_active->app, cw_cocoa_sel("stopModalWithCode:"), response);
}
// A sheet on a shown window, otherwise a free-standing alert. The modal session
// keeps other windows painting; their input waits in the queue, so no window
// can be destroyed until the alert is gone.
static int cw_cocoa_message(void *opaque, void *owner, int style, const char *title, const char *text) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !title || !text || !cw_cocoa_main())
        return cw_fail("Invalid AppKit message request");
    int sheet = cw_cocoa_blocks() && cw_cocoa_boolean(host->window, "isVisible") &&
        !cw_cocoa_boolean(host->window, "isMiniaturized") && !cw_cocoa_id(host->window, "attachedSheet");
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId alert = cw_cocoa_id(cw_cocoa_runtime.get_class("NSAlert"), "new");
    CwCocoaId heading = cw_cocoa_string(title, strlen(title)), body = cw_cocoa_string(text, strlen(text));
    int result = alert && heading && body;
    if (result) {
        cw_cocoa_object(alert, "setMessageText:", heading);
        cw_cocoa_object(alert, "setInformativeText:", body);
        // NSAlertStyle: warning 0, informational 1, critical 2.
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, unsigned long))(alert, cw_cocoa_sel("setAlertStyle:"),
            style == CW_MESSAGE_ERROR ? 2ul : style == CW_MESSAGE_WARNING ? 0ul : 1ul);
        if (sheet) {
            static const CwCocoaBlockDescriptor descriptor = {0, sizeof(CwCocoaAlertBlock), NULL, NULL, "v16@?0q8"};
            CwCocoaAlertBlock stack = {cw_cocoa_runtime.stack_block, 1 << 30, 0, cw_cocoa_alert_done, &descriptor};
            CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaId, void *))(
                alert, cw_cocoa_sel("beginSheetModalForWindow:completionHandler:"), host->window, &stack); // AppKit copies it
            (void)CW_COCOA_SEND(long (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(
                host->loop->app, cw_cocoa_sel("runModalForWindow:"), cw_cocoa_id(alert, "window"));
        } else (void)CW_COCOA_SEND(long (*)(CwCocoaId, CwCocoaSel))(alert, cw_cocoa_sel("runModal"));
    } else cw_fail("Could not create the AppKit alert");
    if (heading) cw_cocoa_void(heading, "release");
    if (body) cw_cocoa_void(body, "release");
    if (alert) cw_cocoa_void(alert, "release");
    cw_cocoa_void(pool, "drain");
    return result;
}
#endif
