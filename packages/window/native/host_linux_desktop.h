// Desktop services X11 and Wayland share: the StatusNotifierItem tray with its
// DBusMenu, the settings portal's light/dark signal, and message boxes. D-Bus
// replies and signals are dispatched only from the window loop's own poll, on
// its thread, in a private context; nothing here initializes GTK.
#ifndef CARROT_WINDOW_HOST_LINUX_DESKTOP_H
#define CARROT_WINDOW_HOST_LINUX_DESKTOP_H
#include "window_state.h"
#include "host_portal.h"
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <spawn.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#define CW_TRAY_ITEM_PATH "/StatusNotifierItem"
#define CW_TRAY_MENU_PATH "/StatusNotifierItem/Menu"
#define CW_TRAY_ITEM_FACE "org.kde.StatusNotifierItem"
#define CW_TRAY_MENU_FACE "com.canonical.dbusmenu"
#define CW_TRAY_WATCHER "org.kde.StatusNotifierWatcher"
#define CW_SETTINGS_FACE "org.freedesktop.portal.Settings"
#define CW_TRAY_PRESSED 64u
#define CW_DESKTOP_TIMEOUT 2000

typedef struct _GDBusNodeInfo CwDesktopNode;
typedef struct _GDBusInterfaceInfo CwDesktopFace;
typedef struct _GDBusMethodInvocation CwDesktopCall;
typedef void (*CwDesktopMethod)(CwPortalBus *, const char *, const char *, const char *, const char *,
                                CwPortalVariant *, CwDesktopCall *, void *);
typedef CwPortalVariant *(*CwDesktopProperty)(CwPortalBus *, const char *, const char *, const char *, const char *,
                                              CwPortalError **, void *);
// GDBusInterfaceVTable, including its reserved tail.
typedef struct CwDesktopTable {
    CwDesktopMethod method;
    CwDesktopProperty get;
    void (*set)(void);
    void *reserved[8];
} CwDesktopTable;

#define CW_DESKTOP_FUNCTIONS(F) \
    F(CwDesktopNode *, g_dbus_node_info_new_for_xml, (const char *, CwPortalError **)) \
    F(CwDesktopFace *, g_dbus_node_info_lookup_interface, (CwDesktopNode *, const char *)) \
    F(void, g_dbus_node_info_unref, (CwDesktopNode *)) \
    F(unsigned, g_dbus_connection_register_object, (CwPortalBus *, const char *, CwDesktopFace *, const CwDesktopTable *, void *, CwPortalDestroy, CwPortalError **)) \
    F(int, g_dbus_connection_unregister_object, (CwPortalBus *, unsigned)) \
    F(int, g_dbus_connection_emit_signal, (CwPortalBus *, const char *, const char *, const char *, const char *, CwPortalVariant *, CwPortalError **)) \
    F(void, g_dbus_connection_call, (CwPortalBus *, const char *, const char *, const char *, const char *, CwPortalVariant *, const CwPortalVariantType *, unsigned, int, CwPortalCancel *, CwPortalReady, void *)) \
    F(CwPortalVariant *, g_dbus_connection_call_finish, (CwPortalBus *, CwPortalAsync *, CwPortalError **)) \
    F(void, g_dbus_method_invocation_return_value, (CwDesktopCall *, CwPortalVariant *)) \
    F(void, g_dbus_method_invocation_return_dbus_error, (CwDesktopCall *, const char *, const char *)) \
    F(int32_t, g_variant_get_int32, (CwPortalVariant *)) \
    F(int, g_variant_get_boolean, (CwPortalVariant *)) \
    F(CwPortalVariant *, g_variant_new_fixed_array, (const CwPortalVariantType *, const void *, size_t, size_t))
#define CW_DESKTOP_FIELD(result, name, args) result (*name) args;
typedef struct CwDesktopGio { CW_DESKTOP_FUNCTIONS(CW_DESKTOP_FIELD) } CwDesktopGio;
#undef CW_DESKTOP_FIELD
static CwDesktopGio cw_desktop_gio; // window loops live on the process main thread

