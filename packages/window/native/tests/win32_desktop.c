// Win32 desktop services against real HWNDs that are never shown: the bitmap
// decoder, hit regions, theme broadcasts, the OLE drop target and the tray.
// `--clipboard` also replaces the user's clipboard, so it is not the default.
#undef NDEBUG
#include "../carrot_window.c"
#include <assert.h>
#include <shlobj.h>
#include <stdio.h>

static int next_event(uint64_t loop, CwEvent *out) {
    CwLoop *state = cw_loop(loop);
    assert(state);
    return state->api->poll(state->state, out);
}

// Skip the events a new window queues by itself.
static int next_kind(uint64_t loop, CwEvent *out, int first, int last) {
    for (int i = 0; i < 200; ++i) {
        int result = next_event(loop, out);
        assert(result >= 0);
        if (!result) return 0;
        if (out->kind >= first && out->kind <= last) return 1;
    }
    return 0;
}

static void put32(uint8_t *at, uint32_t value) { memcpy(at, &value, 4); }

static void bitmaps(void) {
    uint8_t rgba[2 * 2 * 4] = {255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 10, 20, 30, 40};
    HGLOBAL block = cw_win32_dib_block(2, 2, rgba, sizeof(rgba));
    assert(block);
    const uint8_t *bytes = GlobalLock(block);
    CwImage image = {0};
    assert(cw_win32_dib_decode(bytes, sizeof(BITMAPV5HEADER) + sizeof(rgba), &image) == 1);
    assert(image.format == CW_IMAGE_RGBA && image.width == 2 && image.height == 2 && image.length == sizeof(rgba));
    assert(!memcmp(image.bytes, rgba, sizeof(rgba)));
    free(image.bytes);
    for (size_t size = 0; size < sizeof(BITMAPV5HEADER) + sizeof(rgba); ++size)
        assert(cw_win32_dib_decode(bytes, size, &image) == -1);
    GlobalUnlock(block);
    GlobalFree(block);

    // BGR rows padded to four bytes, top-down.
    uint8_t dib[sizeof(BITMAPINFOHEADER) + 8 + 8] = {0};
    BITMAPINFOHEADER info = {.biSize = sizeof(info), .biWidth = 1, .biHeight = -2, .biPlanes = 1, .biBitCount = 24};
    memcpy(dib, &info, sizeof(info));
    dib[sizeof(info)] = 3; dib[sizeof(info) + 1] = 2; dib[sizeof(info) + 2] = 1;
    dib[sizeof(info) + 4] = 6; dib[sizeof(info) + 5] = 5; dib[sizeof(info) + 6] = 4;
    assert(cw_win32_dib_decode(dib, sizeof(info) + 8, &image) == 1);
    assert(!memcmp(image.bytes, (uint8_t[]){1, 2, 3, 255, 4, 5, 6, 255}, 8));
    free(image.bytes);

    // A 32-bit bitmap whose unused byte is zero everywhere is opaque.
    info.biHeight = 1;
    info.biBitCount = 32;
    memcpy(dib, &info, sizeof(info));
    put32(dib + sizeof(info), 0x00010203u);
    assert(cw_win32_dib_decode(dib, sizeof(info) + 4, &image) == 1);
    assert(!memcmp(image.bytes, (uint8_t[]){1, 2, 3, 255}, 4));
    free(image.bytes);

    // One bit per pixel with a palette; then a palette larger than the format allows.
    info.biBitCount = 1;
    memcpy(dib, &info, sizeof(info));
    put32(dib + sizeof(info), 0);
    put32(dib + sizeof(info) + 4, 0x00ffffffu);
    dib[sizeof(info) + 8] = 0x80;
    assert(cw_win32_dib_decode(dib, sizeof(info) + 12, &image) == 1);
    assert(!memcmp(image.bytes, (uint8_t[]){255, 255, 255, 255}, 4));
    free(image.bytes);
    info.biClrUsed = 3;
    memcpy(dib, &info, sizeof(info));
    assert(cw_win32_dib_decode(dib, sizeof(dib), &image) == -1);

    info = (BITMAPINFOHEADER){.biSize = sizeof(info), .biWidth = 1, .biHeight = INT32_MIN, .biPlanes = 1, .biBitCount = 32};
    memcpy(dib, &info, sizeof(info));
    assert(cw_win32_dib_decode(dib, sizeof(dib), &image) == -1);

    static const uint8_t png[] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n', 0, 0, 0, 0, 'I', 'E', 'N', 'D', 1, 2, 3, 4, 0, 0};
    assert(cw_png_image(png, sizeof(png), &image) == 1 && image.length == sizeof(png) - 2);
    free(image.bytes);
    for (size_t size = 0; size < sizeof(png) - 2; ++size) assert(cw_png_image(png, size, &image) == -1);
}

