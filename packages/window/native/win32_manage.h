// Win32 desktop placement and managed top-level ownership. Borderless
// fullscreen never changes the hardware display mode or borrows a GPU surface.
#ifndef CARROT_WINDOW_WIN32_MANAGE_H
#define CARROT_WINDOW_WIN32_MANAGE_H

static int cw_win32_set_window_value(HWND hwnd, int index, LONG_PTR value) {
    SetLastError(ERROR_SUCCESS);
    return SetWindowLongPtrW(hwnd, index, value) || GetLastError() == ERROR_SUCCESS;
}

static int cw_win32_fit_monitor(CwWin32Window *window, const RECT *hint, UINT flags) {
    HMONITOR monitor = hint ? MonitorFromRect(hint, MONITOR_DEFAULTTONEAREST) :
        MonitorFromWindow(window->hwnd, MONITOR_DEFAULTTONEAREST);
    MONITORINFO info = {.cbSize = sizeof(info)};
    if (!monitor || !GetMonitorInfoW(monitor, &info)) return 0;
    int64_t width = (int64_t)info.rcMonitor.right - info.rcMonitor.left;
    int64_t height = (int64_t)info.rcMonitor.bottom - info.rcMonitor.top;
    if (width <= 0 || width > INT_MAX || height <= 0 || height > INT_MAX) return 0;
    return SetWindowPos(window->hwnd, NULL, info.rcMonitor.left, info.rcMonitor.top, (int)width, (int)height,
        flags | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE) != 0;
}

static int cw_win32_refresh_frame(HWND hwnd) {
    return SetWindowPos(hwnd, NULL, 0, 0, 0, 0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED) != 0;
}

static int cw_win32_restore_geometry(CwWin32Window *window, const WINDOWPLACEMENT *placement, int visible) {
    if (visible) return SetWindowPlacement(window->hwnd, placement) && cw_win32_refresh_frame(window->hwnd);
    // SetWindowPlacement may change the show state. Use saved screen
    // coordinates directly to restore a hidden window without flashing it.
    RECT rect = window->windowed_rect;
    int64_t width = (int64_t)rect.right - rect.left, height = (int64_t)rect.bottom - rect.top;
    if (width <= 0 || width > INT_MAX || height <= 0 || height > INT_MAX) return 0;
    return SetWindowPos(window->hwnd, NULL, rect.left, rect.top, (int)width, (int)height,
        SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED) != 0;
}

static int cw_win32_fullscreen(CwWin32Window *window, int mode) {
    if (mode != 0 && mode != 1) return cw_fail("Win32 only implements borderless fullscreen, not exclusive modes");
    if (window->fullscreen == mode) return 1;
    HWND hwnd = window->hwnd;
    DWORD style = (DWORD)GetWindowLongPtrW(hwnd, GWL_STYLE);
    int visible = IsWindowVisible(hwnd) != 0;
    if (mode) {
        WINDOWPLACEMENT saved = {.length = sizeof(saved)};
        if (!GetWindowPlacement(hwnd, &saved) || !GetWindowRect(hwnd, &window->windowed_rect))
            return cw_fail("Cannot preserve Win32 window placement");
        window->windowed_placement = saved;
        window->windowed_style = style;
        // Clear any maximized/minimized frame state before placing the popup.
        if (visible && (IsIconic(hwnd) || IsZoomed(hwnd))) ShowWindow(hwnd, SW_SHOWNORMAL);
        DWORD popup = (style & ~(WS_OVERLAPPEDWINDOW | WS_MINIMIZE | WS_MAXIMIZE)) | WS_POPUP;
        window->fullscreen = 1;
        if (cw_win32_set_window_value(hwnd, GWL_STYLE, (LONG_PTR)popup) &&
            cw_win32_fit_monitor(window, NULL, SWP_FRAMECHANGED)) return 1;
        window->fullscreen = 0;
        cw_win32_set_window_value(hwnd, GWL_STYLE, (LONG_PTR)style);
        cw_win32_restore_geometry(window, &saved, visible);
        return cw_fail("Cannot enter Win32 borderless fullscreen");
    }
    WINDOWPLACEMENT restored = window->windowed_placement;
    if (visible && restored.showCmd == SW_HIDE) restored.showCmd = SW_SHOWNORMAL;
    // Visibility and modality can have changed while fullscreen. Preserve
    // those live bits; SetWindowPlacement restores the saved show state.
    DWORD normal = (window->windowed_style & ~(WS_VISIBLE | WS_DISABLED | WS_MINIMIZE | WS_MAXIMIZE)) |
                   (style & (WS_VISIBLE | WS_DISABLED));
    window->fullscreen = 0;
    if (cw_win32_set_window_value(hwnd, GWL_STYLE, (LONG_PTR)normal) &&
        cw_win32_restore_geometry(window, &restored, visible)) return 1;
    window->fullscreen = 1;
    cw_win32_set_window_value(hwnd, GWL_STYLE, (LONG_PTR)style);
    cw_win32_fit_monitor(window, NULL, SWP_FRAMECHANGED);
    if (!visible && IsWindowVisible(hwnd)) ShowWindow(hwnd, SW_HIDE);
    return cw_fail("Cannot restore Win32 windowed placement");
}

