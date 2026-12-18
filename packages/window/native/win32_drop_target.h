// OLE drop target for external file drags. It reports the pointer position
// before the drop, which WM_DROPFILES cannot; that older path stays in use
// when this thread cannot be a single-threaded COM apartment.
#ifndef CARROT_WINDOW_WIN32_DROP_TARGET_H
#define CARROT_WINDOW_WIN32_DROP_TARGET_H

#ifndef COBJMACROS
#define COBJMACROS
#endif
#include <ole2.h>

// COM may keep a reference after the window is gone, so the target is its own
// allocation and only points at the window while that window accepts drops.
struct CwWin32Target {
    IDropTarget face;
    LONG refs;
    CwWin32Window *window;
    int files; // the current drag carries CF_HDROP
};

static FORMATETC cw_win32_hdrop(void) {
    return (FORMATETC){.cfFormat = CF_HDROP, .dwAspect = DVASPECT_CONTENT, .lindex = -1, .tymed = TYMED_HGLOBAL};
}

static HRESULT STDMETHODCALLTYPE cw_win32_target_query(IDropTarget *face, REFIID id, void **out) {
    if (!out) return E_POINTER;
    *out = NULL;
    if (!IsEqualIID(id, &IID_IUnknown) && !IsEqualIID(id, &IID_IDropTarget)) return E_NOINTERFACE;
    *out = face;
    InterlockedIncrement(&((CwWin32Target *)face)->refs);
    return S_OK;
}

static ULONG STDMETHODCALLTYPE cw_win32_target_ref(IDropTarget *face) {
    return (ULONG)InterlockedIncrement(&((CwWin32Target *)face)->refs);
}

static ULONG STDMETHODCALLTYPE cw_win32_target_unref(IDropTarget *face) {
    LONG left = InterlockedDecrement(&((CwWin32Target *)face)->refs);
    if (!left) free(face);
    return (ULONG)left;
}

static int cw_win32_screen_to_client(CwWin32Window *window, POINT *point) {
    DPI_AWARENESS_CONTEXT previous = cw_win32_enter_dpi(window->loop);
    int ok = ScreenToClient(window->hwnd, point) != 0;
    cw_win32_leave_dpi(window->loop, previous);
    return ok;
}

// Positions arrive in screen pixels; events carry physical client pixels.
static HRESULT cw_win32_target_at(CwWin32Target *target, POINTL point, DWORD *effect) {
    CwWin32Window *window = target->window;
    if (!effect) return E_POINTER;
    DWORD allowed = *effect;
    *effect = DROPEFFECT_NONE;
    if (!window || !window->accepts_drops || !target->files) return S_OK;
    POINT at = {point.x, point.y};
    if (!IsWindowEnabled(window->hwnd) || !cw_win32_screen_to_client(window, &at)) {
        cw_drag_end(&window->drag);
        return S_OK;
    }
    cw_drag_over(&window->drag, at.x, at.y);
    *effect = allowed & DROPEFFECT_COPY ? DROPEFFECT_COPY : allowed & DROPEFFECT_LINK ? DROPEFFECT_LINK :
        allowed & DROPEFFECT_MOVE;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE cw_win32_target_enter(IDropTarget *face, IDataObject *data, DWORD keys,
                                                       POINTL point, DWORD *effect) {
    (void)keys;
    CwWin32Target *target = (CwWin32Target *)face;
    FORMATETC format = cw_win32_hdrop();
    target->files = data && IDataObject_QueryGetData(data, &format) == S_OK;
    return cw_win32_target_at(target, point, effect);
}

static HRESULT STDMETHODCALLTYPE cw_win32_target_over(IDropTarget *face, DWORD keys, POINTL point, DWORD *effect) {
    (void)keys;
    return cw_win32_target_at((CwWin32Target *)face, point, effect);
}

static HRESULT STDMETHODCALLTYPE cw_win32_target_leave(IDropTarget *face) {
    CwWin32Target *target = (CwWin32Target *)face;
    target->files = 0;
    if (target->window) cw_drag_end(&target->window->drag);
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE cw_win32_target_drop(IDropTarget *face, IDataObject *data, DWORD keys,
                                                      POINTL point, DWORD *effect) {
    (void)keys;
    CwWin32Target *target = (CwWin32Target *)face;
    HRESULT result = cw_win32_target_at(target, point, effect);
    CwWin32Window *window = target->window;
    target->files = 0;
    if (window) cw_drag_end(&window->drag);
    if (result != S_OK || !window || !data || !*effect) return result;
    FORMATETC format = cw_win32_hdrop();
    STGMEDIUM medium = {0};
    int taken = 0;
    if (IDataObject_GetData(data, &format, &medium) == S_OK) {
        POINT at = {point.x, point.y};
        int inside = cw_win32_screen_to_client(window, &at);
        if (medium.tymed == TYMED_HGLOBAL) taken = cw_win32_copy_drop(window, (HDROP)medium.hGlobal, at, inside);
        ReleaseStgMedium(&medium);
    }
    // Never report a move: the source would then delete files we only read.
    if (!taken || *effect == DROPEFFECT_MOVE) *effect = DROPEFFECT_NONE;
    return S_OK;
}

static void cw_win32_start_drops(CwWin32Window *window) {
    static IDropTargetVtbl table = {
        cw_win32_target_query, cw_win32_target_ref, cw_win32_target_unref,
        cw_win32_target_enter, cw_win32_target_over, cw_win32_target_leave, cw_win32_target_drop};
    CwWin32Loop *loop = window->loop;
    if (!loop->ole_tried) {
        loop->ole_tried = 1;
        loop->ole = SUCCEEDED(OleInitialize(NULL));
    }
    CwWin32Target *target = loop->ole ? calloc(1, sizeof(*target)) : NULL;
    if (target) {
        *target = (CwWin32Target){.face = {&table}, .refs = 1, .window = window};
        if (RegisterDragDrop(window->hwnd, &target->face) == S_OK) window->target = target;
        else free(target);
    }
    if (!window->target) DragAcceptFiles(window->hwnd, TRUE);
    window->accepts_drops = 1;
}

#endif
