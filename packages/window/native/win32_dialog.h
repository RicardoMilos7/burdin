// Windows Common Item Dialogs with one independently owned STA per active
// call. The event loop never blocks in IFileDialog::Show and no worker
// borrows the initiating HWND or the native event loop's allocations.
#ifndef CARROT_WINDOW_WIN32_DIALOG_H
#define CARROT_WINDOW_WIN32_DIALOG_H

#ifndef COBJMACROS
#define COBJMACROS
#endif
#include <shobjidl.h>
#include <process.h>
#include <stdio.h>

#define CW_WIN32_DIALOG_THREADS 8
#define CW_WIN32_DIALOG_PENDING 32u
#define CW_WIN32_DIALOG_FILTERS 32u
#define CW_WIN32_DIALOG_FILTER_BYTES 16384u
#define CW_WIN32_DIALOG_PATH_UNITS 32767u
#define CW_WIN32_DIALOG_PATHS 256u
#define CW_WIN32_DIALOG_BYTES ((size_t)1024 * 1024)
#define CW_WIN32_DIALOG_TIMER ((UINT_PTR)1)

struct CwWin32Dialog {
    CwWin32Dialog *next; // main-owner thread only
    uint64_t window;    // token, never a borrowed window pointer or HWND
    uint32_t request;
    int kind;
    wchar_t *location;
    COMDLG_FILTERSPEC filters[CW_WIN32_DIALOG_FILTERS];
    UINT filter_count;
    volatile LONG refs, cancelled, finished;
    IFileDialog *picker; // STA only, including its cancellation timer
    int status;
    char error[128];
    char *result;
    // A completely staged, owned UTF-8 selection. NULs are storage only;
    // each path is streamed independently after the STA publishes finished.
    size_t result_bytes, result_capacity, sent;
    uint32_t result_offsets[CW_WIN32_DIALOG_PATHS];
    UINT result_count, result_index;
};

static volatile LONG cw_win32_dialog_threads;
static const wchar_t cw_win32_dialog_class[] = L"Carrot.NativeDialog.1";

static int cw_win32_get_flag(volatile LONG *flag) { return InterlockedCompareExchange(flag, 0, 0) != 0; }

static void cw_win32_dialog_release(CwWin32Dialog *job) {
    if (InterlockedDecrement(&job->refs)) return;
    for (UINT i = 0; i < job->filter_count; ++i) {
        free((void *)job->filters[i].pszName);
        free((void *)job->filters[i].pszSpec);
    }
    free(job->location);
    free(job->result);
    free(job);
}

static wchar_t *cw_win32_dialog_wide(const char *text, size_t length) {
    if (!text || !length || length > (size_t)CW_WIN32_DIALOG_PATH_UNITS * 4) return NULL;
    int units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, (int)length, NULL, 0);
    if (units <= 0 || (unsigned)units > CW_WIN32_DIALOG_PATH_UNITS) return NULL;
    wchar_t *wide = malloc(((size_t)units + 1) * sizeof(*wide));
    if (!wide) return NULL;
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, (int)length, wide, units) != units) {
        free(wide);
        return NULL;
    }
    wide[units] = 0;
    return wide;
}

