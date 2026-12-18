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
    int kind, listed, completed;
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
enum { CW_COCOA_DIALOG_PATH_LIMIT = 256 };
typedef struct CwCocoaDialogPaths {
    char *bytes;
    size_t lengths[CW_COCOA_DIALOG_PATH_LIMIT];
    size_t total, capacity, count;
} CwCocoaDialogPaths;

static int cw_cocoa_dialog_path_valid(const char *path, size_t length) {
    return path && length && length <= CW_COCOA_TEXT_LIMIT && path[0] == '/' && !memchr(path, 0, length);
}

// Copies each path immediately: NSString.UTF8String does not transfer ownership.
// The packed bytes contain no separators; lengths preserve every path boundary.
static int cw_cocoa_dialog_append(CwCocoaDialogPaths *paths, const char *path, size_t length) {
    if (paths->count >= CW_COCOA_DIALOG_PATH_LIMIT || length > CW_COCOA_TEXT_LIMIT - paths->total ||
        !cw_cocoa_dialog_path_valid(path, length)) return 0;
    size_t needed = paths->total + length;
    if (needed > paths->capacity) {
        size_t capacity = paths->capacity ? paths->capacity * 2u : 256u;
        if (capacity < needed) capacity = needed;
        if (capacity > CW_COCOA_TEXT_LIMIT) capacity = CW_COCOA_TEXT_LIMIT;
        char *fresh = realloc(paths->bytes, capacity);
        if (!fresh) return 0;
        paths->bytes = fresh;
        paths->capacity = capacity;
    }
    memcpy(paths->bytes + paths->total, path, length);
    paths->lengths[paths->count++] = length;
    paths->total = needed;
    return 1;
}

// Reserve the whole result before queueing anything. After this reservation
// there are only C copies, so no native callback can interleave these events.
static int cw_cocoa_dialog_results(CwCocoaWindow *host, uint32_t request, const CwCocoaDialogPaths *paths) {
    if (!host || !host->live || !paths->count) return 0;
    size_t pieces = 0, start = 0;
    for (size_t i = 0; i < paths->count; ++i) {
        size_t offset = 0;
        while (offset < paths->lengths[i]) {
            size_t length = cw_cocoa_utf8_prefix(paths->bytes + start + offset, paths->lengths[i] - offset,
                                                 sizeof(((CwEvent *)0)->text) - 1u);
            if (!length) return 0;
            offset += length;
            ++pieces;
        }
        start += paths->lengths[i];
    }
    if (!cw_cocoa_reserve(host->loop, pieces)) return 0;
    start = 0;
    for (size_t i = 0; i < paths->count; ++i) {
        size_t offset = 0;
        while (offset < paths->lengths[i]) {
            CwEvent event = {0}; event.kind = CW_DIALOG; event.code = request; event.a = 1;
            size_t remaining = paths->lengths[i] - offset;
            event.length = cw_cocoa_utf8_prefix(paths->bytes + start + offset, remaining, sizeof(event.text) - 1u);
            event.b = event.length < remaining;
            event.modifiers = !event.b && i + 1u < paths->count;
            memcpy(event.text, paths->bytes + start + offset, event.length);
            cw_cocoa_queue(host, event);
            offset += event.length;
        }
        start += paths->lengths[i];
    }
    return 1;
}

static int cw_cocoa_dialog_result(CwCocoaWindow *host, uint32_t request, int status, const char *path, size_t length) {
    if (!host || !host->live) return 0;
    if (status == 1 && cw_cocoa_dialog_path_valid(path, length)) {
        // The single-result boundary can borrow a validated path just for this
        // synchronous queue operation. The resulting events own their bytes.
        CwCocoaDialogPaths one = {.bytes = (char *)path, .lengths = {length}, .total = length, .count = 1};
        return cw_cocoa_dialog_results(host, request, &one);
    }
    if (!cw_cocoa_reserve(host->loop, 1)) return 0;
    CwEvent event = {0}; event.kind = CW_DIALOG; event.code = request; event.a = status == 0 ? 0 : -1;
    cw_cocoa_queue(host, event);
    return 1;
}

static int cw_cocoa_dialog_read_url(CwCocoaDialogPaths *paths, CwCocoaId url) {
    if (!url || !CW_COCOA_SEND(unsigned char (*)(CwCocoaId, CwCocoaSel, CwCocoaId))(
        url, cw_cocoa_sel("isKindOfClass:"), cw_cocoa_runtime.get_class("NSURL")) || !cw_cocoa_boolean(url, "isFileURL"))
        return 0;
    CwCocoaId string = cw_cocoa_id(url, "path");
    if (!string) return 0;
    size_t length = (size_t)CW_COCOA_SEND(unsigned long (*)(CwCocoaId, CwCocoaSel, unsigned long))(
        string, cw_cocoa_sel("lengthOfBytesUsingEncoding:"), 4ul);
    if (!length || length > CW_COCOA_TEXT_LIMIT - paths->total) return 0;
    const char *path = CW_COCOA_SEND(const char *(*)(CwCocoaId, CwCocoaSel))(string, cw_cocoa_sel("UTF8String"));
    return cw_cocoa_dialog_append(paths, path, length);
}

