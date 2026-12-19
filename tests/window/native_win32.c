// Win32 private transport smoke test. Run on a Windows desktop session:
//   cl /nologo /std:c11 /W4 tests\window\native_win32.c user32.lib gdi32.lib shell32.lib imm32.lib ole32.lib uuid.lib
//   native_win32.exe
// Add --replace-clipboard only on a test desktop where replacing the system
// clipboard is OK. A MinGW cross-link is not native runtime verification.
#include "../../packages/window/native/host_win32.h"
#include <assert.h>
#include <shlobj.h>
#include <stdio.h>

_Static_assert(sizeof(void *) == 8, "supported Win32 package targets are 64-bit");
_Static_assert(sizeof(HWND) == 8 && sizeof(HINSTANCE) == 8, "raw handles fit the u64 transport");
_Static_assert(offsetof(CwEvent, x) == 32 && offsetof(CwEvent, text) == 56 && sizeof(CwEvent) == 1080,
    "native event ABI has the fixed 64-bit layout");

static char error[512];
static int cw_fail(const char *message) {
    snprintf(error, sizeof(error), "%s", message);
    return 0;
}

static void drain(const CwBackend *backend, void *loop) {
    CwEvent event;
    int result = 0;
    for (unsigned i = 0; i < 2048; ++i) {
        result = backend->poll(loop, &event);
        if (result != 1) break;
    }
    assert(result == 0);
}

static CwEvent take(const CwBackend *backend, void *loop, uint64_t window, int kind) {
    CwEvent event;
    for (unsigned i = 0; i < 2048 && backend->poll(loop, &event) == 1; ++i)
        if (event.window == window && event.kind == kind) return event;
    fprintf(stderr, "missing Win32 event %d on token %llu: %s\n", kind, (unsigned long long)window, error);
    abort();
}

static HWND hwnd_for(const CwBackend *backend, void *loop, void *window) {
    uint64_t handles[4] = {UINT64_MAX, UINT64_MAX, UINT64_MAX, UINT64_MAX};
    assert(backend->native(loop, window, handles));
    HWND hwnd = (HWND)(uintptr_t)handles[0];
    assert(IsWindow(hwnd));
    assert((HINSTANCE)(uintptr_t)handles[1] == GetModuleHandleW(NULL));
    assert(handles[2] == 0 && handles[3] == 0);
    return hwnd;
}

static void check_blit(const CwBackend *backend, void *loop, void *window) {
    uint8_t rgba[] = {255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 0, 255, 200, 0, 128};
    const uint8_t bgrx[] = {0, 0, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 100, 128, 0};
    assert(!backend->present(loop, window, 0, 2, rgba, sizeof(rgba)));
    assert(!backend->present(loop, window, 2, 2, rgba, sizeof(rgba) - 1));
    assert(!backend->present(loop, window, 32768, 32768, rgba, (size_t)32768 * 32768 * 4));
    assert(backend->present(loop, window, 2, 2, rgba, sizeof(rgba)));
    memset(rgba, 0, sizeof(rgba));
    assert(!memcmp(((CwWin32Window *)window)->frame, bgrx, sizeof(bgrx)));
    // Use the same GDI blitter against an in-memory top-down DIB so color
    // and row orientation are independent of compositor/window occlusion.
    BITMAPINFO bitmap = {0};
    bitmap.bmiHeader.biSize = sizeof(bitmap.bmiHeader);
    bitmap.bmiHeader.biWidth = 2;
    bitmap.bmiHeader.biHeight = -2;
    bitmap.bmiHeader.biPlanes = 1;
    bitmap.bmiHeader.biBitCount = 32;
    bitmap.bmiHeader.biCompression = BI_RGB;
    HDC dc = CreateCompatibleDC(NULL);
    assert(dc);
    void *pixels = NULL;
    HBITMAP image = CreateDIBSection(dc, &bitmap, DIB_RGB_COLORS, &pixels, NULL, 0);
    assert(image && pixels);
    HGDIOBJ old = SelectObject(dc, image);
    assert(old && old != HGDI_ERROR);
    assert(cw_win32_blit(window, dc, 2, 2));
    GdiFlush();
    for (size_t row = 0; row < 2; ++row)
        for (size_t col = 0; col < 2; ++col) {
            size_t i = (row * 2 + col) * 4;
            assert(!memcmp((const uint8_t *)pixels + i, bgrx + i, 3));
        }
    SelectObject(dc, old);
    DeleteObject(image);
    DeleteDC(dc);
}

