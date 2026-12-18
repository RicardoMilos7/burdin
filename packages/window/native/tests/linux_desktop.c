// Linux message boxes, the StatusNotifierItem tray and the theme signal. The
// default run uses fake helpers on a private PATH; the second one talks to a
// fake panel and a fake settings portal on a private bus. No desktop is used.
//   cc -std=c11 -O2 -Wall -Wextra -Werror linux_desktop.c -ldl -pthread -o /tmp/cw-linux-desktop
//   /tmp/cw-linux-desktop
//   dbus-run-session -- env CARROT_TEST_PRIVATE_BUS=1 /tmp/cw-linux-desktop --private-bus
#define _POSIX_C_SOURCE 200809L
#include "../carrot_window.c"
#include <assert.h>
#include <pthread.h>
#include <sys/stat.h>

static void arguments(void) {
    char *argv[8];
    assert(cw_message_arguments(0, CW_MESSAGE_WARNING, 77, "A & B", "a\\n<b> \xf0\x9f\xa5\x95\nline", argv));
    assert(!strcmp(argv[0], "zenity") && !strcmp(argv[1], "--title=A & B") && !strcmp(argv[2], "--warning"));
    assert(!strcmp(argv[3], "--no-markup") && !strcmp(argv[4], "--text=a\\\\n<b> \xf0\x9f\xa5\x95\nline"));
    assert(!strcmp(argv[5], "--attach=77") && !argv[6]);
    for (int i = 1; i < 8; ++i) free(argv[i]);
    assert(cw_message_arguments(1, CW_MESSAGE_ERROR, 0, "--title", "<b>&\\n\nend", argv));
    assert(!strcmp(argv[0], "kdialog") && !strcmp(argv[1], "--title=--title"));
    assert(!strcmp(argv[2], "--error=<html>&lt;b&gt;&amp;&#92;n<br>end") && !argv[3]);
    for (int i = 1; i < 8; ++i) free(argv[i]);
    assert(cw_message_arguments(0, CW_MESSAGE_INFO, 0, "", "", argv) && !strcmp(argv[2], "--info") && !argv[5]);
    for (int i = 1; i < 8; ++i) free(argv[i]);
}

static void script(const char *directory, const char *name) {
    char path[256];
    snprintf(path, sizeof(path), "%s/%s", directory, name);
    FILE *file = fopen(path, "w");
    assert(file);
    // Only shell builtins: PATH holds nothing but this directory.
    fputs("#!/bin/sh\nprintf '%s\\n' \"${0##*/}\" \"$@\" > \"$CARROT_TEST_LOG\"\nexit \"$CARROT_TEST_STATUS\"\n", file);
    assert(!fclose(file) && !chmod(path, 0700));
}
static void expect_log(const char *path, const char *text) {
    char found[1024] = {0};
    FILE *file = fopen(path, "r");
    assert(file);
    size_t length = fread(found, 1, sizeof(found) - 1, file);
    fclose(file);
    if (length != strlen(text) || strcmp(found, text)) { fprintf(stderr, "helper got:\n%s\n", found); abort(); }
}

static void helpers(void) {
    char directory[] = "/tmp/carrot-message-XXXXXX", log[64], path[64];
    assert(mkdtemp(directory));
    snprintf(log, sizeof(log), "%s/log", directory);
    assert(!setenv("PATH", directory, 1) && !setenv("CARROT_TEST_LOG", log, 1) && !setenv("CARROT_TEST_STATUS", "0", 1));
    assert(!unsetenv("XDG_CURRENT_DESKTOP"));
    assert(!cw_linux_message(CW_MESSAGE_INFO, 0, "T", "text", NULL, NULL) && strstr(carrot_window_error(), "zenity or kdialog"));
    script(directory, "kdialog"); // the other desktop's helper is better than none
    assert(cw_linux_message(CW_MESSAGE_INFO, 0, "T", "text", NULL, NULL) == 1);
    expect_log(log, "kdialog\n--title=T\n--msgbox=<html>text\n");
    script(directory, "zenity");
    assert(cw_linux_message(CW_MESSAGE_INFO, 5, "$(id)", "`id`; \"quoted\"", NULL, NULL) == 1);
    expect_log(log, "zenity\n--title=$(id)\n--info\n--no-markup\n--text=`id`; \"quoted\"\n--attach=5\n");
    assert(!setenv("XDG_CURRENT_DESKTOP", "ubuntu:KDE", 1));
    assert(cw_linux_message(CW_MESSAGE_WARNING, 0, "T", "text", NULL, NULL) == 1);
    expect_log(log, "kdialog\n--title=T\n--sorry=<html>text\n");
    // A helper that could not show anything is a failure, not an answer.
    assert(!setenv("CARROT_TEST_STATUS", "1", 1) && !cw_linux_message(CW_MESSAGE_INFO, 0, "T", "text", NULL, NULL));
    assert(!setenv("CARROT_TEST_STATUS", "127", 1) && !cw_linux_message(CW_MESSAGE_INFO, 0, "T", "text", NULL, NULL));
    const char *names[] = {"zenity", "kdialog", "log"};
    for (size_t i = 0; i < 3; ++i) { snprintf(path, sizeof(path), "%s/%s", directory, names[i]); assert(!unlink(path)); }
    assert(!rmdir(directory));
}

