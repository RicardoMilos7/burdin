// AccessKit C 0.24.0. The optional ABI is pinned, and each dynamic signature
// is checked against the unmodified upstream header at compile time.
#include "accesskit.h"

#define AK_COMMON(F) \
    F(accesskit_node *, node_new, (accesskit_role)) \
    F(void, node_free, (accesskit_node *)) \
    F(void, node_push_child, (accesskit_node *, accesskit_node_id)) \
    F(void, node_set_label, (accesskit_node *, const char *)) \
    F(void, node_set_description, (accesskit_node *, const char *)) \
    F(void, node_set_value, (accesskit_node *, const char *)) \
    F(void, node_set_disabled, (accesskit_node *)) \
    F(void, node_set_selected, (accesskit_node *, bool)) \
    F(void, node_set_expanded, (accesskit_node *, bool)) \
    F(void, node_set_level, (accesskit_node *, size_t)) \
    F(void, node_set_modal, (accesskit_node *)) \
    F(void, node_set_toggled, (accesskit_node *, accesskit_toggled)) \
    F(void, node_set_scroll_x, (accesskit_node *, double)) \
    F(void, node_set_scroll_y, (accesskit_node *, double)) \
    F(void, node_set_scroll_x_min, (accesskit_node *, double)) \
    F(void, node_set_scroll_y_min, (accesskit_node *, double)) \
    F(void, node_set_scroll_x_max, (accesskit_node *, double)) \
    F(void, node_set_scroll_y_max, (accesskit_node *, double)) \
    F(void, node_set_numeric_value, (accesskit_node *, double)) \
    F(void, node_set_min_numeric_value, (accesskit_node *, double)) \
    F(void, node_set_max_numeric_value, (accesskit_node *, double)) \
    F(void, node_set_numeric_value_step, (accesskit_node *, double)) \
    F(void, node_set_live, (accesskit_node *, accesskit_live)) \
    F(void, node_set_bounds, (accesskit_node *, accesskit_rect)) \
    F(void, node_add_action, (accesskit_node *, accesskit_action)) \
    F(accesskit_tree_info *, tree_info_new, (accesskit_node_id)) \
    F(accesskit_tree_update *, tree_update_with_capacity_and_focus, (size_t, accesskit_node_id)) \
    F(void, tree_update_set_tree_info, (accesskit_tree_update *, accesskit_tree_info *)) \
    F(void, tree_update_push_node, (accesskit_tree_update *, accesskit_node_id, accesskit_node *)) \
    F(void, tree_update_free, (accesskit_tree_update *)) \
    F(void, action_request_free, (accesskit_action_request *))

// Older providers can continue sending descriptions and other properties.
#define AK_FIELD_OPTIONAL(F) \
    F(void, node_set_invalid, (accesskit_node *, accesskit_invalid))

#define AK_CALLBACKS accesskit_activation_handler_callback, void *, accesskit_action_handler_callback, void *
#define AK_UPDATE accesskit_tree_update_factory, void *
#if defined(_WIN32)
#define AK_LIBRARY "accesskit-0.24.0.dll"
typedef accesskit_windows_subclassing_adapter Adapter;
#define AK_PLATFORM(F) \
    F(Adapter *, windows_subclassing_adapter_new, (HWND, AK_CALLBACKS)) \
    F(void, windows_subclassing_adapter_free, (Adapter *)) \
    F(accesskit_windows_queued_events *, windows_subclassing_adapter_update_if_active, (Adapter *, AK_UPDATE)) \
    F(void, windows_queued_events_raise, (accesskit_windows_queued_events *))
#elif defined(ACCESSKIT_MACOS)
#define AK_LIBRARY "libaccesskit-0.24.0.dylib"
typedef accesskit_macos_subclassing_adapter Adapter;
#define AK_PLATFORM(F) \
    F(void, macos_add_focus_forwarder_to_window_class, (const char *)) \
    F(Adapter *, macos_subclassing_adapter_for_window, (void *, AK_CALLBACKS)) \
    F(void, macos_subclassing_adapter_free, (Adapter *)) \
    F(accesskit_macos_queued_events *, macos_subclassing_adapter_update_if_active, (Adapter *, AK_UPDATE)) \
    F(accesskit_macos_queued_events *, macos_subclassing_adapter_update_view_focus_state, (Adapter *, bool)) \
    F(void, macos_queued_events_raise, (accesskit_macos_queued_events *))
