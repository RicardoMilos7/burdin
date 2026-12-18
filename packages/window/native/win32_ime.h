// Win32 input-method composition for a focused application-drawn editor.
// Included in host_win32.h after its window and event-queue helpers.
#ifndef CARROT_WINDOW_WIN32_IME_H
#define CARROT_WINDOW_WIN32_IME_H

#include <imm.h>

#define CW_WIN32_IME_UNITS 1024u

enum { CW_WIN32_EDIT_DEFAULT, CW_WIN32_EDIT_ACTIVE, CW_WIN32_EDIT_DISABLED };

static COMPOSITIONFORM cw_win32_composition_form(const CwWin32Window *window) {
    return (COMPOSITIONFORM){.dwStyle = CFS_POINT,
        .ptCurrentPos = {window->ime_rect.left, window->ime_rect.top}, .rcArea = window->ime_rect};
}

static void cw_win32_place_ime(CwWin32Window *window, DWORD candidates) {
    if (window->ime_mode != CW_WIN32_EDIT_ACTIVE || !window->hwnd || window->destroying) return;
    HWND hwnd = window->hwnd;
    HIMC context = ImmGetContext(hwnd);
    if (!context) return; // the current keyboard layout need not provide an IME
    COMPOSITIONFORM composition = cw_win32_composition_form(window);
    ImmSetCompositionWindow(context, &composition);
    CANDIDATEFORM candidate = {.dwStyle = CFS_EXCLUDE,
        .ptCurrentPos = {window->ime_rect.left, window->ime_rect.bottom}, .rcArea = window->ime_rect};
    if (!candidates) candidates = 1;
    for (DWORD i = 0; i < 32; ++i) if (candidates & (UINT32_C(1) << i)) {
        candidate.dwIndex = i;
        ImmSetCandidateWindow(context, &candidate);
    }
    ImmReleaseContext(hwnd, context);
}

static void cw_win32_clear_preedit(CwWin32Window *window) {
    if (!window->ime_preedit) return;
    window->ime_preedit = 0;
    cw_win32_queue(window, (CwEvent){.kind = CW_PREEDIT, .a = -1, .b = -1});
}

static int cw_win32_ime_text(CwEvent *event, const wchar_t *wide, size_t units) {
    if (!units) { event->length = 0; return 1; }
    if (units > CW_WIN32_IME_UNITS) return 0;
    int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)units, NULL, 0, NULL, NULL);
    if (bytes <= 0 || (size_t)bytes >= sizeof(event->text)) return 0;
    if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)units, event->text, bytes, NULL, NULL) != bytes ||
        memchr(event->text, 0, (size_t)bytes)) return 0;
    event->length = (size_t)bytes;
    return 1;
}

static int cw_win32_ime_offset(const wchar_t *wide, size_t units, LONG cursor, int end) {
    if (cursor < 0 || (size_t)cursor > units) return -1;
    if (cursor && (size_t)cursor < units && wide[cursor] >= 0xdc00 && wide[cursor] <= 0xdfff)
        cursor += end ? 1 : -1;
    if (!cursor) return 0;
    int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, cursor, NULL, 0, NULL, NULL);
    return bytes > 0 ? bytes : -1;
}

static int cw_win32_ime_read(HIMC context, DWORD what, wchar_t out[CW_WIN32_IME_UNITS], size_t *units) {
    LONG bytes = ImmGetCompositionStringW(context, what, NULL, 0);
    if (bytes < 0 || (size_t)bytes > CW_WIN32_IME_UNITS * sizeof(*out) || bytes % (LONG)sizeof(*out)) return 0;
    if (bytes && ImmGetCompositionStringW(context, what, out, (DWORD)bytes) != bytes) return 0;
    *units = (size_t)bytes / sizeof(*out);
    return 1;
}

static void cw_win32_ime_selection(HIMC context, const wchar_t *wide, size_t units, CwEvent *event) {
    LONG caret = ImmGetCompositionStringW(context, GCS_CURSORPOS, NULL, 0);
    event->a = event->b = cw_win32_ime_offset(wide, units, caret, 0);
    uint8_t attributes[CW_WIN32_IME_UNITS];
    if (!units || ImmGetCompositionStringW(context, GCS_COMPATTR, attributes, (DWORD)units) != (LONG)units) return;
    for (size_t i = 0; i < units; ++i) {
        if (attributes[i] != ATTR_TARGET_CONVERTED && attributes[i] != ATTR_TARGET_NOTCONVERTED) continue;
        size_t end = i + 1;
        while (end < units && (attributes[end] == ATTR_TARGET_CONVERTED || attributes[end] == ATTR_TARGET_NOTCONVERTED)) ++end;
        event->a = cw_win32_ime_offset(wide, units, (LONG)i, 0);
        event->b = cw_win32_ime_offset(wide, units, (LONG)end, 1);
        return;
    }
}

