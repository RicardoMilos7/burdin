// Exercise the exact Win32 balloon lifecycle without the Windows shell or a display.
// cc -std=c11 -O2 -Wall -Wextra -Werror tests/windows_notification.c -o notice && ./notice
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#define CALLBACK
#define WM_APP 0x8000
#define WM_NCCREATE 0x81
#define WM_NCDESTROY 0x82
#define WM_TIMER 0x113
#define GWLP_USERDATA (-21)
#define ERROR_CLASS_ALREADY_EXISTS 1410
#define WS_EX_TOOLWINDOW 0x80
#define WS_EX_NOACTIVATE 0x08000000
#define WS_POPUP 0x80000000u
#define NIF_INFO 0x10
#define NIF_ICON 2
#define NIF_MESSAGE 1
#define NIF_TIP 4
#define NIM_ADD 0
#define NIM_DELETE 2
#define NIM_SETVERSION 4
#define NIIF_INFO 1
#define NOTIFYICON_VERSION_4 4
#define NIN_BALLOONHIDE 0x403
#define NIN_BALLOONTIMEOUT 0x404
#define NIN_BALLOONUSERCLICK 0x405
#define LOWORD(n) ((unsigned)(n) & 0xffffu)
#define HIWORD(n) (((unsigned)(n) >> 16) & 0xffffu)
#define MAKEINTRESOURCEW(n) ((const wchar_t *)(uintptr_t)(n))

typedef struct WindowFake *HWND;
typedef void *HINSTANCE;
typedef uintptr_t WPARAM;
typedef intptr_t LONG_PTR, LPARAM, LRESULT;
typedef unsigned UINT;
typedef LRESULT (*WndProc)(HWND, UINT, WPARAM, LPARAM);
typedef struct { WndProc lpfnWndProc; int cbWndExtra; HINSTANCE hInstance; const wchar_t *lpszClassName; } WNDCLASSW;
typedef struct { void *lpCreateParams; } CREATESTRUCTW;
typedef struct {
    unsigned cbSize, uID, uFlags, uCallbackMessage, dwInfoFlags, uVersion;
    HWND hWnd;
    void *hIcon;
    wchar_t szTip[128], szInfoTitle[64], szInfo[256];
} NOTIFYICONDATAW;
struct WindowFake { LONG_PTR owner, marked, command; bool live, timer, icon; };
typedef struct Host { struct Host *next; HWND notification, handle; uint32_t token; } Host;
static Host *hosts;
enum { UI_COMMAND = 42 };
static unsigned posts;
static uint32_t last_token, last_command;
static void post(uint32_t token, uint32_t type, uint32_t command, uint64_t target, const char *text) {
    assert(token && command && type == UI_COMMAND && !target && !text);
    ++posts;
    last_token = token;
    last_command = command;
}
static WNDCLASSW registered;
static struct WindowFake windows[12];
static size_t count;
static unsigned adds, deletes;
static bool timer_error, shell_error, version_error;
static const char *reason;

static HWND native_hwnd(Host *h) { return h->handle; }
static int fail(const char *error) { reason = error; return 0; }
static wchar_t *wide(const char *text) {
    if (*text == '!') return NULL;
    size_t n = strlen(text);
    wchar_t *w = calloc(n + 1, sizeof(*w));
    assert(w);
    for (size_t i = 0; i < n; ++i) w[i] = (unsigned char)text[i];
    return w;
}
static LONG_PTR *window_part(HWND w, int part) {
    if (part == GWLP_USERDATA) return &w->owner;
    assert(part == 0 || part == sizeof(LONG_PTR));
    return part == 0 ? &w->marked : &w->command;
}
static LONG_PTR GetWindowLongPtrW(HWND w, int part) { return *window_part(w, part); }
static void SetWindowLongPtrW(HWND w, int part, LONG_PTR n) { *window_part(w, part) = n; }
static void KillTimer(HWND w, UINT id) { assert(id == 1); w->timer = false; }
static LRESULT DefWindowProcW(HWND w, UINT message, WPARAM p, LPARAM l) {
    (void)w; (void)p; (void)l; return message == WM_NCCREATE;
}
static void DestroyWindow(HWND w) {
    assert(w->live);
    registered.lpfnWndProc(w, WM_NCDESTROY, 0, 0);
    assert(!w->icon && !w->timer && !w->owner && !w->marked && !w->command);
    w->live = false;
}
static bool Shell_NotifyIconW(UINT action, NOTIFYICONDATAW *icon) {
    HWND w = icon->hWnd;
    assert(w->live && icon->uID == 1);
    if (action == NIM_ADD) {
        assert(!w->icon && w->timer && (icon->uFlags & NIF_MESSAGE));
        if (shell_error) return false;
        ++adds;
        return w->icon = true;
    }
    if (action == NIM_SETVERSION) return !version_error && icon->uVersion == 4;
    assert(action == NIM_DELETE && w->icon && !w->marked);
    ++deletes;
    // Shell can report a hide as a direct consequence of deleting the icon.
    registered.lpfnWndProc(w, icon->uCallbackMessage ? icon->uCallbackMessage : WM_APP + 301,
        0, (1 << 16) | NIN_BALLOONUSERCLICK);
    w->icon = false;
    return true;
}
static HINSTANCE GetModuleHandleW(const wchar_t *name) { assert(!name); return &registered; }
static bool RegisterClassW(const WNDCLASSW *cls) {
    if (registered.lpfnWndProc) return false;
    registered = *cls;
    return true;
}
static unsigned GetLastError(void) { return ERROR_CLASS_ALREADY_EXISTS; }
static bool GetClassInfoW(HINSTANCE module, const wchar_t *name, WNDCLASSW *out) {
    assert(module == &registered && !wcscmp(name, registered.lpszClassName));
    *out = registered;
    return true;
}
static HWND CreateWindowExW(unsigned ex, const wchar_t *c, const wchar_t *t, unsigned style, int x, int y,
        int width, int height, HWND owner, void *menu, HINSTANCE module, void *userdata) {
    assert(ex == (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) && style == WS_POPUP && !owner && !menu);
    assert(!width && !height && !x && !y && !*t && c == registered.lpszClassName && module == &registered);
    assert(count < sizeof(windows) / sizeof(*windows));
    HWND w = &windows[count++];
    w->live = true;
    CREATESTRUCTW create = {userdata};
    assert(registered.lpfnWndProc(w, WM_NCCREATE, 0, (LPARAM)&create));
    return w;
}
static UINT SetTimer(HWND w, UINT id, UINT ms, void *callback) {
    assert(id == 1 && ms == 60000 && !callback);
    if (timer_error) return 0;
    w->timer = true;
    return id;
}
static void *LoadIconW(HINSTANCE module, const wchar_t *name) {
    assert(!module && (uintptr_t)name == 32512); return &registered;
}
#include "../native/host_notification_win32.h"