static void cw_win32_modal_state(CwWin32Window *child, int visible) {
    CwWin32Window *parent = child->modal_parent;
    if (!parent || !parent->hwnd || parent->native_dying) return;
    int active = visible && !child->destroying && !child->native_dying && !IsIconic(child->hwnd);
    if (active == child->modal_active) return;
    child->modal_active = active;
    if (active) {
        if (parent->modal_children++ == 0) {
            parent->modal_restore_enabled = IsWindowEnabled(parent->hwnd) != 0;
            if (parent->modal_restore_enabled) EnableWindow(parent->hwnd, FALSE);
        }
    } else if (parent->modal_children && --parent->modal_children == 0) {
        int restore = parent->modal_restore_enabled;
        parent->modal_restore_enabled = 0;
        if (restore && !parent->destroying) EnableWindow(parent->hwnd, TRUE);
    }
}

static void cw_win32_retire_modality(CwWin32Window *window) {
    window->native_dying = 1;
    cw_win32_modal_state(window, 0);
    window->modal_parent = NULL;
    window->modal_active = 0;
    // The OS owns the cascade for owned HWNDs. Forget the private links
    // regardless of the order in which it sends their destroy notifications.
    for (CwWin32Window *child = window->loop->windows; child; child = child->next) {
        if (child->modal_parent == window) {
            child->modal_parent = NULL;
            child->modal_active = 0;
        }
    }
    window->modal_children = 0;
    window->modal_restore_enabled = 0;
}

static int cw_win32_modal(CwWin32Window *window, uint64_t parent_token) {
    CwWin32Window *parent = NULL;
    if (parent_token) {
        for (parent = window->loop->windows; parent; parent = parent->next)
            if (parent->token == parent_token) break;
        if (!parent || !parent->hwnd || parent->destroying || parent->native_dying)
            return cw_fail("Win32 modal owner is closed or belongs to another event loop");
        for (CwWin32Window *ancestor = parent; ancestor; ancestor = ancestor->modal_parent)
            if (ancestor == window) return cw_fail("Win32 modal owner would create a window cycle");
    }
    if (parent == window->modal_parent) return 1;
    HWND owner = parent ? parent->hwnd : NULL;
    // GWLP_HWNDPARENT changes the OWNER of our top-level HWND, not the
    // parent of a WS_CHILD. Windows anchors z-order/owned shutdown itself.
    if (!cw_win32_set_window_value(window->hwnd, GWLP_HWNDPARENT, (LONG_PTR)owner))
        return cw_fail("Cannot set Win32 modal window owner");
    cw_win32_modal_state(window, 0);
    window->modal_parent = parent;
    window->modal_active = 0;
    cw_win32_modal_state(window, IsWindowVisible(window->hwnd) != 0);
    return 1;
}