static LRESULT cw_win32_ime_composing(CwWin32Window *window, WPARAM wparam, LPARAM lparam) {
    HWND hwnd = window->hwnd;
    HIMC context = ImmGetContext(hwnd);
    if (!context) return DefWindowProcW(hwnd, WM_IME_COMPOSITION, wparam, lparam);
    wchar_t wide[CW_WIN32_IME_UNITS];
    size_t units = 0;
    int fallback = 0;
    if (lparam & GCS_RESULTSTR) {
        CwEvent commit = {.kind = CW_IME_COMMIT};
        if (cw_win32_ime_read(context, GCS_RESULTSTR, wide, &units) && cw_win32_ime_text(&commit, wide, units)) {
            if (commit.length) {
                cw_win32_clear_preedit(window);
                cw_win32_queue(window, commit);
            }
        } else {
            // Do not truncate a large committed string or emit it twice.
            // The default procedure preserves its ordinary WM_CHAR delivery.
            fallback = 1;
            cw_win32_clear_preedit(window);
        }
    }
    if (lparam & (GCS_COMPSTR | GCS_CURSORPOS | GCS_COMPATTR | GCS_COMPCLAUSE)) {
        CwEvent preedit = {.kind = CW_PREEDIT, .a = -1, .b = -1};
        if (cw_win32_ime_read(context, GCS_COMPSTR, wide, &units) && cw_win32_ime_text(&preedit, wide, units) && preedit.length) {
            cw_win32_ime_selection(context, wide, units, &preedit);
            window->ime_preedit = 1;
            cw_win32_queue(window, preedit);
        } else cw_win32_clear_preedit(window);
    } else if (!lparam) {
        cw_win32_clear_preedit(window);
    }
    ImmReleaseContext(hwnd, context);
    if (fallback) return DefWindowProcW(hwnd, WM_IME_COMPOSITION, wparam, lparam);
    return 0; // handled GCS_RESULTSTR ourselves; no duplicate WM_CHAR commit
}

static int cw_win32_edit(void *state, void *owner, int active, double x, double y, double width, double height) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window) return 0;
    HWND hwnd = window->hwnd;
    if (!active) {
        if (window->ime_mode == CW_WIN32_EDIT_DISABLED) return 1;
        // Cancel this window's composition before disassociating its default
        // context. Never disable text services for the application or thread.
        if (GetFocus() == hwnd) {
            HIMC context = ImmGetContext(hwnd);
            if (context) {
                ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
                ImmReleaseContext(hwnd, context);
            }
        }
        if (!ImmAssociateContextEx(hwnd, NULL, 0)) return cw_fail("Cannot disassociate Win32 window IME context");
        cw_win32_clear_preedit(window);
        window->ime_mode = CW_WIN32_EDIT_DISABLED;
        return 1;
    }
    if (!(x >= INT32_MIN && y >= INT32_MIN && width >= 0.0 && height >= 0.0 &&
          x + width <= INT32_MAX && y + height <= INT32_MAX)) return cw_fail("Invalid Win32 IME caret rectangle");
    RECT previous_rect = window->ime_rect;
    int previous_mode = window->ime_mode;
    window->ime_rect = (RECT){(LONG)x, (LONG)y, (LONG)(x + width), (LONG)(y + height)};
    window->ime_mode = CW_WIN32_EDIT_ACTIVE;
    if (previous_mode == CW_WIN32_EDIT_DISABLED && !ImmAssociateContextEx(hwnd, NULL, IACE_DEFAULT)) {
        window->ime_rect = previous_rect;
        window->ime_mode = previous_mode;
        return cw_fail("Cannot restore Win32 window IME context");
    }
    if (GetFocus() == hwnd) {
        DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(loop);
        cw_win32_place_ime(window, 0);
        cw_win32_leave_dpi(loop, previous);
    }
    return 1;
}

#endif