static wchar_t *cw_win32_dialog_pattern(const char *hint, size_t bytes) {
    if (!bytes || bytes > 255) return NULL;
    if (bytes == 1 && hint[0] == '*') return cw_win32_dialog_wide("*.*", 3);
    // COMDLG_FILTERSPEC takes semicolon-delimited globs. The shared input
    // carries bare extensions and compound suffixes, e.g. txt;tar.gz.
    char globs[3 * 255];
    size_t offset = 0, used = 0;
    while (offset < bytes) {
        const char *current = hint + offset;
        const char *sep = memchr(current, ';', bytes - offset);
        size_t size = sep ? (size_t)(sep - current) : bytes - offset;
        int component = 0;
        for (size_t i = 0; i < size; ++i) {
            unsigned char c = (unsigned char)current[i];
            if (c == '.' && component) component = 0;
            else if ((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '_' || c == '-')
                component = 1;
            else return NULL;
        }
        if (!component) return NULL;
        if (used) globs[used++] = ';';
        globs[used++] = '*';
        globs[used++] = '.';
        memcpy(globs + used, current, size);
        used += size;
        offset += size;
        if (sep && ++offset == bytes) return NULL;
    }
    return cw_win32_dialog_wide(globs, used);
}

static int cw_win32_dialog_filters(CwWin32Dialog *job, const char *filters, size_t length) {
    while (length) {
        if (job->filter_count == CW_WIN32_DIALOG_FILTERS) return 0;
        const char *label_end = memchr(filters, 0, length);
        if (!label_end || label_end == filters) return 0;
        size_t label_bytes = (size_t)(label_end - filters);
        const char *pattern = label_end + 1;
        const char *pattern_end = memchr(pattern, 0, length - label_bytes - 1);
        if (!pattern_end || pattern_end == pattern) return 0;
        wchar_t *wide_label = label_bytes <= 255 ? cw_win32_dialog_wide(filters, label_bytes) : NULL;
        wchar_t *wide_pattern = cw_win32_dialog_pattern(pattern, (size_t)(pattern_end - pattern));
        if (!wide_label || !wide_pattern) {
            free(wide_label);
            free(wide_pattern);
            return 0;
        }
        job->filters[job->filter_count++] = (COMDLG_FILTERSPEC){wide_label, wide_pattern};
        length -= (size_t)(pattern_end - filters) + 1;
        filters = pattern_end + 1;
    }
    return 1;
}

static void cw_win32_dialog_error(CwWin32Dialog *job, const char *message, HRESULT result) {
    job->status = -1;
    snprintf(job->error, sizeof(job->error), "%s (0x%08lx)", message, (unsigned long)(uint32_t)result);
}

static LRESULT CALLBACK cw_win32_dialog_proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == WM_NCCREATE) {
        if (!lparam) return FALSE;
        const CREATESTRUCTW *create = (const CREATESTRUCTW *)lparam;
        SetLastError(ERROR_SUCCESS);
        if (!SetWindowLongPtrW(hwnd, GWLP_USERDATA, (LONG_PTR)create->lpCreateParams) && GetLastError() != ERROR_SUCCESS)
            return FALSE;
    }
    CwWin32Dialog *job = (CwWin32Dialog *)GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if (message == WM_TIMER && wparam == CW_WIN32_DIALOG_TIMER && job && job->picker &&
        cw_win32_get_flag(&job->cancelled)) {
        // Runs inside the STA's modal message pump, not from the owning
        // Carrot thread. Leave the timer alive if the dialog isn't ready yet.
        if (SUCCEEDED(IFileDialog_Close(job->picker, HRESULT_FROM_WIN32(ERROR_CANCELLED))))
            KillTimer(hwnd, CW_WIN32_DIALOG_TIMER);
        return 0;
    }
    if (message == WM_NCDESTROY) SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

static HWND cw_win32_dialog_signal(CwWin32Dialog *job) {
    HINSTANCE instance = GetModuleHandleW(NULL);
    if (!instance) return NULL;
    WNDCLASSEXW cls = {.cbSize = sizeof(cls), .lpfnWndProc = cw_win32_dialog_proc,
        .hInstance = instance, .lpszClassName = cw_win32_dialog_class};
    if (!RegisterClassExW(&cls)) {
        if (GetLastError() != ERROR_CLASS_ALREADY_EXISTS || !GetClassInfoExW(instance, cw_win32_dialog_class, &cls) ||
            cls.lpfnWndProc != cw_win32_dialog_proc) return NULL;
    }
    return CreateWindowExW(0, cw_win32_dialog_class, L"", 0, 0, 0, 0, 0,
        HWND_MESSAGE, NULL, instance, job);
}