static int cw_desktop_load(void) {
    static int loaded;
    if (loaded) return 1;
    if (!cw_portal_load()) return 0;
    void *library = dlopen("libgio-2.0.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!library) return cw_fail("Linux desktop services require the system GIO runtime");
#define CW_DESKTOP_LOAD(result, name, args) do { \
        void *address = dlsym(library, #name); \
        if (!address) return cw_fail("Missing system GIO symbol for Linux desktop services: " #name); \
        memcpy(&cw_desktop_gio.name, &address, sizeof(address)); \
    } while (0);
    CW_DESKTOP_FUNCTIONS(CW_DESKTOP_LOAD)
#undef CW_DESKTOP_LOAD
    return loaded = 1; // the portal code keeps GIO mapped for the process lifetime
}
#undef CW_DESKTOP_FUNCTIONS

typedef struct CwDesktop CwDesktop;
// One bus connection per icon: hosts drop an item when its connection goes,
// which is the only removal they all notice.
typedef struct CwLinuxTray {
    struct CwLinuxTray *next;
    CwDesktop *desktop;
    uint64_t window;
    const CwTray *model; // borrowed from the common registry until HIDE
    CwPortalBus *bus;
    CwDesktopNode *node;
    unsigned item, menu, watcher;
    uint32_t revision;
} CwLinuxTray;
struct CwDesktop {
    CwPortalContext *context;
    CwLinuxTray *trays;
    struct { uint64_t window; uint32_t command; } pressed[CW_TRAY_PRESSED];
    size_t pressed_at, pressed_count;
    CwPortalBus *settings;
    CwPortalCancel *cancel; // pending settings work
    unsigned subscription, outstanding;
    int known, dark; // known: the portal has answered or signalled
};

static int cw_desktop_context(CwDesktop *desktop) {
    if (!cw_desktop_load()) return 0;
    if (!desktop->context) desktop->context = cw_portal_gio.g_main_context_new();
    return 1;
}

static void cw_desktop_pump(CwDesktop *desktop) {
    cw_portal_gio.g_main_context_push_thread_default(desktop->context); // callbacks start more calls
    cw_portal_pump(desktop->context);
    cw_portal_gio.g_main_context_pop_thread_default(desktop->context);
}

static const char *cw_desktop_address(void) {
    const char *address = getenv("DBUS_SESSION_BUS_ADDRESS");
    size_t length = cw_portal_length(address, 4096);
    return length && length <= 4096 ? address : NULL;
}

// Light and dark.

static void cw_settings_value(CwDesktop *desktop, CwPortalVariant *value) {
    CwPortalGio *api = &cw_portal_gio;
    const char *type = api->g_variant_get_type_string(value);
    if (!strcmp(type, "v")) { // Read wraps its answer in one more variant
        CwPortalVariant *inner = api->g_variant_get_child_value(value, 0);
        cw_settings_value(desktop, inner);
        api->g_variant_unref(inner);
    } else if (!strcmp(type, "u")) {
        desktop->dark = api->g_variant_get_uint32(value) == 1; // 0 no preference, 1 dark, 2 light
        desktop->known = 1;
    }
}

static void cw_settings_changed(CwPortalBus *bus, const char *sender, const char *path, const char *face,
                                const char *signal, CwPortalVariant *params, void *data) {
    (void)bus; (void)sender; (void)path; (void)face; (void)signal;
    CwPortalGio *api = &cw_portal_gio;
    if (strcmp(api->g_variant_get_type_string(params), "(ssv)")) return;
    CwPortalVariant *space = api->g_variant_get_child_value(params, 0);
    CwPortalVariant *key = api->g_variant_get_child_value(params, 1);
    CwPortalVariant *value = api->g_variant_get_child_value(params, 2);
    if (!strcmp(api->g_variant_get_string(space, NULL), "org.freedesktop.appearance") &&
        !strcmp(api->g_variant_get_string(key, NULL), "color-scheme")) cw_settings_value(data, value);
    api->g_variant_unref(value);
    api->g_variant_unref(key);
    api->g_variant_unref(space);
}

static void cw_settings_read(CwPortalObject *source, CwPortalAsync *result, void *data) {
    CwDesktop *desktop = data;
    --desktop->outstanding;
    CwPortalVariant *reply = cw_desktop_gio.g_dbus_connection_call_finish((CwPortalBus *)source, result, NULL);
    if (!reply) return;
    CwPortalVariant *value = cw_portal_gio.g_variant_get_child_value(reply, 0);
    if (!desktop->known) cw_settings_value(desktop, value); // a signal is newer than this answer
    cw_portal_gio.g_variant_unref(value);
    cw_portal_gio.g_variant_unref(reply);
}

static void cw_settings_connected(CwPortalObject *source, CwPortalAsync *result, void *data) {
    (void)source;
    CwDesktop *desktop = data;
    CwPortalGio *api = &cw_portal_gio;
    --desktop->outstanding;
    desktop->settings = api->g_dbus_connection_new_for_address_finish(result, NULL);
    if (!desktop->settings) return;
    desktop->subscription = api->g_dbus_connection_signal_subscribe(desktop->settings, CW_PORTAL_SERVICE,
        CW_SETTINGS_FACE, "SettingChanged", CW_PORTAL_OBJECT, "org.freedesktop.appearance", 0,
        cw_settings_changed, desktop, NULL);
    ++desktop->outstanding;
    cw_desktop_gio.g_dbus_connection_call(desktop->settings, CW_PORTAL_SERVICE, CW_PORTAL_OBJECT, CW_SETTINGS_FACE,
        "Read", api->g_variant_new("(ss)", "org.freedesktop.appearance", "color-scheme"), CW_PORTAL_TYPE("(v)"), 0,
        CW_PORTAL_CALL_TIMEOUT, desktop->cancel, cw_settings_read, desktop);
}

// Best effort: without a session bus or a portal the theme simply never
// changes. GTK_THEME pins the appearance, so nothing is watched under it.
static void cw_desktop_watch(CwDesktop *desktop) {
    const char *address = cw_desktop_address(), *pinned = getenv("GTK_THEME");
    if (desktop->cancel || !address || (pinned && *pinned) || !cw_desktop_context(desktop)) return;
    CwPortalGio *api = &cw_portal_gio;
    desktop->cancel = api->g_cancellable_new();
    api->g_main_context_push_thread_default(desktop->context);
    ++desktop->outstanding;
    api->g_dbus_connection_new_for_address(address, CW_PORTAL_CONNECTION_FLAGS, NULL, desktop->cancel,
                                           cw_settings_connected, desktop);
    api->g_main_context_pop_thread_default(desktop->context);
}

static int cw_desktop_dark(const CwDesktop *desktop, int fallback) { return desktop->known ? desktop->dark : fallback; }

// Report a change once per window. `shown` is what the window last reported.
static int cw_desktop_theme(const CwDesktop *desktop, int *shown, uint64_t window, CwEvent *out) {
    if (!desktop->known || *shown == desktop->dark) return 0;
    *shown = desktop->dark;
    *out = (CwEvent){.window = window, .kind = CW_THEME, .a = desktop->dark};
    return 1;
}

// Tray.

static const char cw_tray_xml[] =
    "<node><interface name='" CW_TRAY_ITEM_FACE "'>"
    "<property name='Category' type='s' access='read'/><property name='Id' type='s' access='read'/>"
    "<property name='Title' type='s' access='read'/><property name='Status' type='s' access='read'/>"
    "<property name='WindowId' type='i' access='read'/><property name='IconName' type='s' access='read'/>"
    "<property name='IconPixmap' type='a(iiay)' access='read'/>"
    "<property name='ToolTip' type='(sa(iiay)ss)' access='read'/>"
    "<property name='ItemIsMenu' type='b' access='read'/><property name='Menu' type='o' access='read'/>"
    "<method name='ContextMenu'><arg type='i' direction='in'/><arg type='i' direction='in'/></method>"
    "<method name='Activate'><arg type='i' direction='in'/><arg type='i' direction='in'/></method>"
    "<method name='SecondaryActivate'><arg type='i' direction='in'/><arg type='i' direction='in'/></method>"
    "<method name='Scroll'><arg type='i' direction='in'/><arg type='s' direction='in'/></method>"
    "<signal name='NewTitle'/><signal name='NewIcon'/><signal name='NewToolTip'/>"
    "<signal name='NewStatus'><arg type='s'/></signal></interface>"
    "<interface name='" CW_TRAY_MENU_FACE "'>"
    "<property name='Version' type='u' access='read'/><property name='TextDirection' type='s' access='read'/>"
    "<property name='Status' type='s' access='read'/><property name='IconThemePath' type='as' access='read'/>"
    "<method name='GetLayout'><arg type='i' direction='in'/><arg type='i' direction='in'/><arg type='as' direction='in'/>"
    "<arg type='u' direction='out'/><arg type='(ia{sv}av)' direction='out'/></method>"
    "<method name='GetGroupProperties'><arg type='ai' direction='in'/><arg type='as' direction='in'/>"
    "<arg type='a(ia{sv})' direction='out'/></method>"
    "<method name='GetProperty'><arg type='i' direction='in'/><arg type='s' direction='in'/><arg type='v' direction='out'/></method>"
    "<method name='Event'><arg type='i' direction='in'/><arg type='s' direction='in'/><arg type='v' direction='in'/>"
    "<arg type='u' direction='in'/></method>"
    "<method name='EventGroup'><arg type='a(isvu)' direction='in'/><arg type='ai' direction='out'/></method>"
    "<method name='AboutToShow'><arg type='i' direction='in'/><arg type='b' direction='out'/></method>"
    "<method name='AboutToShowGroup'><arg type='ai' direction='in'/><arg type='ai' direction='out'/><arg type='ai' direction='out'/></method>"
    "<signal name='ItemsPropertiesUpdated'><arg type='a(ia{sv})'/><arg type='a(ias)'/></signal>"
    "<signal name='LayoutUpdated'><arg type='u'/><arg type='i'/></signal>"
    "<signal name='ItemActivationRequested'><arg type='i'/><arg type='u'/></signal></interface></node>";

static CwPortalVariant *cw_tray_built(CwPortalBuilder *builder) {
    CwPortalVariant *value = cw_portal_gio.g_variant_builder_end(builder);
    cw_portal_gio.g_variant_builder_unref(builder);
    return value;
}

// ARGB32 in network byte order, in the sizes panels ask for.
static CwPortalVariant *cw_tray_pixmaps(const CwTray *model) {
    static const int sizes[] = {22, 32, 48, 64};
    CwPortalBuilder *list = cw_portal_gio.g_variant_builder_new(CW_PORTAL_TYPE("a(iiay)"));
    uint8_t *pixels = malloc(64u * 64u * 4u);
    for (size_t i = 0; pixels && i < sizeof(sizes) / sizeof(*sizes); ++i) {
        size_t length = (size_t)sizes[i] * (size_t)sizes[i] * 4u;
        cw_tray_square(model, sizes[i], pixels);
        for (size_t at = 0; at < length; at += 4) {
            uint8_t alpha = pixels[at + 3];
            memmove(pixels + at + 1, pixels + at, 3);
            pixels[at] = alpha;
        }
        cw_portal_gio.g_variant_builder_add(list, "(ii@ay)", sizes[i], sizes[i],
            cw_desktop_gio.g_variant_new_fixed_array(CW_PORTAL_TYPE("y"), pixels, length, 1));
    }
    free(pixels);
    return cw_tray_built(list);
}

static CwPortalVariant *cw_tray_item_get(CwPortalBus *bus, const char *sender, const char *path, const char *face,
                                         const char *name, CwPortalError **error, void *data) {
    (void)bus; (void)sender; (void)path; (void)face; (void)error;
    const CwLinuxTray *tray = data;
    CwPortalGio *api = &cw_portal_gio;
    if (!strcmp(name, "Category")) return api->g_variant_new_string("ApplicationStatus");
    if (!strcmp(name, "Status")) return api->g_variant_new_string("Active");
    if (!strcmp(name, "Title")) return api->g_variant_new_string(tray->model->tooltip);
    if (!strcmp(name, "WindowId")) return api->g_variant_new("i", 0);
    if (!strcmp(name, "IconPixmap")) return cw_tray_pixmaps(tray->model);
    if (!strcmp(name, "ItemIsMenu")) return api->g_variant_new_boolean(1);
    if (!strcmp(name, "Menu")) return api->g_variant_new("o", CW_TRAY_MENU_PATH);
    if (!strcmp(name, "ToolTip"))
        return api->g_variant_new("(s@a(iiay)ss)", "", cw_tray_built(api->g_variant_builder_new(CW_PORTAL_TYPE("a(iiay)"))),
                                  tray->model->tooltip, "");
    if (!strcmp(name, "Id")) {
        char id[48];
        snprintf(id, sizeof(id), "carrot-%ld-%" PRIu64, (long)getpid(), tray->window);
        return api->g_variant_new_string(id);
    }
    return api->g_variant_new_string(""); // IconName: the pixmap is the icon
}

static void cw_tray_item_method(CwPortalBus *bus, const char *sender, const char *path, const char *face,
                                const char *method, CwPortalVariant *params, CwDesktopCall *call, void *data) {
    (void)bus; (void)sender; (void)path; (void)face; (void)method; (void)params; (void)data;
    cw_desktop_gio.g_dbus_method_invocation_return_value(call, NULL); // ItemIsMenu: the host opens the menu
}

static CwPortalVariant *cw_tray_menu_get(CwPortalBus *bus, const char *sender, const char *path, const char *face,
                                         const char *name, CwPortalError **error, void *data) {
    (void)bus; (void)sender; (void)path; (void)face; (void)error; (void)data;
    CwPortalGio *api = &cw_portal_gio;
    if (!strcmp(name, "Version")) return api->g_variant_new("u", 3u);
    if (!strcmp(name, "TextDirection")) return api->g_variant_new_string("ltr");
    if (!strcmp(name, "IconThemePath")) return cw_tray_built(api->g_variant_builder_new(CW_PORTAL_TYPE("as")));
    return api->g_variant_new_string("normal");
}

static const CwTrayItem *cw_tray_serial(const CwTray *model, int32_t id) {
    if (id > 0) for (size_t i = 0; i < model->count; ++i) if (model->items[i].serial == (uint32_t)id) return &model->items[i];
    return NULL;
}

// Properties of one entry, or of the root (NULL). A single underscore would
// otherwise mark an access key.
static CwPortalVariant *cw_tray_properties(const CwTrayItem *item) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalBuilder *map = api->g_variant_builder_new(CW_PORTAL_TYPE("a{sv}"));
    if (!item) api->g_variant_builder_add(map, "{sv}", "children-display", api->g_variant_new_string("submenu"));
    else {
        char label[2 * CW_TRAY_LABEL_BYTES + 1];
        char *to = label;
        for (const char *from = item->label; *from; ++from) {
            if (*from == '_') *to++ = '_';
            *to++ = *from;
        }
        *to = 0;
        api->g_variant_builder_add(map, "{sv}", "label", api->g_variant_new_string(label));
        api->g_variant_builder_add(map, "{sv}", "enabled", api->g_variant_new_boolean(item->enabled));
        if (item->checked >= 0) {
            api->g_variant_builder_add(map, "{sv}", "toggle-type", api->g_variant_new_string("checkmark"));
            api->g_variant_builder_add(map, "{sv}", "toggle-state", api->g_variant_new("i", item->checked));
        }
    }
    return cw_tray_built(map);
}

static CwPortalVariant *cw_tray_layout(const CwLinuxTray *tray, int32_t id, int32_t depth) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalBuilder *children = api->g_variant_builder_new(CW_PORTAL_TYPE("av"));
    if (!id && depth) for (size_t i = 0; i < tray->model->count; ++i) {
        const CwTrayItem *item = &tray->model->items[i];
        api->g_variant_builder_add(children, "v", api->g_variant_new("(i@a{sv}@av)", (int32_t)item->serial,
            cw_tray_properties(item), cw_tray_built(api->g_variant_builder_new(CW_PORTAL_TYPE("av")))));
    }
    return api->g_variant_new("(i@a{sv}@av)", id, cw_tray_properties(id ? cw_tray_serial(tray->model, id) : NULL),
                              cw_tray_built(children));
}

