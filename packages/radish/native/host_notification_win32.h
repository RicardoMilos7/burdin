// Temporary shell notifications; separate from application tray menu icons.
enum { NOTICE_ID = 1, NOTICE_MESSAGE = WM_APP + 301, NOTICE_TIMER = 1, NOTICE_TIMEOUT_MS = 60000 };

// Separate userdata for each HWND. Store the generation, not a Host pointer.
enum { NOTICE_STATE = 0, NOTICE_COMMAND = sizeof(LONG_PTR), NOTICE_EXTRA = sizeof(LONG_PTR) * 2 };

static Host *notification_owner(uint32_t token) {
    for (Host *h = hosts; token && h; h = h->next)
        if (h->token == token) return h;
    return NULL;
}

static NOTIFYICONDATAW notification_icon(HWND window) {
    NOTIFYICONDATAW icon = {0};
    icon.cbSize = sizeof(icon);
    icon.hWnd = window;
    icon.uID = NOTICE_ID;
    return icon;
}

static void detach_notification(HWND window) {
    uint32_t token = (uint32_t)GetWindowLongPtrW(window, GWLP_USERDATA);
    Host *owner = notification_owner(token);
    SetWindowLongPtrW(window, GWLP_USERDATA, 0);
    if (owner && owner->notification == window) owner->notification = NULL;
    SetWindowLongPtrW(window, NOTICE_COMMAND, 0);
    KillTimer(window, NOTICE_TIMER);
    // Clear the marker before deleting, which can itself dismiss the balloon.
    if (GetWindowLongPtrW(window, NOTICE_STATE)) {
        SetWindowLongPtrW(window, NOTICE_STATE, 0);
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
        const LONG_PTR state = GetWindowLongPtrW(window, NOTICE_STATE);
        const bool v4 = state == NOTIFYICON_VERSION_4;
        const UINT event = v4 ? LOWORD(lparam) : (UINT)lparam;
        const bool own_icon = v4 ? HIWORD(lparam) == NOTICE_ID : wparam == NOTICE_ID;
        const bool finished = own_icon && (event == NIN_BALLOONHIDE ||
            event == NIN_BALLOONTIMEOUT || event == NIN_BALLOONUSERCLICK);
        if ((message == WM_TIMER || finished) && state) {
            uint32_t token = (uint32_t)GetWindowLongPtrW(window, GWLP_USERDATA);
            uint32_t command = (uint32_t)GetWindowLongPtrW(window, NOTICE_COMMAND);
            Host *owner = notification_owner(token);
            bool activated = message == NOTICE_MESSAGE && event == NIN_BALLOONUSERCLICK &&
                command && owner && owner->notification == window;
            detach_notification(window);
            DestroyWindow(window);
            // The token still has to resolve after reentrant shell cleanup.
            if (activated) post(token, UI_COMMAND, command, 0, NULL);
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

static int notify_windows(Host *h, uint32_t command, const char *title, const char *message) {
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
    static const wchar_t class_name[] = L"CarrotRadishBalloonHostV2";
    HINSTANCE module = GetModuleHandleW(NULL);
    WNDCLASSW cls = {0};
    cls.lpfnWndProc = notification_proc;
    cls.cbWndExtra = NOTICE_EXTRA;
    cls.hInstance = module;
    cls.lpszClassName = class_name;
    if (!RegisterClassW(&cls)) {
        WNDCLASSW found;
        if (GetLastError() != ERROR_CLASS_ALREADY_EXISTS || !GetClassInfoW(module, class_name, &found) ||
            found.lpfnWndProc != notification_proc || found.cbWndExtra != cls.cbWndExtra)
            return fail("Cannot register the Windows notification window");
    }
    HWND window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class_name, L"", WS_POPUP,
        0, 0, 0, 0, NULL, NULL, module, (void *)(uintptr_t)h->token);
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
    SetWindowLongPtrW(window, NOTICE_COMMAND, (LONG_PTR)command);
    SetWindowLongPtrW(window, NOTICE_STATE, 1);
    HWND previous = h->notification;
    h->notification = window;
    if (previous) {
        detach_notification(previous);
        DestroyWindow(previous);
    }
    if (h->notification == window) {
        icon.uVersion = NOTIFYICON_VERSION_4;
        if (Shell_NotifyIconW(NIM_SETVERSION, &icon) && h->notification == window)
            SetWindowLongPtrW(window, NOTICE_STATE, NOTIFYICON_VERSION_4);
    }
    return 1;
}


static int notify_platform(Host *h, const char *title, const char *message) {
    return notify_windows(h, 0, title, message);
}