static int cw_win32_manage(void *state, void *owner, int action, int a, int b) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window) return 0;
    HWND hwnd = window->hwnd;
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
    int ok = 0;
    switch (action) {
        case 1:
            if (window->fullscreen) cw_fail("Leave Win32 borderless fullscreen before moving the window");
            else if (!(ok = SetWindowPos(hwnd, NULL, a, b, 0, 0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE) != 0))
                cw_fail("Cannot move Win32 window");
            break;
        case 2: ok = cw_win32_fullscreen(window, a); break;
        case 3:
            if (window->fullscreen) cw_fail("Leave Win32 borderless fullscreen before changing maximized state");
            else {
                window->initial_maximize = 0; // An explicit request supersedes startup state.
                // ShowWindow changes the native show state, and may show a hidden window.
                if (a || IsZoomed(hwnd) || IsIconic(hwnd)) ShowWindow(hwnd, a ? SW_MAXIMIZE : SW_RESTORE);
                ok = 1;
            }
            break;
        case 4:
            if (!(ok = SetWindowPos(hwnd, a ? HWND_TOPMOST : HWND_NOTOPMOST, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_NOACTIVATE) != 0))
                cw_fail("Cannot change Win32 topmost state");
            break;
        case 5:
            if (!(ok = IsWindowEnabled(hwnd) && IsWindowVisible(hwnd) && SetForegroundWindow(hwnd)))
                cw_fail("Windows did not grant this window foreground focus");
            break;
        case 6: ok = cw_win32_modal(window, ((uint64_t)(uint32_t)b << 32) | (uint32_t)a); break;
        case CW_MANAGE_MINIMIZE:
            if (a || b || !IsWindowVisible(hwnd) || !IsWindowEnabled(hwnd)) {
                cw_fail("Minimize requires a visible, enabled Win32 window");
            } else {
                // ShowWindow reports prior visibility, not request success.
                if (!IsIconic(hwnd)) ShowWindow(hwnd, SW_MINIMIZE);
                ok = IsIconic(hwnd) != 0;
                if (!ok) cw_fail("Windows did not minimize this window");
            }
            break;
        case CW_MANAGE_MIN_SIZE:
        case CW_MANAGE_MAX_SIZE:
            if (a < 0 || b < 0 || a > CW_WIN32_MAX_EXTENT || b > CW_WIN32_MAX_EXTENT) {
                cw_fail("Win32 window limits must be between 0 and 32768 per axis");
            } else if (action == CW_MANAGE_MIN_SIZE) {
                window->min_width = a;
                window->min_height = b;
                ok = 1;
            } else {
                window->max_width = a;
                window->max_height = b;
                ok = 1;
            }
            break;
        case CW_MANAGE_RESTORE:
            if (a || b) {
                cw_fail("Invalid Win32 restore request");
            } else if (window->fullscreen && !cw_win32_fullscreen(window, 0)) {
                // Existing error describes why the saved placement could not return.
            } else {
                window->initial_maximize = 0;
                ShowWindow(hwnd, SW_RESTORE);
                ok = 1;
            }
            break;
        case CW_MANAGE_DECORATIONS:
            if (a != 0 && a != 1) {
                cw_fail("Invalid Win32 decorations request");
            } else {
                LONG_PTR mask = WS_CAPTION | WS_THICKFRAME | WS_SYSMENU;
                LONG_PTR style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                LONG_PTR updated = a ? (style | mask) : (style & ~mask);
                if (!cw_win32_set_window_value(hwnd, GWL_STYLE, updated)) {
                    cw_fail("Cannot update Win32 window decorations");
                } else {
                    if (window->fullscreen) {
                        window->windowed_style = (DWORD)(a ? (window->windowed_style | (DWORD)mask)
                            : (window->windowed_style & ~(DWORD)mask));
                    }
                    ok = cw_win32_refresh_frame(hwnd);
                    if (!ok) cw_fail("Cannot refresh Win32 window decorations");
                }
            }
            break;
        default: cw_fail("Unknown Win32 window management operation"); break;
    }
    cw_win32_leave_dpi(loop, previous);
    return ok;
}

static int cw_win32_geometry(void *state, void *owner, int32_t out[5]) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window || !out) return 0;
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
    RECT frame, client;
    int ok = GetWindowRect(window->hwnd, &frame) && GetClientRect(window->hwnd, &client);
    if (ok) {
        int32_t flags = CW_GEOM_POSITION;
        if (IsIconic(window->hwnd)) flags |= CW_GEOM_MINIMIZED;
        if (IsZoomed(window->hwnd)) flags |= CW_GEOM_MAXIMIZED;
        if (window->fullscreen) flags |= CW_GEOM_FULLSCREEN;
        if (GetWindowLongPtrW(window->hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST) flags |= CW_GEOM_TOPMOST;
        if (GetWindowLongPtrW(window->hwnd, GWL_STYLE) & WS_CAPTION) flags |= CW_GEOM_DECORATED;
        out[0] = (int32_t)frame.left;
        out[1] = (int32_t)frame.top;
        out[2] = (int32_t)(client.right - client.left);
        out[3] = (int32_t)(client.bottom - client.top);
        out[4] = flags;
    }
    cw_win32_leave_dpi(loop, previous);
    return ok ? 1 : cw_fail("Cannot query Win32 window geometry");
}

#endif
