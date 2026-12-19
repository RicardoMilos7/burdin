// Win32 implementation of the private native-window vtable. Included only
// on Windows by carrot_window.c; uses Windows system libraries only.
#ifndef CARROT_WINDOW_HOST_WIN32_H
#define CARROT_WINDOW_HOST_WIN32_H

#include "window_state.h"

// Expose the Windows 8 pointer declarations even with older SDK default
// target macros. GetPointerTouchInfo is still resolved at runtime.
#if !defined(_WIN32_WINNT) || _WIN32_WINNT < 0x0602
#undef _WIN32_WINNT
#define _WIN32_WINNT 0x0602
#endif
#if defined(WINVER) && WINVER < 0x0602
#undef WINVER
#define WINVER 0x0602
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <windowsx.h>
#include <shellapi.h>
#include <winreg.h>
#include <xinput.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>

#define CW_WIN32_STANDARD_DPI 96u
#define CW_WIN32_MAX_EXTENT 32768
#define CW_WIN32_QUEUE_CAPACITY 256u
#define CW_WIN32_PUMP_BUDGET 64u
#define CW_WIN32_DROP_PATHS 256u
#define CW_WIN32_DROP_BYTES ((size_t)1024 * 1024)
#define CW_WIN32_DROP_QUEUE_BYTES ((size_t)4 * 1024 * 1024)
#define CW_WIN32_TOUCH_LIMIT 64u
static const wchar_t cw_win32_class[] = L"Carrot.NativeWindow.1";

typedef struct CwWin32Loop CwWin32Loop;
typedef struct CwWin32Dialog CwWin32Dialog;
typedef struct CwWin32Tray CwWin32Tray;
typedef struct CwWin32Target CwWin32Target;
typedef struct CwWin32Drop {
    uint64_t window;
    size_t count, used, capacity, file, offset;
    uint32_t offsets[CW_WIN32_DROP_PATHS];
    char paths[];
} CwWin32Drop;

typedef struct CwWin32Queued {
    CwEvent event;
    CwWin32Drop *drop; // owned whole batch, only on CW_DROP_BEGIN
} CwWin32Queued;

typedef struct CwWin32Touch { UINT32 native; uint32_t id; int x, y; } CwWin32Touch;
typedef struct CwWin32Window {
    struct CwWin32Window *next;
    CwWin32Loop *loop;
    uint64_t token;
    HWND hwnd;
    UINT dpi;
    int min_width, min_height, max_width, max_height;
    int pointer_x, pointer_y;
    CwWin32Touch touches[CW_WIN32_TOUCH_LIMIT];
    size_t touch_count;
    ULONGLONG touch_recent;
    unsigned buttons;
    uint16_t high_surrogate;
    int tracking, ready, destroying, accepts_drops;
    int ime_mode, ime_preedit;
    RECT ime_rect;
    HCURSOR cursor;
    int cursor_hidden, cursor_grab, cursor_clipped;
    unsigned cursor_suspend;
    RECT cursor_clip;
    int fullscreen, native_dying, initial_maximize;
    DWORD windowed_style;
    WINDOWPLACEMENT windowed_placement;
    RECT windowed_rect;
    struct CwWin32Window *modal_parent;
    unsigned modal_children;
    int modal_active, modal_restore_enabled;
    uint8_t *frame;
    size_t frame_capacity;
    int frame_width, frame_height;
    int dark, resizable; // dark: last reported value, -1 unknown
    CwHitMap hits;
    CwDrag drag;
    CwWin32Target *target;
    CwWin32Tray *tray;
} CwWin32Window;

// Resolve these optionally: linking the symbols by name makes the whole
// executable fail to start on systems without the newer User32 DPI APIs.
typedef DPI_AWARENESS_CONTEXT (WINAPI *CwWin32SetDpiContext)(DPI_AWARENESS_CONTEXT);
typedef UINT (WINAPI *CwWin32WindowDpi)(HWND);
typedef UINT (WINAPI *CwWin32SystemDpi)(void);
typedef BOOL (WINAPI *CwWin32AdjustDpi)(LPRECT, DWORD, BOOL, DWORD, UINT);
typedef BOOL (WINAPI *CwWin32TouchInfo)(UINT32, POINTER_TOUCH_INFO *);
typedef DWORD (WINAPI *CwWin32GamepadGet)(DWORD, XINPUT_STATE *);
typedef DWORD (WINAPI *CwWin32GamepadCaps)(DWORD, DWORD, XINPUT_CAPABILITIES *);
typedef LSTATUS (WINAPI *CwWin32RegGetValueW)(HKEY, LPCWSTR, LPCWSTR, DWORD, LPDWORD, PVOID, LPDWORD);
#include "win32_rumble.h"
typedef struct CwWin32Pad {
    DWORD packet;
    uint32_t buttons;
    double axes[6];
    ULONGLONG next_probe;
    int connected;
} CwWin32Pad;

struct CwWin32Loop {
    HINSTANCE instance;
    DWORD owner;
    CwWin32Window *windows, *poll_from;
    CwWin32SetDpiContext set_context;
    CwWin32WindowDpi window_dpi;
    CwWin32SystemDpi system_dpi;
    CwWin32AdjustDpi adjust_dpi;
    DPI_AWARENESS_CONTEXT context;
    CwWin32TouchInfo touch_info;
    uint32_t next_touch;
    CwWin32GamepadGet gamepad_get;
    CwWin32GamepadCaps gamepad_caps;
    CwWin32RumbleSet gamepad_set;
    HMODULE gamepad_library;
    CwWin32Window *gamepad_owner;
    CwWin32Pad gamepads[XUSER_MAX_COUNT];
    CwWin32Rumble rumbles[XUSER_MAX_COUNT];
    ULONGLONG gamepad_sample_at, rumble_probe_at;
    CwWin32Queued events[CW_WIN32_QUEUE_CAPACITY];
    size_t event_head, event_count;
    CwWin32Drop *active_drop;
    size_t drop_memory;
    CwWin32Dialog *dialogs;
    int overflowed, ole, ole_tried;
};

static int cw_win32_owner(const CwWin32Loop *loop) {
    if (!loop || loop->owner != GetCurrentThreadId())
        return cw_fail("Win32 window operation requires the event loop's owner thread");
    return 1;
}

static CwWin32Window *cw_win32_live(CwWin32Loop *loop, CwWin32Window *window) {
    if (!cw_win32_owner(loop)) return NULL;
    if (!window || window->loop != loop || !window->hwnd || window->destroying) {
        cw_fail("Win32 window is closed or belongs to another event loop");
        return NULL;
    }
    return window;
}

#include "win32_clipboard.h"
#include "win32_image.h"

static DPI_AWARENESS_CONTEXT cw_win32_enter_dpi(CwWin32Loop *loop) {
    return loop->context ? loop->set_context(loop->context) : NULL;
}

static void cw_win32_leave_dpi(CwWin32Loop *loop, DPI_AWARENESS_CONTEXT previous) {
    if (previous) loop->set_context(previous);
}

static UINT cw_win32_dpi(CwWin32Window *window) {
    UINT dpi = window->loop->window_dpi ? window->loop->window_dpi(window->hwnd) : 0;
    return dpi ? dpi : window->dpi;
}