static CwTray *tray_model(void) {
    CwTray *tray = calloc(1, sizeof(*tray));
    assert(tray);
    tray->width = tray->height = 1;
    tray->rgba = malloc(4);
    assert(tray->rgba);
    memcpy(tray->rgba, "\x0a\x14\x1e\xff", 4);
    tray->tooltip = cw_tray_copy("Carrot \xf0\x9f\xa5\x95", CW_TRAY_TIP_BYTES);
    tray->items[0] = (CwTrayItem){.id = 1, .command = 100, .enabled = 1, .checked = -1, .label = cw_tray_label("Open_file"), .serial = 1};
    tray->items[1] = (CwTrayItem){.id = 2, .command = 200, .enabled = 0, .checked = 1, .label = cw_tray_label("Sync"), .serial = 2};
    tray->count = tray->serials = 2;
    assert(tray->tooltip && tray->items[0].label && tray->items[1].label);
    return tray;
}

// The fake desktop runs in its own thread, because a tray registers with a
// blocking call. The test asks it for one step at a time and keeps polling.
enum { STEP_IDLE, STEP_MENU, STEP_CLICK, STEP_DISABLED, STEP_STALE, STEP_ICON, STEP_DARK, STEP_LIGHT, STEP_NO_HOST, STEP_QUIT };
static _Atomic int step;
static _Atomic unsigned registered, layouts, vanished, ready;
static char item_name[128];
static int host_shown = 1;
static CwPortalBus *desktop_bus;

static const char desktop_xml[] = "<node><interface name='" CW_TRAY_WATCHER "'>"
    "<method name='RegisterStatusNotifierItem'><arg type='s' direction='in'/></method>"
    "<property name='IsStatusNotifierHostRegistered' type='b' access='read'/></interface>"
    "<interface name='" CW_SETTINGS_FACE "'><method name='Read'><arg type='s' direction='in'/><arg type='s' direction='in'/>"
    "<arg type='v' direction='out'/></method></interface></node>";

static void watcher_call(CwPortalBus *bus, const char *sender, const char *path, const char *face, const char *method,
                         CwPortalVariant *params, CwDesktopCall *call, void *data) {
    (void)bus; (void)path; (void)face; (void)method; (void)data;
    const char *service;
    cw_portal_gio.g_variant_get(params, "(&s)", &service);
    assert(!strcmp(service, CW_TRAY_ITEM_PATH));
    snprintf(item_name, sizeof(item_name), "%s", sender);
    ++registered;
    cw_desktop_gio.g_dbus_method_invocation_return_value(call, NULL);
}
static CwPortalVariant *watcher_get(CwPortalBus *bus, const char *sender, const char *path, const char *face,
                                    const char *name, CwPortalError **error, void *data) {
    (void)bus; (void)sender; (void)path; (void)face; (void)name; (void)error; (void)data;
    return cw_portal_gio.g_variant_new_boolean(host_shown);
}
static void settings_call(CwPortalBus *bus, const char *sender, const char *path, const char *face, const char *method,
                          CwPortalVariant *params, CwDesktopCall *call, void *data) {
    (void)bus; (void)sender; (void)path; (void)face; (void)method; (void)params; (void)data;
    CwPortalGio *api = &cw_portal_gio;
    cw_desktop_gio.g_dbus_method_invocation_return_value(call, api->g_variant_new("(v)", api->g_variant_new("v", api->g_variant_new("u", 2u))));
}
static const CwDesktopTable watcher_table = {.method = watcher_call, .get = watcher_get};
static const CwDesktopTable settings_table = {.method = settings_call};

