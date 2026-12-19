// Read-only monitor work-area query. Include after the Win32 owner helpers.
#ifndef CARROT_WINDOW_WIN32_WORK_AREA_H
#define CARROT_WINDOW_WIN32_WORK_AREA_H

static int cw_win32_read_work_area(HWND hwnd, int32_t out[CW_WORK_AREA_COORDS]) {
    // IsWindowVisible is OS show state, not an occlusion test. In particular
    // MonitorFromWindow would use a minimized window's pre-minimize bounds.
    if (!IsWindowVisible(hwnd) || IsIconic(hwnd)) return CW_WORK_AREA_NONE;
    HMONITOR monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    if (!monitor) return CW_WORK_AREA_NONE;
    MONITORINFO info = {.cbSize = sizeof(info)};
    if (!GetMonitorInfoW(monitor, &info)) {
        cw_fail("Cannot read the Win32 monitor work area");
        return CW_WORK_AREA_ERROR;
    }
    RECT work = info.rcWork, bounds = info.rcMonitor;
    if (work.left >= work.right || work.top >= work.bottom ||
        work.left < bounds.left || work.top < bounds.top ||
        work.right > bounds.right || work.bottom > bounds.bottom) {
        cw_fail("Win32 returned an invalid monitor work-area rectangle");
        return CW_WORK_AREA_ERROR;
    }
    // Preserve native signed screen units. No size arithmetic or DPI guess.
    out[0] = work.left;
    out[1] = work.top;
    out[2] = work.right;
    out[3] = work.bottom;
    return CW_WORK_AREA_FOUND;
}

static int cw_win32_monitor_work_area(CwWin32Loop *loop, CwWin32Window *owner,
                                     int32_t out[CW_WORK_AREA_COORDS]) {
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window) return CW_WORK_AREA_ERROR;
    if (window->native_dying || !IsWindow(window->hwnd)) {
        cw_fail("Win32 monitor work area requires a live window");
        return CW_WORK_AREA_ERROR;
    }
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
    int result = cw_win32_read_work_area(window->hwnd, out);
    cw_win32_leave_dpi(loop, previous);
    return result;
}

#endif
