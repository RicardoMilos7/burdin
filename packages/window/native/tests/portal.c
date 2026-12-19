// No GTK or portal process is needed. The default tests are local codecs;
// the integration test uses a private D-Bus daemon and a fake FileChooser:
//   cc -std=c11 -O2 -Wall -Wextra -Wpedantic -Werror portal.c -ldl -o /tmp/cw-portal-test
//   /tmp/cw-portal-test
//   dbus-run-session -- env CARROT_TEST_PRIVATE_BUS=1 /tmp/cw-portal-test --private-bus
#include "../host_portal.h"
#include <assert.h>

static char last_error[256];
static int cw_fail(const char *message) {
    snprintf(last_error, sizeof(last_error), "%s", message);
    return 0;
}

static CwPortalVariant *response_value(uint32_t status, const char *first, const char *second) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalBuilder *dict = api->g_variant_builder_new(CW_PORTAL_TYPE("a{sv}"));
    if (first) {
        CwPortalBuilder *uris = api->g_variant_builder_new(CW_PORTAL_TYPE("as"));
        api->g_variant_builder_add(uris, "s", first);
        if (second) api->g_variant_builder_add(uris, "s", second);
        api->g_variant_builder_add(dict, "{sv}", "uris", api->g_variant_builder_end(uris));
        api->g_variant_builder_unref(uris);
    }
    CwPortalVariant *value = api->g_variant_new("(u@a{sv})", status, api->g_variant_builder_end(dict));
    api->g_variant_builder_unref(dict);
    return value;
}

static void multiple_selection(void) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalJob bad = {.kind = 4};
    CwPortalVariant *response = response_value(0, "file:///mock/first", "file://remote.invalid/mock/second");
    cw_portal_unpack(&bad, response);
    assert(bad.status == -1 && !bad.result && !bad.selection);
    api->g_variant_unref(response);
    response = response_value(0, NULL, NULL);
    cw_portal_unpack(&bad, response);
    assert(bad.status == -1 && !bad.result && !bad.selection);
    api->g_variant_unref(response);
    response = response_value(1, NULL, NULL);
    cw_portal_unpack(&bad, response);
    assert(bad.status == 0 && !bad.result && !bad.selection);
    api->g_variant_unref(response);

    CwPortalBuilder *dict = api->g_variant_builder_new(CW_PORTAL_TYPE("a{sv}"));
    CwPortalBuilder *uris = api->g_variant_builder_new(CW_PORTAL_TYPE("as"));
    for (size_t i = 0; i <= CW_URI_MAX_PATHS; ++i) api->g_variant_builder_add(uris, "s", "file:///mock/doc");
    api->g_variant_builder_add(dict, "{sv}", "uris", api->g_variant_builder_end(uris));
    response = api->g_variant_new("(u@a{sv})", 0u, api->g_variant_builder_end(dict));
    api->g_variant_builder_unref(uris);
    api->g_variant_builder_unref(dict);
    cw_portal_unpack(&bad, response);
    assert(bad.status == -1 && !bad.result && !bad.selection);
    api->g_variant_unref(response);

    size_t giant_length = CW_URI_MAX_BYTES / 2u + 8u;
    char *giant = malloc(giant_length + 1u);
    assert(giant);
    memcpy(giant, "file:///", 8u);
    memset(giant + 8u, 'a', giant_length - 8u);
    giant[giant_length] = 0;
    response = response_value(0, giant, giant);
    free(giant);
    cw_portal_unpack(&bad, response);
    assert(bad.status == -1 && !bad.result && !bad.selection);
    api->g_variant_unref(response);

    CwPortalJob *job = calloc(1, sizeof(*job));
    assert(job);
    atomic_init(&job->refs, 1);
    atomic_init(&job->finished, 0);
    atomic_init(&job->retired, 0);
    job->kind = 4;
    job->window = 7;
    job->request = 13;
    CwPortalVariant *opts = cw_portal_options(job, "carrot_13");
    CwPortalVariant *value = api->g_variant_lookup_value(opts, "multiple", CW_PORTAL_TYPE("b"));
    int multiple = 0;
    assert(value);
    api->g_variant_get(value, "b", &multiple);
    assert(multiple);
    api->g_variant_unref(value);
    api->g_variant_unref(opts);

    char uri[12u + 3u * 422u];
    memcpy(uri, "file:///abc", 11u);
    for (size_t i = 11u; i + 3u < sizeof(uri); i += 3u) memcpy(uri + i, "\xe9\x9b\xaa", 3u);
    uri[sizeof(uri) - 1u] = 0;
    response = response_value(0, uri, "file:///mock/two%0Alines");
    cw_portal_unpack(job, response);
    api->g_variant_unref(response);
    assert(job->status == 1 && job->selection && job->selection->count == 2);
    atomic_store_explicit(&job->finished, 1, memory_order_release);
    CwPortal portal = {.jobs = job};
    CwEvent event;
    assert(cw_portal_poll(&portal, &event) == 1 && event.kind == CW_DIALOG && event.a == 1 && event.b == 1);
    assert(event.window == 7 && event.code == 13 && !event.modifiers && cw_file_utf8(event.text, event.length));
    size_t first = event.length;
    assert(cw_portal_poll(&portal, &event) == 1 && event.a == 1 && !event.b && event.modifiers == 1);
    assert(event.window == 7 && event.code == 13 && first + event.length == 4u + 3u * 422u);
    assert(cw_file_utf8(event.text, event.length));
    assert(cw_portal_poll(&portal, &event) == 1 && event.a == 1 && !event.b && !event.modifiers);
    assert(event.window == 7 && event.code == 13 && !strcmp(event.text, "/mock/two\nlines"));
    assert(!portal.jobs && !cw_portal_poll(&portal, &event));
}