static void seen_signal(CwPortalBus *bus, const char *sender, const char *path, const char *face, const char *signal,
                        CwPortalVariant *params, void *data) {
    (void)bus; (void)sender; (void)path; (void)face; (void)data;
    if (!strcmp(signal, "LayoutUpdated")) ++layouts;
    if (!strcmp(signal, "NameOwnerChanged")) {
        const char *name, *old, *owner;
        cw_portal_gio.g_variant_get(params, "(&s&s&s)", &name, &old, &owner);
        if (!strcmp(name, item_name) && !*owner) ++vanished;
    }
}
static CwPortalVariant *ask(const char *path, const char *face, const char *method, CwPortalVariant *params) {
    return cw_portal_gio.g_dbus_connection_call_sync(desktop_bus, item_name, path, face, method, params, NULL, 0, 3000, NULL, NULL);
}
static void own(const char *name) {
    CwPortalVariant *reply = cw_portal_gio.g_dbus_connection_call_sync(desktop_bus, "org.freedesktop.DBus", "/org/freedesktop/DBus",
        "org.freedesktop.DBus", "RequestName", cw_portal_gio.g_variant_new("(su)", name, 4u), CW_PORTAL_TYPE("(u)"), 0, 3000, NULL, NULL);
    uint32_t answer = 0;
    assert(reply);
    cw_portal_gio.g_variant_get(reply, "(u)", &answer);
    assert(answer == 1);
    cw_portal_gio.g_variant_unref(reply);
}
static int press(int id) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalVariant *reply = ask(CW_TRAY_MENU_PATH, CW_TRAY_MENU_FACE, "Event",
        api->g_variant_new("(isvu)", id, "clicked", api->g_variant_new_string(""), 0u));
    if (!reply) return 0;
    api->g_variant_unref(reply);
    return 1;
}
static void read_menu(void) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalBuilder *names = api->g_variant_builder_new(CW_PORTAL_TYPE("as"));
    CwPortalVariant *reply = ask(CW_TRAY_MENU_PATH, CW_TRAY_MENU_FACE, "GetLayout",
        api->g_variant_new("(ii@as)", 0, -1, api->g_variant_builder_end(names)));
    api->g_variant_builder_unref(names);
    assert(reply);
    uint32_t revision;
    int32_t id;
    CwPortalVariant *map, *children;
    api->g_variant_get(reply, "(u(i@a{sv}@av))", &revision, &id, &map, &children);
    assert(id == 0 && revision >= 1 && api->g_variant_n_children(children) == 2);
    api->g_variant_unref(map);
    for (size_t i = 0; i < 2; ++i) {
        CwPortalVariant *boxed = api->g_variant_get_child_value(children, i), *entry, *nested;
        api->g_variant_get(boxed, "v", &entry);
        api->g_variant_get(entry, "(i@a{sv}@av)", &id, &map, &nested);
        CwPortalVariant *label = api->g_variant_lookup_value(map, "label", CW_PORTAL_TYPE("s"));
        CwPortalVariant *enabled = api->g_variant_lookup_value(map, "enabled", CW_PORTAL_TYPE("b"));
        CwPortalVariant *state = api->g_variant_lookup_value(map, "toggle-state", CW_PORTAL_TYPE("i"));
        assert(id == (int32_t)i + 1 && label && enabled && !strcmp(api->g_variant_get_string(label, NULL), i ? "Sync" : "Open__file"));
        assert(cw_desktop_gio.g_variant_get_boolean(enabled) == !i && (state != NULL) == (i == 1));
        if (state) { assert(cw_desktop_gio.g_variant_get_int32(state) == 1); api->g_variant_unref(state); }
        api->g_variant_unref(enabled); api->g_variant_unref(label);
        api->g_variant_unref(nested); api->g_variant_unref(map); api->g_variant_unref(entry); api->g_variant_unref(boxed);
    }
    api->g_variant_unref(children);
    api->g_variant_unref(reply);
}
static void read_icon(void) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalVariant *reply = ask(CW_TRAY_ITEM_PATH, "org.freedesktop.DBus.Properties", "GetAll", api->g_variant_new("(s)", CW_TRAY_ITEM_FACE));
    assert(reply);
    CwPortalVariant *map = api->g_variant_get_child_value(reply, 0);
    CwPortalVariant *title = api->g_variant_lookup_value(map, "Title", CW_PORTAL_TYPE("s"));
    CwPortalVariant *menu = api->g_variant_lookup_value(map, "Menu", CW_PORTAL_TYPE("o"));
    CwPortalVariant *icons = api->g_variant_lookup_value(map, "IconPixmap", CW_PORTAL_TYPE("a(iiay)"));
    assert(title && menu && icons && !strcmp(api->g_variant_get_string(title, NULL), "Carrot \xf0\x9f\xa5\x95"));
    assert(!strcmp(api->g_variant_get_string(menu, NULL), CW_TRAY_MENU_PATH) && api->g_variant_n_children(icons) == 4);
    CwPortalVariant *first = api->g_variant_get_child_value(icons, 0), *bytes;
    int32_t width, height;
    api->g_variant_get(first, "(ii@ay)", &width, &height, &bytes);
    assert(width == 22 && height == 22 && api->g_variant_n_children(bytes) == 22u * 22u * 4u);
    static const int argb[4] = {255, 10, 20, 30};
    for (size_t i = 0; i < 4; ++i) {
        CwPortalVariant *byte = api->g_variant_get_child_value(bytes, i);
        unsigned char value;
        api->g_variant_get(byte, "y", &value);
        assert(value == argb[i]);
        api->g_variant_unref(byte);
    }
    api->g_variant_unref(bytes); api->g_variant_unref(first); api->g_variant_unref(icons);
    api->g_variant_unref(menu); api->g_variant_unref(title); api->g_variant_unref(map); api->g_variant_unref(reply);
}
static void theme(uint32_t scheme) {
    CwPortalGio *api = &cw_portal_gio;
    assert(cw_desktop_gio.g_dbus_connection_emit_signal(desktop_bus, NULL, CW_PORTAL_OBJECT, CW_SETTINGS_FACE, "SettingChanged",
        api->g_variant_new("(ssv)", "org.freedesktop.appearance", "color-scheme", api->g_variant_new("u", scheme)), NULL));
    assert(cw_desktop_gio.g_dbus_connection_emit_signal(desktop_bus, NULL, CW_PORTAL_OBJECT, CW_SETTINGS_FACE, "SettingChanged",
        api->g_variant_new("(ssv)", "org.freedesktop.appearance", "accent-color", api->g_variant_new("u", 1u)), NULL));
}