static int cw_win32_adjust(CwWin32Window *window, RECT *rect, DWORD style, DWORD ex_style) {
    CwWin32Loop *loop = window->loop;
    if (loop->adjust_dpi && loop->adjust_dpi(rect, style, FALSE, ex_style, window->dpi)) return 1;
    return AdjustWindowRectEx(rect, style, FALSE, ex_style) != 0;
}

static int cw_win32_extent(int width, int height) {
    return width > 0 && width <= CW_WIN32_MAX_EXTENT && height > 0 && height <= CW_WIN32_MAX_EXTENT;
}

// Config sizes and constraints are logical; the live size and software
// framebuffer APIs take physical pixels. Keep their common extent bound.
static int cw_win32_pixels(int logical, UINT dpi) {
    if (logical <= 0) return 0;
    int64_t pixels = ((int64_t)logical * dpi + CW_WIN32_STANDARD_DPI / 2) / CW_WIN32_STANDARD_DPI;
    if (pixels < 1) return 1;
    return pixels > CW_WIN32_MAX_EXTENT ? CW_WIN32_MAX_EXTENT : (int)pixels;
}

static void cw_win32_clamp(CwWin32Window *window, int *width, int *height) {
    int min_width = cw_win32_pixels(window->min_width, window->dpi);
    int min_height = cw_win32_pixels(window->min_height, window->dpi);
    int max_width = cw_win32_pixels(window->max_width, window->dpi);
    int max_height = cw_win32_pixels(window->max_height, window->dpi);
    if (*width < min_width) *width = min_width;
    if (*height < min_height) *height = min_height;
    if (max_width && *width > max_width) *width = max_width;
    if (max_height && *height > max_height) *height = max_height;
}

static int cw_win32_outer_size(CwWin32Window *window, int width, int height,
                               DWORD style, DWORD ex_style, int *out_width, int *out_height) {
    RECT rect = {0, 0, width, height};
    if (!cw_win32_adjust(window, &rect, style, ex_style)) return 0;
    int64_t outer_width = (int64_t)rect.right - rect.left;
    int64_t outer_height = (int64_t)rect.bottom - rect.top;
    if (outer_width <= 0 || outer_width > INT_MAX || outer_height <= 0 || outer_height > INT_MAX) return 0;
    *out_width = (int)outer_width;
    *out_height = (int)outer_height;
    return 1;
}

static int cw_win32_client(CwWin32Window *window, int *width, int *height) {
    RECT rect;
    if (!GetClientRect(window->hwnd, &rect)) return 0;
    // GetClientRect returns a rect with origin (0, 0), in client pixels.
    *width = rect.right;
    *height = rect.bottom;
    return 1;
}

static wchar_t *cw_win32_title_text(const char *text) {
    int length = text ? MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, -1, NULL, 0) : 0;
    if (length <= 0 || length > 32768) {
        cw_fail("Win32 window title must be valid UTF-8 and at most 32767 UTF-16 units");
        return NULL;
    }
    wchar_t *wide = malloc((size_t)length * sizeof(*wide));
    if (!wide) { cw_fail("Cannot allocate Win32 window title"); return NULL; }
    if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, -1, wide, length)) {
        free(wide);
        cw_fail("Cannot convert Win32 window title to UTF-16");
        return NULL;
    }
    return wide;
}

static int cw_win32_enqueue(CwWin32Window *window, CwEvent event, CwWin32Drop *drop) {
    if (!window->ready || window->destroying) return 0;
    CwWin32Loop *loop = window->loop;
    event.window = window->token;
    if (drop && sizeof(*drop) + drop->capacity > CW_WIN32_DROP_QUEUE_BYTES - loop->drop_memory) return 0;
    if (!drop && loop->event_count && (event.kind == CW_REDRAW || event.kind == CW_MOTION ||
                                       event.kind == CW_RESIZED || event.kind == CW_MOVED ||
                                       (event.kind == CW_TOUCH && event.a == 1))) {
        size_t tail = (loop->event_head + loop->event_count - 1) % CW_WIN32_QUEUE_CAPACITY;
        CwEvent *previous = &loop->events[tail].event;
        if (previous->window == event.window && previous->kind == event.kind &&
            (event.kind != CW_TOUCH || (previous->a == event.a && previous->code == event.code))) {
            loop->events[tail].event = event;
            return 1;
        }
    }
    // Synchronous/native-modal messages can arrive even outside poll. Bound
    // memory, but report overflow after draining; never silently drop keys.
    if (loop->event_count == CW_WIN32_QUEUE_CAPACITY) {
        if (!drop) loop->overflowed = 1;
        return 0;
    }
    loop->events[(loop->event_head + loop->event_count++) % CW_WIN32_QUEUE_CAPACITY] = (CwWin32Queued){event, drop};
    if (drop) loop->drop_memory += sizeof(*drop) + drop->capacity;
    return 1;
}

static void cw_win32_queue(CwWin32Window *window, CwEvent event) {
    cw_win32_enqueue(window, event, NULL);
}

static void cw_win32_free_drop(CwWin32Loop *loop, CwWin32Drop *drop) {
    if (drop) {
        loop->drop_memory -= sizeof(*drop) + drop->capacity;
        free(drop);
    }
}

static void cw_win32_forget_events(CwWin32Loop *loop, uint64_t token, int drops_only) {
    if (loop->active_drop && loop->active_drop->window == token) {
        cw_win32_free_drop(loop, loop->active_drop);
        loop->active_drop = NULL;
    }
    size_t kept = 0;
    for (size_t i = 0; i < loop->event_count; ++i) {
        size_t from = (loop->event_head + i) % CW_WIN32_QUEUE_CAPACITY;
        const CwWin32Queued *queued = &loop->events[from];
        if (queued->event.window == token && (!drops_only || queued->drop)) {
            cw_win32_free_drop(loop, queued->drop);
        } else {
            loop->events[(loop->event_head + kept++) % CW_WIN32_QUEUE_CAPACITY] = *queued;
        }
    }
    loop->event_count = kept;
}

static int cw_win32_add_drop(CwWin32Drop **batch, const wchar_t *path, int length) {
    int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, path, length, NULL, 0, NULL, NULL);
    CwWin32Drop *drop = *batch;
    if (bytes <= 0 || drop->count >= CW_WIN32_DROP_PATHS || (size_t)bytes >= CW_WIN32_DROP_BYTES - drop->used)
        return 0;
    size_t required = drop->used + (size_t)bytes + 1;
    if (required > drop->capacity) {
        size_t capacity = drop->capacity ? drop->capacity : 256;
        while (capacity < required) capacity *= 2;
        drop = realloc(drop, sizeof(*drop) + capacity);
        if (!drop) return 0;
        drop->capacity = capacity;
        *batch = drop;
    }
    char *dest = drop->paths + drop->used;
    if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, path, length, dest, bytes, NULL, NULL) != bytes) return 0;
    dest[bytes] = 0;
    drop->offsets[drop->count++] = (uint32_t)drop->used;
    drop->used = required;
    return 1;
}