// An entry that was removed or disabled while the menu stayed open is refused.
static int cw_tray_press(CwLinuxTray *tray, int32_t id, const char *event) {
    const CwTrayItem *item = cw_tray_serial(tray->model, id);
    if (!item) return id == 0;
    CwDesktop *desktop = tray->desktop;
    if (!strcmp(event, "clicked") && item->enabled && desktop->pressed_count < CW_TRAY_PRESSED) {
        size_t at = (desktop->pressed_at + desktop->pressed_count++) % CW_TRAY_PRESSED;
        desktop->pressed[at].window = tray->window;
        desktop->pressed[at].command = item->command;
    }
    return 1;
}

static int32_t cw_tray_number(CwPortalVariant *tuple, size_t index) {
    CwPortalVariant *value = cw_portal_gio.g_variant_get_child_value(tuple, index);
    int32_t number = cw_desktop_gio.g_variant_get_int32(value);
    cw_portal_gio.g_variant_unref(value);
    return number;
}

static int cw_tray_event(CwLinuxTray *tray, CwPortalVariant *tuple) {
    CwPortalVariant *name = cw_portal_gio.g_variant_get_child_value(tuple, 1);
    int known = cw_tray_press(tray, cw_tray_number(tuple, 0), cw_portal_gio.g_variant_get_string(name, NULL));
    cw_portal_gio.g_variant_unref(name);
    return known;
}

