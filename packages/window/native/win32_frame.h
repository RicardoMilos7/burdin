// Frame behavior of an undecorated Win32 window: caller-defined hit regions
// become the system's own move and resize areas, so snapping, keyboard
// modifiers, cursors and size limits work as on a decorated window. Also the
// light/dark notification, which every top-level window receives.
#ifndef CARROT_WINDOW_WIN32_FRAME_H
#define CARROT_WINDOW_WIN32_FRAME_H

static int cw_win32_dark_mode(void *state);

// The broadcast also covers unrelated color changes, so compare the value.
static void cw_win32_check_theme(CwWin32Window *window) {
    int dark = cw_win32_dark_mode(window->loop);
    if (dark < 0 || dark == window->dark) return;
    window->dark = dark;
    cw_win32_queue(window, (CwEvent){.kind = CW_THEME, .a = dark});
}

static int cw_win32_set_hit_regions(void *state, void *owner, const int32_t *regions, size_t count) {
    CwWin32Window *window = cw_win32_live(state, owner);
    if (!window) return 0;
    cw_hits_set(&window->hits, regions, count);
    return 1;
}

static LRESULT cw_win32_hit_test(CwWin32Window *window, LPARAM position) {
    static const int codes[] = {HTCLIENT, HTCAPTION, HTTOPLEFT, HTTOP, HTTOPRIGHT, HTRIGHT,
                                HTBOTTOMRIGHT, HTBOTTOM, HTBOTTOMLEFT, HTLEFT};
    POINT point = {GET_X_LPARAM(position), GET_Y_LPARAM(position)};
    if (!window->hits.count || window->fullscreen || !ScreenToClient(window->hwnd, &point)) return HTCLIENT;
    int role = cw_hits_role(&window->hits, point.x, point.y);
    if (role >= CW_HIT_RESIZE_NW && (!window->resizable || IsZoomed(window->hwnd))) return HTCLIENT;
    return codes[role];
}

// The default handler maximizes only a window with a maximize box, which an
// undecorated one does not have.
static int cw_win32_toggle_zoom(CwWin32Window *window) {
    if (GetWindowLongPtrW(window->hwnd, GWL_STYLE) & WS_MAXIMIZEBOX) return 0;
    if (window->fullscreen || !window->resizable) return 1;
    ShowWindow(window->hwnd, IsZoomed(window->hwnd) ? SW_RESTORE : SW_MAXIMIZE);
    return 1;
}

// A maximized window without a caption would otherwise cover the taskbar.
static void cw_win32_maximized_area(CwWin32Window *window, MINMAXINFO *limits) {
    if (!window->hits.count || (GetWindowLongPtrW(window->hwnd, GWL_STYLE) & WS_CAPTION) == WS_CAPTION) return;
    MONITORINFO info = {.cbSize = sizeof(info)};
    HMONITOR monitor = MonitorFromWindow(window->hwnd, MONITOR_DEFAULTTONEAREST);
    if (!monitor || !GetMonitorInfoW(monitor, &info)) return;
    limits->ptMaxPosition.x = info.rcWork.left - info.rcMonitor.left;
    limits->ptMaxPosition.y = info.rcWork.top - info.rcMonitor.top;
    limits->ptMaxSize.x = info.rcWork.right - info.rcWork.left;
    limits->ptMaxSize.y = info.rcWork.bottom - info.rcWork.top;
}

#endif
