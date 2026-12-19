// Included by host_win32.h after the live-window validation helpers.
#ifndef CARROT_WINDOW_WIN32_CLIPBOARD_H
#define CARROT_WINDOW_WIN32_CLIPBOARD_H

#define CW_WIN32_CLIPBOARD_BYTES ((size_t)1024 * 1024)
// Input bounded to 1 MiB UTF-8. CF_UNICODETEXT's CRLF can add one UTF-16
// unit per LF; never scan more than that amount plus the terminator.
#define CW_WIN32_CLIPBOARD_UNITS (2 * CW_WIN32_CLIPBOARD_BYTES + 1)

static int cw_win32_clip_error(const char *message) {
    cw_fail(message);
    return -1;
}

static HGLOBAL cw_win32_clip_encode(const char *text, size_t length) {
    if (length > CW_WIN32_CLIPBOARD_BYTES || (length && (!text || memchr(text, 0, length)))) {
        cw_fail("Win32 clipboard text exceeds 1 MiB or contains NUL");
        return NULL;
    }
    int units = length ? MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, (int)length, NULL, 0) : 0;
    if (length && units <= 0) { cw_fail("Win32 clipboard text is not valid UTF-8"); return NULL; }
    size_t extra = 0;
    for (size_t i = 0; i < length; ++i)
        if (text[i] == '\n' && (!i || text[i - 1] != '\r')) ++extra;
    size_t total = (size_t)units + extra;
    HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, (total + 1) * sizeof(wchar_t));
    if (!memory) { cw_fail("Cannot allocate Win32 clipboard text"); return NULL; }
    wchar_t *wide = GlobalLock(memory);
    if (!wide) {
        GlobalFree(memory);
        cw_fail("Cannot lock Win32 clipboard storage");
        return NULL;
    }
    if (units && MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, (int)length, wide, units) != units) {
        GlobalUnlock(memory);
        GlobalFree(memory);
        cw_fail("Cannot convert Win32 clipboard text to UTF-16");
        return NULL;
    }
    // Write CRLF for interop with native clipboard consumers. Work backwards
    // in the moveable block, so expansion does not overwrite unread units.
    wide[total] = 0;
    size_t from = (size_t)units, to = total;
    while (from) {
        wchar_t unit = wide[--from];
        wide[--to] = unit;
        if (unit == L'\n' && (!from || wide[from - 1] != L'\r')) wide[--to] = L'\r';
    }
    GlobalUnlock(memory);
    return memory;
}

// Read/measure/convert one still-owned clipboard handle. A failed operation
// publishes no bytes to the caller, even for unterminated or invalid UTF-16.
static int cw_win32_clip_decode(HGLOBAL memory, char *out, size_t capacity, size_t *written) {
    *written = 0;
    size_t available = GlobalSize(memory) / sizeof(wchar_t);
    if (available > CW_WIN32_CLIPBOARD_UNITS) available = CW_WIN32_CLIPBOARD_UNITS;
    if (!available) return cw_win32_clip_error("Win32 clipboard Unicode storage is empty or invalid");
    const wchar_t *wide = GlobalLock(memory);
    if (!wide) return cw_win32_clip_error("Cannot lock Win32 clipboard Unicode data");
    size_t units = 0, crlf = 0;
    while (units < available && wide[units]) {
        if (wide[units] == L'\n' && units && wide[units - 1] == L'\r') ++crlf;
        ++units;
    }
    int result = -1;
    wchar_t *normalized = NULL;
    if (units == available) {
        cw_fail("Win32 clipboard Unicode text exceeds bounds or lacks its terminator");
        goto done;
    }
    if (!units) { result = 1; goto done; }
    int native_bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)units, NULL, 0, NULL, NULL);
    if (native_bytes <= 0) { cw_fail("Win32 clipboard contains malformed UTF-16"); goto done; }
    size_t bytes = (size_t)native_bytes - crlf;
    if (bytes > CW_WIN32_CLIPBOARD_BYTES || bytes > capacity) {
        cw_fail("Win32 clipboard text exceeds the output capacity or 1 MiB");
        goto done;
    }
    const wchar_t *input = wide;
    if (crlf) {
        size_t count = units - crlf;
        normalized = malloc(count * sizeof(*normalized));
        if (!normalized) { cw_fail("Cannot normalize Win32 clipboard line endings"); goto done; }
        size_t dest = 0;
        for (size_t i = 0; i < units; ++i)
            if (!(wide[i] == L'\r' && i + 1 < units && wide[i + 1] == L'\n')) normalized[dest++] = wide[i];
        input = normalized;
        units = count;
    }
    if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, input, (int)units, out, (int)bytes, NULL, NULL) != (int)bytes) {
        cw_fail("Cannot convert Win32 clipboard text to UTF-8");
        goto done;
    }
    *written = bytes;
    result = 1;
done:
    free(normalized);
    GlobalUnlock(memory);
    return result;
}

static int cw_win32_clipboard_get(void *state, void *owner, char *out, size_t capacity, size_t *written) {
    CwWin32Window *window = cw_win32_live(state, owner);
    if (!window) return -1;
    if (!out || !written) return cw_win32_clip_error("Invalid Win32 clipboard output buffer");
    *written = 0;
    if (!OpenClipboard(window->hwnd)) return cw_win32_clip_error("Win32 clipboard is unavailable or in use");
    int result = 0;
    if (IsClipboardFormatAvailable(CF_UNICODETEXT)) {
        HGLOBAL data = GetClipboardData(CF_UNICODETEXT);
        result = data ? cw_win32_clip_decode(data, out, capacity, written) :
            cw_win32_clip_error("Cannot read Win32 clipboard Unicode data");
    }
    if (!CloseClipboard()) {
        *written = 0;
        return cw_win32_clip_error("Cannot close Win32 clipboard after read");
    }
    return result;
}

static int cw_win32_clipboard_set(void *state, void *owner, const char *text, size_t length) {
    CwWin32Window *window = cw_win32_live(state, owner);
    if (!window) return 0;
    // Validate and allocate first, so invalid input never empties the system clipboard.
    HGLOBAL memory = cw_win32_clip_encode(text, length);
    if (!memory) return 0;
    // In particular, OpenClipboard(NULL) cannot be used with EmptyClipboard
    // here: SetClipboardData requires the live HWND to own the clipboard.
    if (!OpenClipboard(window->hwnd)) {
        GlobalFree(memory);
        return cw_fail("Win32 clipboard is unavailable or in use");
    }
    int transferred = EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, memory);
    int closed = CloseClipboard() != 0;
    // Successful SetClipboardData transfers the moveable block to the OS.
    if (!transferred) {
        GlobalFree(memory);
        return cw_fail("Cannot set Win32 clipboard Unicode text");
    }
    return closed ? 1 : cw_fail("Cannot close Win32 clipboard after write");
}

#endif