static void check_clipboard_encoding(void) {
    const char input[] = "Radish \xf0\x9f\x8c\xb1\nReady\r\n";
    const char expected[] = "Radish \xf0\x9f\x8c\xb1\nReady\n";
    char text[64];
    size_t written = 0;
    HGLOBAL memory = cw_win32_clip_encode(input, sizeof(input) - 1);
    assert(memory);
    const wchar_t *wide = GlobalLock(memory);
    assert(wide && !wcscmp(wide, L"Radish \U0001f331\r\nReady\r\n"));
    GlobalUnlock(memory);
    assert(cw_win32_clip_decode(memory, text, 2, &written) == -1 && !written);
    assert(cw_win32_clip_decode(memory, text, sizeof(text), &written) == 1);
    assert(written == sizeof(expected) - 1 && !memcmp(text, expected, written));
    GlobalFree(memory);
    assert(!cw_win32_clip_encode("\xc0\x80", 2));
    assert(!cw_win32_clip_encode("a\0b", 3));
    assert(!cw_win32_clip_encode("small", CW_WIN32_CLIPBOARD_BYTES + 1));
    memory = cw_win32_clip_encode(NULL, 0);
    assert(memory && cw_win32_clip_decode(memory, text, 0, &written) == 1 && !written);
    GlobalFree(memory);

    memory = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 8);
    assert(memory);
    wchar_t *corrupt = GlobalLock(memory);
    assert(corrupt);
    corrupt[0] = (wchar_t)0xd800; // no low surrogate
    GlobalUnlock(memory);
    assert(cw_win32_clip_decode(memory, text, sizeof(text), &written) == -1 && !written);
    corrupt = GlobalLock(memory);
    size_t allocated = GlobalSize(memory) / sizeof(*corrupt);
    assert(corrupt && allocated);
    for (size_t i = 0; i < allocated; ++i) corrupt[i] = L'x'; // no NUL anywhere in the allocation
    GlobalUnlock(memory);
    assert(cw_win32_clip_decode(memory, text, sizeof(text), &written) == -1 && !written);
    GlobalFree(memory);
}

// Opt-in: replaces the actual system clipboard; never run by default.
static void check_live_clipboard(const CwBackend *backend, void *loop, void *owner, void *other) {
    const char greeting[] = "Radish \xf0\x9f\x8c\xb1\nUnicode clipboard";
    char text[128];
    size_t written = 0;
    assert(backend->clipboard_set(loop, owner, greeting, sizeof(greeting) - 1));
    assert(backend->clipboard_get(loop, other, text, sizeof(text), &written) == 1);
    assert(written == sizeof(greeting) - 1 && !memcmp(text, greeting, written));
    assert(!backend->clipboard_set(loop, owner, "a\0b", 3));
    assert(backend->clipboard_get(loop, other, text, sizeof(text), &written) == 1);
    assert(written == sizeof(greeting) - 1 && !memcmp(text, greeting, written));
}

static HDROP make_drop(const wchar_t **paths, size_t count) {
    size_t units = 1; // extra NUL at the end of the sequence
    for (size_t i = 0; i < count; ++i) units += wcslen(paths[i]) + 1;
    HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, sizeof(DROPFILES) + units * sizeof(wchar_t));
    assert(memory);
    DROPFILES *drop = GlobalLock(memory);
    assert(drop);
    drop->pFiles = sizeof(*drop);
    drop->pt.x = 13;
    drop->pt.y = 25;
    drop->fWide = TRUE;
    wchar_t *out = (wchar_t *)(drop + 1);
    for (size_t i = 0; i < count; ++i) {
        size_t length = wcslen(paths[i]) + 1;
        memcpy(out, paths[i], length * sizeof(*out));
        out += length;
    }
    GlobalUnlock(memory);
    return (HDROP)memory;
}