// A data object that offers one CF_HDROP, or nothing.
typedef struct Source { IDataObject face; const wchar_t *path; } Source;
static HRESULT STDMETHODCALLTYPE source_get(IDataObject *face, FORMATETC *format, STGMEDIUM *out) {
    const wchar_t *path = ((Source *)face)->path;
    assert(format->cfFormat == CF_HDROP && path);
    size_t bytes = (wcslen(path) + 2) * sizeof(wchar_t);
    HGLOBAL memory = GlobalAlloc(GHND, sizeof(DROPFILES) + bytes);
    DROPFILES *files = GlobalLock(memory);
    files->pFiles = sizeof(*files);
    files->fWide = TRUE;
    memcpy(files + 1, path, bytes - sizeof(wchar_t));
    GlobalUnlock(memory);
    *out = (STGMEDIUM){.tymed = TYMED_HGLOBAL};
    out->hGlobal = memory;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE source_query(IDataObject *face, FORMATETC *format) {
    return ((Source *)face)->path && format->cfFormat == CF_HDROP ? S_OK : DV_E_FORMATETC;
}
static IDataObjectVtbl source_table = {.GetData = source_get, .QueryGetData = source_query};

static void drags(uint64_t loop, uint64_t id) {
    CwWin32Window *window = cw_window(cw_loop(loop), id)->state;
    if (!window->target) { puts("no OLE apartment; drag sequences not run"); return; }
    IDropTarget *target = &window->target->face;
    Source files = {{&source_table}, L"C:\\carrot\\\x00e9.txt"}, text = {{&source_table}, NULL};
    POINT origin = {0, 0};
    assert(ClientToScreen(window->hwnd, &origin));
    POINTL at = {origin.x + 7, origin.y + 9};
    CwEvent event;

    // Moves are merged; the drop ends the preview before the files arrive.
    DWORD effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
    assert(IDropTarget_DragEnter(target, &files.face, 0, at, &effect) == S_OK && effect == DROPEFFECT_COPY);
    assert(next_kind(loop, &event, CW_DRAG_ENTER, CW_DRAG_LEAVE) && event.kind == CW_DRAG_ENTER);
    assert(event.x == 7 && event.y == 9 && event.window == id);
    for (int i = 1; i <= 20; ++i) {
        at.x = origin.x + i;
        effect = DROPEFFECT_COPY;
        assert(IDropTarget_DragOver(target, 0, at, &effect) == S_OK && effect == DROPEFFECT_COPY);
    }
    assert(next_kind(loop, &event, CW_DRAG_ENTER, CW_DRAG_LEAVE) && event.kind == CW_DRAG_MOVE && event.x == 20);
    assert(!next_kind(loop, &event, CW_DRAG_ENTER, CW_DRAG_LEAVE));
    effect = DROPEFFECT_COPY;
    assert(IDropTarget_Drop(target, &files.face, 0, at, &effect) == S_OK && effect == DROPEFFECT_COPY);
    assert(next_event(loop, &event) == 1 && event.kind == CW_DRAG_LEAVE);
    assert(next_event(loop, &event) == 1 && event.kind == CW_DROP_BEGIN && event.x == 20 && event.y == 9);
    assert(next_event(loop, &event) == 1 && event.kind == CW_DROP_FILE && !strcmp(event.text, "C:\\carrot\\\xc3\xa9.txt"));
    assert(next_event(loop, &event) == 1 && event.kind == CW_DROP_END);

    // A cancelled drag, then one without files.
    effect = DROPEFFECT_COPY;
    assert(IDropTarget_DragEnter(target, &files.face, 0, at, &effect) == S_OK);
    assert(next_event(loop, &event) == 1 && event.kind == CW_DRAG_ENTER);
    assert(IDropTarget_DragLeave(target) == S_OK);
    assert(next_event(loop, &event) == 1 && event.kind == CW_DRAG_LEAVE);
    effect = DROPEFFECT_COPY;
    assert(IDropTarget_DragEnter(target, &text.face, 0, at, &effect) == S_OK && effect == DROPEFFECT_NONE);
    assert(IDropTarget_DragLeave(target) == S_OK);
    assert(!next_kind(loop, &event, CW_DRAG_ENTER, CW_DRAG_LEAVE));

    // Only a move is allowed: the source must keep its file.
    effect = DROPEFFECT_MOVE;
    assert(IDropTarget_DragEnter(target, &files.face, 0, at, &effect) == S_OK && effect == DROPEFFECT_MOVE);
    assert(IDropTarget_Drop(target, &files.face, 0, at, &effect) == S_OK && effect == DROPEFFECT_NONE);
    assert(next_event(loop, &event) == 1 && event.kind == CW_DROP_BEGIN);
    assert(next_event(loop, &event) == 1 && event.kind == CW_DROP_FILE);
    assert(next_event(loop, &event) == 1 && event.kind == CW_DROP_END);

    // The window closes while the pointer is over it and COM still holds the target.
    IDropTarget_AddRef(target);
    effect = DROPEFFECT_COPY;
    assert(IDropTarget_DragEnter(target, &files.face, 0, at, &effect) == S_OK);
    assert(carrot_window_destroy(loop, id));
    effect = DROPEFFECT_COPY;
    assert(IDropTarget_DragOver(target, 0, at, &effect) == S_OK && effect == DROPEFFECT_NONE);
    assert(IDropTarget_Drop(target, &files.face, 0, at, &effect) == S_OK && effect == DROPEFFECT_NONE);
    assert(!next_kind(loop, &event, CW_DRAG_ENTER, CW_DRAG_LEAVE));
    assert(IDropTarget_Release(target) == 0);
}

static void hits(uint64_t loop, uint64_t id) {
    CwWin32Window *window = cw_window(cw_loop(loop), id)->state;
    static const int32_t regions[][5] = {
        {0, 0, 4, 4, CW_HIT_RESIZE_NW}, {0, 0, 100, 20, CW_HIT_MOVE}, {50, 0, 10, 10, CW_HIT_CLIENT},
        {96, 20, 4, 40, CW_HIT_RESIZE_E}, {0, 500, 10, 10, CW_HIT_RESIZE_S}};
    assert(carrot_window_hit_regions(loop, id, regions[0], 5));
    POINT origin = {0, 0};
    assert(ClientToScreen(window->hwnd, &origin));
#define AT(X, Y) SendMessageW(window->hwnd, WM_NCHITTEST, 0, MAKELPARAM(origin.x + (X), origin.y + (Y)))
    assert(AT(1, 1) == HTTOPLEFT && AT(10, 5) == HTCAPTION && AT(52, 5) == HTCAPTION);
    assert(AT(97, 30) == HTRIGHT && AT(50, 50) == HTCLIENT);
    int32_t invalid[5] = {0, 0, 1, 1, 10};
    assert(!carrot_window_hit_regions(loop, id, invalid, 1) && AT(1, 1) == HTTOPLEFT);
    assert(carrot_window_hit_regions(loop, id, NULL, 0) && AT(1, 1) == HTCLIENT);
#undef AT
}

static void theme(uint64_t loop, uint64_t id) {
    CwWin32Window *window = cw_window(cw_loop(loop), id)->state;
    CwEvent event;
    int now = cw_win32_dark_mode(window->loop);
    SendMessageW(window->hwnd, WM_SETTINGCHANGE, 0, (LPARAM)L"ImmersiveColorSet");
    assert(!next_kind(loop, &event, CW_THEME, CW_THEME));
    if (now < 0) { puts("no theme setting; change event not run"); return; }
    window->dark = !now; // as if the setting had the other value before this broadcast
    SendMessageW(window->hwnd, WM_SETTINGCHANGE, 0, (LPARAM)L"intl");
    assert(!next_kind(loop, &event, CW_THEME, CW_THEME));
    SendMessageW(window->hwnd, WM_SETTINGCHANGE, 0, (LPARAM)L"ImmersiveColorSet");
    SendMessageW(window->hwnd, WM_SETTINGCHANGE, 0, (LPARAM)L"ImmersiveColorSet");
    assert(next_kind(loop, &event, CW_THEME, CW_THEME) && event.a == now);
    assert(!next_kind(loop, &event, CW_THEME, CW_THEME));
}

static void tray(uint64_t loop, uint64_t id) {
    CwWin32Window *window = cw_window(cw_loop(loop), id)->state;
    uint8_t icon[4 * 2 * 4];
    memset(icon, 200, sizeof(icon));
    wchar_t tip[128];
    char text[401] = {0};
    for (int i = 0; i < 400; i += 4) memcpy(text + i, "\xf0\x9f\xa5\x95", 4);
    cw_win32_tray_tip(text, tip);
    assert(wcslen(tip) == 126 && tip[125] >= 0xdc00 && tip[125] <= 0xdfff); // no half character
    if (!carrot_window_tray_show(loop, id, "Carrot test", 4, 2, icon, sizeof(icon))) {
        printf("no notification area; tray not run: %s\n", carrot_window_error());
        return;
    }
    assert(carrot_window_tray_add(loop, id, 1, "Save & close", 41, 1, -1));
    assert(carrot_window_tray_add(loop, id, 2, "Autosave", 42, 0, 1));
    HMENU menu = cw_win32_tray_menu(window->tray->model);
    wchar_t label[64];
    assert(menu && GetMenuItemCount(menu) == 2);
    assert(GetMenuStringW(menu, 0, label, 64, MF_BYPOSITION) && !wcscmp(label, L"Save && close"));
    assert(!(GetMenuState(menu, 0, MF_BYPOSITION) & (MF_GRAYED | MF_CHECKED)));
    assert((GetMenuState(menu, 1, MF_BYPOSITION) & (MF_GRAYED | MF_CHECKED)) == (MF_GRAYED | MF_CHECKED));
    DestroyMenu(menu);
    assert(carrot_window_tray_icon(loop, id, 2, 4, icon, sizeof(icon)));
    assert(carrot_window_tray_tooltip(loop, id, text));

    // Explorer forgets the icon when it restarts, then announces the new taskbar.
    CwWin32Tray *shown = window->tray;
    NOTIFYICONDATAW data = {.cbSize = sizeof(data), .hWnd = shown->hwnd, .uID = 1};
    assert(Shell_NotifyIconW(NIM_DELETE, &data) && !cw_win32_tray_notify(shown, NIM_MODIFY));
    assert(carrot_window_tray_tooltip(loop, id, "while away"));
    SendMessageW(shown->hwnd, shown->created, 0, 0);
    assert(cw_win32_tray_notify(shown, NIM_MODIFY));

    HWND host = shown->hwnd;
    assert(carrot_window_tray_hide(loop, id) && carrot_window_tray_hide(loop, id) && !IsWindow(host));
    assert(carrot_window_tray_show(loop, id, "again", 4, 2, icon, sizeof(icon)) == 1);
    host = window->tray->hwnd; // closing the window removes its icon
    assert(carrot_window_destroy(loop, id) && !IsWindow(host));
}

static void clipboard(uint64_t loop, uint64_t id) {
    // 1x1 transparent PNG; the bitmap carries different pixels, so the test
    // sees which of the two formats was read.
    static const uint8_t png[] = {
        0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n', 0, 0, 0, 13, 'I', 'H', 'D', 'R', 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0,
        0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 13, 'I', 'D', 'A', 'T', 0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4,
        0, 0, 0, 0, 'I', 'E', 'N', 'D', 0xae, 0x42, 0x60, 0x82};
    static const uint8_t pixel[4] = {9, 8, 7, 6};
    int32_t info[3];
    size_t length = 0;
    assert(carrot_window_image_set(loop, id, 1, 1, pixel, 4, png, sizeof(png)));
    uint8_t *bytes = carrot_window_image_get(loop, id, info, &length);
    assert(bytes && info[0] == CW_IMAGE_PNG && length == sizeof(png) && !memcmp(bytes, png, length));
    carrot_window_free(bytes);

    // Another program that offers only a bitmap.
    HGLOBAL block = cw_win32_dib_block(1, 1, pixel, 4);
    CwWin32Window *window = cw_window(cw_loop(loop), id)->state;
    assert(OpenClipboard(window->hwnd) && EmptyClipboard() && SetClipboardData(CF_DIBV5, block) && CloseClipboard());
    bytes = carrot_window_image_get(loop, id, info, &length);
    assert(bytes && info[0] == CW_IMAGE_RGBA && info[1] == 1 && info[2] == 1 && !memcmp(bytes, pixel, 4));
    carrot_window_free(bytes);

    assert(carrot_window_clipboard_set(loop, id, "text", 4));
    assert(!carrot_window_image_get(loop, id, info, &length) && info[0] == 0);
    puts("clipboard round trip passed");
}

int main(int argc, char **argv) {
    bitmaps();
    uint64_t loop = carrot_window_open(1);
    assert(loop);
    static const int values[9] = {200, 120, 0, 0, 0, 0, 0, 0, 2}; // hidden, undecorated, resizable
    for (int step = 0; step < 4 + (argc > 1 && !strcmp(argv[1], "--clipboard")); ++step) {
        uint64_t id = carrot_window_create(loop, "Carrot desktop fixture", values, 9);
        assert(id);
        (step == 0 ? hits : step == 1 ? theme : step == 2 ? drags : step == 3 ? tray : clipboard)(loop, id);
    }
    carrot_window_close(loop);
    puts("Win32 desktop services passed");
    return 0;
}