// GDBus has already checked every argument against the introspected signature.
static void cw_tray_menu_method(CwPortalBus *bus, const char *sender, const char *path, const char *face,
                                const char *method, CwPortalVariant *params, CwDesktopCall *call, void *data) {
    (void)bus; (void)sender; (void)path; (void)face;
    CwLinuxTray *tray = data;
    CwPortalGio *api = &cw_portal_gio;
    CwDesktopGio *more = &cw_desktop_gio;
    if (!strcmp(method, "GetLayout")) {
        int32_t id = cw_tray_number(params, 0);
        if (id && !cw_tray_serial(tray->model, id)) goto unknown;
        more->g_dbus_method_invocation_return_value(call, api->g_variant_new("(u@(ia{sv}av))", tray->revision,
            cw_tray_layout(tray, id, cw_tray_number(params, 1))));
    } else if (!strcmp(method, "GetGroupProperties")) {
        CwPortalVariant *ids = api->g_variant_get_child_value(params, 0);
        CwPortalBuilder *list = api->g_variant_builder_new(CW_PORTAL_TYPE("a(ia{sv})"));
        size_t count = api->g_variant_n_children(ids);
        // An empty list asks for every entry.
        for (size_t i = 0; i < (count ? count : tray->model->count) && i < CW_TRAY_ITEM_LIMIT + 1u; ++i) {
            int32_t id = count ? cw_tray_number(ids, i) : (int32_t)tray->model->items[i].serial;
            const CwTrayItem *item = cw_tray_serial(tray->model, id);
            if (item || !id) api->g_variant_builder_add(list, "(i@a{sv})", id, cw_tray_properties(item));
        }
        api->g_variant_unref(ids);
        more->g_dbus_method_invocation_return_value(call, api->g_variant_new("(@a(ia{sv}))", cw_tray_built(list)));
    } else if (!strcmp(method, "GetProperty")) {
        int32_t id = cw_tray_number(params, 0);
        const CwTrayItem *item = cw_tray_serial(tray->model, id);
        if (id && !item) goto unknown;
        CwPortalVariant *name = api->g_variant_get_child_value(params, 1), *map = cw_tray_properties(item);
        CwPortalVariant *value = api->g_variant_lookup_value(map, api->g_variant_get_string(name, NULL), NULL);
        api->g_variant_unref(map); // a floating reference; unref frees it
        api->g_variant_unref(name);
        if (!value) goto unknown;
        more->g_dbus_method_invocation_return_value(call, api->g_variant_new("(v)", value));
        api->g_variant_unref(value);
    } else if (!strcmp(method, "Event")) {
        if (!cw_tray_event(tray, params)) goto unknown;
        more->g_dbus_method_invocation_return_value(call, NULL);
    } else if (!strcmp(method, "EventGroup")) {
        CwPortalVariant *events = api->g_variant_get_child_value(params, 0);
        CwPortalBuilder *errors = api->g_variant_builder_new(CW_PORTAL_TYPE("ai"));
        size_t count = api->g_variant_n_children(events);
        for (size_t i = 0; i < count && i < CW_TRAY_ITEM_LIMIT; ++i) {
            CwPortalVariant *event = api->g_variant_get_child_value(events, i);
            if (!cw_tray_event(tray, event)) api->g_variant_builder_add(errors, "i", cw_tray_number(event, 0));
            api->g_variant_unref(event);
        }
        api->g_variant_unref(events);
        more->g_dbus_method_invocation_return_value(call, api->g_variant_new("(@ai)", cw_tray_built(errors)));
    } else if (!strcmp(method, "AboutToShow")) {
        more->g_dbus_method_invocation_return_value(call, api->g_variant_new("(b)", 0)); // signals keep hosts current
    } else if (!strcmp(method, "AboutToShowGroup")) {
        more->g_dbus_method_invocation_return_value(call, api->g_variant_new("(@ai@ai)",
            cw_tray_built(api->g_variant_builder_new(CW_PORTAL_TYPE("ai"))),
            cw_tray_built(api->g_variant_builder_new(CW_PORTAL_TYPE("ai")))));
    } else goto unknown;
    return;
unknown:
    more->g_dbus_method_invocation_return_dbus_error(call, "com.canonical.dbusmenu.Error.UnknownId",
                                                     "No such tray menu entry or property");
}

