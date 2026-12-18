// AccessKit for the opt-in NativeRunner. This does not acquire SDL, attach to
// an SDL window, or post into its event queue. Include after host_access.h to
// share the pinned ABI/loader and the semantic node projection only.
#ifndef CARROT_RADISH_NATIVE_ACCESS_H
#define CARROT_RADISH_NATIVE_ACCESS_H
#if defined(_WIN32)
static SRWLOCK native_access_lock = SRWLOCK_INIT;
static void native_access_enter(void) { AcquireSRWLockExclusive(&native_access_lock); }
static void native_access_leave(void) { ReleaseSRWLockExclusive(&native_access_lock); }
#else
#include <pthread.h>
static pthread_mutex_t native_access_lock = PTHREAD_MUTEX_INITIALIZER;
static void native_access_enter(void) { pthread_mutex_lock(&native_access_lock); }
static void native_access_leave(void) { pthread_mutex_unlock(&native_access_lock); }
#endif
#if defined(_MSC_VER)
#define ACCESS_LOCAL __declspec(thread)
#else
#define ACCESS_LOCAL _Thread_local
#endif

// Window backend tags deliberately match NativeEventLoop's private transport.
enum { ACCESS_WIN32 = 1, ACCESS_APPKIT, ACCESS_WAYLAND, ACCESS_X11 };
#define ACCESS_MAX_NODES 65535u
#define ACCESS_MAX_MESSAGES 128u
#define ACCESS_MAX_TEXT (1024u * 1024u)
#define ACCESS_MAX_TITLE 65535u

typedef struct NativeAccessMessage {
    struct NativeAccessMessage *next;
    uint64_t target;
    uint32_t code;
    double number;
    size_t length;
    char text[];
} NativeAccessMessage;

typedef struct NativeAccessHost {
    struct NativeAccessHost *next;
    const void *owner;
    uintptr_t token;
    int backend;
    char *title;
    Access projection;
    // These are protected by native_access_lock. Callbacks never enter Carrot,
    // use a platform window, or invoke provider code while holding the lock.
    bool reading, overflow;
    uint64_t revision, presented;
    NativeAccessMessage *first, *last;
    size_t messages, bytes;
    // Owner-thread state. The currently returned text is valid up to the next
    // poll/close; the Carrot caller copies it before returning the action.
    NativeAccessMessage *current;
    uint64_t projection_revision;
    bool focus_known, focused, has_bounds;
    accesskit_rect bounds;
} NativeAccessHost;

static ACCESS_LOCAL unsigned char native_access_owner;
static NativeAccessHost *native_access_hosts;
static uintptr_t native_access_last_token;

static NativeAccessHost *native_access_find_locked(uintptr_t token) {
    for (NativeAccessHost *host = native_access_hosts; host; host = host->next)
        if (host->token == token) return host;
    return NULL;
}
static NativeAccessHost *native_access_find(uint64_t token) {
    if (!token || token > UINTPTR_MAX) return NULL;
    native_access_enter();
    NativeAccessHost *host = native_access_find_locked((uintptr_t)token);
    if (host && host->owner != &native_access_owner) host = NULL;
    native_access_leave();
    // Only the owning main thread can unregister or free this object.
    return host;
}
static bool native_access_register(NativeAccessHost *host) {
    native_access_enter();
    if (native_access_last_token != UINTPTR_MAX) {
        host->token = ++native_access_last_token;
        host->owner = &native_access_owner;
        host->next = native_access_hosts;
        native_access_hosts = host;
    }
    native_access_leave();
    return host->token != 0;
}
static void native_access_free_messages(NativeAccessMessage *message) {
    while (message) {
        NativeAccessMessage *next = message->next;
        free(message);
        message = next;
    }
}
static NativeAccessMessage *native_access_discard_locked(NativeAccessHost *host) {
    NativeAccessMessage *first = host->first;
    host->first = host->last = NULL;
    host->messages = host->bytes = 0;
    host->overflow = false;
    return first;
}
static void native_access_unregister(NativeAccessHost *host) {
    native_access_enter();
    NativeAccessHost **entry = &native_access_hosts;
    while (*entry && *entry != host) entry = &(*entry)->next;
    if (*entry == host) *entry = host->next;
    NativeAccessMessage *messages = native_access_discard_locked(host);
    native_access_leave();
    native_access_free_messages(messages);
}
static size_t native_access_text_length(const char *text, size_t limit) {
    size_t length = 0;
    if (text) while (length <= limit && text[length]) ++length;
    return length;
}