static void pure_codecs(void) {
    CwPortalGio *api = &cw_portal_gio;
    assert(cw_portal_load());
    assert(cw_portal_load());
    char path[256];
    assert(cw_portal_path(path, sizeof(path), ":1.42", "carrot_9"));
    assert(!strcmp(path, "/org/freedesktop/portal/desktop/request/1_42/carrot_9"));
    assert(!cw_portal_path(path, 8, ":1.42", "carrot_9"));
    assert(!cw_portal_path(path, sizeof(path), ":1/42", "carrot_9"));
    assert(!cw_portal_path(path, sizeof(path), "org.example.App", "carrot_9"));
    assert(!cw_portal_path(path, sizeof(path), ":1.42", "bad/token"));
    assert(cw_portal_parent("") && cw_portal_parent("x11:3f8a") && cw_portal_parent("wayland:foreign_1"));
    assert(!cw_portal_parent("x11:0") && !cw_portal_parent("x11:not-hex") && !cw_portal_parent("wayland:"));

    char filters[] = "Text and archives\0txt;tar.gz\0Image \xe9\x9b\xaa\0png\0";
    assert(cw_portal_filters(filters, sizeof(filters) - 1, NULL));
    assert(!cw_portal_filters("Text\0", 5, NULL));
    const char trailing[] = "Text\0txt;\0", empty[] = "Text\0txt;;png\0", glob_input[] = "Text\0*.txt\0";
    const char bad_component[] = "Text\0tar..gz\0", all[] = "All\0*\0";
    assert(!cw_portal_filters(trailing, sizeof(trailing) - 1, NULL));
    assert(!cw_portal_filters(empty, sizeof(empty) - 1, NULL));
    assert(!cw_portal_filters(glob_input, sizeof(glob_input) - 1, NULL));
    assert(!cw_portal_filters(bad_component, sizeof(bad_component) - 1, NULL));
    assert(cw_portal_filters(all, sizeof(all) - 1, NULL));
    assert(!cw_portal_filters("\xff\0*\0", 4, NULL));
    CwPortalJob job = {.parent = "x11:3f8a", .kind = 1,
        .filters = filters, .filters_bytes = sizeof(filters) - 1, .location = "/mock/workspace"};
    CwPortalVariant *opts = cw_portal_options(&job, "carrot_9");
    assert(opts && !strcmp(api->g_variant_get_type_string(opts), "a{sv}"));
    CwPortalVariant *value = api->g_variant_lookup_value(opts, "handle_token", CW_PORTAL_TYPE("s"));
    assert(value && !strcmp(api->g_variant_get_string(value, NULL), "carrot_9"));
    api->g_variant_unref(value);
    value = api->g_variant_lookup_value(opts, "current_folder", CW_PORTAL_TYPE("ay"));
    const char *folder;
    api->g_variant_get(value, "^&ay", &folder);
    assert(!strcmp(folder, job.location));
    api->g_variant_unref(value);
    value = api->g_variant_lookup_value(opts, "filters", CW_PORTAL_TYPE("a(sa(us))"));
    assert(value && api->g_variant_n_children(value) == 2);
    CwPortalVariant *first = api->g_variant_get_child_value(value, 0), *patterns;
    const char *label;
    api->g_variant_get(first, "(&s@a(us))", &label, &patterns);
    assert(!strcmp(label, "Text and archives") && api->g_variant_n_children(patterns) == 2);
    CwPortalVariant *last = api->g_variant_get_child_value(patterns, 1);
    uint32_t type;
    const char *glob;
    api->g_variant_get(last, "(u&s)", &type, &glob);
    assert(type == 0 && !strcmp(glob, "*.tar.gz"));
    api->g_variant_unref(last);
    api->g_variant_unref(patterns);
    api->g_variant_unref(first);
    api->g_variant_unref(value);
    api->g_variant_unref(opts);

    char urls[] = "file:///mock/a\nfile:///mock/b\n";
    CwUriBatch batch;
    assert(cw_decode_uri_list(urls, sizeof(urls) - 1, &batch) && batch.count == 2);
    CwPortalVariant *response = response_value(0, "file://localhost/mock/hello%20%E9%9B%AA", NULL);
    cw_portal_unpack(&job, response);
    assert(job.status == 1 && !strcmp(job.result, "/mock/hello \xe9\x9b\xaa"));
    free(job.result);
    job.result = NULL;
    api->g_variant_unref(response);
    response = response_value(0, "file://example.invalid/mock/doc", NULL);
    cw_portal_unpack(&job, response);
    assert(job.status == -1 && !job.result);
    api->g_variant_unref(response);
    response = response_value(0, "file:///mock/a", "file:///mock/b");
    cw_portal_unpack(&job, response);
    assert(job.status == -1 && !job.result);
    api->g_variant_unref(response);
    response = response_value(1, NULL, NULL);
    cw_portal_unpack(&job, response);
    assert(!job.status && !job.result);
    api->g_variant_unref(response);
    response = api->g_variant_new("(s)", "bad shape");
    cw_portal_unpack(&job, response);
    assert(job.status == -1 && !job.result);
    api->g_variant_unref(response);

    CwPortal portal = {0};
    CwPortalJob *ready = calloc(1, sizeof(*ready));
    assert(ready);
    atomic_init(&ready->refs, 1);
    atomic_init(&ready->finished, 1);
    atomic_init(&ready->retired, 0);
    ready->window = 7;
    ready->request = 9;
    ready->status = 1;
    ready->bytes = 4 + 3 * 422;
    ready->result = malloc(ready->bytes);
    assert(ready->result);
    memcpy(ready->result, "/abc", 4);
    for (size_t i = 4; i < ready->bytes; i += 3) memcpy(ready->result + i, "\xe9\x9b\xaa", 3);
    portal.jobs = ready;
    CwEvent event;
    assert(cw_portal_poll(&portal, &event) == 1 && event.kind == CW_DIALOG && event.a == 1 && event.b == 1);
    assert(event.window == 7 && event.code == 9 && cw_file_utf8(event.text, event.length));
    assert(cw_portal_poll(&portal, &event) == 1 && event.a == 1 && !event.b && cw_file_utf8(event.text, event.length));
    assert(!portal.jobs && !cw_portal_poll(&portal, &event));
    cw_portal_close(&portal);
    multiple_selection();
}

