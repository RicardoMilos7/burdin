// Win32 work-area protocol fixture. No Windows API, desktop, cursor, or devices.
#include "../window_host.h"
#include <assert.h>
#include <string.h>

typedef struct MockWindow {
    int live, shown, minimized, intersects;
} *HWND;
typedef struct MockMonitor {
    int readable;
} *HMONITOR;
typedef void *DPI_AWARENESS_CONTEXT;
typedef struct {
    int32_t left, top, right, bottom;
} RECT;
typedef struct {
    uint32_t cbSize;
    RECT rcMonitor, rcWork;
    uint32_t dwFlags;
} MONITORINFO;
typedef struct {
    int owner;
} CwWin32Loop;
typedef struct {
    CwWin32Loop *loop;
    HWND hwnd;
    int native_dying;
} CwWin32Window;
enum { MONITOR_DEFAULTTONULL = 0 };

static int placed_context;
static unsigned enters, restores, selects, probes;
static const char *last_error;
static struct MockMonitor monitor = {.readable = 1};
static RECT bounds = {-1920, -200, 0, 880};
static RECT work = {-1880, -200, 0, 840};

static int cw_fail(const char *message) {
    last_error = message;
    return 0;
}
static CwWin32Window *cw_win32_live(CwWin32Loop *loop, CwWin32Window *owner) {
    if (loop && loop->owner && owner && owner->loop == loop && owner->hwnd) return owner;
    cw_fail("invalid mock owner");
    return NULL;
}
static DPI_AWARENESS_CONTEXT cw_win32_enter_dpi(CwWin32Loop *loop) {
    assert(loop->owner && !placed_context);
    placed_context = 1;
    enters++;
    return &placed_context;
}
static void cw_win32_leave_dpi(CwWin32Loop *loop, DPI_AWARENESS_CONTEXT previous) {
    assert(loop->owner && placed_context && previous == &placed_context);
    placed_context = 0;
    restores++;
}
static int IsWindow(HWND window) { return window->live; }
static int IsWindowVisible(HWND window) {
    assert(placed_context);
    return window->shown;
}
static int IsIconic(HWND window) {
    assert(placed_context);
    return window->minimized;
}
static HMONITOR MonitorFromWindow(HWND window, uint32_t mode) {
    assert(placed_context && window->live && window->shown && !window->minimized);
    assert(mode == MONITOR_DEFAULTTONULL);
    selects++;
    return window->intersects ? &monitor : NULL;
}
static int GetMonitorInfoW(HMONITOR handle, MONITORINFO *info) {
    assert(placed_context && handle == &monitor && info->cbSize == sizeof(*info));
    probes++;
    if (!handle->readable) return 0;
    info->rcMonitor = bounds;
    info->rcWork = work;
    return 1;
}

#include "../win32_work_area.h"

int main(void) {
    struct MockWindow window = {.live = 1, .shown = 1, .intersects = 1};
    CwWin32Loop loop = {.owner = 1}, other = {.owner = 1};
    CwWin32Window owner = {.loop = &loop, .hwnd = &window};
    int32_t out[CW_WORK_AREA_COORDS] = {0};
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_FOUND);
    const int32_t expected[CW_WORK_AREA_COORDS] = {-1880, -200, 0, 840};
    assert(memcmp(out, expected, sizeof(out)) == 0);
    assert(selects == 1 && probes == 1 && enters == 1 && restores == 1 && !placed_context);

    assert(cw_win32_monitor_work_area(&other, &owner, out) == CW_WORK_AREA_ERROR);
    window.live = 0;
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_ERROR);
    window.live = 1;
    owner.native_dying = 1;
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_ERROR);
    owner.native_dying = 0;
    assert(selects == 1 && probes == 1 && enters == 1 && restores == 1);

    window.shown = 0;
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_NONE);
    window.shown = 1;
    window.minimized = 1;
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_NONE);
    window.minimized = 0;
    assert(selects == 1 && probes == 1); // Do not select by the pre-minimize frame.
    window.intersects = 0;
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_NONE);
    assert(selects == 2 && probes == 1); // No nearest/primary fallback.
    assert(memcmp(out, expected, sizeof(out)) == 0);

    window.intersects = 1;
    monitor.readable = 0;
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_ERROR);
    assert(strstr(last_error, "Cannot read"));
    monitor.readable = 1;
    work.right = work.left;
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_ERROR);
    assert(strstr(last_error, "invalid"));
    work.right = 40;
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_ERROR);
    assert(memcmp(out, expected, sizeof(out)) == 0); // No partial native result.
    assert(selects == 5 && probes == 4 && enters == 7 && restores == 7 && !placed_context);

    // (0, 0) is a valid origin; do not treat signed edges as a sentinel.
    work = (RECT){0, 0, 1280, 680};
    bounds = (RECT){0, 0, 1280, 720};
    assert(cw_win32_monitor_work_area(&loop, &owner, out) == CW_WORK_AREA_FOUND);
    assert(!out[0] && !out[1] && out[2] == 1280 && out[3] == 680);
    assert(enters == restores && !placed_context);
    return 0;
}
