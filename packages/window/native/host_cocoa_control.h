// Cursor and window-management services; no private AppKit selectors or global
// mouse disassociation/warping is used to fake unsupported pointer grabs.
#ifndef CARROT_WINDOW_HOST_COCOA_CONTROL_H
#define CARROT_WINDOW_HOST_COCOA_CONTROL_H
static const char *cw_cocoa_cursor_selector(int icon) {
    static const char *const selectors[22] = {
        "arrowCursor", "pointingHandCursor", "IBeamCursor", "crosshairCursor",
        "closedHandCursor", "operationNotAllowedCursor", NULL, NULL,
        "openHandCursor", "closedHandCursor", "resizeUpCursor", "resizeDownCursor",
        "resizeRightCursor", "resizeLeftCursor", NULL, NULL, NULL, NULL,
        "resizeUpDownCursor", "resizeLeftRightCursor", "zoomInCursor", "zoomOutCursor",
    };
    return icon >= 0 && icon < 22 ? selectors[icon] : NULL;
}
static int cw_cocoa_cursor_should_hide(int inside, int key, int active, int visible) {
    return inside && key && active && !visible;
}
static void cw_cocoa_cursor_sync(CwCocoaWindow *host, int inside) {
    CwCocoaLoop *loop = host->loop;
    host->pointer_inside = inside != 0;
    int active = inside && host->live && cw_cocoa_boolean(host->window, "isKeyWindow")
        && cw_cocoa_boolean(loop->app, "isActive");
    if (!active && loop->cursor_owner != host->token) return;
    int hidden = cw_cocoa_cursor_should_hide(inside, active, active, host->cursor_visible);
    if (hidden != loop->cursor_hidden) {
        cw_cocoa_void(cw_cocoa_runtime.get_class("NSCursor"), hidden ? "hide" : "unhide");
        loop->cursor_hidden = hidden;
    }
    loop->cursor_owner = active ? host->token : 0;
    if (active) cw_cocoa_void(host->cursor ? host->cursor : cw_cocoa_id(cw_cocoa_runtime.get_class("NSCursor"), "arrowCursor"), "set");
}
static void cw_cocoa_cursor_rects(CwCocoaId self, CwCocoaSel command) {
    (void)command;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return;
    CwCocoaId cursor = host->cursor ? host->cursor : cw_cocoa_id(cw_cocoa_runtime.get_class("NSCursor"), "arrowCursor");
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaRect, CwCocoaId))(
        self, cw_cocoa_sel("addCursorRect:cursor:"), cw_cocoa_rect(self, "bounds"), cursor);
}
static int cw_cocoa_cursor(void *opaque, void *owner, int icon, int visible, int grab) {
    CwCocoaWindow *host = owner;
    const char *selector = cw_cocoa_cursor_selector(icon);
    if (!host || !host->live || host->loop != opaque || !cw_cocoa_main()) return cw_fail("Invalid AppKit cursor request");
    if (grab != 0) return cw_fail("AppKit confined/locked pointer grabs are not implemented; no global mouse lock was applied");
    if (!selector) return cw_fail("This cursor icon has no implemented public AppKit representation");
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId type = cw_cocoa_runtime.get_class("NSCursor");
    if (!CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaSel))(
        type, cw_cocoa_sel("respondsToSelector:"), cw_cocoa_sel(selector))) {
        cw_cocoa_void(pool, "drain"); return cw_fail("This cursor is not available on the current macOS version");
    }
    CwCocoaId cursor = cw_cocoa_id(type, selector);
    if (!cursor) { cw_cocoa_void(pool, "drain"); return cw_fail("AppKit could not create the requested cursor"); }
    cw_cocoa_void(cursor, "retain");
    if (host->cursor) cw_cocoa_void(host->cursor, "release");
    host->cursor = cursor; host->cursor_visible = visible != 0;
    cw_cocoa_object(host->window, "invalidateCursorRectsForView:", host->view);
    cw_cocoa_cursor_sync(host, host->pointer_inside);
    cw_cocoa_void(pool, "drain");
    return 1;
}
static int cw_cocoa_fullscreen_needed(int desired, int current, int transitioning) {
    return !transitioning && !!desired != !!current;
}
static void cw_cocoa_fullscreen_apply(CwCocoaWindow *host) {
    int current = (cw_cocoa_number(host->window, "styleMask") & (1ul << 14)) != 0;
    if (!cw_cocoa_boolean(host->window, "isVisible") || cw_cocoa_boolean(host->window, "isMiniaturized")) return;
    if (cw_cocoa_fullscreen_needed(host->fullscreen_desired, current, host->fullscreen_transition)) {
        host->fullscreen_transition = 1;
        cw_cocoa_object(host->window, "toggleFullScreen:", NULL);
    }
}
static void cw_cocoa_request_fullscreen(CwCocoaWindow *host, int requested) {
    unsigned long behavior = cw_cocoa_number(host->window, "collectionBehavior");
    CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, unsigned long))(
        host->window, cw_cocoa_sel("setCollectionBehavior:"), behavior | (1ul << 7));
    host->fullscreen_desired = requested;
    cw_cocoa_fullscreen_apply(host);
}
static void cw_cocoa_start_initial_fullscreen(CwCocoaWindow *host) {
    if (!host->initial_fullscreen) { cw_cocoa_fullscreen_apply(host); return; }
    // AppKit runs the transition asynchronously and needs an ordered-in
    // window. Hidden initial windows must not start a Space until shown.
    host->initial_fullscreen = 0;
    cw_cocoa_request_fullscreen(host, 1);
}
static void cw_cocoa_fullscreen(CwCocoaId self, CwCocoaSel command, CwCocoaId notification) {
    (void)notification;
    CwCocoaWindow *host = cw_cocoa_host(self);
    if (!host) return;
    if (command == cw_cocoa_sel("windowWillEnterFullScreen:") || command == cw_cocoa_sel("windowWillExitFullScreen:")) {
        if (!host->fullscreen_transition) host->fullscreen_desired = command == cw_cocoa_sel("windowWillEnterFullScreen:");
        host->fullscreen_transition = 1;
    } else if (command == cw_cocoa_sel("windowDidFailToEnterFullScreen:") || command == cw_cocoa_sel("windowDidFailToExitFullScreen:")) {
        host->fullscreen_transition = 0;
        host->fullscreen_desired = (cw_cocoa_number(host->window, "styleMask") & (1ul << 14)) != 0;
        cw_cocoa_error(host->loop, "AppKit could not complete its fullscreen transition");
    } else {
        host->fullscreen_transition = 0;
        cw_cocoa_fullscreen_apply(host); // Honour the latest request made during animation.
        CwEvent event = {0}; event.kind = CW_REDRAW; cw_cocoa_queue(host, event);
    }
}
static uint64_t cw_cocoa_parent_token(int low, int high) {
    return (uint64_t)(uint32_t)low | ((uint64_t)(uint32_t)high << 32);
}
static int cw_cocoa_manage(void *opaque, void *owner, int action, int a, int b) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !cw_cocoa_main()) return cw_fail("Invalid AppKit window-management request");
    if (action < 1 || action > CW_MANAGE_DECORATIONS) return cw_fail("Unknown AppKit window-management action");
    if (action == CW_MANAGE_MINIMIZE && (a || b)) return cw_fail("Invalid AppKit minimize request");
    if (action == 2 && a != 0 && a != 1) return cw_fail("AppKit exclusive display-mode fullscreen is not implemented");
    if ((action == 3 || action == 4 || action == CW_MANAGE_DECORATIONS) && a != 0 && a != 1)
        return cw_fail("Invalid AppKit window-management Boolean");
    if (action == CW_MANAGE_RESTORE && (a || b)) return cw_fail("Invalid AppKit restore request");
    if ((action == CW_MANAGE_MIN_SIZE || action == CW_MANAGE_MAX_SIZE) && (a < 0 || b < 0))
        return cw_fail("Invalid AppKit window size limits");
    CwCocoaId pool = cw_cocoa_pool();
    int result = 1;
    if (action == 1) {
        CwCocoaPoint point = {(double)a, cw_cocoa_screen_top() - (double)b};
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaPoint))(host->window, cw_cocoa_sel("setFrameTopLeftPoint:"), point);
    } else if (action == 2) {
        unsigned long style = cw_cocoa_number(host->window, "styleMask");
        if (a && !(style & 1ul)) result = cw_fail("AppKit system fullscreen requires a titled window");
        else {
            host->initial_fullscreen = 0;
            cw_cocoa_request_fullscreen(host, a);
        }
    } else if (action == 3) {
        if (host->initial_fullscreen || host->fullscreen_transition || (cw_cocoa_number(host->window, "styleMask") & (1ul << 14)))
            result = cw_fail("Leave AppKit fullscreen before changing maximization");
        else if (a && !(cw_cocoa_number(host->window, "styleMask") & 8ul))
            result = cw_fail("This AppKit window is not resizable");
        else if (cw_cocoa_boolean(host->window, "isZoomed") != a) cw_cocoa_object(host->window, "zoom:", NULL);
    } else if (action == 4) {
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, long))(host->window, cw_cocoa_sel("setLevel:"), a ? 3l : 0l);
    } else if (action == 5) {
        cw_cocoa_object(host->window, "makeKeyAndOrderFront:", NULL);
        cw_cocoa_bool(host->loop->app, "activateIgnoringOtherApps:", 1);
        cw_cocoa_start_initial_fullscreen(host);
    } else if (action == CW_MANAGE_MINIMIZE) {
        if (!cw_cocoa_boolean(host->window, "isMiniaturized")) {
            if (host->initial_fullscreen || host->fullscreen_transition ||
                (cw_cocoa_number(host->window, "styleMask") & (1ul << 14)) ||
                !cw_cocoa_boolean(host->window, "isVisible") ||
                !cw_cocoa_boolean(host->window, "isMiniaturizable") ||
                cw_cocoa_id(host->window, "sheetParent") || cw_cocoa_id(host->window, "attachedSheet")) {
                result = cw_fail("Minimize requires a shown miniaturizable AppKit window without a sheet or fullscreen");
            } else cw_cocoa_object(host->window, "miniaturize:", NULL);
        }
    } else if (action == 6) {
        uint64_t token = cw_cocoa_parent_token(a, b);
        CwCocoaWindow *parent = host->loop->windows;
        while (parent && (parent->token != token || !parent->live)) parent = parent->next;
        CwCocoaId old = cw_cocoa_id(host->window, "sheetParent");
        if (token && (!parent || parent == host)) result = cw_fail("AppKit modal parent must be another live window in this loop");
        else if (old && token && old != parent->window)
            result = cw_fail("Detach the existing AppKit modal sheet before changing its parent");
        else if (!token && old) {
            cw_cocoa_object(old, "endSheet:", host->window);
            cw_cocoa_object(host->window, "orderOut:", NULL); // Detaching a sheet hides it; caller may show it again.
        } else if (token && !old) {
            cw_cocoa_object(host->window, "orderOut:", NULL);
            CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaId, void *))(
                parent->window, cw_cocoa_sel("beginSheet:completionHandler:"), host->window, NULL);
        }
    } else if (action == CW_MANAGE_MIN_SIZE) {
        host->minimum = (CwCocoaSize){(double)(a > 0 ? a : 1), (double)(b > 0 ? b : 1)};
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(
            host->window, cw_cocoa_sel("setContentMinSize:"), host->minimum);
    } else if (action == CW_MANAGE_MAX_SIZE) {
        host->maximum = (CwCocoaSize){(double)(a > 0 ? a : INT_MAX), (double)(b > 0 ? b : INT_MAX)};
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaSize))(
            host->window, cw_cocoa_sel("setContentMaxSize:"), host->maximum);
    } else if (action == CW_MANAGE_RESTORE) {
        unsigned long style = cw_cocoa_number(host->window, "styleMask");
        if (host->initial_fullscreen || host->fullscreen_desired || host->fullscreen_transition ||
            (style & (1ul << 14))) {
            host->initial_fullscreen = 0;
            cw_cocoa_request_fullscreen(host, 0);
        }
        if (cw_cocoa_boolean(host->window, "isZoomed")) cw_cocoa_object(host->window, "zoom:", NULL);
        if (cw_cocoa_boolean(host->window, "isMiniaturized")) cw_cocoa_object(host->window, "deminiaturize:", NULL);
    } else if (action == CW_MANAGE_DECORATIONS) {
        unsigned long style = cw_cocoa_number(host->window, "styleMask");
        unsigned long decorations = 1ul | 2ul | 4ul;
        style = a ? (style | decorations) : (style & ~decorations);
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, unsigned long))(
            host->window, cw_cocoa_sel("setStyleMask:"), style);
    }
    cw_cocoa_void(pool, "drain");
    return result;
}