// The fake service uses the same system GIO through additional test-only
// symbols. No actual user portal, GUI event loop, or local file is accessed.
typedef struct _GDBusNodeInfo TestNode;
typedef struct _GDBusInterfaceInfo TestInterface;
typedef struct _GDBusMethodInvocation TestInvocation;
typedef void (*TestMethod)(CwPortalBus *, const char *, const char *, const char *, const char *, CwPortalVariant *, TestInvocation *, void *);
typedef CwPortalVariant *(*TestGetProperty)(CwPortalBus *, const char *, const char *, const char *, const char *, CwPortalError **, void *);
typedef int (*TestSetProperty)(CwPortalBus *, const char *, const char *, const char *, const char *, CwPortalVariant *, CwPortalError **, void *);
typedef struct TestVtable { TestMethod method; TestGetProperty get; TestSetProperty set; void *padding[8]; } TestVtable;

#define TEST_GIO(F) \
    F(CwPortalBus *, g_dbus_connection_new_for_address_sync, (const char *, unsigned, CwPortalObserver *, CwPortalCancel *, CwPortalError **)) \
    F(TestNode *, g_dbus_node_info_new_for_xml, (const char *, CwPortalError **)) \
    F(void, g_dbus_node_info_unref, (TestNode *)) \
    F(TestInterface *, g_dbus_node_info_lookup_interface, (TestNode *, const char *)) \
    F(unsigned, g_dbus_connection_register_object, (CwPortalBus *, const char *, TestInterface *, const TestVtable *, void *, CwPortalDestroy, CwPortalError **)) \
    F(int, g_dbus_connection_unregister_object, (CwPortalBus *, unsigned)) \
    F(void, g_dbus_method_invocation_return_value, (TestInvocation *, CwPortalVariant *)) \
    F(int, g_dbus_connection_emit_signal, (CwPortalBus *, const char *, const char *, const char *, const char *, CwPortalVariant *, CwPortalError **))