static void cw_tray_signal(CwLinuxTray *tray, const char *path, const char *face, const char *name, CwPortalVariant *params) {
    cw_desktop_gio.g_dbus_connection_emit_signal(tray->bus, NULL, path, face, name, params, NULL);
}

// A restarted panel starts with an empty list.
static void cw_tray_watcher(CwPortalBus *bus, const char *sender, const char *path, const char *face,
                            const char *signal, CwPortalVariant *params, void *data) {
    (void)sender; (void)path; (void)face; (void)signal; (void)data;
    CwPortalGio *api = &cw_portal_gio;
    if (strcmp(api->g_variant_get_type_string(params), "(sss)")) return;
    CwPortalVariant *owner = api->g_variant_get_child_value(params, 2);
    if (*api->g_variant_get_string(owner, NULL))
        cw_desktop_gio.g_dbus_connection_call(bus, CW_TRAY_WATCHER, "/StatusNotifierWatcher", CW_TRAY_WATCHER,
            "RegisterStatusNotifierItem", api->g_variant_new("(s)", CW_TRAY_ITEM_PATH), NULL, 0, CW_DESKTOP_TIMEOUT,
            NULL, NULL, NULL);
    api->g_variant_unref(owner);
}

static int cw_tray_register(CwPortalBus *bus) {
    CwPortalGio *api = &cw_portal_gio;
    // A path instead of a name makes the watcher use this connection, so no
    // well-known name is needed (sandboxes refuse most of them).
    CwPortalVariant *reply = api->g_dbus_connection_call_sync(bus, CW_TRAY_WATCHER, "/StatusNotifierWatcher",
        CW_TRAY_WATCHER, "RegisterStatusNotifierItem", api->g_variant_new("(s)", CW_TRAY_ITEM_PATH), NULL, 0,
        CW_DESKTOP_TIMEOUT, NULL, NULL);
    if (!reply) return cw_fail("This desktop has no StatusNotifierItem tray (GNOME needs the AppIndicator extension)");
    api->g_variant_unref(reply);
    reply = api->g_dbus_connection_call_sync(bus, CW_TRAY_WATCHER, "/StatusNotifierWatcher",
        "org.freedesktop.DBus.Properties", "Get", api->g_variant_new("(ss)", CW_TRAY_WATCHER, "IsStatusNotifierHostRegistered"),
        CW_PORTAL_TYPE("(v)"), 0, CW_DESKTOP_TIMEOUT, NULL, NULL);
    if (!reply) return 1; // a watcher that cannot say still accepted the item
    CwPortalVariant *value = NULL;
    api->g_variant_get(reply, "(v)", &value);
    int shown = strcmp(api->g_variant_get_type_string(value), "b") || cw_desktop_gio.g_variant_get_boolean(value);
    api->g_variant_unref(value);
    api->g_variant_unref(reply);
    return shown ? 1 : cw_fail("No panel on this desktop shows StatusNotifierItem tray icons");
}