// Copy a whole batch out of a borrowed HDROP. All or nothing.
static int cw_win32_copy_drop(CwWin32Window *window, HDROP handle, POINT point, int in_client) {
    int queued = 0;
    CwWin32Drop *batch = NULL;
    wchar_t *path = NULL;
    size_t units = 0;
    if (!window->accepts_drops || window->destroying) goto finish;
    UINT count = DragQueryFileW(handle, 0xffffffffu, NULL, 0);
    if (!count || count > CW_WIN32_DROP_PATHS) goto finish;
    batch = calloc(1, sizeof(*batch));
    if (!batch) goto finish;
    batch->window = window->token;
    for (UINT i = 0; i < count; ++i) {
        UINT length = DragQueryFileW(handle, i, NULL, 0);
        if (!length || length > 32767) goto finish;
        if ((size_t)length + 1 > units) {
            units = (size_t)length + 1;
            wchar_t *grown = realloc(path, units * sizeof(*path));
            if (!grown) goto finish;
            path = grown;
        }
        if (DragQueryFileW(handle, i, path, length + 1) != length || path[length] != 0 ||
            !cw_win32_add_drop(&batch, path, (int)length)) goto finish;
    }
    // Publish one queue marker only after every path was copied. A batch can
    // outlive the HDROP and contain more events than the fixed input ring.
    queued = cw_win32_enqueue(window, (CwEvent){.kind = CW_DROP_BEGIN, .a = (int)count, .b = in_client,
        .x = point.x, .y = point.y}, batch);
    if (queued) batch = NULL;
finish:
    free(path);
    free(batch);
    return queued;
}

static void cw_win32_receive_drop(CwWin32Window *window, HDROP handle) {
    if (!handle) return;
    POINT point = {0};
    int in_client = DragQueryPoint(handle, &point) != 0;
    cw_win32_copy_drop(window, handle, point, in_client);
    DragFinish(handle);
}

#include "win32_drop_target.h"

static void cw_win32_stop_drops(CwWin32Window *window) {
    if (!window->accepts_drops || !window->hwnd) return;
    HWND hwnd = window->hwnd;
    window->accepts_drops = 0;
    cw_drag_end(&window->drag);
    if (window->target) {
        window->target->window = NULL;
        RevokeDragDrop(hwnd);
        IDropTarget_Release(&window->target->face);
        window->target = NULL;
        return;
    }
    DragAcceptFiles(hwnd, FALSE);
    // Retire handles from messages already posted to this HWND. The native
    // drop has not been copied into our queue until its WndProc handles it.
    MSG message;
    while (window->hwnd == hwnd && PeekMessageW(&message, hwnd, WM_DROPFILES, WM_DROPFILES, PM_REMOVE)) {
        if (message.message == WM_QUIT) { PostQuitMessage((int)message.wParam); break; }
        if (message.wParam) DragFinish((HDROP)message.wParam);
    }
}

static void cw_win32_drop_next(CwWin32Loop *loop, CwEvent *out) {
    CwWin32Drop *drop = loop->active_drop;
    if (drop->file == drop->count) {
        *out = (CwEvent){.window = drop->window, .kind = CW_DROP_END};
        cw_win32_free_drop(loop, drop);
        loop->active_drop = NULL;
        return;
    }
    size_t start = drop->offsets[drop->file];
    size_t end = (drop->file + 1 == drop->count ? drop->used : drop->offsets[drop->file + 1]) - 1;
    size_t from = start + drop->offset;
    size_t length = end - from;
    if (length >= sizeof(out->text)) {
        length = sizeof(out->text) - 1;
        // Each fragment is independently valid UTF-8 at the Carrot boundary.
        while (((unsigned char)drop->paths[from + length] & 0xc0) == 0x80) --length;
    }
    int more = from + length < end;
    *out = (CwEvent){.window = drop->window, .kind = CW_DROP_FILE, .a = more, .length = length};
    memcpy(out->text, drop->paths + from, length);
    if (more) drop->offset += length;
    else { ++drop->file; drop->offset = 0; }
}

static uint32_t cw_win32_modifiers(void) {
    return (GetKeyState(VK_SHIFT) < 0 ? 1u : 0u) |
           (GetKeyState(VK_CONTROL) < 0 ? 2u : 0u) |
           (GetKeyState(VK_MENU) < 0 ? 4u : 0u) |
           (GetKeyState(VK_LWIN) < 0 || GetKeyState(VK_RWIN) < 0 ? 8u : 0u) |
           (GetKeyState(VK_CAPITAL) & 1 ? 16u : 0u) |
           (GetKeyState(VK_NUMLOCK) & 1 ? 32u : 0u);
}

static void cw_win32_key(CwWin32Window *window, int down, WPARAM wparam, LPARAM lparam) {
    uint32_t bits = (uint32_t)lparam;
    uint32_t code = (uint32_t)wparam;
    uint32_t scan = (bits >> 16) & 0xffu;
    int extended = (bits & (1u << 24)) != 0;
    if (code == VK_SHIFT) code = scan == 0x36 ? VK_RSHIFT : VK_LSHIFT;
    if (code == VK_CONTROL) code = extended ? VK_RCONTROL : VK_LCONTROL;
    if (code == VK_MENU) code = extended ? VK_RMENU : VK_LMENU;
    cw_win32_queue(window, (CwEvent){.kind = CW_KEY, .a = down, .b = down && (bits & (1u << 30)),
        .modifiers = cw_win32_modifiers(), .code = code, .scan = scan | (extended ? 0xe000u : 0u)});
}

static void cw_win32_scalar(CwWin32Window *window, uint32_t scalar) {
    // Control keys are already sent as keyboard events, not inserted as text.
    if (scalar < 0x20 || (scalar >= 0x7f && scalar < 0xa0)) return;
    if (scalar > 0x10ffff || (scalar >= 0xd800 && scalar <= 0xdfff)) scalar = 0xfffd;
    CwEvent event = {.kind = CW_TEXT};
    if (scalar <= 0x7f) {
        event.text[0] = (char)scalar;
        event.length = 1;
    } else if (scalar <= 0x7ff) {
        event.text[0] = (char)(0xc0 | (scalar >> 6));
        event.text[1] = (char)(0x80 | (scalar & 0x3f));
        event.length = 2;
    } else if (scalar <= 0xffff) {
        event.text[0] = (char)(0xe0 | (scalar >> 12));
        event.text[1] = (char)(0x80 | ((scalar >> 6) & 0x3f));
        event.text[2] = (char)(0x80 | (scalar & 0x3f));
        event.length = 3;
    } else {
        event.text[0] = (char)(0xf0 | (scalar >> 18));
        event.text[1] = (char)(0x80 | ((scalar >> 12) & 0x3f));
        event.text[2] = (char)(0x80 | ((scalar >> 6) & 0x3f));
        event.text[3] = (char)(0x80 | (scalar & 0x3f));
        event.length = 4;
    }
    cw_win32_queue(window, event);
}

static void cw_win32_utf16(CwWin32Window *window, uint16_t unit) {
    uint32_t high = window->high_surrogate;
    window->high_surrogate = 0;
    if (unit >= 0xdc00 && unit <= 0xdfff && high) {
        cw_win32_scalar(window, 0x10000 + ((high - 0xd800) << 10) + (unit - 0xdc00));
        return;
    }
    if (high) cw_win32_scalar(window, 0xfffd);
    if (unit >= 0xd800 && unit <= 0xdbff) window->high_surrogate = unit;
    else cw_win32_scalar(window, unit);
}