#define TEST_SLOT(result, name, args) result (*name) args;
static struct { TEST_GIO(TEST_SLOT) } gio;
#undef TEST_SLOT

static const char chooser_xml[] = "<node><interface name='" CW_PORTAL_CHOOSER "'>"
    "<property name='version' type='u' access='read'/><method name='OpenFile'>"
    "<arg type='s' direction='in'/><arg type='s' direction='in'/><arg type='a{sv}' direction='in'/>"
    "<arg type='o' direction='out'/></method><method name='SaveFile'>"
    "<arg type='s' direction='in'/><arg type='s' direction='in'/><arg type='a{sv}' direction='in'/>"
    "<arg type='o' direction='out'/></method></interface></node>";
static const char request_xml[] = "<node><interface name='" CW_PORTAL_REQUEST "'>"
    "<method name='Close'/><signal name='Response'><arg type='u'/><arg type='a{sv}'/></signal></interface></node>";

typedef struct FakeChooser {
    TestInterface *request_iface;
    unsigned issued, closed, version, registration;
    int kind, hold, mismatch;
    uint32_t response;
    const char *uri, *second_uri, *parent;
    char sender[128], path[256];
} FakeChooser;

static void fake_cancel(CwPortalBus *bus, const char *sender, const char *path, const char *iface,
                        const char *method, CwPortalVariant *params, TestInvocation *call, void *data) {
    (void)bus; (void)iface; (void)params;
    FakeChooser *fake = data;
    assert(!strcmp(sender, fake->sender) && !strcmp(path, fake->path) && !strcmp(method, "Close"));
    ++fake->closed;
    gio.g_dbus_method_invocation_return_value(call, NULL);
}

static const TestVtable request_vtable = {.method = fake_cancel};