static void check_drops(const CwBackend *backend, void *loop, HWND a, HWND b) {
    wchar_t long_path[520];
    long_path[0] = L'C';
    long_path[1] = L':';
    long_path[2] = L'\\';
    for (size_t i = 3; i < sizeof(long_path) / sizeof(*long_path) - 1; ++i) long_path[i] = L'\u96ea';
    long_path[sizeof(long_path) / sizeof(*long_path) - 1] = 0;
    const wchar_t *batch[] = {L"C:\\Carrot patches\\leaf \U0001f331.txt", long_path, L"C:\\Radish\\last.txt"};
    const wchar_t *other_batch[] = {L"C:\\Radish\\other.txt"};
    // Each synthetic HDROP's lifetime ends in the WndProc. Polling still
    // returns both complete gestures in order and with the right window.
    SendMessageW(b, WM_DROPFILES, (WPARAM)make_drop(batch, 3), 0);
    SendMessageW(a, WM_DROPFILES, (WPARAM)make_drop(other_batch, 1), 0);
    CwEvent event = take(backend, loop, 20, CW_DROP_BEGIN);
    assert(event.a == 3 && event.b == 1 && event.x == 13.0 && event.y == 25.0);
    for (size_t i = 0; i < 3; ++i) {
        wchar_t combined[520];
        size_t written = 0;
        do {
            assert(backend->poll(loop, &event) == 1);
            assert(event.window == 20 && event.kind == CW_DROP_FILE && event.length < sizeof(event.text));
            // Every fragment must be independently decodable, with no
            // splitting in the middle of a multibyte character.
            int units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, event.text, (int)event.length,
                combined + written, (int)(sizeof(combined) / sizeof(*combined) - 1 - written));
            assert(units > 0);
            written += (size_t)units;
        } while (event.a != 0);
        combined[written] = 0;
        assert(!wcscmp(combined, batch[i]));
        if (i == 1) assert(written > 500);
    }
    assert(backend->poll(loop, &event) == 1 && event.kind == CW_DROP_END && event.window == 20);
    assert(backend->poll(loop, &event) == 1 && event.kind == CW_DROP_BEGIN && event.window == 10);
    assert(backend->poll(loop, &event) == 1 && event.kind == CW_DROP_FILE && event.window == 10);
    assert(!strcmp(event.text, "C:\\Radish\\other.txt"));
    assert(backend->poll(loop, &event) == 1 && event.kind == CW_DROP_END && event.window == 10);
    assert(!((CwWin32Loop *)loop)->drop_memory);

    const wchar_t *many[CW_WIN32_DROP_PATHS + 1];
    for (size_t i = 0; i < CW_WIN32_DROP_PATHS + 1; ++i) many[i] = batch[0];
    SendMessageW(b, WM_DROPFILES, (WPARAM)make_drop(many, CW_WIN32_DROP_PATHS), 0);
    event = take(backend, loop, 20, CW_DROP_BEGIN);
    assert(event.a == CW_WIN32_DROP_PATHS);
    for (size_t i = 0; i < CW_WIN32_DROP_PATHS; ++i)
        assert(backend->poll(loop, &event) == 1 && event.kind == CW_DROP_FILE && event.window == 20);
    assert(backend->poll(loop, &event) == 1 && event.kind == CW_DROP_END);
    // Excess count or malformed UTF-16 rejects the whole gesture, never
    // presenting a partial set of paths to the application.
    SendMessageW(b, WM_DROPFILES, (WPARAM)make_drop(many, CW_WIN32_DROP_PATHS + 1), 0);
    const wchar_t malformed[] = {(wchar_t)0xd800, 0};
    const wchar_t *invalid[] = {batch[0], malformed};
    SendMessageW(b, WM_DROPFILES, (WPARAM)make_drop(invalid, 2), 0);
    int result;
    while ((result = backend->poll(loop, &event)) == 1)
        assert(event.kind < CW_DROP_BEGIN || event.kind > CW_DROP_END);
    assert(result == 0 && !((CwWin32Loop *)loop)->drop_memory);
}

static void check_ime_encoding(void) {
    const wchar_t text[] = L"A\U0001f331\u304b";
    const char expected[] = "A\xf0\x9f\x8c\xb1\xe3\x81\x8b";
    size_t units = sizeof(text) / sizeof(*text) - 1;
    CwEvent event = {.kind = CW_PREEDIT};
    assert(cw_win32_ime_text(&event, text, units));
    assert(event.length == sizeof(expected) - 1 && !memcmp(event.text, expected, event.length));
    assert(cw_win32_ime_offset(text, units, 0, 0) == 0);
    assert(cw_win32_ime_offset(text, units, 2, 0) == 1); // cursor inside surrogate pair rounds down
    assert(cw_win32_ime_offset(text, units, 2, 1) == 5); // selection end includes full scalar
    assert(cw_win32_ime_offset(text, units, 3, 0) == 5);
    assert(cw_win32_ime_offset(text, units, 5, 0) == -1);
    const wchar_t broken[] = {(wchar_t)0xd800};
    assert(!cw_win32_ime_text(&event, broken, 1));
    wchar_t long_text[CW_WIN32_IME_UNITS];
    for (size_t i = 0; i < CW_WIN32_IME_UNITS; ++i) long_text[i] = L'x';
    assert(!cw_win32_ime_text(&event, long_text, CW_WIN32_IME_UNITS)); // never truncate
}

static CwWin32Dialog *test_dialog(CwWin32Loop *loop, uint64_t window, uint32_t request, int status) {
    CwWin32Dialog *job = calloc(1, sizeof(*job));
    assert(job);
    job->refs = 1;
    job->window = window;
    job->request = request;
    job->status = status;
    job->next = loop->dialogs;
    loop->dialogs = job;
    return job;
}