int main(void) {
    struct WindowFake app = {.live = true, .icon = true}; // independent app-owned tray indicator
    Host other = {.handle = &app, .token = 17};
    Host h = {.next = &other, .handle = &app, .token = 23};
    hosts = &h;
    assert(notify_windows(&h, 19, "Title", "First"));
    HWND first = h.notification;
    notification_proc(first, NOTICE_MESSAGE, 0, NIN_BALLOONHIDE); // wrong icon id
    assert(first->live && first->icon);
    version_error = true;
    assert(notify_windows(&other, 27, "Other", "Legacy callback"));
    version_error = false;
    HWND separate = other.notification;
    timer_error = true;
    assert(!notify_platform(&h, "Title", "No timer") && strstr(reason, "cleanup"));
    assert(h.notification == first && first->icon);
    timer_error = false;
    shell_error = true;
    assert(!notify_platform(&h, "Title", "Denied") && strstr(reason, "Shell"));
    assert(h.notification == first && first->live && separate->live);
    shell_error = false;
    assert(notify_windows(&h, 32, "Title", "Replacement"));
    assert(!first->live && !first->icon && adds == 3 && deletes == 1);
    HWND replacement = h.notification;
    notification_proc(first, NOTICE_MESSAGE, 0, (NOTICE_ID << 16) | NIN_BALLOONUSERCLICK);
    notification_proc(replacement, NOTICE_MESSAGE, NOTICE_ID, (2 << 16) | NIN_BALLOONUSERCLICK);
    assert(posts == 0 && replacement->live && separate->live);
    notification_proc(replacement, NOTICE_MESSAGE, 0, (NOTICE_ID << 16) | NIN_BALLOONUSERCLICK);
    assert(!h.notification && !replacement->live && separate->live && app.icon);
    notification_proc(replacement, NOTICE_MESSAGE, 0, (NOTICE_ID << 16) | NIN_BALLOONUSERCLICK);
    assert(posts == 1 && last_token == h.token && last_command == 32);
    notification_proc(separate, NOTICE_MESSAGE, 0, (NOTICE_ID << 16) | NIN_BALLOONUSERCLICK);
    assert(posts == 1 && separate->live);
    notification_proc(separate, NOTICE_MESSAGE, NOTICE_ID, NIN_BALLOONUSERCLICK);
    assert(posts == 2 && last_token == other.token && last_command == 27);
    assert(!other.notification && !separate->live && app.icon);
    assert(notify_windows(&h, 53, "Title", "Timeout"));
    notification_proc(h.notification, WM_TIMER, NOTICE_TIMER, 0);
    assert(posts == 2 && !h.notification);
    assert(notify_platform(&h, "Title", "No action"));
    notification_proc(h.notification, NOTICE_MESSAGE, 0, (NOTICE_ID << 16) | NIN_BALLOONUSERCLICK);
    assert(posts == 2 && !h.notification);
    assert(notify_windows(&h, 45, "Title", "Closing"));
    HWND closed = h.notification;
    h.handle = NULL; // the owner has already gone away
    clear_notification(&h);
    hosts = &other;
    notification_proc(closed, NOTICE_MESSAGE, 0, (NOTICE_ID << 16) | NIN_BALLOONUSERCLICK);
    assert(!h.notification && adds == 6 && deletes == 6 && app.icon && posts == 2);
    assert(!notify_platform(&h, "Title", "Closed") && strstr(reason, "HWND"));
    return 0;
}