static void fake_open(CwPortalBus *bus, const char *sender, const char *path, const char *iface,
                      const char *method, CwPortalVariant *params, TestInvocation *call, void *data) {
    (void)path; (void)iface;
    CwPortalGio *api = &cw_portal_gio;
    FakeChooser *fake = data;
    assert(!strcmp(method, fake->kind == 2 ? "SaveFile" : "OpenFile"));
    const char *parent, *title;
    CwPortalVariant *opts;
    api->g_variant_get(params, "(&s&s@a{sv})", &parent, &title, &opts);
    assert(!strcmp(parent, fake->parent) && *title);
    CwPortalVariant *value = api->g_variant_lookup_value(opts, "modal", CW_PORTAL_TYPE("b"));
    assert(value);
    int flag = !*parent;
    api->g_variant_get(value, "b", &flag);
    assert(flag == (*parent != 0));
    api->g_variant_unref(value);
    value = api->g_variant_lookup_value(opts, "multiple", CW_PORTAL_TYPE("b"));
    if (fake->kind == 2) assert(!value);
    else {
        assert(value);
        api->g_variant_get(value, "b", &flag);
        assert(flag == (fake->kind == 4));
        api->g_variant_unref(value);
    }
    if (fake->kind == 3) {
        value = api->g_variant_lookup_value(opts, "directory", CW_PORTAL_TYPE("b"));
        assert(value);
        api->g_variant_get(value, "b", &flag);
        assert(flag);
        api->g_variant_unref(value);
    }
    value = api->g_variant_lookup_value(opts, "current_folder", CW_PORTAL_TYPE("ay"));
    const char *folder;
    api->g_variant_get(value, "^&ay", &folder);
    assert(!strcmp(folder, "/mock/folder"));
    api->g_variant_unref(value);
    value = api->g_variant_lookup_value(opts, "handle_token", CW_PORTAL_TYPE("s"));
    assert(value && cw_portal_path(fake->path, sizeof(fake->path), sender, api->g_variant_get_string(value, NULL)));
    api->g_variant_unref(value);
    api->g_variant_unref(opts);
    snprintf(fake->sender, sizeof(fake->sender), "%s", sender);
    if (fake->mismatch) {
        size_t length = strlen(fake->path);
        fake->path[length] = '_';
        fake->path[length + 1] = 'x';
        fake->path[length + 2] = 0;
    }
    if (fake->registration) assert(gio.g_dbus_connection_unregister_object(bus, fake->registration));
    fake->registration = gio.g_dbus_connection_register_object(bus, fake->path, fake->request_iface,
        &request_vtable, fake, NULL, NULL);
    assert(fake->registration);
    ++fake->issued;
    // Deliberately send Response before replying to the initial method.
    if (!fake->hold && !fake->mismatch)
        assert(gio.g_dbus_connection_emit_signal(bus, sender, fake->path, CW_PORTAL_REQUEST, "Response",
            response_value(fake->response, fake->uri, fake->second_uri), NULL));
    gio.g_dbus_method_invocation_return_value(call, api->g_variant_new("(o)", fake->path));
}

static CwPortalVariant *fake_version(CwPortalBus *bus, const char *sender, const char *path, const char *iface,
                                     const char *name, CwPortalError **error, void *data) {
    (void)bus; (void)sender; (void)path; (void)iface; (void)error;
    assert(!strcmp(name, "version"));
    return cw_portal_gio.g_variant_new("u", ((FakeChooser *)data)->version);
}

static const TestVtable chooser_vtable = {.method = fake_open, .get = fake_version};

static CwEvent wait_reply(CwPortal *portal, CwPortalContext *server) {
    int64_t deadline = cw_portal_gio.g_get_monotonic_time() + INT64_C(6000000);
    CwEvent event;
    while (cw_portal_gio.g_get_monotonic_time() < deadline) {
        cw_portal_pump(server);
        if (cw_portal_poll(portal, &event)) return event;
        cw_portal_gio.g_usleep(1000);
    }
    fprintf(stderr, "missing fake portal response: %s\n", last_error);
    abort();
}

