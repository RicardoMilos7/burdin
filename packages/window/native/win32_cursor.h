// Window-local Win32 cursor state. Never change ShowCursor's shared counter
// or use capture as a substitute for true relative pointer locking.
#ifndef CARROT_WINDOW_WIN32_CURSOR_H
#define CARROT_WINDOW_WIN32_CURSOR_H

enum { CW_WIN32_SIZING_CURSOR = 1u, CW_WIN32_MENU_CURSOR = 2u };

static unsigned cw_win32_cursor_resource(int icon) {
    // Same semantic order as window.CursorIcon. Hand/size-all approximate
    // grab/grabbing; system cursors do not provide zoom in/out glyphs.
    static const unsigned resources[] = {
        32512, 32649, 32513, 32515, 32646, 32648, 32514, 32650, 32649, 32646, 32645,
        32645, 32644, 32644, 32643, 32642, 32642, 32643, 32645, 32644, 32512, 32512,
    };
    if (icon < 0 || (size_t)icon >= sizeof(resources) / sizeof(*resources)) return 0;
    return resources[icon];
}

static void cw_win32_apply_cursor(CwWin32Window *window) {
    if (window->cursor_hidden) SetCursor(NULL);
    else if (window->cursor) SetCursor(window->cursor);
    else SetCursor(LoadCursorW(NULL, MAKEINTRESOURCEW(32512)));
}

static int cw_win32_hover(CwWin32Window *window) {
    if (!IsWindowVisible(window->hwnd) || IsIconic(window->hwnd)) return 0;
    if (GetCapture() == window->hwnd) return 1;
    POINT point;
    RECT client;
    return GetCursorPos(&point) && WindowFromPoint(point) == window->hwnd &&
        ScreenToClient(window->hwnd, &point) && GetClientRect(window->hwnd, &client) && PtInRect(&client, point);
}

static int cw_win32_unclip(CwWin32Window *window) {
    if (!window->cursor_clipped) return 1;
    RECT current;
    if (!GetClipCursor(&current)) return 0;
    // Another window or subsystem may have changed the desktop-global clip.
    // Release only the still-installed rectangle that we actually applied.
    if (EqualRect(&current, &window->cursor_clip) && !ClipCursor(NULL)) return 0;
    window->cursor_clipped = 0;
    return 1;
}

static RECT cw_win32_desktop_extent(void) {
    int x = GetSystemMetrics(SM_XVIRTUALSCREEN), y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    return (RECT){x, y, x + GetSystemMetrics(SM_CXVIRTUALSCREEN), y + GetSystemMetrics(SM_CYVIRTUALSCREEN)};
}

static int cw_win32_update_clip(CwWin32Window *window) {
    HWND hwnd = window->hwnd;
    if (!window->cursor_grab && !window->cursor_clipped) return 1;
    if (!hwnd || !window->cursor_grab || window->cursor_suspend || window->destroying ||
        !IsWindowVisible(hwnd) || !IsWindowEnabled(hwnd) || IsIconic(hwnd) || GetFocus() != hwnd ||
        GetForegroundWindow() != hwnd) return cw_win32_unclip(window);

    RECT client;
    if (!GetClientRect(hwnd, &client)) return 0;
    POINT top_left = {client.left, client.top}, bottom_right = {client.right, client.bottom};
    if (!ClientToScreen(hwnd, &top_left) || !ClientToScreen(hwnd, &bottom_right)) return 0;
    RECT screen_client = {top_left.x, top_left.y, bottom_right.x, bottom_right.y};
    RECT desktop = cw_win32_desktop_extent(), clip, current;
    if (!IntersectRect(&clip, &screen_client, &desktop)) return cw_win32_unclip(window);
    if (!GetClipCursor(&current)) return 0;
    int owns_clip = window->cursor_clipped && EqualRect(&current, &window->cursor_clip);
    // Do not steal a confinement installed by another owner, even when a
    // stale HWND has just regained focus. No way to identify that owner.
    window->cursor_clipped = owns_clip;
    if (!owns_clip && !EqualRect(&current, &desktop)) return 0;
    if (EqualRect(&current, &clip)) return 1;
    if (!ClipCursor(&clip)) return 0;
    window->cursor_clip = clip;
    window->cursor_clipped = 1;
    return 1;
}

static int cw_win32_cursor(void *state, void *owner, int icon, int visible, int grab) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window) return 0;
    if (grab == 2) return cw_fail("Win32 relative pointer locking is not implemented");
    unsigned resource = cw_win32_cursor_resource(icon);
    if (!resource || (grab != 0 && grab != 1)) return cw_fail("Invalid Win32 cursor icon or confinement mode");
    HCURSOR cursor = LoadCursorW(NULL, MAKEINTRESOURCEW(resource));
    if (!cursor) return cw_fail("Cannot load the Win32 system cursor");
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
    int prior_grab = window->cursor_grab;
    window->cursor_grab = grab;
    if (!cw_win32_update_clip(window)) {
        window->cursor_grab = prior_grab;
        cw_win32_leave_dpi(loop, previous);
        return cw_fail("Cannot change Win32 cursor confinement on this desktop");
    }
    window->cursor = cursor; // LoadCursor with a system resource is borrowed.
    window->cursor_hidden = !visible;
    if (cw_win32_hover(window)) cw_win32_apply_cursor(window);
    cw_win32_leave_dpi(loop, previous);
    return 1;
}

#endif