static accesskit_tree_update *native_access_activate(void *data) {
    native_access_enter();
    NativeAccessHost *host = native_access_find_locked((uintptr_t)data);
    if (host) {
        host->reading = true;
        ++host->revision; // repeated activations also require a full projection
    }
    native_access_leave();
    return NULL; // The owner supplies a full tree on its next turn, even idle.
}
#if !defined(_WIN32) && !defined(ACCESSKIT_MACOS)
static void native_access_deactivate(void *data) {
    NativeAccessMessage *messages = NULL;
    native_access_enter();
    NativeAccessHost *host = native_access_find_locked((uintptr_t)data);
    if (host) {
        host->reading = false;
        ++host->revision;
        messages = native_access_discard_locked(host);
    }
    native_access_leave();
    native_access_free_messages(messages);
}
#endif
static void native_access_action(accesskit_action_request *request, void *data) {
    if (!request) return;
    native_access_enter();
    const NativeAccessHost *initial = native_access_find_locked((uintptr_t)data);
    bool reading = initial && initial->reading;
    uint64_t revision = reading ? initial->revision : 0;
    native_access_leave();
    if (!reading) { ak.action_request_free(request); return; }
    const char *value;
    double number;
    uint32_t code = access_request_fields(request, &value, &number);
    if (!code || !request->target_node || (code == 5 && !value) || (code == 6 && !isfinite(number))) {
        ak.action_request_free(request);
        return;
    }
    size_t length = native_access_text_length(value, ACCESS_MAX_TEXT);
    NativeAccessMessage *message = NULL;
    if (length <= ACCESS_MAX_TEXT) {
        message = malloc(sizeof(*message) + length + 1);
        if (message) {
            message->next = NULL;
            message->target = request->target_node;
            message->code = code;
            message->number = number;
            message->length = length;
            if (length) memcpy(message->text, value, length);
            message->text[length] = 0;
        }
    }
    // Copy before freeing. Providers can recycle the entire request at once.
    ak.action_request_free(request);
    native_access_enter();
    NativeAccessHost *host = native_access_find_locked((uintptr_t)data);
    if (host && host->reading && host->revision == revision) {
        if (!message || host->messages == ACCESS_MAX_MESSAGES || length > ACCESS_MAX_TEXT - host->bytes) {
            host->overflow = true;
        } else {
            if (host->last) host->last->next = message;
            else host->first = message;
            host->last = message;
            ++host->messages;
            host->bytes += length;
            message = NULL;
        }
    }
    native_access_leave();
    free(message);
}