static void *fake_desktop(void *data) {
    (void)data;
    CwPortalGio *api = &cw_portal_gio;
    CwDesktopGio *more = &cw_desktop_gio;
    CwPortalContext *context = api->g_main_context_new();
    api->g_main_context_push_thread_default(context);
    CwPortalConnected connected = {0};
    api->g_dbus_connection_new_for_address(getenv("DBUS_SESSION_BUS_ADDRESS"), CW_PORTAL_CONNECTION_FLAGS, NULL, NULL,
                                           cw_portal_connected, &connected);
    while (!connected.done) { cw_portal_pump(context); api->g_usleep(1000); }
    desktop_bus = connected.bus;
    assert(desktop_bus);
    CwDesktopNode *node = more->g_dbus_node_info_new_for_xml(desktop_xml, NULL);
    assert(node);
    unsigned watcher = more->g_dbus_connection_register_object(desktop_bus, "/StatusNotifierWatcher",
        more->g_dbus_node_info_lookup_interface(node, CW_TRAY_WATCHER), &watcher_table, NULL, NULL, NULL);
    unsigned settings = more->g_dbus_connection_register_object(desktop_bus, CW_PORTAL_OBJECT,
        more->g_dbus_node_info_lookup_interface(node, CW_SETTINGS_FACE), &settings_table, NULL, NULL, NULL);
    assert(watcher && settings);
    api->g_dbus_connection_signal_subscribe(desktop_bus, NULL, CW_TRAY_MENU_FACE, "LayoutUpdated", NULL, NULL, 0, seen_signal, NULL, NULL);
    api->g_dbus_connection_signal_subscribe(desktop_bus, "org.freedesktop.DBus", "org.freedesktop.DBus", "NameOwnerChanged",
                                            NULL, NULL, 0, seen_signal, NULL, NULL);
    own(CW_PORTAL_SERVICE);
    own(CW_TRAY_WATCHER);
    ready = 1;
    for (;;) {
        cw_portal_pump(context);
        int now = step;
        if (now == STEP_QUIT) break;
        if (now == STEP_MENU) read_menu();
        else if (now == STEP_ICON) read_icon();
        else if (now == STEP_CLICK) assert(press(1));
        else if (now == STEP_DISABLED) assert(press(2));
        else if (now == STEP_STALE) assert(!press(9));
        else if (now == STEP_DARK) theme(1);
        else if (now == STEP_LIGHT) theme(2);
        else if (now == STEP_NO_HOST) host_shown = 0;
        if (now) step = STEP_IDLE;
        api->g_usleep(1000);
    }
    more->g_dbus_node_info_unref(node);
    (void)api->g_dbus_connection_close_sync(desktop_bus, NULL, NULL);
    api->g_object_unref(desktop_bus);
    api->g_main_context_pop_thread_default(context);
    api->g_main_context_unref(context);
    return NULL;
}

