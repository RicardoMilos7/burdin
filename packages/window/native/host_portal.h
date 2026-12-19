// Linux XDG FileChooser transport shared by X11 and Wayland. The display
// thread only copies requests and polls completed values. No GLib headers,
// direct GIO link, GTK initialization, or process-default context is needed.
#ifndef CARROT_WINDOW_HOST_PORTAL_H
#define CARROT_WINDOW_HOST_PORTAL_H

#include "window_host.h"
#include "native_file_uri.h"
#include <dlfcn.h>
#include <inttypes.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CW_PORTAL_SERVICE "org.freedesktop.portal.Desktop"
#define CW_PORTAL_OBJECT "/org/freedesktop/portal/desktop"
#define CW_PORTAL_CHOOSER "org.freedesktop.portal.FileChooser"
#define CW_PORTAL_REQUEST "org.freedesktop.portal.Request"
#define CW_PORTAL_REQUEST_PREFIX CW_PORTAL_OBJECT "/request/"
#define CW_PORTAL_FILTER_BYTES 16384u
#define CW_PORTAL_FILTER_COUNT 32u
#define CW_PORTAL_LOCATION_BYTES 32768u
#define CW_PORTAL_THREADS 8u
#define CW_PORTAL_PENDING 32u
#define CW_PORTAL_CALL_TIMEOUT 5000
#define CW_PORTAL_CONNECT_USEC INT64_C(5000000)
#define CW_PORTAL_REPLY_USEC INT64_C(600000000)
#define CW_PORTAL_CONNECTION_FLAGS ((1u << 0) | (1u << 3)) // AUTHENTICATION_CLIENT | MESSAGE_BUS_CONNECTION
#define CW_PORTAL_TYPE(s) ((const CwPortalVariantType *)(s))

// Only the documented GLib/GIO opaque-pointer C ABI is used.
typedef struct _GMainContext CwPortalContext;
typedef struct _GVariant CwPortalVariant;
typedef struct _GVariantType CwPortalVariantType;
typedef struct _GVariantBuilder CwPortalBuilder;
typedef struct _GDBusConnection CwPortalBus;
typedef struct _GCancellable CwPortalCancel;
typedef struct _GAsyncResult CwPortalAsync;
typedef struct _GDBusAuthObserver CwPortalObserver;
typedef struct _GError CwPortalError;
typedef struct _GObject CwPortalObject;
typedef struct _GThread CwPortalThread;
typedef void (*CwPortalReady)(CwPortalObject *, CwPortalAsync *, void *);
typedef void (*CwPortalSignal)(CwPortalBus *, const char *, const char *, const char *, const char *, CwPortalVariant *, void *);
typedef void (*CwPortalDestroy)(void *);
typedef void *(*CwPortalThreadFn)(void *);

