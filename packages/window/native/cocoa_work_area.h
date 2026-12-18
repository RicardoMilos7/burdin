// Read-only AppKit work-area query. Include after the Cocoa owner helpers.
#ifndef CARROT_WINDOW_COCOA_WORK_AREA_H
#define CARROT_WINDOW_COCOA_WORK_AREA_H

typedef struct {
    unsigned char (*boolean)(CwCocoaId, const char *);
    CwCocoaId (*object)(CwCocoaId, const char *);
    CwCocoaId (*first_screen)(void);
    CwCocoaRect (*rect)(CwCocoaId, const char *);
} CwCocoaWorkAreaRead;

static int cw_cocoa_project_work_area(CwCocoaRect first, CwCocoaRect visible, double out[CW_WORK_AREA_COORDS]) {
    double left = visible.origin.x, min_y = visible.origin.y;
    if (!isfinite(first.origin.y) || !isfinite(first.size.height) || first.size.height <= 0.0 ||
        !isfinite(left) || !isfinite(min_y) ||
        !isfinite(visible.size.width) || visible.size.width <= 0.0 ||
        !isfinite(visible.size.height) || visible.size.height <= 0.0) return 0;
    double desktop_top = first.origin.y + first.size.height;
    double right = left + visible.size.width;
    double max_y = min_y + visible.size.height;
    if (!isfinite(desktop_top) || desktop_top <= first.origin.y ||
        !isfinite(right) || right <= left || !isfinite(max_y) || max_y <= min_y) return 0;
    // AppKit rectangles are bottom-up points. Match the native desktop
    // position's top-down origin without rounding or applying a backing scale.
    double top = desktop_top - max_y, bottom = desktop_top - min_y;
    if (!isfinite(top) || !isfinite(bottom) || bottom <= top) return 0;
    out[0] = left;
    out[1] = top;
    out[2] = right;
    out[3] = bottom;
    return 1;
}

static int cw_cocoa_read_screen_work_area(CwCocoaId window, const CwCocoaWorkAreaRead *read,
                                          double out[CW_WORK_AREA_COORDS]) {
    if (!read->boolean(window, "isVisible") || read->boolean(window, "isMiniaturized"))
        return CW_WORK_AREA_NONE;
    // The screen that contains most of this window, not the app's key screen.
    CwCocoaId screen = read->object(window, "screen");
    if (!screen) return CW_WORK_AREA_NONE;
    CwCocoaId first = read->first_screen();
    if (!first) {
        cw_fail("AppKit did not report a screen coordinate origin");
        return CW_WORK_AREA_ERROR;
    }
    CwCocoaRect frame = read->rect(first, "frame");
    CwCocoaRect visible = read->rect(screen, "visibleFrame");
    if (!cw_cocoa_project_work_area(frame, visible, out)) {
        cw_fail("AppKit returned an invalid screen work-area rectangle");
        return CW_WORK_AREA_ERROR;
    }
    return CW_WORK_AREA_FOUND;
}

static int cw_cocoa_screen_work_area(CwCocoaLoop *loop, CwCocoaWindow *host,
                                     double out[CW_WORK_AREA_COORDS]) {
    if (!loop || loop->closing || !host || host->loop != loop || !host->live || !host->window) {
        cw_fail("AppKit screen work area requires a live owned window");
        return CW_WORK_AREA_ERROR;
    }
    if (!cw_cocoa_main()) return CW_WORK_AREA_ERROR;
    CwCocoaId pool = cw_cocoa_pool();
    if (!pool) {
        cw_fail("Could not create an AppKit work-area autorelease pool");
        return CW_WORK_AREA_ERROR;
    }
    static const CwCocoaWorkAreaRead read = {
        .boolean = cw_cocoa_boolean, .object = cw_cocoa_id,
        .first_screen = cw_cocoa_first_screen, .rect = cw_cocoa_rect
    };
    int result = cw_cocoa_read_screen_work_area(host->window, &read, out);
    cw_cocoa_void(pool, "drain");
    return result;
}

#endif