// Polls the desktop services while the fake desktop runs one step, then for up
// to `settle` milliseconds more, until an event arrives.
static int run(CwDesktop *desktop, int what, int *shown, int settle, CwEvent *event) {
    step = what;
    int64_t deadline = cw_portal_gio.g_get_monotonic_time() + INT64_C(8000000), end = 0;
    int found = 0;
    for (;;) {
        int64_t now = cw_portal_gio.g_get_monotonic_time();
        assert(now < deadline);
        if (!found) found = cw_desktop_theme(desktop, shown, 7, event) || cw_desktop_poll(desktop, event);
        if (step == STEP_IDLE) {
            if (found) return 1;
            if (!end) end = now + (int64_t)settle * 1000;
            if (now >= end) return 0;
        }
        cw_portal_gio.g_usleep(1000);
    }
}

static void private_bus(void) {
    const char *isolate = getenv("CARROT_TEST_PRIVATE_BUS");
    assert(isolate && !strcmp(isolate, "1") && cw_desktop_address() && !unsetenv("GTK_THEME"));
    CwDesktop desktop = {0};
    CwTray *model = tray_model();
    CwEvent event;
    int shown = 0;
    // Nobody owns the watcher name yet.
    assert(!cw_desktop_tray(&desktop, 7, model, CW_TRAY_SHOW) && !desktop.trays);
    assert(strstr(carrot_window_error(), "AppIndicator"));
    pthread_t thread;
    assert(!pthread_create(&thread, NULL, fake_desktop, NULL));
    while (!ready) cw_portal_gio.g_usleep(1000);

    cw_desktop_watch(&desktop);
    assert(!run(&desktop, STEP_IDLE, &shown, 500, &event) && desktop.known && !desktop.dark); // the portal said light
    assert(run(&desktop, STEP_DARK, &shown, 2000, &event) && event.kind == CW_THEME && event.window == 7 && event.a == 1);
    assert(!run(&desktop, STEP_DARK, &shown, 100, &event)); // no change, no event
    assert(run(&desktop, STEP_LIGHT, &shown, 2000, &event) && event.kind == CW_THEME && !event.a);

    assert(cw_desktop_tray(&desktop, 7, model, CW_TRAY_SHOW) && registered == 1);
    assert(!run(&desktop, STEP_ICON, &shown, 0, &event));
    assert(!run(&desktop, STEP_MENU, &shown, 0, &event));
    assert(run(&desktop, STEP_CLICK, &shown, 2000, &event) && event.kind == CW_TRAY_COMMAND && event.code == 100 && event.window == 7);
    assert(!run(&desktop, STEP_DISABLED, &shown, 50, &event));
    assert(!run(&desktop, STEP_STALE, &shown, 50, &event));
    assert(cw_desktop_tray(&desktop, 7, model, CW_TRAY_MENU));
    for (int i = 0; i < 2000 && !layouts; ++i) assert(!run(&desktop, STEP_IDLE, &shown, 1, &event));
    assert(layouts == 1);
    assert(!cw_desktop_tray(&desktop, 8, model, CW_TRAY_MENU)); // another window has no icon
    assert(cw_desktop_tray(&desktop, 7, model, CW_TRAY_ICON) && cw_desktop_tray(&desktop, 7, model, CW_TRAY_TOOLTIP));

    // A click that was never polled goes with the icon, and so does its connection.
    step = STEP_CLICK;
    while (step) { cw_desktop_pump(&desktop); cw_portal_gio.g_usleep(1000); }
    assert(desktop.pressed_count == 1);
    assert(cw_desktop_tray(&desktop, 7, NULL, CW_TRAY_HIDE) && !desktop.trays && !desktop.pressed_count);
    for (int i = 0; i < 2000 && !vanished; ++i) cw_portal_gio.g_usleep(1000);
    assert(vanished == 1);
    assert(!run(&desktop, STEP_NO_HOST, &shown, 0, &event));
    assert(!cw_desktop_tray(&desktop, 7, model, CW_TRAY_SHOW) && strstr(carrot_window_error(), "No panel") && !desktop.trays);
    cw_desktop_close(&desktop);
    assert(!desktop.context);
    step = STEP_QUIT;
    assert(!pthread_join(thread, NULL));
    cw_tray_free(model);
}

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "--private-bus")) {
        private_bus();
        puts("Linux tray and theme protocols passed against a private bus");
        return 0;
    }
    arguments();
    helpers();
    puts("Linux message box helpers passed (fake zenity and kdialog)");
    return 0;
}