// The caller borrows real handles from a live window on its owner thread.
// Win32 additionally requires a never-shown HWND. Return zero if no pinned
// provider/adapter is available; native input and presentation still work.
uint64_t carrot_ui_native_access_open(int backend, uint64_t first, uint64_t second, const char *title) {
    if (!title || !first || first > UINTPTR_MAX || second > UINTPTR_MAX) return 0;
#if defined(_WIN32)
    if (backend != ACCESS_WIN32) return 0;
    HWND window = (HWND)(uintptr_t)first;
    if (GetWindowThreadProcessId(window, NULL) != GetCurrentThreadId() || IsWindowVisible(window)) return 0;
#elif defined(ACCESSKIT_MACOS)
    // The NativeEventLoop creates a real AppKit content view/first responder,
    // unlike SDL windows. No global class focus override is needed.
    if (backend != ACCESS_APPKIT || !second) return 0;
    extern int pthread_main_np(void);
    if (!pthread_main_np()) return 0;
#else
    if ((backend != ACCESS_WAYLAND && backend != ACCESS_X11) || !second) return 0;
#endif
    size_t length = native_access_text_length(title, ACCESS_MAX_TITLE);
    if (length > ACCESS_MAX_TITLE || !load_accesskit()) return 0;
    NativeAccessHost *host = calloc(1, sizeof(*host));
    if (!host) return 0;
    host->title = malloc(length + 1);
    if (!host->title || !native_access_register(host)) { free(host->title); free(host); return 0; }
    memcpy(host->title, title, length + 1);
    host->backend = backend;
    // Register before invoking provider code: activation can be synchronous.
    void *token = (void *)host->token;
#if defined(_WIN32)
    host->projection.adapter = ak.windows_subclassing_adapter_new(window, native_access_activate, token, native_access_action, token);
#elif defined(ACCESSKIT_MACOS)
    host->projection.adapter = ak.macos_subclassing_adapter_for_window((void *)(uintptr_t)first, native_access_activate, token, native_access_action, token);
#else
    host->projection.adapter = ak.unix_adapter_new(native_access_activate, token, native_access_action, token, native_access_deactivate, token);
#endif
    if (!host->projection.adapter) {
        native_access_unregister(host);
        free(host->title);
        free(host);
        return 0;
    }
    return (uint64_t)host->token;
}
void carrot_ui_native_access_close(uint64_t token) {
    NativeAccessHost *host = native_access_find(token);
    if (!host) return;
    native_access_unregister(host); // callbacks during or after free see no recipient
#if defined(_WIN32)
    ak.windows_subclassing_adapter_free(host->projection.adapter);
#elif defined(ACCESSKIT_MACOS)
    ak.macos_subclassing_adapter_free(host->projection.adapter);
#else
    ak.unix_adapter_free(host->projection.adapter);
#endif
    clear_entries(&host->projection);
    free(host->current);
    free(host->title);
    free(host);
}
int carrot_ui_native_access_status(uint64_t token) {
    NativeAccessHost *host = native_access_find(token);
    if (!host) return 0;
    native_access_enter();
    int result = host->reading ? 2 : 1;
    native_access_leave();
    return result;
}
int carrot_ui_native_access_pending(uint64_t token) {
    NativeAccessHost *host = native_access_find(token);
    if (!host) return 0;
    native_access_enter();
    int result = host->reading && host->revision != host->presented;
    native_access_leave();
    return result;
}

// Windows tracks HWND focus/geometry itself. AppKit gets view focus; AT-SPI
// gets authoritative client screen geometry on X11 only, with no guessed
// decoration inset. Wayland neither exposes nor receives a global origin.
void carrot_ui_native_access_window(uint64_t token, int focused, double x, double y, double width, double height) {
    NativeAccessHost *host = native_access_find(token);
    if (!host) return;
#if defined(_WIN32) || defined(ACCESSKIT_MACOS)
    (void)x; (void)y; (void)width; (void)height;
#endif
    if (!host->focus_known || host->focused != (focused != 0)) {
        host->focus_known = true;
        host->focused = focused != 0;
#if defined(ACCESSKIT_MACOS)
        accesskit_macos_queued_events *events = ak.macos_subclassing_adapter_update_view_focus_state(host->projection.adapter, host->focused);
        if (events) ak.macos_queued_events_raise(events);
#elif !defined(_WIN32)
        ak.unix_adapter_update_window_focus_state(host->projection.adapter, host->focused);
#endif
    }
#if !defined(_WIN32) && !defined(ACCESSKIT_MACOS)
    if (host->backend == ACCESS_X11 && isfinite(x) && isfinite(y) && isfinite(x + width) && isfinite(y + height) && width > 0 && height > 0) {
        accesskit_rect bounds = {x, y, x + width, y + height};
        if (!host->has_bounds || host->bounds.x0 != bounds.x0 || host->bounds.y0 != bounds.y0
            || host->bounds.x1 != bounds.x1 || host->bounds.y1 != bounds.y1) {
            host->has_bounds = true;
            host->bounds = bounds;
            ak.unix_adapter_set_root_window_bounds(host->projection.adapter, bounds, bounds);
        }
    }
#endif
}