static void cw_win32_button(CwWin32Window *window, int button, int down, LPARAM position) {
    int x = GET_X_LPARAM(position), y = GET_Y_LPARAM(position);
    window->pointer_x = x;
    window->pointer_y = y;
    unsigned mask = 1u << (button - 1);
    if (down) {
        if (!window->buttons) SetCapture(window->hwnd);
        window->buttons |= mask;
    } else {
        window->buttons &= ~mask;
        if (!window->buttons && GetCapture() == window->hwnd) ReleaseCapture();
    }
    cw_win32_queue(window, (CwEvent){.kind = CW_BUTTON, .a = button, .b = down,
        .modifiers = cw_win32_modifiers(), .x = x, .y = y});
}

static void cw_win32_cancel_buttons(CwWin32Window *window) {
    unsigned buttons = window->buttons;
    window->buttons = 0;
    for (int i = 0; i < 5; ++i) if (buttons & (1u << i))
        cw_win32_queue(window, (CwEvent){.kind = CW_BUTTON, .a = i + 1,
            .modifiers = cw_win32_modifiers(), .x = window->pointer_x, .y = window->pointer_y});
}

static int cw_win32_blit(CwWin32Window *window, HDC dc, int width, int height) {
    if (width <= 0 || height <= 0) return 1;
    BITMAPINFO bitmap = {0};
    bitmap.bmiHeader.biSize = sizeof(bitmap.bmiHeader);
    bitmap.bmiHeader.biWidth = window->frame_width;
    bitmap.bmiHeader.biHeight = -window->frame_height; // top-down, like RGBA input
    bitmap.bmiHeader.biPlanes = 1;
    bitmap.bmiHeader.biBitCount = 32;
    bitmap.bmiHeader.biCompression = BI_RGB;
    int lines = StretchDIBits(dc, 0, 0, width, height, 0, 0, window->frame_width, window->frame_height,
                              window->frame, &bitmap, DIB_RGB_COLORS, SRCCOPY);
    return lines != 0 && lines != (int)GDI_ERROR;
}

static void cw_win32_track_limits(CwWin32Window *window, MINMAXINFO *limits) {
    DWORD style = (DWORD)GetWindowLongPtrW(window->hwnd, GWL_STYLE);
    DWORD ex_style = (DWORD)GetWindowLongPtrW(window->hwnd, GWL_EXSTYLE);
    int min_width = cw_win32_pixels(window->min_width, window->dpi);
    int min_height = cw_win32_pixels(window->min_height, window->dpi);
    int max_width = cw_win32_pixels(window->max_width, window->dpi);
    int max_height = cw_win32_pixels(window->max_height, window->dpi);
    int width, height;
    if ((min_width || min_height) && cw_win32_outer_size(window, min_width ? min_width : 1,
            min_height ? min_height : 1, style, ex_style, &width, &height)) {
        if (min_width && width > limits->ptMinTrackSize.x) limits->ptMinTrackSize.x = width;
        if (min_height && height > limits->ptMinTrackSize.y) limits->ptMinTrackSize.y = height;
    }
    if ((max_width || max_height) && cw_win32_outer_size(window, max_width ? max_width : 1,
            max_height ? max_height : 1, style, ex_style, &width, &height)) {
        if (max_width)
            limits->ptMaxTrackSize.x = width > limits->ptMinTrackSize.x ? width : limits->ptMinTrackSize.x;
        if (max_height)
            limits->ptMaxTrackSize.y = height > limits->ptMinTrackSize.y ? height : limits->ptMinTrackSize.y;
    }
}

#include "win32_ime.h"
#include "win32_cursor.h"
#include "win32_manage.h"
#include "win32_touch.h"
#include "win32_gamepad.h"
#include "win32_dialog.h"
#include "win32_tray.h"
#include "win32_frame.h"

