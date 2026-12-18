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
    size_t result_bytes, sent;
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
    options &= ~FOS_ALLOWMULTISELECT;
    if (job->kind == 1) options |= FOS_FILEMUSTEXIST;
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

static HRESULT cw_win32_dialog_path(CwWin32Dialog *job) {
    IShellItem *item = NULL;
    HRESULT result = IFileDialog_GetResult(job->picker, &item);
    if (FAILED(result) || !item) return FAILED(result) ? result : E_FAIL;
    wchar_t *wide = NULL;
    result = IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &wide);
    IShellItem_Release(item);
    if (SUCCEEDED(result) && wide) {
        size_t units = 0;
        while (units <= CW_WIN32_DIALOG_PATH_UNITS && wide[units]) ++units;
        int bytes = units > 0 && units <= CW_WIN32_DIALOG_PATH_UNITS ?
            WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)units, NULL, 0, NULL, NULL) : 0;
        if (bytes <= 0) result = HRESULT_FROM_WIN32(ERROR_NO_UNICODE_TRANSLATION);
        else {
            job->result = malloc((size_t)bytes);
            if (!job->result) result = E_OUTOFMEMORY;
            else if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)units,
                         job->result, bytes, NULL, NULL) != bytes) result = HRESULT_FROM_WIN32(ERROR_NO_UNICODE_TRANSLATION);
            else job->result_bytes = (size_t)bytes;
        }
    } else if (SUCCEEDED(result)) result = E_FAIL;
    CoTaskMemFree(wide);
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
    if (kind < 1 || kind > 3 || (length && !filters) || length > CW_WIN32_DIALOG_FILTER_BYTES ||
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
        const char *text = job->status == 1 ? job->result : job->error;
        size_t available = job->status == 1 ? job->result_bytes : strlen(job->error);
        size_t length = available - job->sent;
        if (length >= sizeof(out->text)) {
            length = sizeof(out->text) - 1;
            while (((unsigned char)text[job->sent + length] & 0xc0) == 0x80) --length;
        }
        int more = job->sent + length < available;
        *out = (CwEvent){.window = job->window, .kind = CW_DIALOG, .a = job->status,
            .b = more, .code = job->request, .length = length};
        if (length) memcpy(out->text, text + job->sent, length);
        if (more) job->sent += length;
        else {
            *next = job->next;
            cw_win32_dialog_release(job);
        }
        return 1;
    }
    return 0;
}

#endif