static HRESULT cw_win32_dialog_options(CwWin32Dialog *job) {
    FILEOPENDIALOGOPTIONS options;
    HRESULT result = IFileDialog_GetOptions(job->picker, &options);
    if (FAILED(result)) return result;
    options |= FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST;
    if (job->kind == 4) options |= FOS_ALLOWMULTISELECT;
    else options &= ~FOS_ALLOWMULTISELECT;
    if (job->kind == 1 || job->kind == 4) options |= FOS_FILEMUSTEXIST;
    if (job->kind == 2) options |= FOS_OVERWRITEPROMPT;
    if (job->kind == 3) options |= FOS_PICKFOLDERS;
    result = IFileDialog_SetOptions(job->picker, options);
    if (FAILED(result)) return result;
    if (job->filter_count) {
        result = IFileDialog_SetFileTypes(job->picker, job->filter_count, job->filters);
        if (FAILED(result)) return result;
    }
    if (job->location) {
        // Location is a hint, not a file-system permission or constraint.
        // A stale or unavailable directory should not prevent choosing one.
        IShellItem *folder = NULL;
        if (SUCCEEDED(SHCreateItemFromParsingName(job->location, NULL, &IID_IShellItem, (void **)&folder)) && folder) {
            SFGAOF attrs = 0;
            if (SUCCEEDED(IShellItem_GetAttributes(folder, SFGAO_FOLDER | SFGAO_FILESYSTEM, &attrs)) &&
                (attrs & (SFGAO_FOLDER | SFGAO_FILESYSTEM)) == (SFGAO_FOLDER | SFGAO_FILESYSTEM))
                IFileDialog_SetDefaultFolder(job->picker, folder);
            IShellItem_Release(folder);
        }
    }
    return S_OK;
}

// Copy each filesystem path while its COM owner is still live. The whole
// selection is bounded including storage terminators, not just event bytes.
static HRESULT cw_win32_dialog_add_path(CwWin32Dialog *job, const wchar_t *wide) {
    if (!wide) return E_INVALIDARG;
    size_t units = 0;
    while (units <= CW_WIN32_DIALOG_PATH_UNITS && wide[units]) ++units;
    int bytes = units > 0 && units <= CW_WIN32_DIALOG_PATH_UNITS ?
        WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)units, NULL, 0, NULL, NULL) : 0;
    if (bytes <= 0) return HRESULT_FROM_WIN32(ERROR_NO_UNICODE_TRANSLATION);
    if (job->result_count >= CW_WIN32_DIALOG_PATHS ||
        (size_t)bytes >= CW_WIN32_DIALOG_BYTES - job->result_bytes)
        return HRESULT_FROM_WIN32(ERROR_BUFFER_OVERFLOW);
    size_t required = job->result_bytes + (size_t)bytes + 1;
    if (required > job->result_capacity) {
        size_t capacity = job->result_capacity ? job->result_capacity : 256;
        while (capacity < required) capacity *= 2;
        char *packed = realloc(job->result, capacity);
        if (!packed) return E_OUTOFMEMORY;
        job->result = packed;
        job->result_capacity = capacity;
    }
    char *text = job->result + job->result_bytes;
    if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)units,
            text, bytes, NULL, NULL) != bytes)
        return HRESULT_FROM_WIN32(ERROR_NO_UNICODE_TRANSLATION);
    text[bytes] = 0;
    job->result_offsets[job->result_count++] = (uint32_t)job->result_bytes;
    job->result_bytes = required;
    return S_OK;
}

static HRESULT cw_win32_dialog_item_path(CwWin32Dialog *job, IShellItem *item) {
    wchar_t *wide = NULL;
    HRESULT result = IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &wide);
    if (SUCCEEDED(result)) result = wide ? cw_win32_dialog_add_path(job, wide) : E_FAIL;
    CoTaskMemFree(wide);
    return result;
}