static void wait_counter(CwPortalContext *server, const unsigned *counter, unsigned expect) {
    int64_t deadline = cw_portal_gio.g_get_monotonic_time() + INT64_C(6000000);
    while (*counter != expect && cw_portal_gio.g_get_monotonic_time() < deadline) {
        cw_portal_pump(server);
        cw_portal_gio.g_usleep(1000);
    }
    assert(*counter == expect);
}

static void fake_bus(void) {
    // Never own the real Desktop portal bus name. Require an isolated caller-
    // created test daemon with just our service connection and the broker.
    const char *isolate = getenv("CARROT_TEST_PRIVATE_BUS");
    const char *address = getenv("DBUS_SESSION_BUS_ADDRESS");
    assert(isolate && !strcmp(isolate, "1") && address && !strchr(address, ';') &&
        (!strncmp(address, "unix:", 5) || !strncmp(address, "tcp:host=127.0.0.1,", 19)));
    void *lib = dlopen("libgio-2.0.so.0", RTLD_NOW | RTLD_LOCAL);
    assert(lib);
#define TEST_LOAD(result, name, args) do { \
        void *fn = dlsym(lib, #name); assert(fn); memcpy(&gio.name, &fn, sizeof(fn)); \
    } while (0);
    TEST_GIO(TEST_LOAD)
#undef TEST_LOAD
    CwPortalGio *api = &cw_portal_gio;
    CwPortalContext *context = api->g_main_context_new();
    api->g_main_context_push_thread_default(context);
    CwPortalBus *service = gio.g_dbus_connection_new_for_address_sync(address, CW_PORTAL_CONNECTION_FLAGS, NULL, NULL, NULL);
    assert(service);
    CwPortalVariant *reply = api->g_dbus_connection_call_sync(service, "org.freedesktop.DBus", "/org/freedesktop/DBus",
        "org.freedesktop.DBus", "ListNames", NULL, CW_PORTAL_TYPE("(as)"), 0, 1000, NULL, NULL);
    assert(reply);
    CwPortalVariant *names = api->g_variant_get_child_value(reply, 0);
    assert(api->g_variant_n_children(names) == 2);
    api->g_variant_unref(names);
    api->g_variant_unref(reply);
    reply = api->g_dbus_connection_call_sync(service, "org.freedesktop.DBus", "/org/freedesktop/DBus",
        "org.freedesktop.DBus", "RequestName", api->g_variant_new("(su)", CW_PORTAL_SERVICE, 4u),
        CW_PORTAL_TYPE("(u)"), 0, 1000, NULL, NULL);
    uint32_t acquired = 0;
    assert(reply);
    api->g_variant_get(reply, "(u)", &acquired);
    assert(acquired == 1);
    api->g_variant_unref(reply);
    TestNode *chooser_node = gio.g_dbus_node_info_new_for_xml(chooser_xml, NULL);
    TestNode *request_node = gio.g_dbus_node_info_new_for_xml(request_xml, NULL);
    assert(chooser_node && request_node);
    FakeChooser fake = {.request_iface = gio.g_dbus_node_info_lookup_interface(request_node, CW_PORTAL_REQUEST), .version = 4};
    unsigned chooser = gio.g_dbus_connection_register_object(service, CW_PORTAL_OBJECT,
        gio.g_dbus_node_info_lookup_interface(chooser_node, CW_PORTAL_CHOOSER), &chooser_vtable, &fake, NULL, NULL);
    assert(chooser && fake.request_iface);

    CwPortal portal = {0};
    fake.kind = 1;
    fake.parent = "x11:123";
    fake.uri = "file:///mock/Carrot%20Patch/%E9%9B%AA";
    const char filters[] = "Text\0txt\0";
    assert(cw_portal_dialog(&portal, 11, fake.parent, 1, fake.kind, filters, sizeof(filters) - 1, "/mock/folder"));
    CwEvent event;
    assert(!cw_portal_poll(&portal, &event)); // no server pump yet: cannot have a reply
    event = wait_reply(&portal, context);
    assert(event.kind == CW_DIALOG && event.window == 11 && event.code == 1 && event.a == 1 && !event.b);
    assert(!strcmp(event.text, "/mock/Carrot Patch/\xe9\x9b\xaa"));

    fake.kind = 2;
    fake.parent = "";
    fake.uri = NULL;
    fake.response = 1;
    assert(cw_portal_dialog(&portal, 11, fake.parent, 2, fake.kind, NULL, 0, "/mock/folder"));
    event = wait_reply(&portal, context);
    assert(event.a == 0 && event.code == 2 && !event.length && !event.b);

    fake.kind = 3;
    fake.response = 0;
    fake.uri = "file:///mock/folder";
    assert(cw_portal_dialog(&portal, 12, "", 3, 3, NULL, 0, "/mock/folder"));
    event = wait_reply(&portal, context);
    assert(event.a == 1 && event.code == 3 && !strcmp(event.text, "/mock/folder"));
    fake.version = 2;
    assert(cw_portal_dialog(&portal, 12, "", 4, 3, NULL, 0, "/mock/folder"));
    event = wait_reply(&portal, context);
    assert(event.a == -1 && event.code == 4 && strstr(event.text, "version 3") && fake.issued == 3);

    fake.kind = 1;
    fake.uri = "file://remote.invalid/mock/private";
    assert(cw_portal_dialog(&portal, 12, "", 5, 1, NULL, 0, "/mock/folder"));
    event = wait_reply(&portal, context);
    assert(event.a == -1 && event.code == 5 && strstr(event.text, "local UTF-8"));

    fake.mismatch = 1;
    assert(cw_portal_dialog(&portal, 12, "", 6, 1, NULL, 0, "/mock/folder"));
    event = wait_reply(&portal, context);
    assert(event.a == -1 && event.code == 6 && fake.closed == 1);
    fake.mismatch = 0;
    fake.hold = 1;
    assert(cw_portal_dialog(&portal, 12, "", 7, 1, NULL, 0, "/mock/folder"));
    wait_counter(context, &fake.issued, 6);
    cw_portal_retire(&portal, 12);
    wait_counter(context, &fake.closed, 2);
    assert(!cw_portal_poll(&portal, &event));

    fake.hold = 0;
    fake.kind = 4;
    fake.uri = "file:///mock/first";
    fake.second_uri = "file:///mock/second%0Aline";
    assert(cw_portal_dialog(&portal, 13, "", 8, 4, NULL, 0, "/mock/folder"));
    event = wait_reply(&portal, context);
    assert(event.a == 1 && event.window == 13 && event.code == 8 && !event.b && event.modifiers == 1);
    assert(!strcmp(event.text, "/mock/first"));
    event = wait_reply(&portal, context);
    assert(event.a == 1 && event.window == 13 && event.code == 8 && !event.b && !event.modifiers);
    assert(!strcmp(event.text, "/mock/second\nline"));
    assert(!cw_portal_poll(&portal, &event));
    cw_portal_close(&portal);

    if (fake.registration) gio.g_dbus_connection_unregister_object(service, fake.registration);
    gio.g_dbus_connection_unregister_object(service, chooser);
    gio.g_dbus_node_info_unref(request_node);
    gio.g_dbus_node_info_unref(chooser_node);
    api->g_dbus_connection_close_sync(service, NULL, NULL);
    api->g_object_unref(service);
    api->g_main_context_pop_thread_default(context);
    api->g_main_context_unref(context);
    dlclose(lib);
}

int main(int argc, char **argv) {
    pure_codecs();
    if (argc == 2 && !strcmp(argv[1], "--private-bus")) fake_bus();
    puts(argc == 1 ? "Linux file chooser protocol codecs passed" : "Linux file chooser fake D-Bus protocol passed");
    return 0;
}