static void cw_tray_dispose(CwLinuxTray *tray) {
    CwPortalGio *api = &cw_portal_gio;
    CwDesktop *desktop = tray->desktop;
    size_t kept = 0;
    for (size_t i = 0; i < desktop->pressed_count; ++i) {
        size_t from = (desktop->pressed_at + i) % CW_TRAY_PRESSED;
        if (desktop->pressed[from].window != tray->window)
            desktop->pressed[(desktop->pressed_at + kept++) % CW_TRAY_PRESSED] = desktop->pressed[from];
    }
    desktop->pressed_count = kept;
    if (tray->bus) {
        if (tray->watcher) api->g_dbus_connection_signal_unsubscribe(tray->bus, tray->watcher);
        if (tray->menu) cw_desktop_gio.g_dbus_connection_unregister_object(tray->bus, tray->menu);
        if (tray->item) cw_desktop_gio.g_dbus_connection_unregister_object(tray->bus, tray->item);
        (void)api->g_dbus_connection_close_sync(tray->bus, NULL, NULL);
        api->g_object_unref(tray->bus);
    }
    if (tray->node) cw_desktop_gio.g_dbus_node_info_unref(tray->node);
    free(tray);
}

static void cw_desktop_retire(CwDesktop *desktop, uint64_t window) {
    for (CwLinuxTray **link = &desktop->trays; *link;) {
        CwLinuxTray *tray = *link;
        if (window && tray->window != window) { link = &tray->next; continue; }
        *link = tray->next;
        cw_tray_dispose(tray);
    }
}