static HRESULT cw_win32_dialog_path(CwWin32Dialog *job) {
    IShellItem *item = NULL;
    IShellItemArray *items = NULL;
    IFileOpenDialog *open = NULL;
    HRESULT result;
    if (job->kind == 4) {
        result = IFileDialog_QueryInterface(job->picker, &IID_IFileOpenDialog, (void **)&open);
        if (FAILED(result) || !open) { if (SUCCEEDED(result)) result = E_FAIL; goto finish; }
        result = IFileOpenDialog_GetResults(open, &items);
        if (FAILED(result) || !items) { if (SUCCEEDED(result)) result = E_FAIL; goto finish; }
        DWORD count = 0;
        result = IShellItemArray_GetCount(items, &count);
        if (FAILED(result)) goto finish;
        if (!count || count > CW_WIN32_DIALOG_PATHS) {
            result = HRESULT_FROM_WIN32(count ? ERROR_BUFFER_OVERFLOW : ERROR_INVALID_DATA);
            goto finish;
        }
        for (DWORD i = 0; i < count; ++i) {
            result = IShellItemArray_GetItemAt(items, i, &item);
            if (FAILED(result) || !item) { if (SUCCEEDED(result)) result = E_FAIL; goto finish; }
            result = cw_win32_dialog_item_path(job, item);
            IShellItem_Release(item);
            item = NULL;
            if (FAILED(result)) goto finish;
        }
    } else {
        result = IFileDialog_GetResult(job->picker, &item);
        if (SUCCEEDED(result)) result = item ? cw_win32_dialog_item_path(job, item) : E_FAIL;
    }
finish:
    if (item) IShellItem_Release(item);
    if (items) IShellItemArray_Release(items);
    if (open) IFileOpenDialog_Release(open);
    if (FAILED(result)) {
        // Never expose a selected prefix if any later item cannot be copied.
        free(job->result);
        job->result = NULL;
        job->result_bytes = job->result_capacity = job->sent = 0;
        job->result_count = job->result_index = 0;
    }
    return result;
}

static unsigned __stdcall cw_win32_dialog_thread(void *opaque) {
    CwWin32Dialog *job = opaque;
    if (cw_win32_get_flag(&job->cancelled)) goto finished;
    HRESULT result = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    if (FAILED(result)) { cw_win32_dialog_error(job, "Cannot initialize the Win32 dialog apartment", result); goto finished; }
    HWND signal = NULL;
    result = CoCreateInstance(job->kind == 2 ? &CLSID_FileSaveDialog : &CLSID_FileOpenDialog, NULL,
        CLSCTX_INPROC_SERVER, &IID_IFileDialog, (void **)&job->picker);
    if (FAILED(result) || !job->picker) {
        cw_win32_dialog_error(job, "Cannot create the Windows file chooser", FAILED(result) ? result : E_FAIL);
        goto uninitialize;
    }
    result = cw_win32_dialog_options(job);
    if (FAILED(result)) { cw_win32_dialog_error(job, "Cannot configure the Windows file chooser", result); goto uninitialize; }
    if (cw_win32_get_flag(&job->cancelled)) goto uninitialize;
    signal = cw_win32_dialog_signal(job);
    if (!signal || !SetTimer(signal, CW_WIN32_DIALOG_TIMER, 80, NULL)) {
        cw_win32_dialog_error(job, "Cannot initialize Windows file chooser cancellation", E_FAIL);
        goto uninitialize;
    }
    // Owner identity is the token used for routing/cancellation. The shell's
    // top-level dialog is not natively modal to a borrowed, recyclable HWND.
    result = IFileDialog_Show(job->picker, NULL);
    if (cw_win32_get_flag(&job->cancelled) || result == HRESULT_FROM_WIN32(ERROR_CANCELLED)) job->status = 0;
    else if (FAILED(result)) cw_win32_dialog_error(job, "The Windows file chooser failed", result);
    else {
        result = cw_win32_dialog_path(job);
        if (FAILED(result)) cw_win32_dialog_error(job, "Cannot read the selected Windows file-system path", result);
        else job->status = 1;
    }
uninitialize:
    if (signal) { KillTimer(signal, CW_WIN32_DIALOG_TIMER); DestroyWindow(signal); }
    if (job->picker) { IFileDialog_Release(job->picker); job->picker = NULL; }
    CoUninitialize();
finished:
    InterlockedDecrement(&cw_win32_dialog_threads);
    InterlockedExchange(&job->finished, 1);
    cw_win32_dialog_release(job);
    return 0;
}

