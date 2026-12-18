// Asynchronous NSOpenPanel/NSSavePanel bridge using the documented Apple block ABI.
// No runModal: the framework's main-thread event loop remains in control.
#ifndef CARROT_WINDOW_HOST_COCOA_DIALOGS_H
#define CARROT_WINDOW_HOST_COCOA_DIALOGS_H
#include <stdatomic.h>
struct CwCocoaDialog {
    CwCocoaLoop *loop;
    CwCocoaDialog *next;
    CwCocoaId panel;
    uint64_t owner;
    uint32_t request;
    atomic_uint references;
    int listed, completed;
};
typedef struct CwCocoaDialogBlock CwCocoaDialogBlock;
typedef struct CwCocoaBlockDescriptor {
    unsigned long reserved, size;
    void (*copy)(void *, const void *);
    void (*dispose)(const void *);
    const char *signature;
} CwCocoaBlockDescriptor;
struct CwCocoaDialogBlock {
    void *isa;
    int flags, reserved;
    void (*invoke)(CwCocoaDialogBlock *, long);
    const CwCocoaBlockDescriptor *descriptor;
    CwCocoaDialog *dialog;
};
static void cw_cocoa_dialog_ref(CwCocoaDialog *dialog) {
    atomic_fetch_add_explicit(&dialog->references, 1u, memory_order_relaxed);
}
static void cw_cocoa_dialog_unref(CwCocoaDialog *dialog) {
    if (atomic_fetch_sub_explicit(&dialog->references, 1u, memory_order_acq_rel) == 1u) free(dialog);
}
static void cw_cocoa_block_copy(void *destination, const void *source) {
    CwCocoaDialogBlock *out = destination;
    const CwCocoaDialogBlock *in = source;
    out->dialog = in->dialog;
    cw_cocoa_dialog_ref(out->dialog);
}
static void cw_cocoa_block_dispose(const void *block) {
    cw_cocoa_dialog_unref(((const CwCocoaDialogBlock *)block)->dialog);
}
// Detachment and AppKit object releases occur on the main thread. A late block
// retains only a C tombstone, not the destroyed loop/window or an AppKit object.
static int cw_cocoa_dialog_detach(CwCocoaDialog *dialog) {
    int owned = dialog->listed;
    if (dialog->listed && dialog->loop) {
        CwCocoaDialog **entry = &dialog->loop->dialogs;
        while (*entry && *entry != dialog) entry = &(*entry)->next;
        if (*entry == dialog) *entry = dialog->next;
    }
    dialog->listed = 0; dialog->loop = NULL; dialog->next = NULL;
    return owned;
}
static int cw_cocoa_dialog_result(CwCocoaWindow *host, uint32_t request, int status, const char *path, size_t length) {
    if (!host || !host->live) return 0;
    if (status < -1 || status > 1) status = -1;
    if (status != 1) { path = NULL; length = 0; }
    if (status == 1 && (!path || !length || length > CW_COCOA_TEXT_LIMIT || path[0] != '/' || memchr(path, 0, length))) {
        status = -1; path = NULL; length = 0;
    }
    size_t pieces = length ? length / (sizeof(((CwEvent *)0)->text) - 4u) + 1u : 1u;
    if (!cw_cocoa_reserve(host->loop, pieces)) return 0;
    size_t offset = 0;
    do {
        CwEvent event = {0}; event.kind = CW_DIALOG; event.code = request; event.a = status;
        event.length = cw_cocoa_utf8_prefix(path ? path + offset : NULL, length - offset, sizeof(event.text) - 1u);
        event.b = event.length < length - offset;
        if (event.length) memcpy(event.text, path + offset, event.length);
        cw_cocoa_queue(host, event); offset += event.length;
    } while (offset < length);
    return 1;
}
static void cw_cocoa_dialog_complete(CwCocoaDialogBlock *block, long response) {
    CwCocoaDialog *dialog = block->dialog;
    if (dialog->completed) return;
    dialog->completed = 1;
    CwCocoaWindow *host = dialog->loop ? dialog->loop->windows : NULL;
    while (host && (host->token != dialog->owner || !host->live)) host = host->next;
    if (host && !dialog->loop->closing) {
        int status = response == 1l ? 1 : response == 0l ? 0 : -1;
        const char *path = NULL; size_t length = 0;
        if (status == 1) {
            CwCocoaId url = cw_cocoa_id(dialog->panel, "URL");
            if (!url || !cw_cocoa_boolean(url, "isFileURL")) status = -1;
            else {
                CwCocoaId string = cw_cocoa_id(url, "path");
                path = CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(string, cw_cocoa_sel("UTF8String"));
                length = (size_t)CW_COCOA_SEND(unsigned long (*)(CwCocoaId, CwCocoaSel, unsigned long))(
                    string, cw_cocoa_sel("lengthOfBytesUsingEncoding:"), 4ul);
            }
        }
        (void)cw_cocoa_dialog_result(host, dialog->request, status, path, length);
    }
    int owned = cw_cocoa_dialog_detach(dialog);
    if (dialog->panel) {
        cw_cocoa_object(dialog->panel, "orderOut:", NULL);
        cw_cocoa_void(dialog->panel, "release"); dialog->panel = NULL;
    }
    if (owned) cw_cocoa_dialog_unref(dialog);
}
static void cw_cocoa_cancel_dialogs(CwCocoaLoop *loop, uint64_t owner) {
    for (;;) {
        CwCocoaDialog *dialog = loop->dialogs;
        while (dialog && owner && dialog->owner != owner) dialog = dialog->next;
        if (!dialog) break;
        // Do not retain a next-list pointer across AppKit calls: cancellation
        // may synchronously complete other sheets and mutate the whole list.
        int owned = cw_cocoa_dialog_detach(dialog);
        CwCocoaId panel = dialog->panel; dialog->panel = NULL;
        if (panel) {
            cw_cocoa_object(panel, "cancel:", NULL);
            cw_cocoa_object(panel, "orderOut:", NULL);
            cw_cocoa_void(panel, "release");
        }
        if (owned) cw_cocoa_dialog_unref(dialog);
    }
}
static int cw_cocoa_filters_valid(const char *filters, size_t length, int *any) {
    if (!filters || length > 16384u) return 0;
    *any = 0;
    size_t at = 0, pairs = 0;
    while (at < length) {
        if (++pairs > 32u) return 0;
        const char *label_end = memchr(filters + at, 0, length - at);
        if (!label_end || label_end == filters + at || (size_t)(label_end - filters - at) > 255u) return 0;
        at = (size_t)(label_end - filters) + 1u;
        if (at >= length) return 0;
        const char *end = memchr(filters + at, 0, length - at);
        if (!end || end == filters + at || (size_t)(end - filters - at) > 255u) return 0;
        if (end == filters + at + 1u && filters[at] == '*') *any = 1;
        else {
            int component = 0;
            for (size_t p = at; p < (size_t)(end - filters); ++p) {
                unsigned char c = (unsigned char)filters[p];
                if (c == '.' || c == ';') { if (!component) return 0; component = 0; }
                else if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '_') component = 1;
                else return 0;
            }
            if (!component) return 0;
        }
        at = (size_t)(end - filters) + 1u;
    }
    return 1;
}
static void cw_cocoa_dialog_filters(CwCocoaId panel, const char *filters, size_t length, int any) {
    if (!length || any) return;
    CwCocoaId extensions = cw_cocoa_id(cw_cocoa_runtime.get_class("NSMutableArray"), "array");
    size_t at = 0;
    while (at < length) {
        at += strlen(filters + at) + 1u; // Complete pairs were validated first.
        const char *pattern = filters + at;
        size_t size = strlen(pattern), start = 0;
        for (size_t i = 0; i <= size; ++i) if (i == size || pattern[i] == ';') {
            CwCocoaId value = cw_cocoa_string(pattern + start, i - start);
            cw_cocoa_object(extensions, "addObject:", value); cw_cocoa_void(value, "release");
            start = i + 1u;
        }
        at += size + 1u;
    }
    // Never pass an empty array: NSSavePanel raises an exception for that.
    if (cw_cocoa_number(extensions, "count")) cw_cocoa_object(panel, "setAllowedFileTypes:", extensions);
    cw_cocoa_bool(panel, "setAllowsOtherFileTypes:", 1); // Filters are hints, not validation.
}
static int cw_cocoa_dialog_location(CwCocoaId panel, int kind, const char *location) {
    if (!*location) return 1;
    CwCocoaId path = cw_cocoa_string(location, strlen(location));
    if (!path) return cw_fail("AppKit dialog starting location is not valid UTF-8");
    unsigned char directory = 0;
    CwCocoaId manager = cw_cocoa_id(cw_cocoa_runtime.get_class("NSFileManager"), "defaultManager");
    CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId, unsigned char *))(
        manager, cw_cocoa_sel("fileExistsAtPath:isDirectory:"), path, &directory);
    CwCocoaId parent = directory ? path : cw_cocoa_id(path, "stringByDeletingLastPathComponent");
    CwCocoaId url = cw_cocoa_id1(cw_cocoa_runtime.get_class("NSURL"), "fileURLWithPath:", parent);
    if (url) cw_cocoa_object(panel, "setDirectoryURL:", url);
    if (kind == 2 && !directory) cw_cocoa_object(panel, "setNameFieldStringValue:", cw_cocoa_id(path, "lastPathComponent"));
    cw_cocoa_void(path, "release");
    return 1;
}
static int cw_cocoa_dialog(void *opaque, void *owner, uint32_t request, int kind, const char *filters, size_t length, const char *location) {
    CwCocoaLoop *loop = opaque;
    CwCocoaWindow *host = owner;
    int any = 0;
    if (!host || !host->live || host->loop != loop || kind < 1 || kind > 3 || !location
        || !cw_cocoa_filters_valid(filters, length, &any) || (kind == 3 && length) || !cw_cocoa_main()) return cw_fail("Invalid AppKit dialog request");
    for (CwCocoaDialog *d = loop->dialogs; d; d = d->next)
        if (d->owner == host->token) return cw_fail("An AppKit dialog is already open for this window");
    CwCocoaRuntime *r = &cw_cocoa_runtime;
    if (!r->stack_block) r->stack_block = dlsym(RTLD_DEFAULT, "_NSConcreteStackBlock");
    if (!r->block_copy) *(void **)(&r->block_copy) = dlsym(RTLD_DEFAULT, "_Block_copy");
    if (!r->block_release) *(void **)(&r->block_release) = dlsym(RTLD_DEFAULT, "_Block_release");
    if (!r->stack_block || !r->block_copy || !r->block_release) return cw_fail("Apple block runtime is unavailable for asynchronous panels");
    CwCocoaDialog *dialog = calloc(1, sizeof(*dialog));
    if (!dialog) return cw_fail("Could not allocate AppKit dialog state");
    atomic_init(&dialog->references, 1u);
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId panel = cw_cocoa_id(r->get_class(kind == 2 ? "NSSavePanel" : "NSOpenPanel"), kind == 2 ? "savePanel" : "openPanel");
    if (!panel) { free(dialog); cw_cocoa_void(pool, "drain"); return cw_fail("Could not create AppKit file panel"); }
    if (kind != 2) {
        cw_cocoa_bool(panel, "setCanChooseFiles:", kind == 1);
        cw_cocoa_bool(panel, "setCanChooseDirectories:", kind == 3);
        cw_cocoa_bool(panel, "setAllowsMultipleSelection:", 0);
    }
    cw_cocoa_bool(panel, "setCanCreateDirectories:", 1);
    cw_cocoa_dialog_filters(panel, filters, length, any);
    if (!cw_cocoa_dialog_location(panel, kind, location)) { free(dialog); cw_cocoa_void(pool, "drain"); return 0; }
    dialog->panel = cw_cocoa_id(panel, "retain"); dialog->owner = host->token; dialog->request = request;
    dialog->loop = loop; dialog->listed = 1; dialog->next = loop->dialogs; loop->dialogs = dialog;
    static const CwCocoaBlockDescriptor descriptor = {0, sizeof(CwCocoaDialogBlock), cw_cocoa_block_copy, cw_cocoa_block_dispose, "v16@?0q8"};
    CwCocoaDialogBlock stack = {r->stack_block, (1 << 25) | (1 << 30), 0, cw_cocoa_dialog_complete, &descriptor, dialog};
    void *block = r->block_copy(&stack);
    if (!block) {
        cw_cocoa_dialog_detach(dialog); cw_cocoa_void(dialog->panel, "release"); dialog->panel = NULL;
        cw_cocoa_dialog_unref(dialog); cw_cocoa_void(pool, "drain"); return cw_fail("Could not retain AppKit dialog completion");
    }
    if (cw_cocoa_boolean(host->window, "isVisible") && !cw_cocoa_boolean(host->window, "isMiniaturized"))
        CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, CwCocoaId, void *))(panel, cw_cocoa_sel("beginSheetModalForWindow:completionHandler:"), host->window, block);
    else CW_COCOA_SEND(void (*)(CwCocoaId, CwCocoaSel, void *))(panel, cw_cocoa_sel("beginWithCompletionHandler:"), block);
    r->block_release(block); cw_cocoa_void(pool, "drain");
    return 1;
}
#endif