#define CW_PORTAL_FUNCTIONS(F) \
    F(CwPortalContext *, g_main_context_new, (void)) \
    F(void, g_main_context_unref, (CwPortalContext *)) \
    F(void, g_main_context_push_thread_default, (CwPortalContext *)) \
    F(void, g_main_context_pop_thread_default, (CwPortalContext *)) \
    F(int, g_main_context_iteration, (CwPortalContext *, int)) \
    F(CwPortalThread *, g_thread_try_new, (const char *, CwPortalThreadFn, void *, CwPortalError **)) \
    F(void, g_thread_unref, (CwPortalThread *)) \
    F(int64_t, g_get_monotonic_time, (void)) \
    F(void, g_usleep, (unsigned long)) \
    F(uint32_t, g_random_int, (void)) \
    F(void, g_object_unref, (void *)) \
    F(CwPortalCancel *, g_cancellable_new, (void)) \
    F(void, g_cancellable_cancel, (CwPortalCancel *)) \
    F(void, g_dbus_connection_new_for_address, (const char *, unsigned, CwPortalObserver *, CwPortalCancel *, CwPortalReady, void *)) \
    F(CwPortalBus *, g_dbus_connection_new_for_address_finish, (CwPortalAsync *, CwPortalError **)) \
    F(const char *, g_dbus_connection_get_unique_name, (CwPortalBus *)) \
    F(int, g_dbus_connection_is_closed, (CwPortalBus *)) \
    F(int, g_dbus_connection_close_sync, (CwPortalBus *, CwPortalCancel *, CwPortalError **)) \
    F(CwPortalVariant *, g_dbus_connection_call_sync, (CwPortalBus *, const char *, const char *, const char *, const char *, CwPortalVariant *, const CwPortalVariantType *, unsigned, int, CwPortalCancel *, CwPortalError **)) \
    F(unsigned, g_dbus_connection_signal_subscribe, (CwPortalBus *, const char *, const char *, const char *, const char *, const char *, unsigned, CwPortalSignal, void *, CwPortalDestroy)) \
    F(void, g_dbus_connection_signal_unsubscribe, (CwPortalBus *, unsigned)) \
    F(CwPortalBuilder *, g_variant_builder_new, (const CwPortalVariantType *)) \
    F(void, g_variant_builder_unref, (CwPortalBuilder *)) \
    F(CwPortalVariant *, g_variant_builder_end, (CwPortalBuilder *)) \
    F(void, g_variant_builder_add, (CwPortalBuilder *, const char *, ...)) \
    F(CwPortalVariant *, g_variant_new, (const char *, ...)) \
    F(CwPortalVariant *, g_variant_new_string, (const char *)) \
    F(CwPortalVariant *, g_variant_new_bytestring, (const char *)) \
    F(CwPortalVariant *, g_variant_new_boolean, (int)) \
    F(void, g_variant_unref, (CwPortalVariant *)) \
    F(const char *, g_variant_get_type_string, (CwPortalVariant *)) \
    F(void, g_variant_get, (CwPortalVariant *, const char *, ...)) \
    F(const char *, g_variant_get_string, (CwPortalVariant *, size_t *)) \
    F(uint32_t, g_variant_get_uint32, (CwPortalVariant *)) \
    F(size_t, g_variant_n_children, (CwPortalVariant *)) \
    F(CwPortalVariant *, g_variant_get_child_value, (CwPortalVariant *, size_t)) \
    F(CwPortalVariant *, g_variant_lookup_value, (CwPortalVariant *, const char *, const CwPortalVariantType *))

#define CW_PORTAL_FIELD(result, name, args) result (*name) args;
typedef struct CwPortalGio { CW_PORTAL_FUNCTIONS(CW_PORTAL_FIELD) } CwPortalGio;
#undef CW_PORTAL_FIELD

static CwPortalGio cw_portal_gio;
static atomic_int cw_portal_provider;
static atomic_uint cw_portal_threads;
static atomic_uint_fast64_t cw_portal_nonce = 1;