static int cw_win32_dialog(void *state, void *owner, uint32_t request, int kind,
                           const char *filters, size_t length, const char *location) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window) return 0;
    if (kind < 1 || kind > 4 || (length && !filters) || length > CW_WIN32_DIALOG_FILTER_BYTES ||
        (kind == 3 && length) || !location) return cw_fail("Invalid Win32 file chooser configuration");
    size_t pending = 0;
    for (CwWin32Dialog *job = loop->dialogs; job; job = job->next) {
        if (job->window == window->token) return cw_fail("This Win32 window already has a pending file chooser");
        if (++pending >= CW_WIN32_DIALOG_PENDING) return cw_fail("Too many pending Win32 file choosers");
    }
    CwWin32Dialog *job = calloc(1, sizeof(*job));
    if (!job) return cw_fail("Cannot allocate Win32 file chooser request");
    job->refs = 1; // loop's reference; worker takes one more when launched
    job->window = window->token;
    job->request = request;
    job->kind = kind;
    size_t location_bytes = 0;
    while (location_bytes <= (size_t)CW_WIN32_DIALOG_PATH_UNITS * 4 && location[location_bytes]) ++location_bytes;
    if (location_bytes) job->location = cw_win32_dialog_wide(location, location_bytes);
    if ((location_bytes && !job->location) || !cw_win32_dialog_filters(job, filters, length)) {
        cw_win32_dialog_release(job);
        return cw_fail("Invalid or oversized Win32 file chooser location or file filters");
    }
    if (InterlockedIncrement(&cw_win32_dialog_threads) > CW_WIN32_DIALOG_THREADS) {
        InterlockedDecrement(&cw_win32_dialog_threads);
        cw_win32_dialog_release(job);
        return cw_fail("Too many active Windows file chooser threads");
    }
    InterlockedIncrement(&job->refs);
    uintptr_t thread = _beginthreadex(NULL, 0, cw_win32_dialog_thread, job, 0, NULL);
    if (!thread) {
        InterlockedDecrement(&cw_win32_dialog_threads);
        InterlockedDecrement(&job->refs); // worker did not start
        cw_win32_dialog_release(job);
        return cw_fail("Cannot start Windows file chooser thread");
    }
    CloseHandle((HANDLE)thread); // completion belongs to the refcounted request, not the thread handle
    job->next = loop->dialogs;
    loop->dialogs = job;
    return 1;
}

static void cw_win32_cancel_dialogs(CwWin32Loop *loop, uint64_t window) {
    CwWin32Dialog **next = &loop->dialogs;
    while (*next) {
        CwWin32Dialog *job = *next;
        if (!window || window == job->window) {
            *next = job->next;
            InterlockedExchange(&job->cancelled, 1);
            cw_win32_dialog_release(job);
        } else next = &job->next;
    }
}

static int cw_win32_dialog_poll(CwWin32Loop *loop, CwEvent *out) {
    for (CwWin32Dialog **next = &loop->dialogs; *next; next = &(*next)->next) {
        CwWin32Dialog *job = *next;
        // Interlocked reads synchronize with the worker's completion write.
        if (!cw_win32_get_flag(&job->finished)) continue;
        const char *text = job->error;
        size_t available = strlen(job->error);
        if (job->status == 1) {
            size_t offset = job->result_offsets[job->result_index];
            size_t end = job->result_index + 1 < job->result_count ?
                job->result_offsets[job->result_index + 1] : job->result_bytes;
            text = job->result + offset;
            available = end - offset - 1; // omit the packed path's NUL
        }
        size_t length = available - job->sent;
        if (length >= sizeof(out->text)) {
            length = sizeof(out->text) - 1;
            while (((unsigned char)text[job->sent + length] & 0xc0) == 0x80) --length;
        }
        int more = job->sent + length < available;
        int more_paths = job->status == 1 && !more && job->result_index + 1 < job->result_count;
        *out = (CwEvent){.window = job->window, .kind = CW_DIALOG, .a = job->status,
            .b = more, .modifiers = (uint32_t)more_paths, .code = job->request, .length = length};
        if (length) memcpy(out->text, text + job->sent, length);
        if (more) job->sent += length;
        else if (more_paths) { ++job->result_index; job->sent = 0; }
        else {
            *next = job->next;
            cw_win32_dialog_release(job);
        }
        return 1;
    }
    return 0;
}

#endif