// Returns 1..12 (action), 0 (none), -1 (oversized input or queue overflow).
// Root/node IDs stay u64 throughout; the text pointer is always NUL-terminated.
int carrot_ui_native_access_next(uint64_t token, uint64_t *target, double *number, const char **text) {
    NativeAccessHost *host = native_access_find(token);
    if (!host || !target || !number || !text) return 0;
    free(host->current);
    host->current = NULL;
    native_access_enter();
    bool overflow = host->overflow;
    if (overflow) host->overflow = false;
    else if (host->first) {
        host->current = host->first;
        host->first = host->first->next;
        if (!host->first) host->last = NULL;
        --host->messages;
        host->bytes -= host->current->length;
    }
    native_access_leave();
    if (overflow) return -1;
    const NativeAccessMessage *message = host->current;
    if (!message) return 0;
    *target = message->target;
    *number = message->number;
    *text = message->text;
    return (int)message->code;
}

int carrot_ui_native_access_begin(uint64_t token, size_t count, uint64_t focus) {
    NativeAccessHost *host = native_access_find(token);
    if (!host || count > ACCESS_MAX_NODES) return 0;
    native_access_enter();
    bool reading = host->reading;
    host->projection_revision = host->revision;
    native_access_leave();
    return reading && access_begin_projection(&host->projection, host->title, count, focus);
}
void carrot_ui_native_access_abort(uint64_t token) {
    NativeAccessHost *host = native_access_find(token);
    if (host) clear_entries(&host->projection);
}
int carrot_ui_native_access_node(uint64_t token, uint64_t node, size_t parent, int role, uint32_t flags,
                                 const char *name, const char *description, const char *value,
                                 double number, double x, double y, double width, double height, size_t level) {
    NativeAccessHost *host = native_access_find(token);
    if (!host || !name || !description || !value || !isfinite(number) || !isfinite(x) || !isfinite(y)
        || !isfinite(x + width) || !isfinite(y + height) || width < 0 || height < 0) return 0;
    return access_append_projection(&host->projection, node, parent, role, flags, name, description,
                                     value, number, x, y, width, height, level);
}
void carrot_ui_native_access_range(uint64_t token, double minimum, double maximum, double step) {
    NativeAccessHost *host = native_access_find(token);
    if (host && isfinite(minimum) && isfinite(maximum) && isfinite(step) && minimum <= maximum && step > 0)
        access_projection_range(&host->projection, minimum, maximum, step);
}
void carrot_ui_native_access_scroll(uint64_t token, double x, double y, double xmax, double ymax, int enabled) {
    NativeAccessHost *host = native_access_find(token);
    if (host && isfinite(x) && isfinite(y) && isfinite(xmax) && isfinite(ymax) && x >= 0 && y >= 0 && x <= xmax && y <= ymax)
        access_projection_scroll(&host->projection, x, y, xmax, ymax, enabled);
}
static int native_access_compare_ids(const void *left, const void *right) {
    uint64_t a = *(const uint64_t *)left, b = *(const uint64_t *)right;
    return (a > b) - (a < b);
}
static bool native_access_projection_valid(const Access *projection) {
    if (!projection->entries || projection->used != projection->count) return false;
    uint64_t *ids = malloc(projection->count * sizeof(*ids));
    if (!ids) return false;
    bool focused = false;
    for (size_t i = 0; i < projection->count; ++i) {
        ids[i] = projection->entries[i].id;
        if (ids[i] == projection->focus) focused = true;
    }
    // Invalid duplicate or missing focus IDs must not reach AccessKit's tree
    // invariants. Parent indices were checked as each node was appended.
    qsort(ids, projection->count, sizeof(*ids), native_access_compare_ids);
    for (size_t i = 1; i < projection->count; ++i)
        if (ids[i] == ids[i - 1]) focused = false;
    free(ids);
    return focused;
}
int carrot_ui_native_access_commit(uint64_t token) {
    NativeAccessHost *host = native_access_find(token);
    if (!host) return 0;
    native_access_enter();
    bool still_reading = host->reading && host->revision == host->projection_revision;
    native_access_leave();
    bool accepted = still_reading && native_access_projection_valid(&host->projection)
        && access_commit_projection(&host->projection) == 2;
    clear_entries(&host->projection);
    if (!accepted) return 0;
    native_access_enter();
    // A worker-thread activation/deactivation can race the provider call;
    // never acknowledge a new reader with an update from an older revision.
    if (host->reading && host->revision == host->projection_revision) host->presented = host->projection_revision;
    native_access_leave();
    return 1;
}
#undef ACCESS_LOCAL
#endif