// No shell dialog is opened: these exercise owned packing and per-path
// continuation using the same finished-job transport as a completed STA.
static void check_dialog_selections(const CwBackend *backend, void *state) {
    CwWin32Loop *loop = state;
    wchar_t long_path[520] = L"C:\\";
    for (size_t i = 3; i < 519; ++i) long_path[i] = L'\u96ea';
    long_path[519] = 0;
    const wchar_t *paths[] = {L"C:\\Carrot patches\\leaf \U0001f331.txt", long_path, L"C:\\Radish\\semicolon;name.txt"};
    char expected[3][2048];
    int bytes[3];
    CwWin32Dialog *job = test_dialog(loop, 10, 8, 1);
    job->kind = 4;
    for (size_t i = 0; i < 3; ++i) {
        bytes[i] = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, paths[i], (int)wcslen(paths[i]),
            expected[i], sizeof(expected[i]), NULL, NULL);
        assert(bytes[i] > 0 && SUCCEEDED(cw_win32_dialog_add_path(job, paths[i])));
    }
    assert(job->result_count == 3 && job->result_bytes < CW_WIN32_DIALOG_BYTES);
    memset(long_path, 0, sizeof(long_path)); // packed bytes no longer borrow UTF-16 inputs
    InterlockedExchange(&job->finished, 1);
    for (size_t i = 0; i < 3; ++i) {
        size_t read = 0;
        CwEvent event;
        do {
            assert(backend->poll(loop, &event) == 1);
            assert(event.window == 10 && event.kind == CW_DIALOG && event.code == 8 && event.a == 1);
            assert(event.length > 0 && event.length < sizeof(event.text));
            assert(read + event.length <= (size_t)bytes[i] && !event.text[event.length]);
            assert(MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, event.text, (int)event.length, NULL, 0) > 0);
            assert(!memcmp(event.text, expected[i] + read, event.length));
            assert(event.modifiers == (uint32_t)(!event.b && i + 1 < 3));
            read += event.length;
        } while (event.b);
        assert(read == (size_t)bytes[i]);
    }
    assert(!loop->dialogs);

    job = test_dialog(loop, 10, 9, 0);
    for (size_t i = 0; i < CW_WIN32_DIALOG_PATHS; ++i)
        assert(SUCCEEDED(cw_win32_dialog_add_path(job, L"C:\\Radish\\file.txt")));
    size_t used = job->result_bytes;
    assert(cw_win32_dialog_add_path(job, L"C:\\Radish\\extra.txt") == HRESULT_FROM_WIN32(ERROR_BUFFER_OVERFLOW));
    assert(job->result_count == CW_WIN32_DIALOG_PATHS && job->result_bytes == used);
    cw_win32_cancel_dialogs(loop, 10);

    // Exactly 1 MiB including the 32 packed NULs is permitted. The next
    // complete path is rejected without changing the existing selection.
    wchar_t *maximum = malloc(((size_t)CW_WIN32_DIALOG_PATH_UNITS + 1) * sizeof(*maximum));
    assert(maximum);
    maximum[0] = L'C'; maximum[1] = L':'; maximum[2] = L'\\';
    for (size_t i = 3; i < CW_WIN32_DIALOG_PATH_UNITS; ++i) maximum[i] = L'a';
    maximum[CW_WIN32_DIALOG_PATH_UNITS] = 0;
    job = test_dialog(loop, 10, 10, 0);
    for (size_t i = 0; i < 32; ++i) assert(SUCCEEDED(cw_win32_dialog_add_path(job, maximum)));
    assert(job->result_count == 32 && job->result_bytes == CW_WIN32_DIALOG_BYTES);
    assert(cw_win32_dialog_add_path(job, L"C:\\extra.txt") == HRESULT_FROM_WIN32(ERROR_BUFFER_OVERFLOW));
    assert(job->result_count == 32 && job->result_bytes == CW_WIN32_DIALOG_BYTES);
    free(maximum);
    cw_win32_cancel_dialogs(loop, 10);
    assert(!loop->dialogs);
}

static void check_dialog_transport(const CwBackend *backend, void *state, void *first) {
    CwWin32Loop *loop = state;
    const char filters[] = "Text\0txt\0Trees \xf0\x9f\x8c\xb1\0tar.gz;csv\0";
    CwWin32Dialog *job = test_dialog(loop, 10, 4, 1);
    assert(cw_win32_dialog_filters(job, filters, sizeof(filters) - 1));
    assert(job->filter_count == 2);
    assert(!wcscmp(job->filters[0].pszName, L"Text") && !wcscmp(job->filters[0].pszSpec, L"*.txt"));
    assert(!wcscmp(job->filters[1].pszName, L"Trees \U0001f331") && !wcscmp(job->filters[1].pszSpec, L"*.tar.gz;*.csv"));
    assert(!cw_win32_dialog_pattern("*.txt", 5) && !cw_win32_dialog_pattern("tar..gz", 7));
    wchar_t *all = cw_win32_dialog_pattern("*", 1);
    assert(all && !wcscmp(all, L"*.*"));
    free(all);
    // One long UTF-8 path; the nominal 1023-byte boundary crosses a scalar.
    const size_t path_bytes = 4 + 3 * 430;
    char path[4 + 3 * 430];
    memcpy(path, "C:\\x", 4);
    for (size_t i = 4; i < path_bytes; i += 3) memcpy(path + i, "\xe9\x9b\xaa", 3);
    job->result = malloc(path_bytes + 1);
    assert(job->result);
    memcpy(job->result, path, path_bytes);
    job->result[path_bytes] = 0;
    job->result_bytes = job->result_capacity = path_bytes + 1;
    job->result_count = 1;
    InterlockedExchange(&job->finished, 1);
    size_t read = 0;
    CwEvent event;
    do {
        assert(backend->poll(loop, &event) == 1);
        assert(event.window == 10 && event.kind == CW_DIALOG && event.a == 1 && event.code == 4 && !event.modifiers);
        assert(event.length > 0 && read + event.length <= path_bytes);
        assert(MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, event.text, (int)event.length, NULL, 0) > 0);
        assert(!memcmp(event.text, path + read, event.length));
        read += event.length;
    } while (event.b);
    assert(read == path_bytes && !loop->dialogs);

    job = test_dialog(loop, 10, 5, 0);
    InterlockedExchange(&job->finished, 1);
    assert(backend->poll(loop, &event) == 1 && event.a == 0 && event.code == 5 && !event.length && !event.b && !event.modifiers);
    job = test_dialog(loop, 10, 6, 0);
    cw_win32_dialog_error(job, "Example file chooser failure", E_FAIL);
    InterlockedExchange(&job->finished, 1);
    assert(backend->poll(loop, &event) == 1 && event.a == -1 && event.code == 6 && event.length && !event.b && !event.modifiers);

    job = test_dialog(loop, 10, 7, 0);
    InterlockedIncrement(&job->refs); // simulate still-live STA's own reference
    CwWin32Dialog *unrelated = test_dialog(loop, 20, 7, 0);
    cw_win32_cancel_dialogs(loop, 10);
    assert(loop->dialogs == unrelated && !unrelated->next);
    assert(cw_win32_get_flag(&job->cancelled) && !cw_win32_get_flag(&unrelated->cancelled));
    assert(!cw_win32_get_flag(&job->finished));
    cw_win32_dialog_release(job);
    cw_win32_cancel_dialogs(loop, 20);
    assert(!loop->dialogs);

    const char incomplete[] = "Text\0";
    // Rejection precedes thread creation: ordinary smoke never raises a
    // real chooser or waits for any desktop input.
    assert(!backend->dialog(loop, first, 92, 1, incomplete, sizeof(incomplete) - 1, ""));
    check_dialog_selections(backend, state);
}

