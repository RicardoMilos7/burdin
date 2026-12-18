// Win32 pointer messages, with Carrot contact IDs distinct from the native
// pointer IDs Windows recycles. This handles touch, not pen or mouse pointers.
#ifndef CARROT_WINDOW_WIN32_TOUCH_H
#define CARROT_WINDOW_WIN32_TOUCH_H

enum { CW_WIN32_TOUCH_START, CW_WIN32_TOUCH_MOVE, CW_WIN32_TOUCH_END, CW_WIN32_TOUCH_CANCEL };

static size_t cw_win32_touch_index(CwWin32Window *window, UINT32 native) {
    size_t i = 0;
    while (i < window->touch_count && window->touches[i].native != native) ++i;
    return i;
}

static void cw_win32_touch_emit(CwWin32Window *window, const CwWin32Touch *contact, int phase) {
    cw_win32_queue(window, (CwEvent){.kind = CW_TOUCH, .a = phase, .code = contact->id,
        .x = contact->x, .y = contact->y});
}

static void cw_win32_touch_cancel(CwWin32Window *window) {
    if (window->touch_count) window->touch_recent = GetTickCount64() + 200;
    while (window->touch_count) {
        --window->touch_count;
        cw_win32_touch_emit(window, &window->touches[window->touch_count], CW_WIN32_TOUCH_CANCEL);
    }
}

static void cw_win32_touch_sample(CwWin32Window *window, UINT32 native, int phase, int x, int y) {
    size_t i = cw_win32_touch_index(window, native);
    if (phase == CW_WIN32_TOUCH_START) {
        if (i < window->touch_count) {
            // A reused platform ID never silently replaces a live contact.
            cw_win32_touch_emit(window, &window->touches[i], CW_WIN32_TOUCH_CANCEL);
            window->touches[i] = window->touches[--window->touch_count];
        }
        if (window->touch_count == CW_WIN32_TOUCH_LIMIT || window->loop->next_touch == UINT32_MAX) return;
        uint32_t id = ++window->loop->next_touch;
        CwWin32Touch contact = {native, id, x, y};
        if (cw_win32_enqueue(window, (CwEvent){.kind = CW_TOUCH, .a = phase, .code = id, .x = x, .y = y}, NULL))
            window->touches[window->touch_count++] = contact;
        return;
    }
    if (i == window->touch_count) return;
    CwWin32Touch *contact = &window->touches[i];
    contact->x = x;
    contact->y = y;
    cw_win32_touch_emit(window, contact, phase);
    if (phase == CW_WIN32_TOUCH_END || phase == CW_WIN32_TOUCH_CANCEL)
        window->touches[i] = window->touches[--window->touch_count];
}

static int cw_win32_touch_message(CwWin32Window *window, UINT message, WPARAM wparam) {
    if (!window->loop->touch_info) return 0;
    UINT32 native = GET_POINTERID_WPARAM(wparam);
    size_t i = cw_win32_touch_index(window, native);
    int known = i < window->touch_count;
    if (message == WM_POINTERCAPTURECHANGED) {
        if (!known) return 0;
        cw_win32_touch_sample(window, native, CW_WIN32_TOUCH_CANCEL, window->touches[i].x, window->touches[i].y);
        window->touch_recent = GetTickCount64() + 200;
        return 1;
    }
    int start = message == WM_POINTERDOWN;
    int end = message == WM_POINTERUP || message == WM_NCPOINTERUP;
    int cancelled = IS_POINTER_FLAG_SET_WPARAM(wparam, POINTER_MESSAGE_FLAG_CANCELED);
    POINTER_TOUCH_INFO info;
    if (!window->loop->touch_info(native, &info)) {
        // The native contact may already have expired when a terminal event
        // is dispatched. Retire our copy using its last known coordinates.
        if (known && (end || cancelled)) {
            cw_win32_touch_sample(window, native, cancelled ? CW_WIN32_TOUCH_CANCEL : CW_WIN32_TOUCH_END,
                window->touches[i].x, window->touches[i].y);
            window->touch_recent = GetTickCount64() + 200;
        }
        return known;
    }
    if (info.pointerInfo.pointerType != PT_TOUCH) return 0;
    if (!known && !start) return 0; // no change to default non-client gestures
    window->touch_recent = GetTickCount64() + 200;
    POINT position = info.pointerInfo.ptPixelLocation;
    if (!ScreenToClient(window->hwnd, &position)) {
        if (known && end)
            cw_win32_touch_sample(window, native, CW_WIN32_TOUCH_CANCEL, window->touches[i].x, window->touches[i].y);
        return 1;
    }
    int phase = cancelled || (info.pointerInfo.pointerFlags & POINTER_FLAG_CANCELED) ? CW_WIN32_TOUCH_CANCEL :
        end ? CW_WIN32_TOUCH_END : start ? CW_WIN32_TOUCH_START : CW_WIN32_TOUCH_MOVE;
    cw_win32_touch_sample(window, native, phase, position.x, position.y);
    return 1; // DefWindowProc must not promote the same touch to a click.
}

static int cw_win32_touch_mouse(CwWin32Window *window) {
    if (!window->loop->touch_info || (!window->touch_count && GetTickCount64() >= window->touch_recent)) return 0;
    // Only ignore compatibility mouse messages marked as touch, not genuine
    // mouse/pen input, nor touch fallback that never sent us a pointer event.
    return ((uint32_t)(uintptr_t)GetMessageExtraInfo() & UINT32_C(0xffffff80)) == UINT32_C(0xff515780);
}

#endif
