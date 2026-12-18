// Notification-area icon and message box for Win32. Each window with a tray
// owns one hidden top-level HWND: the shell posts clicks to it, the
// TaskbarCreated broadcast reaches it when Explorer restarts (a message-only
// window would miss it), and its menu never raises the application's window.
#ifndef CARROT_WINDOW_WIN32_TRAY_H
#define CARROT_WINDOW_WIN32_TRAY_H

#define CW_WIN32_TRAY_MESSAGE (WM_APP + 1u)
static const wchar_t cw_win32_tray_class[] = L"Carrot.NativeTray.1";

struct CwWin32Tray {
    CwWin32Window *window;
    const CwTray *model; // borrowed from the common registry until HIDE
    HWND hwnd;
    HICON icon;
    UINT created; // the TaskbarCreated message
    int open;     // a menu is tracking
};

static HICON cw_win32_tray_icon(const CwTray *model) {
    int size = GetSystemMetrics(SM_CXSMICON);
    if (size < 16) size = 16;
    if (size > 256) size = 256;
    uint8_t *rgba = malloc((size_t)size * (size_t)size * 4u);
    if (!rgba) return NULL;
    cw_tray_square(model, size, rgba);
    BITMAPV5HEADER header = {.bV5Size = sizeof(header), .bV5Width = size, .bV5Height = -size, .bV5Planes = 1,
        .bV5BitCount = 32, .bV5Compression = BI_BITFIELDS, .bV5RedMask = 0x00ff0000u, .bV5GreenMask = 0x0000ff00u,
        .bV5BlueMask = 0x000000ffu, .bV5AlphaMask = 0xff000000u};
    void *bits = NULL;
    HBITMAP color = CreateDIBSection(NULL, (const BITMAPINFO *)&header, DIB_RGB_COLORS, &bits, NULL, 0);
    // The mask is ignored for an icon with alpha, but must exist.
    HBITMAP mask = CreateBitmap(size, size, 1, 1, NULL);
    HICON icon = NULL;
    if (color && mask && bits) {
        uint8_t *to = bits;
        for (size_t i = 0; i < (size_t)size * (size_t)size * 4u; i += 4) {
            to[i] = rgba[i + 2];
            to[i + 1] = rgba[i + 1];
            to[i + 2] = rgba[i];
            to[i + 3] = rgba[i + 3];
        }
        ICONINFO info = {.fIcon = TRUE, .hbmMask = mask, .hbmColor = color};
        icon = CreateIconIndirect(&info);
    }
    if (color) DeleteObject(color);
    if (mask) DeleteObject(mask);
    free(rgba);
    return icon;
}

// The shell keeps 127 UTF-16 units of tooltip; longer text is cut between characters.
static void cw_win32_tray_tip(const char *text, wchar_t out[128]) {
    size_t used = 0;
    for (const unsigned char *at = (const unsigned char *)text; *at;) {
        int length = *at < 0x80 ? 1 : *at < 0xe0 ? 2 : *at < 0xf0 ? 3 : 4;
        wchar_t units[2];
        int count = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)at, length, units, 2);
        if (count <= 0 || used + (size_t)count > 127) break;
        memcpy(out + used, units, (size_t)count * sizeof(*units));
        used += (size_t)count;
        at += length;
    }
    out[used] = 0;
}

static int cw_win32_tray_notify(CwWin32Tray *tray, DWORD operation) {
    NOTIFYICONDATAW data = {.cbSize = sizeof(data), .hWnd = tray->hwnd, .uID = 1,
        .uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP, .uCallbackMessage = CW_WIN32_TRAY_MESSAGE,
        .hIcon = tray->icon};
    cw_win32_tray_tip(tray->model->tooltip, data.szTip);
    if (!Shell_NotifyIconW(operation, &data)) return 0;
    if (operation != NIM_ADD) return 1;
    data.uVersion = NOTIFYICON_VERSION_4;
    if (Shell_NotifyIconW(NIM_SETVERSION, &data)) return 1;
    Shell_NotifyIconW(NIM_DELETE, &data);
    return 0;
}

// Menu ids are positions plus one. "&" would otherwise mark an access key.
static HMENU cw_win32_tray_menu(const CwTray *model) {
    HMENU menu = CreatePopupMenu();
    wchar_t *label = menu ? malloc((3u * CW_TRAY_LABEL_BYTES + 2u) * sizeof(*label)) : NULL;
    wchar_t *wide = label ? label + 2u * CW_TRAY_LABEL_BYTES + 1u : NULL;
    int ok = label != NULL;
    for (size_t i = 0; ok && i < model->count; ++i) {
        const CwTrayItem *item = &model->items[i];
        int units = MultiByteToWideChar(CP_UTF8, 0, item->label, -1, wide, CW_TRAY_LABEL_BYTES + 1);
        wchar_t *to = label;
        for (int at = 0; at < units; ++at) {
            if (wide[at] == L'&') *to++ = L'&';
            *to++ = wide[at];
        }
        ok = units > 0 && AppendMenuW(menu, MF_STRING | (item->enabled ? MF_ENABLED : MF_GRAYED) |
                                      (item->checked > 0 ? MF_CHECKED : MF_UNCHECKED), i + 1u, label);
    }
    free(label);
    if (!ok && menu) { DestroyMenu(menu); menu = NULL; }
    return menu;
}