// These assertions run only on a real Windows desktop. Cross-linking this
// file proves syntax/imports, not that ShowWindow or shell policy passed.
static void check_initial_state(const CwBackend *backend, void *loop) {
    CwConfig config = {.token = 90, .title = "Initial managed state", .width = 400, .height = 300,
                       .flags = 2u | 4u | 16u | 32u};
    void *state = backend->create(loop, &config); assert(state);
    CwWin32Window *window = state;
    HWND hwnd = hwnd_for(backend, loop, state);
    assert(!IsWindowVisible(hwnd) && window->initial_maximize);
    assert(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST);
    assert(backend->visible(loop, state, 0) && window->initial_maximize);
    assert(backend->visible(loop, state, 1) && !window->initial_maximize);
    drain(backend, loop);
    assert(IsWindowVisible(hwnd) && IsZoomed(hwnd));
    assert(backend->manage(loop, state, 3, 0, 0));
    drain(backend, loop); assert(!IsZoomed(hwnd));
    backend->destroy(loop, state);
    // An explicit restoration before first show cancels the startup request.
    config.token = 91;
    state = backend->create(loop, &config); assert(state);
    window = state; hwnd = hwnd_for(backend, loop, state);
    assert(backend->manage(loop, state, 3, 0, 0) && !window->initial_maximize);
    assert(!IsWindowVisible(hwnd));
    assert(backend->visible(loop, state, 1));
    drain(backend, loop); assert(!IsZoomed(hwnd));
    backend->destroy(loop, state);
    // An initially full-screen popup is still hidden. Restore windowed
    // geometry before (or after) first show without losing the saved frame.
    config.token = 92;
    config.flags = 2u | 4u | CW_INITIAL_FULLSCREEN;
    state = backend->create(loop, &config); assert(state);
    window = state; hwnd = hwnd_for(backend, loop, state);
    assert(!IsWindowVisible(hwnd) && window->fullscreen);
    assert(GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_POPUP);
    assert(backend->visible(loop, state, 1));
    drain(backend, loop);
    assert(IsWindowVisible(hwnd) && window->fullscreen);
    assert(backend->manage(loop, state, 2, 0, 0) && !window->fullscreen);
    assert(IsWindowVisible(hwnd) && (GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_CAPTION));
    backend->destroy(loop, state);

}