// Keep a successful system DSO load for the lifetime of the process: detached
// workers and GIO's own I/O threads must never call into unloaded code.
static int cw_portal_load(void) {
    int state = atomic_load_explicit(&cw_portal_provider, memory_order_acquire);
    if (state == 2) return 1;
    int unopened = 0;
    if (state || !atomic_compare_exchange_strong(&cw_portal_provider, &unopened, 1))
        return unopened == 2 ? 1 : cw_fail("Linux file chooser provider is being initialized");
    void *library = dlopen("libgio-2.0.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!library) {
        atomic_store(&cw_portal_provider, 0);
        return cw_fail("Linux file chooser requires the system GIO runtime");
    }
    CwPortalGio api = {0};
#define CW_PORTAL_LOAD(result, name, args) do { \
        void *address = dlsym(library, #name); \
        _Static_assert(sizeof(address) == sizeof(api.name), "Linux DSO function pointer size"); \
        if (!address) { dlclose(library); atomic_store(&cw_portal_provider, 0); \
            return cw_fail("Missing system GIO symbol for Linux file chooser: " #name); } \
        memcpy(&api.name, &address, sizeof(address)); \
    } while (0);
    CW_PORTAL_FUNCTIONS(CW_PORTAL_LOAD)
#undef CW_PORTAL_LOAD
    cw_portal_gio = api;
    atomic_store_explicit(&cw_portal_provider, 2, memory_order_release);
    return 1;
}
#undef CW_PORTAL_FUNCTIONS

typedef struct CwPortalJob {
    struct CwPortalJob *next; // display-thread only
    uint64_t window, nonce;
    uint32_t request;
    int kind;
    char parent[256];
    char *filters, *location, *address;
    size_t filters_bytes;
    CwPortalCancel *connect_cancel;
    atomic_uint refs;
    atomic_int retired, finished;
    int status;
    char error[128];
    char *result;       // worker writes before finished release
    CwUriBatch *selection; // optional OpenMultiple offsets into result; no path escapes the job
    size_t bytes, sent, path_index; // sent and path_index are display-thread only
} CwPortalJob;

typedef struct CwPortal { CwPortalJob *jobs; } CwPortal; // initialize with zeroes

static uint64_t cw_portal_ticket(void) {
    uint_fast64_t next = atomic_load(&cw_portal_nonce);
    while (next < UINT64_MAX)
        if (atomic_compare_exchange_weak(&cw_portal_nonce, &next, next + 1)) return (uint64_t)next;
    return 0;
}

static size_t cw_portal_length(const char *text, size_t limit) {
    size_t n = 0;
    if (!text) return 0;
    while (n <= limit && text[n]) ++n;
    return n;
}

static char *cw_portal_copy(const char *text, size_t n) {
    char *copy = malloc(n + 1);
    if (copy) { if (n) memcpy(copy, text, n); copy[n] = 0; }
    return copy;
}

static int cw_portal_element(unsigned char c) {
    return (c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '_';
}

static int cw_portal_path(char *out, size_t capacity, const char *sender, const char *token) {
    if (!sender || *sender != ':' || !token || !*token) return 0;
    char encoded[128];
    size_t n = 0;
    for (const char *p = sender + 1; *p; ++p) {
        if (n == sizeof(encoded) - 1 || (!cw_portal_element((unsigned char)*p) && *p != '.')) return 0;
        encoded[n++] = *p == '.' ? '_' : *p;
    }
    if (!n) return 0;
    encoded[n] = 0;
    for (const char *p = token; *p; ++p) if (!cw_portal_element((unsigned char)*p)) return 0;
    int written = snprintf(out, capacity, CW_PORTAL_REQUEST_PREFIX "%s/%s", encoded, token);
    return written >= 0 && (size_t)written < capacity;
}

static int cw_portal_parent(const char *parent) {
    const size_t length = cw_portal_length(parent, 255);
    if (!parent || length > 255) return 0;
    if (!length) return 1;
    if (length > 4 && length <= 12 && !memcmp(parent, "x11:", 4)) {
        int nonzero = 0;
        for (size_t i = 4; i < length; ++i) {
            int hex = cw_file_hex((unsigned char)parent[i]);
            if (hex < 0) return 0;
            nonzero |= hex;
        }
        return nonzero != 0;
    }
    return length > 8 && !memcmp(parent, "wayland:", 8) && cw_file_utf8(parent + 8, length - 8);
}

static int cw_portal_patterns(const char *pattern, size_t bytes, CwPortalBuilder *builder) {
    if (!bytes || bytes > 255) return 0;
    if (bytes == 1 && *pattern == '*') {
        if (builder) cw_portal_gio.g_variant_builder_add(builder, "(us)", 0u, "*");
        return 1;
    }
    size_t offset = 0;
    while (offset < bytes) {
        const char *current = pattern + offset;
        const char *sep = memchr(current, ';', bytes - offset);
        size_t size = sep ? (size_t)(sep - current) : bytes - offset;
        int component = 0;
        for (size_t i = 0; i < size; ++i) {
            unsigned char c = (unsigned char)current[i];
            if (c == '.' && component) component = 0;
            else if (cw_portal_element(c) || c == '-') component = 1;
            else return 0;
        }
        if (!component) return 0;
        if (builder) {
            // NativeFileFilter stores extensions, not already-built globs.
            char glob[258] = "*.";
            memcpy(glob + 2, current, size);
            glob[size + 2] = 0;
            cw_portal_gio.g_variant_builder_add(builder, "(us)", 0u, glob);
        }
        offset += size;
        if (sep && ++offset == bytes) return 0;
    }
    return 1;
}

static int cw_portal_filters(const char *filters, size_t bytes, CwPortalBuilder *builder) {
    if (bytes > CW_PORTAL_FILTER_BYTES || (bytes && !filters)) return 0;
    size_t count = 0;
    while (bytes) {
        const char *label_end = memchr(filters, 0, bytes);
        if (!label_end || label_end == filters || ++count > CW_PORTAL_FILTER_COUNT) return 0;
        size_t label_bytes = (size_t)(label_end - filters);
        const char *pattern = label_end + 1;
        const char *pattern_end = memchr(pattern, 0, bytes - label_bytes - 1);
        if (!pattern_end || pattern_end == pattern || label_bytes > 255 || !cw_file_utf8(filters, label_bytes)) return 0;
        CwPortalBuilder *patterns = builder ? cw_portal_gio.g_variant_builder_new(CW_PORTAL_TYPE("a(us)")) : NULL;
        const int valid = cw_portal_patterns(pattern, (size_t)(pattern_end - pattern), patterns);
        if (patterns) {
            if (valid) cw_portal_gio.g_variant_builder_add(builder, "(s@a(us))", filters,
                cw_portal_gio.g_variant_builder_end(patterns));
            cw_portal_gio.g_variant_builder_unref(patterns);
        }
        if (!valid) return 0;
        bytes -= (size_t)(pattern_end - filters) + 1;
        filters = pattern_end + 1;
    }
    return 1;
}

static CwPortalVariant *cw_portal_options(const CwPortalJob *job, const char *handle_token) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalBuilder *options = api->g_variant_builder_new(CW_PORTAL_TYPE("a{sv}"));
    api->g_variant_builder_add(options, "{sv}", "handle_token", api->g_variant_new_string(handle_token));
    api->g_variant_builder_add(options, "{sv}", "modal", api->g_variant_new_boolean(job->parent[0] != 0));
    if (job->kind != 2)
        api->g_variant_builder_add(options, "{sv}", "multiple", api->g_variant_new_boolean(job->kind == 4));
    if (job->kind == 3) api->g_variant_builder_add(options, "{sv}", "directory", api->g_variant_new_boolean(1));
    if (job->location) api->g_variant_builder_add(options, "{sv}", "current_folder", api->g_variant_new_bytestring(job->location));
    if (job->filters_bytes) {
        CwPortalBuilder *filters = api->g_variant_builder_new(CW_PORTAL_TYPE("a(sa(us))"));
        if (!cw_portal_filters(job->filters, job->filters_bytes, filters)) {
            api->g_variant_builder_unref(filters);
            api->g_variant_builder_unref(options);
            return NULL;
        }
        api->g_variant_builder_add(options, "{sv}", "filters", api->g_variant_builder_end(filters));
        api->g_variant_builder_unref(filters);
    }
    CwPortalVariant *value = api->g_variant_builder_end(options);
    api->g_variant_builder_unref(options);
    return value;
}

static void cw_portal_fail(CwPortalJob *job, const char *message) {
    job->status = -1;
    snprintf(job->error, sizeof(job->error), "%s", message);
}

static void cw_portal_release(CwPortalJob *job) {
    if (atomic_fetch_sub_explicit(&job->refs, 1, memory_order_acq_rel) != 1) return;
    if (job->connect_cancel) cw_portal_gio.g_object_unref(job->connect_cancel);
    free(job->filters);
    free(job->location);
    free(job->address);
    free(job->result);
    free(job->selection);
    free(job);
}

static int cw_portal_retired(CwPortalJob *job) { return atomic_load_explicit(&job->retired, memory_order_acquire); }

typedef struct CwPortalResponse {
    CwPortalJob *job;
    const char *path;
    int received, released;
} CwPortalResponse;

// Build the whole selection before publishing any paths. Decoded paths may
// contain newlines, so keep private offsets rather than using text separators.
static int cw_portal_unpack_selection(CwPortalJob *job, CwPortalVariant *uris, size_t count) {
    if (!count || count > CW_URI_MAX_PATHS) return 0;
    CwPortalGio *api = &cw_portal_gio;
    CwUriBatch *selection = malloc(sizeof(*selection));
    if (!selection) return 0;
    selection->count = count;
    char *packed = NULL;
    size_t capacity = 0, used = 0;
    for (size_t i = 0; i < count; ++i) {
        CwPortalVariant *item = api->g_variant_get_child_value(uris, i);
        size_t length = 0, written = 0;
        const char *uri = api->g_variant_get_string(item, &length);
        char *path = length && length <= CW_URI_MAX_BYTES ? malloc(length + 1) : NULL;
        int valid = path && cw_file_path(uri, length, path, &written);
        api->g_variant_unref(item);
        // Include each terminator in the aggregate 1 MiB allocation budget.
        if (!valid || written >= CW_URI_MAX_BYTES - used) {
            free(path);
            goto invalid;
        }
        size_t need = used + written + 1;
        if (need > capacity) {
            size_t next = capacity ? capacity : 256u;
            while (next < need) next *= 2u; // need is bounded by the power-of-two limit
            char *grown = realloc(packed, next);
            if (!grown) { free(path); goto invalid; }
            packed = grown;
            capacity = next;
        }
        memcpy(packed + used, path, written);
        packed[used + written] = 0;
        selection->start[i] = used;
        selection->length[i] = written;
        used = need;
        free(path);
    }
    job->result = packed;
    job->selection = selection;
    job->bytes = used;
    return 1;

invalid:
    free(packed);
    free(selection);
    return 0;
}

static void cw_portal_unpack(CwPortalJob *job, CwPortalVariant *params) {
    CwPortalGio *api = &cw_portal_gio;
    if (strcmp(api->g_variant_get_type_string(params), "(ua{sv})")) {
        cw_portal_fail(job, "Linux file chooser sent a malformed response");
        return;
    }
    uint32_t code;
    CwPortalVariant *dict;
    api->g_variant_get(params, "(u@a{sv})", &code, &dict);
    if (code == 1) job->status = 0;
    else if (code != 0) cw_portal_fail(job, "Linux file chooser did not complete successfully");
    else {
        CwPortalVariant *uris = api->g_variant_lookup_value(dict, "uris", CW_PORTAL_TYPE("as"));
        size_t count = uris ? api->g_variant_n_children(uris) : 0;
        if (job->kind == 4) {
            if (cw_portal_unpack_selection(job, uris, count)) job->status = 1;
            else cw_portal_fail(job, "Linux file chooser must return 1 to 256 bounded local UTF-8 paths (1 MiB total)");
        } else if (count == 1) {
            CwPortalVariant *item = api->g_variant_get_child_value(uris, 0);
            size_t length = 0;
            const char *uri = api->g_variant_get_string(item, &length);
            char *path = length && length <= CW_URI_MAX_BYTES ? malloc(length + 1) : NULL;
            size_t written = 0;
            if (path && cw_file_path(uri, length, path, &written)) {
                path[written] = 0;
                job->result = path;
                job->bytes = written;
                job->status = 1;
            } else {
                free(path);
                cw_portal_fail(job, "Linux file chooser must return a bounded local UTF-8 file path");
            }
            api->g_variant_unref(item);
        } else cw_portal_fail(job, "Linux file chooser must return exactly one path");
        if (uris) api->g_variant_unref(uris);
    }
    api->g_variant_unref(dict);
}

static void cw_portal_response(CwPortalBus *bus, const char *sender, const char *path, const char *interface,
                               const char *signal, CwPortalVariant *params, void *data) {
    (void)bus; (void)sender; (void)interface; (void)signal;
    CwPortalResponse *response = data;
    if (response->received || cw_portal_retired(response->job) || strcmp(path, response->path)) return;
    response->received = 1;
    cw_portal_unpack(response->job, params);
}

static void cw_portal_unsubscribed(void *data) { ((CwPortalResponse *)data)->released = 1; }

typedef struct CwPortalConnected { CwPortalBus *bus; int done; } CwPortalConnected;

static void cw_portal_connected(CwPortalObject *source, CwPortalAsync *result, void *data) {
    (void)source;
    CwPortalConnected *connected = data;
    connected->bus = cw_portal_gio.g_dbus_connection_new_for_address_finish(result, NULL);
    connected->done = 1;
}

static void cw_portal_pump(CwPortalContext *context) {
    for (unsigned i = 0; i < 32; ++i) if (!cw_portal_gio.g_main_context_iteration(context, 0)) break;
}

static int cw_portal_folder_supported(CwPortalBus *bus) {
    CwPortalGio *api = &cw_portal_gio;
    CwPortalVariant *reply = api->g_dbus_connection_call_sync(bus, CW_PORTAL_SERVICE, CW_PORTAL_OBJECT,
        "org.freedesktop.DBus.Properties", "Get", api->g_variant_new("(ss)", CW_PORTAL_CHOOSER, "version"),
        CW_PORTAL_TYPE("(v)"), 0, CW_PORTAL_CALL_TIMEOUT, NULL, NULL);
    if (!reply) return 0;
    CwPortalVariant *version;
    api->g_variant_get(reply, "(v)", &version);
    int supported = !strcmp(api->g_variant_get_type_string(version), "u") && api->g_variant_get_uint32(version) >= 3;
    api->g_variant_unref(version);
    api->g_variant_unref(reply);
    return supported;
}

static void cw_portal_cancel_request(CwPortalBus *bus, const char *path) {
    CwPortalGio *api = &cw_portal_gio;
    if (api->g_dbus_connection_is_closed(bus) ||
        strncmp(path, CW_PORTAL_REQUEST_PREFIX, sizeof(CW_PORTAL_REQUEST_PREFIX) - 1)) return;
    CwPortalVariant *reply = api->g_dbus_connection_call_sync(bus, CW_PORTAL_SERVICE, path, CW_PORTAL_REQUEST,
        "Close", NULL, CW_PORTAL_TYPE("()"), 0, 1000, NULL, NULL);
    if (reply) api->g_variant_unref(reply);
}

static void *cw_portal_worker(void *data) {
    CwPortalJob *job = data;
    CwPortalGio *api = &cw_portal_gio;
    if (cw_portal_retired(job)) goto finished;
    if (!job->address) { cw_portal_fail(job, "Linux file chooser has no desktop session D-Bus address"); goto finished; }
    CwPortalContext *context = api->g_main_context_new();
    api->g_main_context_push_thread_default(context);
    CwPortalConnected connected = {0};
    api->g_dbus_connection_new_for_address(job->address, CW_PORTAL_CONNECTION_FLAGS, NULL,
        job->connect_cancel, cw_portal_connected, &connected);
    int64_t deadline = api->g_get_monotonic_time() + CW_PORTAL_CONNECT_USEC;
    while (!connected.done) {
        if (cw_portal_retired(job) || api->g_get_monotonic_time() >= deadline) api->g_cancellable_cancel(job->connect_cancel);
        cw_portal_pump(context);
        if (!connected.done) api->g_usleep(10000);
    }
    CwPortalBus *bus = connected.bus;
    if (!bus) { cw_portal_fail(job, "Cannot connect to the Linux desktop session bus"); goto end_context; }
    if (cw_portal_retired(job)) goto close_bus;
    if (job->kind == 3 && !cw_portal_folder_supported(bus)) {
        cw_portal_fail(job, "Linux folder selection requires FileChooser portal version 3 or newer");
        goto close_bus;
    }
    if (cw_portal_retired(job)) goto close_bus;
    char token[64], path[256];
    snprintf(token, sizeof(token), "carrot_%016" PRIx64 "_%08" PRIx32, job->nonce, api->g_random_int());
    if (!cw_portal_path(path, sizeof(path), api->g_dbus_connection_get_unique_name(bus), token)) {
        cw_portal_fail(job, "Linux file chooser could not form a request path");
        goto close_bus;
    }
    CwPortalVariant *options = cw_portal_options(job, token);
    if (!options) { cw_portal_fail(job, "Cannot encode Linux file chooser options"); goto close_bus; }
    CwPortalResponse response = {.job = job, .path = path};
    // Subscribe before calling FileChooser: a portal may send Response before
    // its initial method reply is received. The sender and exact object path
    // are both filtered; modern Request handle_token paths are deterministic.
    unsigned subscription = api->g_dbus_connection_signal_subscribe(bus, CW_PORTAL_SERVICE, CW_PORTAL_REQUEST,
        "Response", path, NULL, 0, cw_portal_response, &response, cw_portal_unsubscribed);
    if (!subscription) {
        api->g_variant_unref(options);
        cw_portal_fail(job, "Cannot subscribe to Linux file chooser response");
        goto close_bus;
    }
    if (cw_portal_retired(job)) {
        api->g_variant_unref(options);
        goto unsubscribe;
    }
    const char *title = job->kind == 4 ? "Open Files" : job->kind == 2 ? "Save File" :
                        job->kind == 3 ? "Choose Folder" : "Open File";
    CwPortalVariant *reply = api->g_dbus_connection_call_sync(bus, CW_PORTAL_SERVICE, CW_PORTAL_OBJECT,
        CW_PORTAL_CHOOSER, job->kind == 2 ? "SaveFile" : "OpenFile",
        api->g_variant_new("(ss@a{sv})", job->parent, title, options), CW_PORTAL_TYPE("(o)"), 0,
        CW_PORTAL_CALL_TIMEOUT, NULL, NULL);
    if (!reply) {
        cw_portal_fail(job, "Linux desktop file chooser service is unavailable or did not accept the request");
        if (!response.received) cw_portal_cancel_request(bus, path);
    } else {
        const char *actual;
        api->g_variant_get(reply, "(&o)", &actual);
        if (strcmp(path, actual)) {
            cw_portal_fail(job, "Linux file chooser returned an unexpected request handle");
            cw_portal_cancel_request(bus, actual);
        } else {
            deadline = api->g_get_monotonic_time() + CW_PORTAL_REPLY_USEC;
            while (!response.received && !cw_portal_retired(job) && !api->g_dbus_connection_is_closed(bus) &&
                   api->g_get_monotonic_time() < deadline) {
                cw_portal_pump(context);
                if (!response.received && !cw_portal_retired(job)) api->g_usleep(10000);
            }
            if (!response.received) {
                if (!cw_portal_retired(job)) cw_portal_fail(job, "Linux file chooser closed or timed out without a response");
                cw_portal_cancel_request(bus, path);
            }
        }
        api->g_variant_unref(reply);
    }
unsubscribe:
    api->g_dbus_connection_signal_unsubscribe(bus, subscription);
    // Same-context unsubscription stops callbacks; drain the destroy notify
    // before retiring its stack data and the private GMainContext.
    while (!response.released) api->g_main_context_iteration(context, 1);
close_bus:
    api->g_dbus_connection_close_sync(bus, NULL, NULL);
    api->g_object_unref(bus);
end_context:
    api->g_main_context_pop_thread_default(context);
    api->g_main_context_unref(context);
finished:
    atomic_fetch_sub(&cw_portal_threads, 1);
    atomic_store_explicit(&job->finished, 1, memory_order_release);
    cw_portal_release(job);
    return NULL;
}

static int cw_portal_dialog(CwPortal *portal, uint64_t window, const char *parent, uint32_t request, int kind,
                            const char *filters, size_t filters_bytes, const char *location) {
    size_t location_bytes = cw_portal_length(location, CW_PORTAL_LOCATION_BYTES);
    if (!portal || !window || kind < 1 || kind > 4 || !cw_portal_parent(parent) || !location ||
        location_bytes > CW_PORTAL_LOCATION_BYTES || !cw_file_utf8(location, location_bytes) ||
        (kind == 3 && filters_bytes) || !cw_portal_filters(filters, filters_bytes, NULL))
        return cw_fail("Invalid Linux file chooser request or filter hints");
    size_t pending = 0;
    for (CwPortalJob *job = portal->jobs; job; job = job->next) {
        if (job->window == window && job->request == request) return cw_fail("Duplicate Linux file chooser request");
        if (++pending >= CW_PORTAL_PENDING) return cw_fail("Too many pending Linux file chooser requests");
    }
    if (!cw_portal_load()) return 0;
    CwPortalJob *job = calloc(1, sizeof(*job));
    if (!job) return cw_fail("Cannot allocate Linux file chooser request");
    atomic_init(&job->refs, 1);
    atomic_init(&job->retired, 0);
    atomic_init(&job->finished, 0);
    job->window = window;
    job->request = request;
    job->kind = kind;
    job->nonce = cw_portal_ticket();
    snprintf(job->parent, sizeof(job->parent), "%s", parent);
    job->filters_bytes = filters_bytes;
    if (filters_bytes) job->filters = cw_portal_copy(filters, filters_bytes);
    // FileChooser current_folder is a NUL-terminated byte array of an
    // absolute path. Relative hints are not anchored to the process cwd.
    if (location[0] == '/') job->location = cw_portal_copy(location, location_bytes);
    const char *address = getenv("DBUS_SESSION_BUS_ADDRESS");
    size_t address_bytes = cw_portal_length(address, 4096);
    if (address_bytes && address_bytes <= 4096) job->address = cw_portal_copy(address, address_bytes);
    if (!job->nonce || (filters_bytes && !job->filters) || (location[0] == '/' && !job->location) ||
        address_bytes > 4096 || (address_bytes && !job->address)) {
        cw_portal_release(job);
        return cw_fail("Cannot copy bounded Linux file chooser configuration");
    }
    if (atomic_fetch_add(&cw_portal_threads, 1) >= CW_PORTAL_THREADS) {
        atomic_fetch_sub(&cw_portal_threads, 1);
        cw_portal_release(job);
        return cw_fail("Too many active Linux file chooser jobs");
    }
    job->connect_cancel = cw_portal_gio.g_cancellable_new();
    atomic_fetch_add(&job->refs, 1);
    CwPortalThread *worker = cw_portal_gio.g_thread_try_new("carrot-file-picker", cw_portal_worker, job, NULL);
    if (!worker) {
        atomic_fetch_sub(&cw_portal_threads, 1);
        cw_portal_release(job); // thread didn't start
        cw_portal_release(job);
        return cw_fail("Cannot start Linux file chooser worker");
    }
    cw_portal_gio.g_thread_unref(worker); // the independently owned job reports completion
    job->next = portal->jobs;
    portal->jobs = job;
    return 1;
}

static void cw_portal_retire(CwPortal *portal, uint64_t window) {
    CwPortalJob **next = &portal->jobs;
    while (*next) {
        CwPortalJob *job = *next;
        if (!window || window == job->window) {
            *next = job->next;
            atomic_store_explicit(&job->retired, 1, memory_order_release);
            if (job->connect_cancel) cw_portal_gio.g_cancellable_cancel(job->connect_cancel);
            cw_portal_release(job);
        } else next = &job->next;
    }
}

static void cw_portal_close(CwPortal *portal) { cw_portal_retire(portal, 0); }

static int cw_portal_poll(CwPortal *portal, CwEvent *out) {
    for (CwPortalJob **next = &portal->jobs; *next; next = &(*next)->next) {
        CwPortalJob *job = *next;
        if (!atomic_load_explicit(&job->finished, memory_order_acquire)) continue;
        const char *text = job->status == 1 ? job->result : job->error;
        size_t bytes = job->status == 1 ? job->bytes : strlen(job->error);
        const CwUriBatch *selection = job->status == 1 ? job->selection : NULL;
        if (selection) {
            text += selection->start[job->path_index];
            bytes = selection->length[job->path_index];
        }
        size_t remaining = bytes - job->sent;
        size_t length = remaining;
        if (length >= sizeof(out->text)) {
            length = sizeof(out->text) - 1;
            while (((unsigned char)text[job->sent + length] & 0xc0) == 0x80) --length;
        }
        int more = length < remaining;
        int more_paths = !more && selection && job->path_index + 1 < selection->count;
        *out = (CwEvent){.window = job->window, .kind = CW_DIALOG, .a = job->status, .b = more,
            .modifiers = (uint32_t)more_paths, .code = job->request, .length = length};
        if (length) memcpy(out->text, text + job->sent, length);
        if (more) job->sent += length;
        else if (more_paths) { ++job->path_index; job->sent = 0; }
        else { *next = job->next; cw_portal_release(job); }
        return 1;
    }
    return 0;
}

#endif