#else
#define AK_LIBRARY "libaccesskit-0.24.0.so"
typedef accesskit_unix_adapter Adapter;
#define AK_PLATFORM(F) \
    F(Adapter *, unix_adapter_new, (AK_CALLBACKS, accesskit_deactivation_handler_callback, void *)) \
    F(void, unix_adapter_free, (Adapter *)) \
    F(void, unix_adapter_update_if_active, (Adapter *, AK_UPDATE)) \
    F(void, unix_adapter_update_window_focus_state, (Adapter *, bool)) \
    F(void, unix_adapter_set_root_window_bounds, (Adapter *, accesskit_rect, accesskit_rect))
#endif

#define AK_DECLARE(result, name, params) result (*name) params;
#define AK_CHECK(result, name, params) \
    _Static_assert(_Generic(&accesskit_##name, result (*) params: 1, default: 0), "accesskit_" #name);
AK_COMMON(AK_CHECK)
AK_PLATFORM(AK_CHECK)
AK_FIELD_OPTIONAL(AK_CHECK)
typedef struct {
    AK_COMMON(AK_DECLARE)
    AK_PLATFORM(AK_DECLARE)
    AK_FIELD_OPTIONAL(AK_DECLARE)
} AccessKit;
static AccessKit ak;
#undef AK_DECLARE
#undef AK_CHECK

// Provider discovery is separate from attaching an OS adapter. This explicit
// diagnostic probe never initializes SDL, opens a window or contacts a client.
// A successful symbol lookup is not version/origin or screen-reader attestation.
enum { AK_PROVIDER_NOT_PROBED, AK_PROVIDER_AVAILABLE, AK_PROVIDER_INVALID_PATH,
       AK_PROVIDER_LOAD_FAILED, AK_PROVIDER_MISSING_SYMBOL };
#define AK_PROVIDER_DETAIL 8192u
static int access_provider_state;
static char access_provider_detail[AK_PROVIDER_DETAIL] =
    "AccessKit provider not probed. Expected AccessKit C 0.24.0 (" AK_LIBRARY "). "
    "Set CARROT_ACCESSKIT_LIBRARY to its absolute local path; use the explicit doctor --accesskit probe.";
#if defined(_WIN32)
static SRWLOCK access_provider_lock = SRWLOCK_INIT;
static void access_provider_enter(void) { AcquireSRWLockExclusive(&access_provider_lock); }
static void access_provider_leave(void) { ReleaseSRWLockExclusive(&access_provider_lock); }
#else
#include <pthread.h>
static pthread_mutex_t access_provider_lock = PTHREAD_MUTEX_INITIALIZER;
static void access_provider_enter(void) { pthread_mutex_lock(&access_provider_lock); }
static void access_provider_leave(void) { pthread_mutex_unlock(&access_provider_lock); }
#endif
static bool load_accesskit_locked(void) {
    if (ak.node_new) return true; // retain the loaded provider for live adapters
    const char *name = getenv("CARROT_ACCESSKIT_LIBRARY");
    if (name && *name) {
        bool absolute;
#ifdef _WIN32
        absolute = ((name[0] >= 'A' && name[0] <= 'Z') || (name[0] >= 'a' && name[0] <= 'z')) &&
            name[1] == ':' && (name[2] == '\\' || name[2] == '/');
#else
        absolute = *name == '/' && name[1] != '/';
#endif
        if (!absolute || strlen(name) > 4095) {
            access_provider_state = AK_PROVIDER_INVALID_PATH;
            snprintf(access_provider_detail, sizeof(access_provider_detail),
                "Invalid CARROT_ACCESSKIT_LIBRARY: expected an absolute local path (at most 4095 bytes) "
                "to pinned AccessKit C 0.24.0 (%s). No provider was loaded.", AK_LIBRARY);
            return false;
        }
    } else name = AK_LIBRARY;
    Library lib = open_library(name);
    if (!lib) {
        access_provider_state = AK_PROVIDER_LOAD_FAILED;
#ifdef _WIN32
        snprintf(access_provider_detail, sizeof(access_provider_detail),
            "Cannot load AccessKit C 0.24.0 request '%s': Windows loader error %lu. "
            "Expected %s with matching process architecture/dependencies; set CARROT_ACCESSKIT_LIBRARY "
            "to the audited absolute library path. Offline provisioning: packages/radish/tools/accesskit_provider.py.",
            name, (unsigned long)GetLastError(), AK_LIBRARY);
#else
        const char *reason = dlerror();
        snprintf(access_provider_detail, sizeof(access_provider_detail),
            "Cannot load AccessKit C 0.24.0 request '%s': %s. "
            "Expected %s with matching process architecture/dependencies; set CARROT_ACCESSKIT_LIBRARY "
            "to the audited absolute library path. Offline provisioning: packages/radish/tools/accesskit_provider.py.",
            name, reason ? reason : "unknown OS loader error", AK_LIBRARY);
#endif
        return false;
    }
    AccessKit api = {0};
#define AK_LOAD(result, symbol, params) do { \
    void (*fn)(void) = (void (*)(void))UI_SYMBOL(lib, "accesskit_" #symbol); \
    if (!fn) { \
        access_provider_state = AK_PROVIDER_MISSING_SYMBOL; \
        snprintf(access_provider_detail, sizeof(access_provider_detail), \
            "Incompatible AccessKit provider request '%s': missing accesskit_%s. " \
            "Use the pinned AccessKit C 0.24.0 build (%s), not another C/Rust release.", name, #symbol, AK_LIBRARY); \
        UI_UNLOAD(lib); return false; \
    } \
    memcpy(&api.symbol, &fn, sizeof(fn)); \
} while (0);
    AK_COMMON(AK_LOAD)
    AK_PLATFORM(AK_LOAD)
#undef AK_LOAD
#define AK_TRY_LOAD(result, symbol, params) do { \
    void (*fn)(void) = (void (*)(void))UI_SYMBOL(lib, "accesskit_" #symbol); \
    _Static_assert(sizeof(api.symbol) == sizeof(fn), "AccessKit function pointer size"); \
    if (fn) memcpy(&api.symbol, &fn, sizeof(fn)); \
} while (0);
    AK_FIELD_OPTIONAL(AK_TRY_LOAD)
#undef AK_TRY_LOAD
    ak = api;
    access_provider_state = AK_PROVIDER_AVAILABLE;
    snprintf(access_provider_detail, sizeof(access_provider_detail),
        "AccessKit provider available for request '%s' (pinned C 0.24.0 symbol set loaded). "
        "Runtime origin/version is not introspected. Native adapter/client and screen-reader behavior are separate checks. "
        "A loaded provider is retained until process exit; changing it requires restart.", name);
    return true;
}
static bool load_accesskit(void) {
    access_provider_enter();
    bool result = load_accesskit_locked(); // a failed attempt can be retried explicitly
    access_provider_leave();
    return result;
}
// Caller-owned output avoids a race with another explicit retry. The ordinary
// status query does not load a provider or poison a later startup attempt.
int carrot_ui_access_provider_info(int probe, char *out, size_t capacity) {
    if (!out || capacity < AK_PROVIDER_DETAIL) return -1;
    access_provider_enter();
    if (probe) (void)load_accesskit_locked();
    int state = access_provider_state;
    snprintf(out, capacity, "%s", access_provider_detail);
    access_provider_leave();
    return state;
}

typedef struct {
    accesskit_node_id id;
    accesskit_node *node;
} Entry;

struct Access {
    Adapter *adapter;
    size_t count, used;
    accesskit_node_id focus;
    Entry *entries;
    accesskit_tree_update *update;
};

// Returning NULL requests deferred activation. Never call into Carrot on
// AccessKit's worker thread or block it while waiting for the next frame.
static accesskit_tree_update *activate_access(void *token) {
    post((uint32_t)(uintptr_t)token, UI_ACCESS_ACTIVE, 0, 0, NULL);
    return NULL;
}
#if !defined(_WIN32) && !defined(ACCESSKIT_MACOS)
static void deactivate_access(void *token) {
    post((uint32_t)(uintptr_t)token, UI_ACCESS_INACTIVE, 0, 0, NULL);
}
#endif
static uint32_t access_request_fields(const accesskit_action_request *request, const char **text, double *numeric) {
    uint32_t action = 0;
    const char *value = NULL;
    double number = 0;
    switch (request->action) {
    case ACCESSKIT_ACTION_FOCUS: action = 1; break;
    case ACCESSKIT_ACTION_CLICK: action = 2; break;
    case ACCESSKIT_ACTION_INCREMENT: action = 3; break;
    case ACCESSKIT_ACTION_DECREMENT: action = 4; break;
    case ACCESSKIT_ACTION_SET_VALUE:
        if (!request->data.has_value) break;
        if (request->data.value.tag == ACCESSKIT_ACTION_DATA_VALUE) {
            action = 5;
            value = request->data.value.value;
        } else if (request->data.value.tag == ACCESSKIT_ACTION_DATA_NUMERIC_VALUE) {
            action = 6;
            number = request->data.value.numeric_value;
        }
        break;
    case ACCESSKIT_ACTION_SCROLL_UP: action = 7; break;
    case ACCESSKIT_ACTION_SCROLL_DOWN: action = 8; break;
    case ACCESSKIT_ACTION_SCROLL_LEFT: action = 9; break;
    case ACCESSKIT_ACTION_SCROLL_RIGHT: action = 10; break;
    case ACCESSKIT_ACTION_EXPAND: action = 11; break;
    case ACCESSKIT_ACTION_COLLAPSE: action = 12; break;
    }
    *text = value;
    *numeric = number;
    return action;
}

static void request_access(accesskit_action_request *request, void *token) {
    const char *value;
    double number;
    uint32_t action = access_request_fields(request, &value, &number);
    if (action) post_value((uint32_t)(uintptr_t)token, UI_ACCESS_ACTION, action, request->target_node, value, number);
    ak.action_request_free(request);
}

static void access_window(Host *h) {
    if (!h->access) return;
#if defined(_WIN32)
    // The Windows subclassing adapter tracks native window focus itself.
#else
    bool focused = !!(sdl.GetWindowFlags(h->window) & UI_FOCUSED);
    Adapter *adapter = h->access->adapter;
#if defined(ACCESSKIT_MACOS)
    accesskit_macos_queued_events *e = ak.macos_subclassing_adapter_update_view_focus_state(adapter, focused);
    if (e) ak.macos_queued_events_raise(e);
#else
    ak.unix_adapter_update_window_focus_state(adapter, focused);
    // Wayland deliberately has no global window coordinates.
    uint32_t props = sdl.GetWindowProperties(h->window);
    if (!sdl.GetPointerProperty(props, "SDL.window.x11.display", NULL)) return;
    int x, y, w, height, t = 0, l = 0, b = 0, r = 0;
    if (!sdl.GetWindowPosition(h->window, &x, &y) ||
        !sdl.GetWindowSize(h->window, &w, &height)) return;
    sdl.GetWindowBordersSize(h->window, &t, &l, &b, &r);
    accesskit_rect inner = {x, y, (double)x + w, (double)y + height};
    accesskit_rect outer = {inner.x0 - l, inner.y0 - t, inner.x1 + r, inner.y1 + b};
    ak.unix_adapter_set_root_window_bounds(adapter, outer, inner);
#endif
#endif
}

static void access_open(Host *h) {
    if (!load_accesskit()) return;
    Access *a = calloc(1, sizeof(*a));
    if (!a) return;
    void *token = (void *)(uintptr_t)h->token;
#ifdef _WIN32
    HWND hwnd = sdl.GetPointerProperty(sdl.GetWindowProperties(h->window), "SDL.window.win32.hwnd", NULL);
    if (hwnd) a->adapter = ak.windows_subclassing_adapter_new(hwnd, activate_access, token, request_access, token);
#elif defined(ACCESSKIT_MACOS)
    void *window = sdl.GetPointerProperty(sdl.GetWindowProperties(h->window), "SDL.window.cocoa.window", NULL);
    if (window) {
        static bool forwarded;
        if (!forwarded) {
            ak.macos_add_focus_forwarder_to_window_class("SDL3Window");
            forwarded = true;
        }
        a->adapter = ak.macos_subclassing_adapter_for_window(window, activate_access, token, request_access, token);
    }
#else
    a->adapter = ak.unix_adapter_new(activate_access, token, request_access, token, deactivate_access, token);
#endif
    if (!a->adapter) { free(a); return; }
    h->access = a;
    access_window(h);
}

static void clear_entries(Access *a) {
    for (size_t i = 0; i < a->used; ++i) ak.node_free(a->entries[i].node);
    free(a->entries);
    a->entries = NULL;
    a->count = a->used = 0;
}

static void access_close(Host *h) {
    Access *a = h->access;
    if (!a) return;
#ifdef _WIN32
    ak.windows_subclassing_adapter_free(a->adapter);
#elif defined(ACCESSKIT_MACOS)
    ak.macos_subclassing_adapter_free(a->adapter);
#else
    ak.unix_adapter_free(a->adapter);
#endif
    clear_entries(a);
    free(a);
    h->access = NULL;
}

// 0 = provider unavailable, 1 = attached, 2 = active. Skip projection and
// string marshalling entirely when no assistive technology is listening.
int carrot_ui_access_status(uint32_t id) {
    Host *h = lookup(id);
    return !h || !h->access ? 0 : (h->reading ? 2 : 1);
}

static int access_begin_projection(Access *a, const char *title, size_t count, uint64_t focus) {
    if (count >= SIZE_MAX / sizeof(Entry)) return 0;
    clear_entries(a);
    a->entries = calloc(count + 1, sizeof(*a->entries));
    if (!a->entries) return 0;
    a->count = count + 1;
    a->focus = focus;
    accesskit_node *root = ak.node_new(ACCESSKIT_ROLE_WINDOW);
    if (!root) { clear_entries(a); return 0; }
    a->used = 1;
    ak.node_set_label(root, title);
    a->entries[0].node = root; // ID zero reserved for the native window.
    return 1;
}

int carrot_ui_access_begin(uint32_t id, size_t count, uint64_t focus) {
    Host *h = lookup(id);
    return h && h->access && h->reading && access_begin_projection(h->access, sdl.GetWindowTitle(h->window), count, focus);
}

// Exact order of role_number in platform_bridge.ct. Avoid exposing the
// provider's enum discriminants in the public Carrot API.
static const accesskit_role roles[] = {
    ACCESSKIT_ROLE_GROUP, ACCESSKIT_ROLE_LABEL, ACCESSKIT_ROLE_BUTTON, ACCESSKIT_ROLE_CHECK_BOX,
    ACCESSKIT_ROLE_RADIO_BUTTON, ACCESSKIT_ROLE_SWITCH, ACCESSKIT_ROLE_SLIDER, ACCESSKIT_ROLE_PROGRESS_INDICATOR,
    ACCESSKIT_ROLE_IMAGE, ACCESSKIT_ROLE_SCROLL_VIEW, ACCESSKIT_ROLE_SPLITTER, ACCESSKIT_ROLE_TAB_LIST,
    ACCESSKIT_ROLE_MENU, ACCESSKIT_ROLE_TOOLTIP, ACCESSKIT_ROLE_DIALOG, ACCESSKIT_ROLE_TEXT_INPUT,
    ACCESSKIT_ROLE_MULTILINE_TEXT_INPUT, ACCESSKIT_ROLE_LIST, ACCESSKIT_ROLE_TABLE, ACCESSKIT_ROLE_TREE,
    ACCESSKIT_ROLE_COMBO_BOX, ACCESSKIT_ROLE_CANVAS, ACCESSKIT_ROLE_PASSWORD_INPUT,
    ACCESSKIT_ROLE_MENU_ITEM, ACCESSKIT_ROLE_TAB, ACCESSKIT_ROLE_MENU_BAR, ACCESSKIT_ROLE_LIST_ITEM,
    ACCESSKIT_ROLE_ROW_GROUP, ACCESSKIT_ROLE_ROW, ACCESSKIT_ROLE_COLUMN_HEADER, ACCESSKIT_ROLE_CELL,
    ACCESSKIT_ROLE_TREE_ITEM, ACCESSKIT_ROLE_LIST_BOX_OPTION, ACCESSKIT_ROLE_SPIN_BUTTON,
    ACCESSKIT_ROLE_MENU_ITEM_CHECK_BOX, ACCESSKIT_ROLE_MENU_ITEM_RADIO
};

enum { UI_ACCESS_INVALID_FIELD = 16384 };

static int access_append_projection(Access *a, uint64_t node, size_t parent, int role, uint32_t flags,
                          const char *name, const char *description, const char *value,
                          double number, double x, double y, double w, double height, size_t level) {
    if (!node || (unsigned)role >= sizeof(roles) / sizeof(*roles)) return 0;
    if (a->used >= a->count || parent >= a->used) return 0;
    accesskit_node *n = ak.node_new(roles[role]);
    if (!n) return 0;
    ak.node_push_child(a->entries[parent].node, node);
    a->entries[a->used].id = node;
    a->entries[a->used++].node = n;
    accesskit_rect bounds = {x, y, x + w, y + height};
    ak.node_set_bounds(n, bounds);
    if (*name && (roles[role] != ACCESSKIT_ROLE_LABEL || strcmp(name, value))) ak.node_set_label(n, name);
    if (*description) ak.node_set_description(n, description);
    // Every projected node is new. Omitting the property clears old errors.
    if ((flags & UI_ACCESS_INVALID_FIELD) && ak.node_set_invalid)
        ak.node_set_invalid(n, ACCESSKIT_INVALID_TRUE);
    bool spin = roles[role] == ACCESSKIT_ROLE_SPIN_BUTTON;
    if (*value && (spin || !(flags & 128))) ak.node_set_value(n, value);
    if (roles[role] == ACCESSKIT_ROLE_DIALOG) ak.node_set_modal(n);
    if (flags & 1) ak.node_set_disabled(n);
    if (flags & 2) ak.node_add_action(n, ACCESSKIT_ACTION_FOCUS);
    if (flags & 4) ak.node_add_action(n, ACCESSKIT_ACTION_CLICK);
    if (flags & 8) ak.node_set_live(n, ACCESSKIT_LIVE_POLITE);
    if (flags & 16) ak.node_set_toggled(n, (flags & 32) ? ACCESSKIT_TOGGLED_TRUE : ACCESSKIT_TOGGLED_FALSE);
    if (flags & 256) ak.node_add_action(n, ACCESSKIT_ACTION_SET_VALUE);
    if (flags & 512) ak.node_set_selected(n, !!(flags & 1024));
    if (level) ak.node_set_level(n, level);
    if (flags & 2048) {
        bool open = !!(flags & 4096);
        ak.node_set_expanded(n, open);
        if (flags & 8192) ak.node_add_action(n, open ? ACCESSKIT_ACTION_COLLAPSE : ACCESSKIT_ACTION_EXPAND);
    }
    if (flags & 64) {
        ak.node_add_action(n, ACCESSKIT_ACTION_INCREMENT);
        ak.node_add_action(n, ACCESSKIT_ACTION_DECREMENT);
        if (!spin) ak.node_set_numeric_value_step(n, 0.05);
    }
    if (flags & 128) {
        ak.node_set_min_numeric_value(n, 0);
        ak.node_set_max_numeric_value(n, 1);
        ak.node_set_numeric_value(n, number);
    }
    return 1;
}

int carrot_ui_access_node(uint32_t id, uint64_t node, size_t parent, int role, uint32_t flags,
                          const char *name, const char *description, const char *value,
                          double number, double x, double y, double w, double height, size_t level) {
    Host *h = lookup(id);
    return h && h->access && access_append_projection(h->access, node, parent, role, flags, name, description,
                                                       value, number, x, y, w, height, level);
}

// Integral steppers are not normalized sliders. Preserve the advertised
// range even when the control is disabled.
static void access_projection_range(Access *a, double minimum, double maximum, double step) {
    if (a->used < 2) return;
    accesskit_node *n = a->entries[a->used - 1].node;
    ak.node_set_min_numeric_value(n, minimum);
    ak.node_set_max_numeric_value(n, maximum);
    ak.node_set_numeric_value_step(n, step);
}

void carrot_ui_access_range(uint32_t id, double minimum, double maximum, double step) {
    Host *h = lookup(id);
    if (h && h->access) access_projection_range(h->access, minimum, maximum, step);
}

// Only the just-appended scroll view can receive these metrics. Do not
// expose an action for a direction which is already at its limit.
static void access_projection_scroll(Access *a, double x, double y, double xmax, double ymax, int enabled) {
    if (a->used < 2) return;
    accesskit_node *n = a->entries[a->used - 1].node;
    ak.node_set_scroll_x(n, x);
    ak.node_set_scroll_y(n, y);
    ak.node_set_scroll_x_min(n, 0);
    ak.node_set_scroll_y_min(n, 0);
    ak.node_set_scroll_x_max(n, xmax);
    ak.node_set_scroll_y_max(n, ymax);
    if (!enabled) return;
    if (x > 0) ak.node_add_action(n, ACCESSKIT_ACTION_SCROLL_LEFT);
    if (y > 0) ak.node_add_action(n, ACCESSKIT_ACTION_SCROLL_UP);
    if (x < xmax) ak.node_add_action(n, ACCESSKIT_ACTION_SCROLL_RIGHT);
    if (y < ymax) ak.node_add_action(n, ACCESSKIT_ACTION_SCROLL_DOWN);
}

void carrot_ui_access_scroll(uint32_t id, double x, double y, double xmax, double ymax, int enabled) {
    Host *h = lookup(id);
    if (h && h->access) access_projection_scroll(h->access, x, y, xmax, ymax, enabled);
}

// The factory is called synchronously, at most once. Ownership transfers to
// the provider only if it is still active; otherwise we must free the update.
static accesskit_tree_update *take_update(void *userdata) {
    Access *a = userdata;
    accesskit_tree_update *update = a->update;
    a->update = NULL;
    return update;
}

// 0 = incomplete/failed, 1 = provider did not consume, 2 = ownership transferred.
static int access_commit_projection(Access *a) {
    if (!a->entries || a->used != a->count) return 0;
    a->update = ak.tree_update_with_capacity_and_focus(a->count, a->focus);
    if (!a->update) return 0;
    accesskit_tree_info *info = ak.tree_info_new(0);
    if (!info) { ak.tree_update_free(a->update); a->update = NULL; return 0; }
    ak.tree_update_set_tree_info(a->update, info);
    for (size_t i = 0; i < a->count; ++i) {
        ak.tree_update_push_node(a->update, a->entries[i].id, a->entries[i].node);
    }
    a->used = 0;
    clear_entries(a);
#ifdef _WIN32
    accesskit_windows_queued_events *e = ak.windows_subclassing_adapter_update_if_active(a->adapter, take_update, a);
    if (e) ak.windows_queued_events_raise(e);
#elif defined(ACCESSKIT_MACOS)
    accesskit_macos_queued_events *e = ak.macos_subclassing_adapter_update_if_active(a->adapter, take_update, a);
    if (e) ak.macos_queued_events_raise(e);
#else
    ak.unix_adapter_update_if_active(a->adapter, take_update, a);
#endif
    if (a->update) {
        ak.tree_update_free(a->update);
        a->update = NULL;
        return 1;
    }
    return 2;
}

int carrot_ui_access_commit(uint32_t id) {
    Host *h = lookup(id);
    return h && h->access && access_commit_projection(h->access) != 0;
}