static void check_window_management(const CwBackend *backend, void *loop, void *first, void *second, HWND a, HWND b) {
    assert(backend->manage(loop, first, 1, 50, 60));
    CwMetrics before, fullscreen, after;
    assert(backend->metrics(loop, first, &before) && before.x == 50 && before.y == 60 && !before.visible);
    assert(!backend->manage(loop, first, 2, 2, 0)); // exclusive is not equivalent to borderless
    assert(backend->manage(loop, first, 2, 1, 0));
    assert(backend->metrics(loop, first, &fullscreen) && !fullscreen.visible);
    assert((GetWindowLongPtrW(a, GWL_STYLE) & WS_POPUP) != 0);
    assert(!backend->size(loop, first, 321, 240));
    assert(!backend->manage(loop, first, 1, 40, 50));
    assert(backend->manage(loop, first, 2, 0, 0));
    assert(backend->metrics(loop, first, &after) && !after.visible);
    assert(before.x == after.x && before.y == after.y && before.width == after.width && before.height == after.height);
    assert((GetWindowLongPtrW(a, GWL_STYLE) & WS_CAPTION) == WS_CAPTION);
    assert(backend->manage(loop, first, 4, 1, 0));
    assert(GetWindowLongPtrW(a, GWL_EXSTYLE) & WS_EX_TOPMOST);
    assert(backend->manage(loop, first, 4, 0, 0));
    assert(!(GetWindowLongPtrW(a, GWL_EXSTYLE) & WS_EX_TOPMOST));
    assert(!backend->manage(loop, first, 5, 0, 0)); // hidden window cannot take foreground

    assert(!backend->manage(loop, second, 6, 30, 0)); // foreign owner token
    assert(backend->manage(loop, second, 6, 10, 0));
    assert(GetWindow(b, GW_OWNER) == a && IsWindowEnabled(a));
    assert(!backend->manage(loop, first, 6, 20, 0)); // parent cycle
    // Drive the same modal counting method used by native show/hide, without
    // displaying a window or blocking this smoke on a modal dialogue.
    cw_win32_modal_state(second, 1);
    assert(!IsWindowEnabled(a));
    cw_win32_modal_state(second, 0);
    assert(IsWindowEnabled(a));
    EnableWindow(a, FALSE);
    cw_win32_modal_state(second, 1);
    cw_win32_modal_state(second, 0);
    assert(!IsWindowEnabled(a)); // do not enable a parent the app already disabled
    EnableWindow(a, TRUE);
    assert(backend->manage(loop, second, 6, 0, 0));
    assert(!GetWindow(b, GW_OWNER));
}

static void check_touch(const CwBackend *backend, void *loop, void *a, void *b) {
    cw_win32_touch_sample(a, 7, CW_WIN32_TOUCH_START, -50, 25);
    CwEvent first = take(backend, loop, 10, CW_TOUCH);
    assert(first.a == 0 && first.code && first.x == -50 && first.y == 25);
    cw_win32_touch_sample(b, 7, CW_WIN32_TOUCH_START, 5, 6);
    CwEvent second = take(backend, loop, 20, CW_TOUCH);
    assert(second.a == 0 && second.code > first.code);
    cw_win32_touch_sample(a, 7, CW_WIN32_TOUCH_MOVE, 25, 30);
    cw_win32_touch_sample(a, 7, CW_WIN32_TOUCH_MOVE, 26, 31);
    CwEvent latest = take(backend, loop, 10, CW_TOUCH);
    assert(latest.a == 1 && latest.code == first.code && latest.x == 26 && latest.y == 31);
    cw_win32_touch_sample(a, 7, CW_WIN32_TOUCH_END, 26, 31);
    latest = take(backend, loop, 10, CW_TOUCH);
    assert(latest.a == 2 && latest.code == first.code);
    cw_win32_touch_cancel(b);
    latest = take(backend, loop, 20, CW_TOUCH);
    assert(latest.a == 3 && latest.code == second.code);
    cw_win32_touch_sample(a, 7, CW_WIN32_TOUCH_START, 3, 4);
    latest = take(backend, loop, 10, CW_TOUCH);
    assert(latest.a == 0 && latest.code > second.code);
    cw_win32_touch_cancel(a);
    latest = take(backend, loop, 10, CW_TOUCH);
    assert(latest.a == 3);
}

static void check_gamepad(const CwBackend *backend, void *state, void *window) {
    CwWin32Loop *loop = state;
    CwWin32Pad *pad = &loop->gamepads[0];
    drain(backend, loop);
    double axis[2];
    cw_win32_stick(10, -14, XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE, axis);
    assert(axis[0] == 0.0 && axis[1] == 0.0);
    cw_win32_stick(-32768, 0, XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE, axis);
    assert(fabs(axis[0] + 1.0) < 1e-12 && axis[1] == 0.0);
    cw_win32_stick(32767, 32767, XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE, axis);
    assert(fabs(axis[0] * axis[0] + axis[1] * axis[1] - 1.0) < 1e-12);
    assert(cw_win32_trigger(XINPUT_GAMEPAD_TRIGGER_THRESHOLD) == 0.0 && cw_win32_trigger(255) == 1.0);

    XINPUT_STATE sample = {.dwPacketNumber = 1, .Gamepad = {.wButtons = XINPUT_GAMEPAD_A | XINPUT_GAMEPAD_DPAD_UP,
        .bLeftTrigger = 255, .sThumbLY = 32767}};
    cw_win32_pad_sample(window, 0, pad, &sample);
    CwEvent event = take(backend, loop, 10, CW_GAMEPAD);
    assert(event.a == 0 && event.code == 0 && event.length > 0);
    int south = 0, up = 0, left_trigger = 0, y_axis = 0, left_trigger_axis = 0;
    while (backend->poll(loop, &event) == 1) {
        assert(event.window == 10 && event.kind == CW_GAMEPAD && event.code == 0);
        if (event.a == 2 && event.scan == 0) south = event.b && event.x == 1.0;
        if (event.a == 2 && event.scan == 6) left_trigger = event.b && event.x == 1.0;
        if (event.a == 2 && event.scan == 13) up = event.b && event.x == 1.0;
        if (event.a == 3 && event.scan == 1) y_axis = fabs(event.x - 1.0) < 1e-12;
        if (event.a == 3 && event.scan == 4) left_trigger_axis = event.x == 1.0;
    }
    assert(south && up && left_trigger && y_axis && left_trigger_axis);
    cw_win32_pad_sample(window, 0, pad, &sample);
    assert(backend->poll(loop, &event) == 0);
    loop->gamepad_owner = window;
    cw_win32_gamepad_leave(window, 1);
    event = take(backend, loop, 10, CW_GAMEPAD);
    assert(event.a == 1 && event.code == 0 && !loop->gamepad_owner && !pad->connected);
}