static LRESULT CALLBACK cw_win32_proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == WM_NCCREATE) {
        if (!lparam) return FALSE;
        CwWin32Window *window = ((const CREATESTRUCTW *)lparam)->lpCreateParams;
        if (!window) return FALSE;
        SetLastError(ERROR_SUCCESS);
        if (!SetWindowLongPtrW(hwnd, GWLP_USERDATA, (LONG_PTR)window) && GetLastError() != ERROR_SUCCESS)
            return FALSE;
        window->hwnd = hwnd;
    }
    CwWin32Window *window = (CwWin32Window *)GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if (!window) {
        if (message == WM_DROPFILES) {
            if (wparam) DragFinish((HDROP)wparam);
            return 0;
        }
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    switch (message) {
        case WM_CLOSE:
            cw_win32_stop_gamepad_rumbles(window);
            cw_win32_queue(window, (CwEvent){.kind = CW_CLOSE});
            return 0; // the application decides when to destroy the HWND
        case WM_DROPFILES:
            cw_win32_receive_drop(window, (HDROP)wparam);
            return 0;
        case WM_DESTROY:
            cw_win32_stop_drops(window); // OLE needs the HWND alive
            cw_win32_tray_retire(window);
            cw_win32_gamepad_leave(window, !window->destroying);
            cw_win32_touch_cancel(window);
            cw_win32_retire_modality(window);
            break;
        case WM_NCDESTROY:
            cw_win32_gamepad_leave(window, !window->destroying);
            cw_win32_touch_cancel(window);
            cw_win32_retire_modality(window);
            cw_win32_unclip(window);
            cw_win32_stop_drops(window);
            cw_win32_cancel_dialogs(window->loop, window->token);
            cw_win32_forget_events(window->loop, window->token, 1);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            window->hwnd = NULL;
            cw_win32_queue(window, (CwEvent){.kind = CW_DESTROYED});
            break;
        case WM_GETMINMAXINFO:
            if (window->fullscreen) break;
            if (lparam) {
                cw_win32_maximized_area(window, (MINMAXINFO *)lparam);
                cw_win32_track_limits(window, (MINMAXINFO *)lparam);
            }
            return 0;
        case WM_SIZE: {
            if (wparam == SIZE_MINIMIZED) {
                cw_win32_gamepad_leave(window, 1);
                cw_win32_touch_cancel(window);
                cw_win32_unclip(window);
            } else cw_win32_update_clip(window);
            cw_win32_modal_state(window, wparam != SIZE_MINIMIZED && IsWindowVisible(hwnd));
            int width = 0, height = 0;
            if (wparam == SIZE_MINIMIZED || cw_win32_client(window, &width, &height))
                cw_win32_queue(window, (CwEvent){.kind = CW_RESIZED, .a = width, .b = height});
            return 0;
        }
        case WM_MOVE: {
            cw_win32_update_clip(window);
            RECT rect;
            if (GetWindowRect(hwnd, &rect))
                cw_win32_queue(window, (CwEvent){.kind = CW_MOVED, .a = rect.left, .b = rect.top,
                    .x = rect.left, .y = rect.top});
            return 0;
        }
        case WM_DPICHANGED: {
            UINT dpi = LOWORD(wparam);
            if (!dpi || dpi == window->dpi) return 0;
            window->dpi = dpi;
            const RECT *rect = (const RECT *)lparam;
            if (window->fullscreen) cw_win32_fit_monitor(window, rect, 0);
            else if (rect) {
                int64_t width = (int64_t)rect->right - rect->left, height = (int64_t)rect->bottom - rect->top;
                if (width > 0 && width <= INT_MAX && height > 0 && height <= INT_MAX)
                    SetWindowPos(hwnd, NULL, rect->left, rect->top, (int)width, (int)height, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            int width = 0, height = 0;
            cw_win32_client(window, &width, &height);
            cw_win32_queue(window, (CwEvent){.kind = CW_SCALE, .a = width, .b = height,
                .x = (double)dpi / CW_WIN32_STANDARD_DPI});
            return 0;
        }
        case WM_DISPLAYCHANGE:
            if (window->fullscreen) cw_win32_fit_monitor(window, NULL, 0);
            break;
        case WM_SETTINGCHANGE:
            if (lparam && !lstrcmpW((const wchar_t *)lparam, L"ImmersiveColorSet")) cw_win32_check_theme(window);
            break;
        case WM_NCHITTEST: {
            LRESULT hit = DefWindowProcW(hwnd, message, wparam, lparam);
            return hit == HTCLIENT ? cw_win32_hit_test(window, lparam) : hit;
        }
        case WM_NCLBUTTONDBLCLK:
            if (wparam == HTCAPTION && window->hits.count && cw_win32_toggle_zoom(window)) return 0;
            break;
        case WM_SETCURSOR:
            if (!window->destroying && LOWORD(lparam) == HTCLIENT) {
                cw_win32_apply_cursor(window);
                return TRUE;
            }
            break;
        case WM_ACTIVATE:
            if (LOWORD(wparam) == WA_INACTIVE) {
                cw_win32_stop_gamepad_rumbles(window);
                cw_win32_unclip(window);
            } else cw_win32_update_clip(window);
            break;
        case WM_SHOWWINDOW:
            if (!wparam) {
                cw_win32_gamepad_leave(window, 1);
                cw_win32_touch_cancel(window);
            }
            cw_win32_modal_state(window, wparam != 0);
            if (!wparam) cw_win32_unclip(window);
            else cw_win32_update_clip(window);
            break;
        case WM_ACTIVATEAPP:
        case WM_ENABLE:
            if (!wparam) {
                cw_win32_gamepad_leave(window, 1);
                cw_win32_unclip(window);
            }
            else cw_win32_update_clip(window);
            break;
        case WM_ENTERSIZEMOVE:
            window->cursor_suspend |= CW_WIN32_SIZING_CURSOR;
            cw_win32_unclip(window);
            break;
        case WM_EXITSIZEMOVE:
            window->cursor_suspend &= ~CW_WIN32_SIZING_CURSOR;
            cw_win32_update_clip(window);
            break;
        case WM_ENTERMENULOOP:
            window->cursor_suspend |= CW_WIN32_MENU_CURSOR;
            cw_win32_unclip(window);
            break;
        case WM_EXITMENULOOP:
            window->cursor_suspend &= ~CW_WIN32_MENU_CURSOR;
            cw_win32_update_clip(window);
            break;
        case WM_CANCELMODE:
            cw_win32_touch_cancel(window);
            cw_win32_unclip(window);
            break;
        case WM_SETFOCUS:
            cw_win32_update_clip(window);
            cw_win32_place_ime(window, 0);
            cw_win32_queue(window, (CwEvent){.kind = CW_FOCUS, .a = 1});
            return 0;
        case WM_KILLFOCUS:
            cw_win32_gamepad_leave(window, 1);
            cw_win32_touch_cancel(window);
            cw_win32_unclip(window);
            window->high_surrogate = 0;
            cw_win32_clear_preedit(window);
            cw_win32_cancel_buttons(window);
            if (GetCapture() == hwnd) ReleaseCapture();
            cw_win32_queue(window, (CwEvent){.kind = CW_FOCUS});
            return 0;
        case WM_PAINT: {
            PAINTSTRUCT paint = {0};
            HDC dc = BeginPaint(hwnd, &paint);
            if (dc) {
                int width, height;
                if (!window->frame || !cw_win32_client(window, &width, &height) || !cw_win32_blit(window, dc, width, height))
                    FillRect(dc, &paint.rcPaint, GetSysColorBrush(COLOR_WINDOW));
            }
            EndPaint(hwnd, &paint);
            cw_win32_queue(window, (CwEvent){.kind = CW_REDRAW});
            return 0;
        }
        case WM_ERASEBKGND: return 1; // WM_PAINT draws the invalid region
        case WM_KEYDOWN: case WM_KEYUP:
            cw_win32_key(window, message == WM_KEYDOWN, wparam, lparam);
            return 0;
        case WM_SYSKEYDOWN: case WM_SYSKEYUP:
            cw_win32_key(window, message == WM_SYSKEYDOWN, wparam, lparam);
            break; // keep default system commands such as Alt+F4
        case WM_IME_SETCONTEXT:
            if (window->ime_mode == CW_WIN32_EDIT_ACTIVE) lparam &= ~(LPARAM)ISC_SHOWUICOMPOSITIONWINDOW;
            break; // keep the operating system's candidate window
        case WM_IME_STARTCOMPOSITION:
            if (window->ime_mode == CW_WIN32_EDIT_ACTIVE) {
                cw_win32_clear_preedit(window);
                cw_win32_place_ime(window, 0);
                return 0;
            }
            break;
        case WM_IME_COMPOSITION:
            if (window->ime_mode == CW_WIN32_EDIT_ACTIVE) return cw_win32_ime_composing(window, wparam, lparam);
            break;
        case WM_IME_ENDCOMPOSITION:
            cw_win32_clear_preedit(window);
            break;
        case WM_IME_NOTIFY:
            if (wparam == IMN_OPENCANDIDATE) cw_win32_place_ime(window, (DWORD)lparam);
            break;
        case WM_IME_REQUEST:
            if (window->ime_mode == CW_WIN32_EDIT_ACTIVE && wparam == IMR_COMPOSITIONWINDOW && lparam) {
                *(COMPOSITIONFORM *)lparam = cw_win32_composition_form(window);
                return TRUE;
            }
            break;
        case WM_CHAR: cw_win32_utf16(window, (uint16_t)wparam); return 0;
        case WM_UNICHAR:
            if (wparam == UNICODE_NOCHAR) return TRUE;
            window->high_surrogate = 0;
            cw_win32_scalar(window, (uint32_t)wparam);
            return 0;
        case WM_POINTERDOWN: case WM_POINTERUPDATE: case WM_POINTERUP:
        case WM_NCPOINTERUPDATE: case WM_NCPOINTERUP: case WM_POINTERCAPTURECHANGED:
            if (cw_win32_touch_message(window, message, wparam)) return 0;
            break;
        case WM_MOUSEMOVE:
            if (cw_win32_touch_mouse(window)) return 0;
            if (!window->tracking) {
                TRACKMOUSEEVENT track = {.cbSize = sizeof(track), .dwFlags = TME_LEAVE, .hwndTrack = hwnd};
                if (TrackMouseEvent(&track)) {
                    window->tracking = 1;
                    cw_win32_queue(window, (CwEvent){.kind = CW_ENTER});
                }
            }
            window->pointer_x = GET_X_LPARAM(lparam);
            window->pointer_y = GET_Y_LPARAM(lparam);
            cw_win32_queue(window, (CwEvent){.kind = CW_MOTION, .x = window->pointer_x, .y = window->pointer_y});
            return 0;
        case WM_MOUSELEAVE:
            window->tracking = 0;
            cw_win32_queue(window, (CwEvent){.kind = CW_LEAVE});
            return 0;
        case WM_LBUTTONDOWN: case WM_LBUTTONUP:
            if (cw_win32_touch_mouse(window)) return 0;
            cw_win32_button(window, 1, message == WM_LBUTTONDOWN, lparam); return 0;
        case WM_MBUTTONDOWN: case WM_MBUTTONUP:
            if (cw_win32_touch_mouse(window)) return 0;
            cw_win32_button(window, 2, message == WM_MBUTTONDOWN, lparam); return 0;
        case WM_RBUTTONDOWN: case WM_RBUTTONUP:
            if (cw_win32_touch_mouse(window)) return 0;
            cw_win32_button(window, 3, message == WM_RBUTTONDOWN, lparam); return 0;
        case WM_XBUTTONDOWN: case WM_XBUTTONUP:
            if (cw_win32_touch_mouse(window)) return TRUE;
            cw_win32_button(window, GET_XBUTTON_WPARAM(wparam) == XBUTTON1 ? 4 : 5, message == WM_XBUTTONDOWN, lparam);
            return TRUE;
        case WM_CAPTURECHANGED: cw_win32_cancel_buttons(window); break;
        case WM_MOUSEWHEEL: case WM_MOUSEHWHEEL: {
            double lines = (double)GET_WHEEL_DELTA_WPARAM(wparam) / WHEEL_DELTA;
            cw_win32_queue(window, (CwEvent){.kind = CW_WHEEL, .modifiers = cw_win32_modifiers(),
                .x = message == WM_MOUSEHWHEEL ? lines : 0.0, .y = message == WM_MOUSEWHEEL ? lines : 0.0});
            return 0;
        }
        default: break;
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

static int cw_win32_register(HINSTANCE instance) {
    WNDCLASSEXW cls = {.cbSize = sizeof(cls), .style = CS_HREDRAW | CS_VREDRAW,
        .lpfnWndProc = cw_win32_proc, .hInstance = instance,
        .hCursor = LoadCursorW(NULL, MAKEINTRESOURCEW(32512)), .lpszClassName = cw_win32_class};
    if (RegisterClassExW(&cls)) return 1;
    if (GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return cw_fail("RegisterClassExW failed for native Carrot windows");
    // Never use another WndProc on the strength of the class name alone.
    WNDCLASSEXW registered = {.cbSize = sizeof(registered)};
    if (!GetClassInfoExW(instance, cw_win32_class, &registered) || registered.lpfnWndProc != cw_win32_proc)
        return cw_fail("Native Carrot window class name is already in use");
    return 1;
}

static void *cw_win32_open(void) {
    HINSTANCE instance = GetModuleHandleW(NULL);
    if (!instance) { cw_fail("Cannot borrow the Win32 process HINSTANCE"); return NULL; }
    if (!cw_win32_register(instance)) return NULL;
    CwWin32Loop *loop = calloc(1, sizeof(*loop));
    if (!loop) { cw_fail("Cannot allocate Win32 event loop"); return NULL; }
    loop->instance = instance;
    loop->owner = GetCurrentThreadId();
    HMODULE user32 = GetModuleHandleW(L"user32.dll");
    if (user32) {
#define CW_WIN32_SYMBOL(field, name) do { \
        FARPROC address = GetProcAddress(user32, name); \
        _Static_assert(sizeof(loop->field) == sizeof(address), "Win32 function pointer size"); \
        memcpy(&loop->field, &address, sizeof(address)); \
    } while (0)
        CW_WIN32_SYMBOL(set_context, "SetThreadDpiAwarenessContext");
        CW_WIN32_SYMBOL(window_dpi, "GetDpiForWindow");
        CW_WIN32_SYMBOL(system_dpi, "GetDpiForSystem");
        CW_WIN32_SYMBOL(adjust_dpi, "AdjustWindowRectExForDpi");
        CW_WIN32_SYMBOL(touch_info, "GetPointerTouchInfo");
#undef CW_WIN32_SYMBOL
    }
    if (loop->set_context && loop->window_dpi && loop->adjust_dpi) {
        // Opt these windows into per-monitor DPI without changing the app's
        // process or the rest of the caller's UI thread.
        DPI_AWARENESS_CONTEXT old = loop->set_context(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if (old) loop->context = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
        cw_win32_leave_dpi(loop, old);
    }
    cw_win32_load_gamepads(loop);
    return loop;
}

static int cw_win32_resize_window(CwWin32Window *window, int width, int height) {
    cw_win32_clamp(window, &width, &height);
    DWORD style = (DWORD)GetWindowLongPtrW(window->hwnd, GWL_STYLE);
    DWORD ex_style = (DWORD)GetWindowLongPtrW(window->hwnd, GWL_EXSTYLE);
    int outer_width, outer_height;
    return cw_win32_outer_size(window, width, height, style, ex_style, &outer_width, &outer_height) &&
        SetWindowPos(window->hwnd, NULL, 0, 0, outer_width, outer_height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
}

static int cw_win32_dispose(CwWin32Loop *loop, CwWin32Window *window);

static void *cw_win32_create(void *state, const CwConfig *config) {
    CwWin32Loop *loop = state;
    if (!cw_win32_owner(loop)) return NULL;
    if (!config || !cw_win32_extent(config->width, config->height)) {
        cw_fail("Invalid Win32 client dimensions"); return NULL;
    }
    wchar_t *title = cw_win32_title_text(config->title);
    if (!title) return NULL;
    CwWin32Window *window = calloc(1, sizeof(*window));
    if (!window) { free(title); cw_fail("Cannot allocate Win32 window"); return NULL; }
    window->loop = loop;
    window->token = config->token;
    window->min_width = config->min_width;
    window->min_height = config->min_height;
    window->max_width = config->max_width;
    window->max_height = config->max_height;
    window->resizable = (config->flags & 2u) != 0;
    window->dark = cw_win32_dark_mode(loop);
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
    window->dpi = loop->system_dpi ? loop->system_dpi() : 0;
    if (!window->dpi) window->dpi = CW_WIN32_STANDARD_DPI;
    int decorated = (config->flags & 4u) != 0;
    DWORD style = decorated ? WS_OVERLAPPEDWINDOW : WS_POPUP;
    if (!(config->flags & 2u)) style &= ~(WS_THICKFRAME | WS_MAXIMIZEBOX);
    // Absolute position is in virtual-desktop coordinates; scaling it by
    // a single monitor's DPI could move a window to another monitor.
    int x = config->flags & 8u ? config->x : (decorated ? CW_USEDEFAULT : 0);
    int y = config->flags & 8u ? config->y : (decorated ? CW_USEDEFAULT : 0);
    DWORD ex_style = config->flags & 32u ? WS_EX_TOPMOST : 0;
    window->initial_maximize = (config->flags & 16u) != 0;
    int width, height;
    HWND hwnd = NULL;
    int client_width = cw_win32_pixels(config->width, window->dpi);
    int client_height = cw_win32_pixels(config->height, window->dpi);
    cw_win32_clamp(window, &client_width, &client_height);
    if (cw_win32_outer_size(window, client_width, client_height, style, ex_style, &width, &height))
        hwnd = CreateWindowExW(ex_style, cw_win32_class, title, style, x, y, width, height, NULL, NULL, loop->instance, window);
    free(title);
    if (!hwnd) {
        cw_win32_leave_dpi(loop, previous);
        free(window);
        cw_fail("Cannot create a Win32 desktop window");
        return NULL;
    }
    window->dpi = cw_win32_dpi(window);
    // The target monitor is known only after creation. Correct the initial
    // non-client extents for its DPI before making the window visible.
    client_width = cw_win32_pixels(config->width, window->dpi);
    client_height = cw_win32_pixels(config->height, window->dpi);
    cw_win32_clamp(window, &client_width, &client_height);
    if (cw_win32_client(window, &width, &height) && (width != client_width || height != client_height))
        cw_win32_resize_window(window, client_width, client_height);
    window->next = loop->windows;
    loop->windows = window;
    // Configure the hidden HWND before enabling input or showing the popup.
    // The existing fullscreen path captures the windowed frame for restore.
    if ((config->flags & CW_INITIAL_FULLSCREEN) && !cw_win32_fullscreen(window, 1)) {
        cw_win32_dispose(loop, window);
        cw_win32_leave_dpi(loop, previous);
        return NULL;
    }
    window->ready = 1;
    cw_win32_start_drops(window);
    if (config->flags & 1u) {
        ShowWindow(hwnd, window->initial_maximize ? SW_SHOWMAXIMIZED : SW_SHOW);
        window->initial_maximize = 0;
    }
    cw_win32_leave_dpi(loop, previous);
    return window;
}

static int cw_win32_dispose(CwWin32Loop *loop, CwWin32Window *window) {
    if (!cw_win32_owner(loop) || !window || window->loop != loop) return 0;
    window->destroying = 1;
    cw_win32_gamepad_leave(window, 0);
    cw_win32_unclip(window);
    cw_win32_tray_retire(window);
    cw_win32_cancel_dialogs(loop, window->token);
    cw_win32_stop_drops(window);
    if (window->hwnd && !DestroyWindow(window->hwnd) && window->hwnd) {
        // Do not free memory still attached to a live HWND's WndProc.
        window->destroying = 0;
        cw_win32_start_drops(window);
        return cw_fail("Cannot destroy Win32 window");
    }
    CwWin32Window **link = &loop->windows;
    while (*link && *link != window) link = &(*link)->next;
    if (!*link) return cw_fail("Win32 window is not owned by its event loop");
    *link = window->next;
    if (loop->poll_from == window) loop->poll_from = window->next ? window->next : loop->windows;
    cw_win32_forget_events(loop, window->token, 0);
    free(window->frame);
    free(window);
    return 1;
}

static void cw_win32_destroy(void *state, void *window) { cw_win32_dispose(state, window); }

static void cw_win32_close(void *state) {
    CwWin32Loop *loop = state;
    if (!cw_win32_owner(loop)) return;
    // Drain every expiry callback before unloading XInput or freeing its slot.
    for (DWORD i = 0; i < XUSER_MAX_COUNT; ++i) cw_win32_rumble_dispose(&loop->rumbles[i]);
    while (loop->windows) if (!cw_win32_dispose(loop, loop->windows)) return;
    cw_win32_cancel_dialogs(loop, 0);
    if (loop->gamepad_library) FreeLibrary(loop->gamepad_library);
    if (loop->ole) OleUninitialize();
    free(loop);
}

static int cw_win32_metrics(void *state, void *opaque, CwMetrics *out) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, opaque);
    if (!window || !out) return 0;
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
    RECT rect;
    int width, height;
    int ok = cw_win32_client(window, &width, &height) && GetWindowRect(window->hwnd, &rect);
    if (ok) *out = (CwMetrics){width, height, rect.left, rect.top,
        (double)cw_win32_dpi(window) / CW_WIN32_STANDARD_DPI,
        IsWindowVisible(window->hwnd) != 0, IsZoomed(window->hwnd) != 0};
    cw_win32_leave_dpi(loop, previous);
    return ok ? 1 : cw_fail("Cannot query Win32 client geometry");
}

static int cw_win32_dark_mode(void *state) {
    CwWin32Loop *loop = state;
    if (!loop || !cw_win32_owner(loop)) return -1;
    HMODULE library = LoadLibraryW(L"advapi32.dll");
    if (!library) return -1;
    FARPROC address = GetProcAddress(library, "RegGetValueW");
    if (!address) { FreeLibrary(library); return -1; }
    CwWin32RegGetValueW query = NULL;
    _Static_assert(sizeof(query) == sizeof(address), "Win32 registry function pointer size");
    memcpy(&query, &address, sizeof(address));
    DWORD light = 0, size = sizeof(light), type = 0;
    LSTATUS status = query(HKEY_CURRENT_USER,
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        L"AppsUseLightTheme", RRF_RT_REG_DWORD, &type, &light, &size);
    FreeLibrary(library);
    if (status != ERROR_SUCCESS || size != sizeof(light) || type != REG_DWORD) return -1;
    if (light == 0) return 1;
    if (light == 1) return 0;
    return -1;
}

static int cw_win32_wait(void *state, int timeout_ms) {
    CwWin32Loop *loop = state;
    if (!loop || !cw_win32_owner(loop)) return -1;
    if (timeout_ms < 0) {
        cw_fail("Win32 event wait timeout must be nonnegative");
        return -1;
    }
    DWORD result = MsgWaitForMultipleObjects(0, NULL, FALSE, (DWORD)timeout_ms, QS_ALLINPUT);
    if (result == WAIT_OBJECT_0) return 1;
    if (result == WAIT_TIMEOUT) return 0;
    cw_fail("Win32 message wait failed");
    return -1;
}

static int cw_win32_handles(void *state, void *opaque, uint64_t out[4]) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, opaque);
    if (!window || !out) return 0;
    out[0] = (uint64_t)(uintptr_t)window->hwnd;
    out[1] = (uint64_t)(uintptr_t)loop->instance;
    out[2] = out[3] = 0;
    return 1;
}

static int cw_win32_title(void *state, void *opaque, const char *text) {
    CwWin32Window *window = cw_win32_live(state, opaque);
    if (!window) return 0;
    wchar_t *title = cw_win32_title_text(text);
    if (!title) return 0;
    int ok = SetWindowTextW(window->hwnd, title) != 0;
    free(title);
    return ok ? 1 : cw_fail("Cannot set Win32 window title");
}

static int cw_win32_size(void *state, void *opaque, int width, int height) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, opaque);
    if (!window) return 0;
    if (!cw_win32_extent(width, height)) return cw_fail("Invalid Win32 client dimensions");
    if (window->fullscreen) return cw_fail("Leave Win32 borderless fullscreen before resizing the window");
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
    window->dpi = cw_win32_dpi(window);
    int ok = cw_win32_resize_window(window, width, height);
    cw_win32_leave_dpi(loop, previous);
    return ok ? 1 : cw_fail("Cannot resize Win32 window");
}