static int cw_tray_open(CwLinuxTray *tray, const char *address) {
    static const CwDesktopTable item = {.method = cw_tray_item_method, .get = cw_tray_item_get};
    static const CwDesktopTable menu = {.method = cw_tray_menu_method, .get = cw_tray_menu_get};
    CwPortalGio *api = &cw_portal_gio;
    CwDesktopGio *more = &cw_desktop_gio;
    CwPortalConnected connected = {0};
    CwPortalCancel *cancel = api->g_cancellable_new();
    api->g_dbus_connection_new_for_address(address, CW_PORTAL_CONNECTION_FLAGS, NULL, cancel, cw_portal_connected, &connected);
    int64_t deadline = api->g_get_monotonic_time() + (int64_t)CW_DESKTOP_TIMEOUT * 1000;
    while (!connected.done) {
        if (api->g_get_monotonic_time() >= deadline) api->g_cancellable_cancel(cancel);
        cw_portal_pump(tray->desktop->context);
        if (!connected.done) api->g_usleep(1000);
    }
    api->g_object_unref(cancel);
    tray->bus = connected.bus;
    tray->node = tray->bus ? more->g_dbus_node_info_new_for_xml(cw_tray_xml, NULL) : NULL;
    if (!tray->node) return cw_fail("Cannot connect to the Linux desktop session bus");
    tray->item = more->g_dbus_connection_register_object(tray->bus, CW_TRAY_ITEM_PATH,
        more->g_dbus_node_info_lookup_interface(tray->node, CW_TRAY_ITEM_FACE), &item, tray, NULL, NULL);
    tray->menu = more->g_dbus_connection_register_object(tray->bus, CW_TRAY_MENU_PATH,
        more->g_dbus_node_info_lookup_interface(tray->node, CW_TRAY_MENU_FACE), &menu, tray, NULL, NULL);
    if (!tray->item || !tray->menu) return cw_fail("Cannot export the Linux tray item");
    if (!cw_tray_register(tray->bus)) return 0;
    tray->watcher = api->g_dbus_connection_signal_subscribe(tray->bus, "org.freedesktop.DBus", "org.freedesktop.DBus",
        "NameOwnerChanged", "/org/freedesktop/DBus", CW_TRAY_WATCHER, 0, cw_tray_watcher, tray, NULL);
    return 1;
}

static int cw_desktop_tray(CwDesktop *desktop, uint64_t window, const CwTray *model, int change) {
    if (change == CW_TRAY_HIDE) { cw_desktop_retire(desktop, window); return 1; }
    if (change == CW_TRAY_SHOW) {
        const char *address = cw_desktop_address();
        if (!address) return cw_fail("A Linux tray icon needs a desktop session D-Bus address");
        if (!cw_desktop_context(desktop)) return 0;
        cw_desktop_retire(desktop, window);
        CwLinuxTray *tray = calloc(1, sizeof(*tray));
        if (!tray) return cw_fail("Cannot allocate Linux tray icon");
        *tray = (CwLinuxTray){.desktop = desktop, .window = window, .model = model, .revision = 1};
        cw_portal_gio.g_main_context_push_thread_default(desktop->context);
        int ok = cw_tray_open(tray, address);
        cw_portal_gio.g_main_context_pop_thread_default(desktop->context);
        if (!ok) { cw_tray_dispose(tray); return 0; }
        tray->next = desktop->trays;
        desktop->trays = tray;
        return 1;
    }
    CwLinuxTray *tray = desktop->trays;
    while (tray && tray->window != window) tray = tray->next;
    if (!tray) return cw_fail("This window has no tray icon");
    if (change == CW_TRAY_ICON) cw_tray_signal(tray, CW_TRAY_ITEM_PATH, CW_TRAY_ITEM_FACE, "NewIcon", NULL);
    else if (change == CW_TRAY_TOOLTIP) {
        cw_tray_signal(tray, CW_TRAY_ITEM_PATH, CW_TRAY_ITEM_FACE, "NewToolTip", NULL);
        cw_tray_signal(tray, CW_TRAY_ITEM_PATH, CW_TRAY_ITEM_FACE, "NewTitle", NULL);
    } else cw_tray_signal(tray, CW_TRAY_MENU_PATH, CW_TRAY_MENU_FACE, "LayoutUpdated",
                          cw_portal_gio.g_variant_new("(ui)", ++tray->revision, 0));
    return 1;
}

static int cw_desktop_poll(CwDesktop *desktop, CwEvent *out) {
    if (desktop->context && !desktop->pressed_count) cw_desktop_pump(desktop);
    if (!desktop->pressed_count) return 0;
    *out = (CwEvent){.window = desktop->pressed[desktop->pressed_at].window, .kind = CW_TRAY_COMMAND,
                     .code = desktop->pressed[desktop->pressed_at].command};
    desktop->pressed_at = (desktop->pressed_at + 1) % CW_TRAY_PRESSED;
    --desktop->pressed_count;
    return 1;
}

static void cw_desktop_close(CwDesktop *desktop) {
    if (!desktop->context) return;
    CwPortalGio *api = &cw_portal_gio;
    api->g_main_context_push_thread_default(desktop->context);
    cw_desktop_retire(desktop, 0);
    if (desktop->cancel) {
        // Every callback borrows `desktop`; cancelling completes them at once.
        api->g_cancellable_cancel(desktop->cancel);
        while (desktop->outstanding) {
            cw_portal_pump(desktop->context);
            if (desktop->outstanding) api->g_usleep(1000);
        }
        api->g_object_unref(desktop->cancel);
    }
    if (desktop->settings) {
        if (desktop->subscription) api->g_dbus_connection_signal_unsubscribe(desktop->settings, desktop->subscription);
        (void)api->g_dbus_connection_close_sync(desktop->settings, NULL, NULL);
        api->g_object_unref(desktop->settings);
    }
    cw_portal_pump(desktop->context);
    api->g_main_context_pop_thread_default(desktop->context);
    api->g_main_context_unref(desktop->context);
    memset(desktop, 0, sizeof(*desktop));
}