static int cw_cocoa_dialog_read_selection(CwCocoaDialogPaths *paths, CwCocoaId panel, int kind) {
    if (kind != 4) return cw_cocoa_dialog_read_url(paths, cw_cocoa_id(panel, "URL"));
    CwCocoaId urls = cw_cocoa_id(panel, "URLs");
    unsigned long count = cw_cocoa_number(urls, "count");
    if (!count || count > CW_COCOA_DIALOG_PATH_LIMIT) return 0;
    for (unsigned long i = 0; i < count; ++i) {
        CwCocoaId url = CW_COCOA_SEND(CwCocoaId (*)(CwCocoaId, CwCocoaSel, unsigned long))(
            urls, cw_cocoa_sel("objectAtIndex:"), i);
        if (!cw_cocoa_dialog_read_url(paths, url)) return 0;
    }
    return 1;
}

static void cw_cocoa_dialog_complete(CwCocoaDialogBlock *block, long response) {
    CwCocoaDialog *dialog = block->dialog;
    if (dialog->completed) return;
    dialog->completed = 1; // Reentrancy guard, not a successful result.
    CwCocoaDialogPaths paths = {0};
    int status = response == 1l ? 1 : response == 0l ? 0 : -1;
    if (status == 1 && dialog->loop && !dialog->loop->closing && dialog->panel) {
        CwCocoaId panel = cw_cocoa_id(dialog->panel, "retain");
        if (!cw_cocoa_dialog_read_selection(&paths, panel, dialog->kind)) status = -1;
        cw_cocoa_void(panel, "release");
    }
    // Look up the live owner after processing Objective-C objects. A detached
    // completion still owns only its C tombstone and must never publish.
    CwCocoaWindow *host = dialog->loop ? dialog->loop->windows : NULL;
    while (host && (host->token != dialog->owner || !host->live)) host = host->next;
    if (host && !dialog->loop->closing) {
        if (status == 1 && paths.count) {
            if (!cw_cocoa_dialog_results(host, dialog->request, &paths) && !host->loop->failed)
                (void)cw_cocoa_dialog_result(host, dialog->request, -1, NULL, 0);
        } else (void)cw_cocoa_dialog_result(host, dialog->request, status, NULL, 0);
    }
    free(paths.bytes);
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
#ifndef RTLD_DEFAULT
#define RTLD_DEFAULT ((void *)-2)
#endif
static int cw_cocoa_blocks(void) {
    CwCocoaRuntime *r = &cw_cocoa_runtime;
    if (!r->stack_block) r->stack_block = dlsym(RTLD_DEFAULT, "_NSConcreteStackBlock");
    if (!r->block_copy) *(void **)(&r->block_copy) = dlsym(RTLD_DEFAULT, "_Block_copy");
    if (!r->block_release) *(void **)(&r->block_release) = dlsym(RTLD_DEFAULT, "_Block_release");
    return r->stack_block && r->block_copy && r->block_release;
}
static int cw_cocoa_dialog(void *opaque, void *owner, uint32_t request, int kind, const char *filters, size_t length, const char *location) {
    CwCocoaLoop *loop = opaque;
    CwCocoaWindow *host = owner;
    int any = 0;
    if (!host || !host->live || host->loop != loop || kind < 1 || kind > 4 || !location
        || !cw_cocoa_filters_valid(filters, length, &any) || (kind == 3 && length) || !cw_cocoa_main()) return cw_fail("Invalid AppKit dialog request");
    for (CwCocoaDialog *d = loop->dialogs; d; d = d->next)
        if (d->owner == host->token) return cw_fail("An AppKit dialog is already open for this window");
    CwCocoaRuntime *r = &cw_cocoa_runtime;
    if (!cw_cocoa_blocks()) return cw_fail("Apple block runtime is unavailable for asynchronous panels");
    CwCocoaDialog *dialog = calloc(1, sizeof(*dialog));
    if (!dialog) return cw_fail("Could not allocate AppKit dialog state");
    atomic_init(&dialog->references, 1u);
    CwCocoaId pool = cw_cocoa_pool();
    CwCocoaId panel = cw_cocoa_id(r->get_class(kind == 2 ? "NSSavePanel" : "NSOpenPanel"), kind == 2 ? "savePanel" : "openPanel");
    if (!panel) { free(dialog); cw_cocoa_void(pool, "drain"); return cw_fail("Could not create AppKit file panel"); }
    if (kind != 2) {
        cw_cocoa_bool(panel, "setCanChooseFiles:", kind == 1 || kind == 4);
        cw_cocoa_bool(panel, "setCanChooseDirectories:", kind == 3);
        cw_cocoa_bool(panel, "setAllowsMultipleSelection:", kind == 4);
    }
    cw_cocoa_bool(panel, "setCanCreateDirectories:", 1);
    cw_cocoa_dialog_filters(panel, filters, length, any);
    if (!cw_cocoa_dialog_location(panel, kind, location)) { free(dialog); cw_cocoa_void(pool, "drain"); return 0; }
    dialog->panel = cw_cocoa_id(panel, "retain"); dialog->owner = host->token; dialog->request = request; dialog->kind = kind;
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