static int cw_win32_visible(void *state, void *opaque, int visible) {
    CwWin32Window *window = cw_win32_live(state, opaque);
    if (!window) return 0;
    if (!visible) cw_win32_unclip(window);
    // ShowWindow returns the *previous* visibility, not success.
    ShowWindow(window->hwnd, visible ? (window->initial_maximize ? SW_SHOWMAXIMIZED : SW_SHOW) : SW_HIDE);
    if (visible) window->initial_maximize = 0;
    return 1;
}

static int cw_win32_present(void *state, void *opaque, int width, int height,
                            const uint8_t *rgba, size_t length) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, opaque);
    if (!window) return 0;
    if (!cw_win32_extent(width, height) || !rgba || (size_t)width > SIZE_MAX / 4 / (size_t)height ||
        length != (size_t)width * (size_t)height * 4 || length > (size_t)256 * 1024 * 1024)
        return cw_fail("Invalid Win32 RGBA framebuffer dimensions or length");
    if (length > window->frame_capacity) {
        uint8_t *grown = realloc(window->frame, length);
        if (!grown) return cw_fail("Cannot allocate Win32 software framebuffer");
        window->frame = grown;
        window->frame_capacity = length;
    }
    // Retain a copy for WM_PAINT after occlusion. Opaque native hosts
    // composite straight RGBA over black; the top-down GDI DIB consumes BGRX.
    for (size_t i = 0; i < length; i += 4) {
        unsigned alpha = rgba[i + 3];
        window->frame[i] = (uint8_t)((rgba[i + 2] * alpha + 127) / 255);
        window->frame[i + 1] = (uint8_t)((rgba[i + 1] * alpha + 127) / 255);
        window->frame[i + 2] = (uint8_t)((rgba[i] * alpha + 127) / 255);
        window->frame[i + 3] = 0;
    }
    window->frame_width = width;
    window->frame_height = height;
    if (!IsWindowVisible(window->hwnd) || IsIconic(window->hwnd)) return 1;
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
    int client_width, client_height;
    int ok = cw_win32_client(window, &client_width, &client_height);
    if (ok && client_width && client_height) {
        // Present immediately without invalidating the window: a synthetic
        // redraw notification after present could cause a repaint loop.
        HDC dc = GetDC(window->hwnd);
        ok = dc && cw_win32_blit(window, dc, client_width, client_height);
        if (dc) ReleaseDC(window->hwnd, dc);
    }
    cw_win32_leave_dpi(loop, previous);
    return ok ? 1 : cw_fail("Win32 GDI software presentation failed");
}

