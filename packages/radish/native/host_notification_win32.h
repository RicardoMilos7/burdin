// Temporary shell notifications; separate from application tray menu icons.
enum { NOTICE_ID = 1, NOTICE_MESSAGE = WM_APP + 301, NOTICE_TIMER = 1, NOTICE_TIMEOUT_MS = 60000 };

static NOTIFYICONDATAW notification_icon(HWND window) {
    NOTIFYICONDATAW icon = {0};
    icon.cbSize = sizeof(icon);
    icon.hWnd = window;
    icon.uID = NOTICE_ID;
    return icon;
}

static void detach_notification(HWND window) {
    Host *owner = (Host *)GetWindowLongPtrW(window, GWLP_USERDATA);
    SetWindowLongPtrW(window, GWLP_USERDATA, 0);
    if (owner && owner->notification == window) owner->notification = NULL;
    KillTimer(window, NOTICE_TIMER);
    // Clear the marker before deleting, which can itself dismiss the balloon.
    if (GetWindowLongPtrW(window, 0)) {
        SetWindowLongPtrW(window, 0, 0);
        NOTIFYICONDATAW icon = notification_icon(window);
        Shell_NotifyIconW(NIM_DELETE, &icon);
    }
}

static LRESULT CALLBACK notification_proc(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == WM_NCCREATE) {
        const CREATESTRUCTW *create = (const CREATESTRUCTW *)lparam;
        SetWindowLongPtrW(window, GWLP_USERDATA, (LONG_PTR)create->lpCreateParams);
    } else if (message == WM_NCDESTROY) {
        detach_notification(window);
    } else if (message == NOTICE_MESSAGE || (message == WM_TIMER && wparam == NOTICE_TIMER)) {
        // NOTIFYICON_VERSION_4 supplies the ID in HIWORD; the default
        // format puts it in wParam. Only this icon uses our callback window.
        const UINT event = LOWORD(lparam);
        const bool finished = (wparam == NOTICE_ID || HIWORD(lparam) == NOTICE_ID) &&
            (event == NIN_BALLOONHIDE || event == NIN_BALLOONTIMEOUT || event == NIN_BALLOONUSERCLICK);
        if ((message == WM_TIMER || finished) && GetWindowLongPtrW(window, 0)) {
            detach_notification(window);
            DestroyWindow(window);
        }
        return 0;
    }
    return DefWindowProcW(window, message, wparam, lparam);
}

static void clear_notification(Host *h) {
    if (!h->notification) return;
    HWND window = h->notification;
    detach_notification(window);
    DestroyWindow(window);
}

static int notify_platform(Host *h, const char *title, const char *message) {
    if (!native_hwnd(h)) return fail("No HWND for notification");
    NOTIFYICONDATAW icon = notification_icon(NULL);
    wchar_t *a = wide(title), *b = wide(message);
    if (!a || !b || wcslen(a) >= sizeof(icon.szInfoTitle) / sizeof(*a) ||
        wcslen(b) >= sizeof(icon.szInfo) / sizeof(*b)) {
        free(a);
        free(b);
        return fail("Invalid or oversized Windows notification");
    }
    memcpy(icon.szInfoTitle, a, (wcslen(a) + 1) * sizeof(*a));
    memcpy(icon.szInfo, b, (wcslen(b) + 1) * sizeof(*b));
    free(a);
    free(b);
    // Each attempt has a separate, never-shown callback window. Replacing
    // one drops the previous icon and cannot consume its delayed callback.
    static const wchar_t class_name[] = L"CarrotRadishBalloonHost";
    HINSTANCE module = GetModuleHandleW(NULL);
    WNDCLASSW cls = {0};
    cls.lpfnWndProc = notification_proc;
    cls.cbWndExtra = sizeof(LONG_PTR);
    cls.hInstance = module;
    cls.lpszClassName = class_name;
    if (!RegisterClassW(&cls)) {
        WNDCLASSW found;
        if (GetLastError() != ERROR_CLASS_ALREADY_EXISTS || !GetClassInfoW(module, class_name, &found) ||
            found.lpfnWndProc != notification_proc || found.cbWndExtra != cls.cbWndExtra)
            return fail("Cannot register the Windows notification window");
    }
    HWND window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class_name, L"", WS_POPUP,
        0, 0, 0, 0, NULL, NULL, module, h);
    if (!window) return fail("Cannot create the Windows notification window");
    if (!SetTimer(window, NOTICE_TIMER, NOTICE_TIMEOUT_MS, NULL)) {
        DestroyWindow(window);
        return fail("Cannot schedule Windows notification cleanup");
    }
    icon.hWnd = window;
    icon.uFlags = NIF_INFO | NIF_ICON | NIF_MESSAGE | NIF_TIP;
    icon.uCallbackMessage = NOTICE_MESSAGE;
    memcpy(icon.szTip, icon.szInfoTitle, sizeof(icon.szInfoTitle));
    icon.dwInfoFlags = NIIF_INFO;
    icon.hIcon = LoadIconW(NULL, MAKEINTRESOURCEW(32512));
    if (!icon.hIcon || !Shell_NotifyIconW(NIM_ADD, &icon)) {
        DestroyWindow(window);
        return fail("Shell notification failed");
    }
    SetWindowLongPtrW(window, 0, 1);
    HWND previous = h->notification;
    h->notification = window;
    if (previous) {
        detach_notification(previous);
        DestroyWindow(previous);
    }
    if (h->notification == window) {
        icon.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &icon); // the callback also supports the default format
    }
    return 1;
}