static void cw_win32_tray_open(CwWin32Tray *tray, int x, int y) {
    if (tray->open || !tray->model->count) return;
    HMENU menu = cw_win32_tray_menu(tray->model);
    if (!menu) return;
    tray->open = 1;
    // Without the foreground the menu would stay open after a click elsewhere.
    SetForegroundWindow(tray->hwnd);
    int chosen = (int)TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON |
        (GetSystemMetrics(SM_MENUDROPALIGNMENT) ? TPM_RIGHTALIGN : TPM_LEFTALIGN), x, y, tray->hwnd, NULL);
    PostMessageW(tray->hwnd, WM_NULL, 0, 0);
    tray->open = 0;
    DestroyMenu(menu);
    // Tracking runs inside poll on the owner thread, so the model cannot have changed.
    if (chosen > 0 && (size_t)chosen <= tray->model->count)
        cw_win32_queue(tray->window, (CwEvent){.kind = CW_TRAY_COMMAND, .code = tray->model->items[chosen - 1].command});
}

static LRESULT CALLBACK cw_win32_tray_proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == WM_NCCREATE && lparam)
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (LONG_PTR)((const CREATESTRUCTW *)lparam)->lpCreateParams);
    CwWin32Tray *tray = (CwWin32Tray *)GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if (tray && tray->created && message == tray->created) {
        cw_win32_tray_notify(tray, NIM_ADD); // Explorer restarted and forgot every icon
        return 0;
    }
    if (tray && message == CW_WIN32_TRAY_MESSAGE) {
        UINT event = LOWORD(lparam);
        if (event == NIN_SELECT || event == NIN_KEYSELECT || event == WM_CONTEXTMENU)
            cw_win32_tray_open(tray, GET_X_LPARAM(wparam), GET_Y_LPARAM(wparam));
        return 0;
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

static void cw_win32_tray_retire(CwWin32Window *window) {
    CwWin32Tray *tray = window->tray;
    if (!tray) return;
    window->tray = NULL;
    if (tray->hwnd) {
        NOTIFYICONDATAW data = {.cbSize = sizeof(data), .hWnd = tray->hwnd, .uID = 1};
        Shell_NotifyIconW(NIM_DELETE, &data);
        SetWindowLongPtrW(tray->hwnd, GWLP_USERDATA, 0);
        DestroyWindow(tray->hwnd);
    }
    if (tray->icon) DestroyIcon(tray->icon);
    free(tray);
}

static int cw_win32_tray_show(CwWin32Window *window, const CwTray *model) {
    CwWin32Loop *loop = window->loop;
    cw_win32_tray_retire(window);
    WNDCLASSEXW cls = {.cbSize = sizeof(cls), .lpfnWndProc = cw_win32_tray_proc, .hInstance = loop->instance,
        .lpszClassName = cw_win32_tray_class};
    if (!RegisterClassExW(&cls) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS)
        return cw_fail("Cannot register the Win32 tray window class");
    CwWin32Tray *tray = calloc(1, sizeof(*tray));
    if (!tray) return cw_fail("Cannot allocate Win32 tray icon");
    tray->window = window;
    tray->model = model;
    tray->icon = cw_win32_tray_icon(model);
    tray->hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, cw_win32_tray_class, L"", WS_POPUP, 0, 0, 0, 0, NULL, NULL, loop->instance, tray);
    window->tray = tray;
    if (!tray->icon || !tray->hwnd) {
        cw_win32_tray_retire(window);
        return cw_fail("Cannot create the Win32 tray icon");
    }
    tray->created = RegisterWindowMessageW(L"TaskbarCreated");
    // Explorer runs at a lower integrity level than an elevated application.
    if (tray->created) ChangeWindowMessageFilterEx(tray->hwnd, tray->created, MSGFLT_ALLOW, NULL);
    if (cw_win32_tray_notify(tray, NIM_ADD)) return 1;
    cw_win32_tray_retire(window);
    return cw_fail("Windows has no notification area to show a tray icon in");
}

static int cw_win32_tray(void *state, void *owner, const CwTray *model, int change) {
    CwWin32Loop *loop = state;
    // Hiding must also work for a window the system already destroyed.
    if (change == CW_TRAY_HIDE) {
        if (!cw_win32_owner(loop) || !owner) return 0;
        cw_win32_tray_retire(owner);
        return 1;
    }
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window || !model) return 0;
    if (change == CW_TRAY_SHOW) return cw_win32_tray_show(window, model);
    CwWin32Tray *tray = window->tray;
    if (!tray) return cw_fail("This window has no tray icon");
    if (change == CW_TRAY_MENU) return 1; // built when it opens
    HICON old = NULL;
    if (change == CW_TRAY_ICON) {
        HICON icon = cw_win32_tray_icon(model);
        if (!icon) return cw_fail("Cannot create the Win32 tray icon");
        old = tray->icon;
        tray->icon = icon;
    }
    // While Explorer restarts there is no icon to modify; TaskbarCreated adds
    // it again from the current model.
    cw_win32_tray_notify(tray, NIM_MODIFY);
    if (old) DestroyIcon(old);
    return 1;
}

static int cw_win32_message(void *state, void *owner, int style, const char *title, const char *text) {
    CwWin32Window *window = cw_win32_live(state, owner);
    if (!window) return 0;
    wchar_t *name = cw_win32_title_text(title);
    if (!name) return 0;
    int length = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, -1, NULL, 0);
    wchar_t *body = length > 0 ? malloc((size_t)length * sizeof(*body)) : NULL;
    int shown = 0;
    if (body && MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, -1, body, length) == length) {
        // MessageBoxW pumps this thread, so other windows keep painting and
        // their input waits in the event queue.
        shown = MessageBoxW(window->hwnd, body, name, MB_OK | (style == CW_MESSAGE_ERROR ? MB_ICONERROR :
            style == CW_MESSAGE_WARNING ? MB_ICONWARNING : MB_ICONINFORMATION)) != 0;
        if (!shown) cw_fail("Cannot show the Win32 message box");
    } else cw_fail("Cannot convert Win32 message box text");
    free(name);
    free(body);
    return shown;
}

#endif