// OLE delivers drags through hidden windows of this apartment, and each tray
// has its own. A thread with native windows is their message loop, so once the
// application's windows are idle the remaining ones get a turn.
static int cw_win32_pump_others(void) {
    MSG message;
    if (!PeekMessageW(&message, NULL, 0, 0, PM_REMOVE)) return 0;
    if (message.message == WM_QUIT) {
        PostQuitMessage((int)message.wParam);
        return 0;
    }
    TranslateMessage(&message);
    DispatchMessageW(&message);
    return 1;
}

static int cw_win32_pump(CwWin32Loop *loop) {
    CwWin32Window *first = loop->poll_from ? loop->poll_from : loop->windows;
    if (!first) return 0;
    CwWin32Window *window = first;
    do {
        CwWin32Window *next = window->next ? window->next : loop->windows;
        MSG message;
        if (window->hwnd && PeekMessageW(&message, window->hwnd, 0, 0, PM_REMOVE)) {
            loop->poll_from = next;
            if (message.message == WM_QUIT) {
                // PeekMessage retrieves WM_QUIT regardless of the HWND filter.
                // Don't steal another owner of this thread's quit notification.
                PostQuitMessage((int)message.wParam);
                return 0;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
            return 1;
        }
        if (loop->event_count) return 1; // PeekMessage may dispatch sent messages synchronously
        window = next;
    } while (window != first);
    return cw_win32_pump_others();
}

static int cw_win32_poll(void *state, CwEvent *out) {
    CwWin32Loop *loop = state;
    if (!cw_win32_owner(loop)) return -1;
    if (!out) { cw_fail("Missing Win32 event output"); return -1; }
    if (loop->active_drop) {
        cw_win32_check_gamepad_rumbles(loop);
        cw_win32_drop_next(loop, out);
        return 1;
    }
    if (cw_win32_dialog_poll(loop, out)) {
        cw_win32_check_gamepad_rumbles(loop);
        return 1;
    }
    cw_win32_poll_gamepads(loop);
    for (size_t i = 0; !loop->event_count && !loop->overflowed && i < CW_WIN32_PUMP_BUDGET; ++i)
        if (!cw_win32_pump(loop)) break;
    for (CwWin32Window *window = loop->windows; window; window = window->next)
        if (cw_drag_next(&window->drag, window->token, out)) return 1;
    if (loop->event_count) {
        CwWin32Queued *queued = &loop->events[loop->event_head];
        *out = queued->event;
        loop->active_drop = queued->drop;
        queued->drop = NULL;
        loop->event_head = (loop->event_head + 1) % CW_WIN32_QUEUE_CAPACITY;
        --loop->event_count;
        return 1;
    }
    if (loop->overflowed) {
        loop->overflowed = 0;
        cw_fail("Win32 event queue overflowed; input may have been lost");
        return -1;
    }
    return 0;
}

static const CwBackend *cw_win32_backend(void) {
    static const CwBackend backend = {
        .capabilities = CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE |
            CW_CAP_POINTER | CW_CAP_KEYBOARD | CW_CAP_TEXT | CW_CAP_DROP | CW_CAP_CLIPBOARD | CW_CAP_PREEDIT | CW_CAP_DIALOGS | CW_CAP_CURSOR | CW_CAP_MANAGE | CW_CAP_TOUCH | CW_CAP_GAMEPAD |
            CW_CAP_TRAY | CW_CAP_IMAGE | CW_CAP_MESSAGE | CW_CAP_DRAG | CW_CAP_THEME | CW_CAP_HIT_REGIONS,
        .open = cw_win32_open,
        .close = cw_win32_close,
        .create = cw_win32_create,
        .destroy = cw_win32_destroy,
        .metrics = cw_win32_metrics,
        .native = cw_win32_handles,
        .title = cw_win32_title,
        .size = cw_win32_size,
        .visible = cw_win32_visible,
        .present = cw_win32_present,
        .poll = cw_win32_poll,
        .clipboard_get = cw_win32_clipboard_get,
        .clipboard_set = cw_win32_clipboard_set,
        .edit = cw_win32_edit,
        .dialog = cw_win32_dialog,
        .cursor = cw_win32_cursor,
        .manage = cw_win32_manage,
        .gamepad_rumble_supported = cw_win32_gamepad_rumble_supported,
        .gamepad_rumble = cw_win32_gamepad_rumble,
        .dark_mode = cw_win32_dark_mode,
        .geometry = cw_win32_geometry,
        .wait = cw_win32_wait,
        .set_hit_regions = cw_win32_set_hit_regions,
        .image_get = cw_win32_image_get,
        .image_set = cw_win32_image_set,
        .message = cw_win32_message,
        .tray = cw_win32_tray,
    };
    return &backend;
}

#endif