int main(int argc, char **argv) {
    check_clipboard_encoding();
    check_ime_encoding();
    const CwBackend *backend = cw_win32_backend();
    assert((backend->capabilities & (CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE)) ==
        (CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE));
    assert(backend->capabilities & CW_CAP_DROP);
    assert(backend->capabilities & CW_CAP_CLIPBOARD);
    assert(backend->capabilities & CW_CAP_PREEDIT);
    assert(backend->capabilities & CW_CAP_DIALOGS);
    assert(backend->capabilities & CW_CAP_CURSOR);
    assert(backend->capabilities & CW_CAP_MANAGE);
    assert(backend->capabilities & CW_CAP_TOUCH);
    assert(backend->capabilities & CW_CAP_GAMEPAD);
    // A second independent loop tests class reuse and message isolation.
    void *loop = backend->open(), *other = backend->open();
    assert(loop && other);
    CwConfig config = {.token = 10, .title = "Radish \xf0\x9f\x8c\xb1", .width = 400, .height = 300,
        .min_width = 300, .min_height = 200, .max_width = 640, .max_height = 480, .flags = 2u | 4u};
    assert(!backend->create(loop, &(CwConfig){.token = 9, .title = "invalid", .width = 0, .height = 200}));
    void *first = backend->create(loop, &config);
    config.token = 20;
    void *second = backend->create(loop, &config);
    config.token = 30;
    void *foreign = backend->create(other, &config);
    assert(first && second && foreign);
    HWND a = hwnd_for(backend, loop, first), b = hwnd_for(backend, loop, second), c = hwnd_for(backend, other, foreign);
    assert(a != b && b != c && a != c);
    assert(cw_win32_cursor_resource(0) == 32512 && cw_win32_cursor_resource(1) == 32649);
    assert(cw_win32_cursor_resource(10) == 32645 && cw_win32_cursor_resource(21) == 32512);
    assert(!cw_win32_cursor_resource(-1) && !cw_win32_cursor_resource(22));
    // Hidden windows retain cursor settings without touching the actual
    // desktop cursor or imposing a desktop-global clip.
    assert(backend->cursor(loop, first, 1, 0, 1));
    CwWin32Window *cursor_owner = first;
    assert(cursor_owner->cursor && cursor_owner->cursor_hidden && cursor_owner->cursor_grab && !cursor_owner->cursor_clipped);
    assert(!backend->cursor(loop, first, 1, 1, 2));
    assert(cursor_owner->cursor_hidden && cursor_owner->cursor_grab == 1);
    assert(backend->cursor(loop, first, 0, 1, 0));
    assert(!cursor_owner->cursor_hidden && !cursor_owner->cursor_grab);
    assert(backend->edit(loop, first, 1, 13, 27, 2, 18));
    COMPOSITIONFORM form = {0};
    assert(SendMessageW(a, WM_IME_REQUEST, IMR_COMPOSITIONWINDOW, (LPARAM)&form));
    assert(form.dwStyle == CFS_POINT && form.ptCurrentPos.x == 13 && form.ptCurrentPos.y == 27);
    assert(!backend->edit(loop, first, 1, INT32_MAX, 0, 10, 4));
    if (argc > 1 && !strcmp(argv[1], "--replace-clipboard")) check_live_clipboard(backend, loop, first, second);
    uint64_t handles[4];
    assert(!backend->native(loop, foreign, handles));
    CwMetrics metrics;
    assert(backend->metrics(loop, first, &metrics));
    double scale = metrics.scale;
    assert(scale > 0.0 && !metrics.visible);
    assert(metrics.width == (int)(400 * scale + 0.5) && metrics.height == (int)(300 * scale + 0.5));
    assert(backend->size(loop, first, 20, 20));
    assert(backend->metrics(loop, first, &metrics));
    assert(metrics.width == (int)(300 * scale + 0.5) && metrics.height == (int)(200 * scale + 0.5));
    assert(backend->size(loop, first, 32768, 32768));
    assert(backend->metrics(loop, first, &metrics));
    assert(metrics.width == (int)(640 * scale + 0.5) && metrics.height == (int)(480 * scale + 0.5));
    assert(backend->title(loop, first, "Harvest \xe2\x98\x80"));
    assert(!backend->title(loop, first, "\xc0\x80"));
    wchar_t text[64];
    assert(GetWindowTextW(a, text, (int)(sizeof(text) / sizeof(*text))));
    assert(!wcscmp(text, L"Harvest \u2600"));
    check_initial_state(backend, loop);
    check_window_management(backend, loop, first, second, a, b);
    drain(backend, loop);
    drain(backend, other);

    // Posted messages traverse the native pump. Closing is advisory and does
    // not auto-destroy the HWND. The other loop's queue is not consumed here.
    assert(PostMessageW(c, WM_CLOSE, 0, 0));
    assert(PostMessageW(b, WM_CLOSE, 0, 0));
    take(backend, loop, 20, CW_CLOSE);
    assert(IsWindow(b));
    drain(backend, loop);
    take(backend, other, 30, CW_CLOSE);
    assert(IsWindow(c));

    assert(PostMessageW(a, WM_KEYDOWN, VK_CONTROL, (LPARAM)(1u | (0x1du << 16) | (1u << 24) | (1u << 30))));
    CwEvent key = take(backend, loop, 10, CW_KEY);
    assert(key.a && key.b && key.code == VK_RCONTROL && key.scan == 0xe01d);

    // UTF-16 state is per HWND. Interleaving another window's text between
    // the two halves must not combine the wrong scalar or corrupt routing.
    SendMessageW(a, WM_CHAR, 0xd83c, 1);
    SendMessageW(b, WM_CHAR, 'B', 1);
    SendMessageW(a, WM_CHAR, 0xdf31, 1);
    CwEvent second_text = take(backend, loop, 20, CW_TEXT);
    CwEvent first_text = take(backend, loop, 10, CW_TEXT);
    assert(second_text.length == 1 && second_text.text[0] == 'B');
    assert(first_text.length == 4 && !memcmp(first_text.text, "\xf0\x9f\x8c\xb1", 4));
    SendMessageW(a, WM_CHAR, 0xdc00, 1);
    first_text = take(backend, loop, 10, CW_TEXT);
    assert(first_text.length == 3 && !memcmp(first_text.text, "\xef\xbf\xbd", 3));
    assert(SendMessageW(a, WM_UNICHAR, UNICODE_NOCHAR, 0));
    SendMessageW(a, WM_CHAR, '\t', 1);

    SendMessageW(b, WM_MOUSEMOVE, 0, MAKELPARAM((WORD)(SHORT)-13, 20));
    CwEvent motion = take(backend, loop, 20, CW_MOTION);
    assert(motion.x == -13.0 && motion.y == 20.0);
    SendMessageW(b, WM_MOUSEWHEEL, MAKEWPARAM(0, (WORD)(SHORT)-60), 0);
    CwEvent wheel = take(backend, loop, 20, CW_WHEEL);
    assert(wheel.a == 0 && wheel.x == 0.0 && wheel.y == -0.5);
    SendMessageW(a, WM_MOUSEHWHEEL, MAKEWPARAM(0, 120), 0);
    wheel = take(backend, loop, 10, CW_WHEEL);
    assert(wheel.x == 1.0 && wheel.y == 0.0);

    check_blit(backend, loop, first);
    drain(backend, loop);

    // A pathological burst is bounded. Polled events stay FIFO; the loss
    // of the extra event is explicitly reported instead of hidden.
    for (unsigned i = 0; i <= CW_WIN32_QUEUE_CAPACITY; ++i)
        SendMessageW(a, WM_KEYUP, VK_F1 + (i % 12), 1);
    CwEvent queued;
    for (unsigned i = 0; i < CW_WIN32_QUEUE_CAPACITY; ++i) {
        assert(backend->poll(loop, &queued) == 1);
        assert(queued.window == 10 && queued.kind == CW_KEY && queued.code == VK_F1 + (i % 12));
    }
    assert(backend->poll(loop, &queued) == -1 && strstr(error, "overflowed"));
    drain(backend, loop);
    check_drops(backend, loop, a, b);
    check_touch(backend, loop, first, second);
    check_gamepad(backend, loop, first);
    check_dialog_transport(backend, loop, first);
    // Destroying a window while its batch is being streamed retires the
    // active and still-queued batches and sends the lifecycle event.
    const wchar_t *pending[] = {L"C:\\Radish\\first.txt", L"C:\\Radish\\second.txt"};
    SendMessageW(b, WM_DROPFILES, (WPARAM)make_drop(pending, 2), 0);
    SendMessageW(b, WM_DROPFILES, (WPARAM)make_drop(pending, 2), 0);
    take(backend, loop, 20, CW_DROP_BEGIN);
    assert(DestroyWindow(b));
    assert(!((CwWin32Loop *)loop)->drop_memory);
    take(backend, loop, 20, CW_DESTROYED);
    assert(!backend->native(loop, second, handles));
    backend->destroy(loop, second); // wrapper remains valid after OS destroys HWND
    backend->destroy(loop, first);
    assert(!IsWindow(a) && IsWindow(c));
    backend->close(loop);
    backend->close(other);
    assert(!IsWindow(c));
    puts("Win32 lifecycle, input, GDI, Unicode codec, file-drop and dialog transport smoke passed");
    return 0;
}