// Message boxes. Neither Xlib nor xdg-shell has one, and this package carries
// no text layout to draw its own, so the desktop's dialog helper shows it. The
// helper gets an argument vector, never a shell command.

extern char **environ;

// zenity undoes C escapes in its text; kdialog undoes "\n" and reads HTML.
enum { CW_MESSAGE_PLAIN, CW_MESSAGE_ESCAPED, CW_MESSAGE_HTML };
static char *cw_message_join(const char *prefix, const char *text, int form) {
    char *joined = malloc(strlen(prefix) + strlen(text) * 5u + 1u);
    if (!joined) return NULL;
    char *to = joined + sprintf(joined, "%s", prefix);
    for (const char *at = text; *at; ++at) {
        const char *replacement = NULL;
        if (form == CW_MESSAGE_ESCAPED) replacement = *at == '\\' ? "\\\\" : NULL;
        else if (form != CW_MESSAGE_HTML) replacement = NULL;
        else if (*at == '\\') replacement = "&#92;";
        else if (*at == '&') replacement = "&amp;";
        else if (*at == '<') replacement = "&lt;";
        else if (*at == '>') replacement = "&gt;";
        else if (*at == '\n') replacement = "<br>";
        if (replacement) to += sprintf(to, "%s", replacement);
        else *to++ = *at;
    }
    *to = 0;
    return joined;
}

static int cw_message_installed(const char *name) {
    const char *path = getenv("PATH");
    while (path && *path) {
        size_t length = strcspn(path, ":");
        char file[1024];
        if (length && length + strlen(name) + 2 < sizeof(file)) {
            sprintf(file, "%.*s/%s", (int)length, path, name);
            if (!access(file, X_OK)) return 1;
        }
        path += length;
        if (*path) ++path;
    }
    return 0;
}

// argv for one helper: allocated arguments from index 1, at most 7, NULL-terminated.
static int cw_message_arguments(int kde, int style, unsigned long window, const char *title, const char *text, char *argv[8]) {
    static const char *const zenity[] = {"--info", "--warning", "--error"};
    static const char *const kdialog[] = {"--msgbox=<html>", "--sorry=<html>", "--error=<html>"};
    char attach[48];
    snprintf(attach, sizeof(attach), "--attach=%lu", window);
    memset(argv, 0, 8 * sizeof(*argv));
    int count = 0;
    argv[count++] = kde ? "kdialog" : "zenity";
    argv[count++] = cw_message_join("--title=", title, CW_MESSAGE_PLAIN);
    if (kde) argv[count++] = cw_message_join(kdialog[style], text, CW_MESSAGE_HTML);
    else {
        argv[count++] = cw_message_join(zenity[style], "", CW_MESSAGE_PLAIN);
        argv[count++] = cw_message_join("--no-markup", "", CW_MESSAGE_PLAIN);
        argv[count++] = cw_message_join("--text=", text, CW_MESSAGE_ESCAPED);
    }
    if (window) argv[count++] = cw_message_join(attach, "", CW_MESSAGE_PLAIN);
    for (int i = 1; i < count; ++i) if (!argv[i]) return 0;
    return 1;
}

// Runs until the box is dismissed. `service` keeps a compositor connection
// answered meanwhile, so the parent is not reported as unresponsive.
static int cw_linux_message(int style, unsigned long window, const char *title, const char *text,
                            void (*service)(void *), void *data) {
    const char *desktop = getenv("XDG_CURRENT_DESKTOP");
    int kde = desktop && strstr(desktop, "KDE") != NULL;
    if (!cw_message_installed(kde ? "kdialog" : "zenity")) kde = !kde;
    if (!cw_message_installed(kde ? "kdialog" : "zenity"))
        return cw_fail("Linux message boxes need zenity or kdialog on PATH");
    char *argv[8];
    int ready = cw_message_arguments(kde, style, window, title, text, argv), status = 0;
    pid_t child = 0;
    posix_spawnattr_t attributes;
    if (ready && !posix_spawnattr_init(&attributes)) {
        sigset_t none;
        sigemptyset(&none);
        posix_spawnattr_setsigmask(&attributes, &none);
        posix_spawnattr_setflags(&attributes, POSIX_SPAWN_SETSIGMASK);
        ready = !posix_spawnp(&child, argv[0], NULL, &attributes, argv, environ);
        posix_spawnattr_destroy(&attributes);
    } else ready = 0;
    for (int i = 1; i < 8; ++i) free(argv[i]);
    if (!ready) return cw_fail("Cannot start the Linux message box helper");
    unsigned waits = 0;
    pid_t ended;
    while ((ended = waitpid(child, &status, WNOHANG)) == 0 || (ended < 0 && errno == EINTR)) {
        if (service) service(data);
        (void)poll(NULL, 0, 10);
        ++waits;
    }
    // With SIGCHLD ignored the system reaps the child and keeps its status.
    if (ended < 0) return 1;
    // Closing the box reports 1, and so does a helper that cannot open the
    // display; only the second one ends before anybody could have read it.
    if (WIFEXITED(status) && (WEXITSTATUS(status) == 0 || (WEXITSTATUS(status) == 1 && waits > 15))) return 1;
    return cw_fail("The Linux message box helper failed");
}

#endif