static int cw_cocoa_dark_mode(void *opaque) {
    CwCocoaLoop *loop = opaque;
    if (!loop || !loop->app || !cw_cocoa_main()) return -1;
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId appearance = cw_cocoa_id(loop->app, "effectiveAppearance");
    CwCocoaId name = appearance ? cw_cocoa_id(appearance, "name") : NULL;
    const char *text = name ? CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(
        name, cw_cocoa_sel("UTF8String")) : NULL;
    int result = text ? (strstr(text, "Dark") ? 1 : 0) : -1;
    cw_cocoa_void(pool, "drain");
    return result;
}

static int cw_cocoa_geometry(void *opaque, void *owner, int32_t out[5]) {
    CwCocoaWindow *host = owner;
    if (!host || !host->live || host->loop != opaque || !out || !cw_cocoa_main())
        return cw_fail("Invalid AppKit window geometry request");
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaRect frame = cw_cocoa_rect(host->window, "frame");
    CwCocoaRect content = cw_cocoa_convert_rect(host->window, "contentRectForFrameRect:", frame);
    unsigned long style = cw_cocoa_number(host->window, "styleMask");
    int32_t flags = CW_GEOM_POSITION;
    if (cw_cocoa_boolean(host->window, "isMiniaturized")) flags |= CW_GEOM_MINIMIZED;
    if (cw_cocoa_boolean(host->window, "isZoomed")) flags |= CW_GEOM_MAXIMIZED;
    if ((style & (1ul << 14)) || host->initial_fullscreen || host->fullscreen_desired)
        flags |= CW_GEOM_FULLSCREEN;
    if (cw_cocoa_number(host->window, "level") != 0) flags |= CW_GEOM_TOPMOST;
    if (style & 1ul) flags |= CW_GEOM_DECORATED;
    out[0] = cw_cocoa_position(frame.origin.x);
    out[1] = cw_cocoa_position(cw_cocoa_screen_top() - frame.origin.y - frame.size.height);
    out[2] = cw_cocoa_extent(content.size.width);
    out[3] = cw_cocoa_extent(content.size.height);
    out[4] = flags;
    cw_cocoa_void(pool, "drain");
    return 1;
}
#endif
