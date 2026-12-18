// Private Wayland client transport; dynamically loads the system client library.
// Only version 1 of xdg-shell is bound. All requests use its stable wire ABI.
#ifndef CARROT_WINDOW_HOST_WAYLAND_H
#define CARROT_WINDOW_HOST_WAYLAND_H

#include "window_host.h"
#include "native_file_uri.h"
#include "host_linux_gamepad.h"
#include "host_linux_desktop.h"
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

struct CwwProxy;
typedef struct CwwMessage CwwMessage;
typedef struct CwwInterface {
    const char *name;
    int version, method_count;
    const CwwMessage *methods;
    int event_count;
    const CwwMessage *events;
} CwwInterface;
struct CwwMessage {
    const char *name, *signature;
    const CwwInterface **types;
};

typedef struct CwwApi {
    void *lib;
    struct CwwProxy *(*connect)(const char *);
    void (*disconnect)(struct CwwProxy *);
    int (*fd)(struct CwwProxy *);
    int (*roundtrip)(struct CwwProxy *);
    int (*dispatch_pending)(struct CwwProxy *);
    int (*prepare_read)(struct CwwProxy *);
    void (*cancel_read)(struct CwwProxy *);
    int (*read_events)(struct CwwProxy *);
    int (*flush)(struct CwwProxy *);
    int (*listen)(struct CwwProxy *, void (**)(void), void *);
    uint32_t (*version)(struct CwwProxy *);
    void (*destroy)(struct CwwProxy *);
    struct CwwProxy *(*marshal)(struct CwwProxy *, uint32_t,
                                const CwwInterface *, uint32_t, uint32_t, ...);
    const CwwInterface *registry, *compositor, *surface, *shm, *pool, *buffer;
    const CwwInterface *seat, *pointer, *keyboard, *touch, *output, *region, *data_manager, *data_device, *data_source;
} CwwApi;

typedef struct CwwXkb {
    void *lib;
    void *(*context)(unsigned);
    void (*context_unref)(void *);
    void *(*keymap)(void *, const char *, size_t, unsigned, unsigned);
    void (*keymap_unref)(void *);
    void *(*state)(void *);
    void (*state_unref)(void *);
    unsigned (*mask)(void *, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
    uint32_t (*sym)(void *, uint32_t);
    int (*utf8)(void *, uint32_t, char *, size_t);
    int (*active)(void *, const char *, unsigned);
    void *(*state_keymap)(void *);
    int (*key_repeats)(void *, uint32_t);
    void *(*compose_table)(void *, const char *, unsigned);
    void (*compose_table_unref)(void *);
    void *(*compose_state)(void *, unsigned);
    void (*compose_unref)(void *);
    int (*compose_feed)(void *, uint32_t);
    int (*compose_status)(void *);
    int (*compose_utf8)(void *, char *, size_t);
    void (*compose_reset)(void *);
} CwwXkb;
#define CWW_INPUT_CAP 256u
#define CWW_OUTPUT_CAP 32u
#define CWW_OFFER_CAP 32u
#define CWW_CLIP_SEND_CAP 4u
#define CWW_TOUCH_CAP 32u

enum { CWW_GRAB_NONE = 0, CWW_GRAB_CONFINED = 1, CWW_GRAB_LOCKED = 2 };

typedef struct CwwCursor CwwCursor;
typedef struct CwwCursorImage CwwCursorImage;
typedef struct CwwLoop CwwLoop;
typedef struct CwwWindow CwwWindow;
typedef struct CwwOutput {
    CwwLoop *loop;
    struct CwwProxy *proxy;
    uint32_t name;
    unsigned scale, next_scale;
} CwwOutput;
typedef struct CwwOffer {
    struct CwwProxy *proxy;
    unsigned actions, action;
    int file, utf8, utf8_string, plain, png;
} CwwOffer;
typedef struct CwwClipSend {
    int fd;
    char *bytes;
    size_t size, sent;
} CwwClipSend;
typedef struct CwwTouch {
    uint64_t window;
    uint32_t id;
    int32_t raw;
    int used;
    double x, y;
} CwwTouch;
typedef struct CwwBuffer {
    struct CwwProxy *proxy;
    void *pixels;
    size_t size;
    int width, height, busy;
} CwwBuffer;

struct CwwLoop {
    CwwApi api;
    struct CwwProxy *display, *registry, *compositor, *shm, *shell;
    CwwInterface shell_type, xdg_surface_type, toplevel_type;
    CwwMessage shell_methods[4], surface_methods[5], toplevel_methods[14];
    const CwwInterface *surface_constructor[2], *toplevel_constructor[1];
    const CwwInterface *toplevel_parent[1], *fullscreen_output[1], *toplevel_seat[3];
    CwwWindow *windows;
    struct CwwProxy *viewporter, *fraction_manager;
    CwwInterface viewporter_type, fraction_manager_type;
    CwwMessage viewporter_methods[2], fraction_manager_methods[2];
    const CwwInterface *viewport_constructor[2], *fraction_constructor[2];
    CwwOutput outputs[CWW_OUTPUT_CAP];
    struct CwwProxy *seat, *pointer, *keyboard, *touch;
    uint32_t touch_next;
    CwwTouch touches[CWW_TOUCH_CAP];
    uint32_t seat_name;
    uint64_t pointer_token, keyboard_token, repeat_at, repeat_token;
    uint32_t repeat_scan;
    int32_t repeat_rate, repeat_delay;
    double pointer_x, pointer_y;
    CwwXkb xkb;
    void *xkb_state, *compose_state;
    CwEvent input[CWW_INPUT_CAP];
    size_t input_head, input_count;
    int input_overflow;
    struct CwwProxy *ime_manager, *ime;
    CwwInterface ime_manager_type, ime_type;
    CwwMessage ime_manager_methods[2], ime_methods[8], ime_events[6];
    const CwwInterface *ime_surface[1], *ime_constructor[2];
    uint64_t ime_token;
    int ime_enabled, ime_composing, ime_edit_overflow;
    char ime_preedit_text[65536], ime_commit[65536];
    size_t ime_preedit_length, ime_commit_length;
    int ime_cursor_begin, ime_cursor_end;
    struct CwwProxy *data_manager, *data_device;
    CwwOffer offers[CWW_OFFER_CAP], *drag_offer, *transfer_offer, *selection_offer;
    uint64_t drag_token, drop_token;
    int drop_fd, drop_started;
    char *drop_bytes;
    size_t drop_size, drop_path, drop_offset;
    CwUriBatch drop_batch;
    CwGamepads gamepads;
    CwPortal portal;
    CwDesktop desktop;
    struct CwwProxy *exporter;
    CwwInterface export_type;
    CwwMessage export_methods[2];
    const CwwInterface *export_constructor[2];
    struct CwwProxy *clipboard_source;
    uint64_t clipboard_serial_token;
    uint32_t clipboard_serial;
    char *clipboard_bytes;
    size_t clipboard_size;
    int clipboard_image; // the bytes are a PNG instead of text
    CwwClipSend clipboard_sends[CWW_CLIP_SEND_CAP];
    struct CwwProxy *cursor_manager, *cursor_device, *cursor_surface;
    CwwInterface cursor_manager_type;
    CwwMessage cursor_manager_methods[3];
    const CwwInterface *cursor_constructor[2];
    uint32_t pointer_enter_serial;
    struct CwwProxy *dialog_manager, *constraints, *relative_manager;
    uint32_t constraints_name, relative_manager_name;
    CwwInterface dialog_manager_type, constraints_type, relative_manager_type;
    CwwMessage dialog_manager_methods[2], constraints_methods[3], relative_manager_methods[2];
    const CwwInterface *dialog_constructor[2], *confined_constructor[5], *locked_constructor[5];
    const CwwInterface *relative_constructor[2];
    void *cursor_lib, *cursor_theme;
    void *(*load_cursor_theme)(const char *, int, struct CwwProxy *);
    void (*destroy_cursor_theme)(void *);
    CwwCursor *(*get_cursor)(void *, const char *);
    struct CwwProxy *(*cursor_image_get_buffer)(CwwCursorImage *);
};

struct CwwWindow {
    int fullscreen_request; // 0 untouched, 1 set, 2 explicitly unset
    CwwLoop *loop;
    CwwWindow *next;
    struct CwwProxy *surface, *xdg_surface, *toplevel;
    struct CwwProxy *viewport, *fraction;
    uint32_t outputs;
    unsigned scale_120, preferred_scale_120;
    CwwBuffer buffers[3];
    uint64_t token;
    int width, height, min_width, min_height, max_width, max_height;
    int pending_width, pending_height;
    int visible, configured, maximized, focused, pending_maximized, pending_focus;
    int close_requested, resize, focus, redraw, scale_changed;
    int edit_active, cursor_icon, cursor_visible, cursor_grab;
    int pointer_locked; // compositor-confirmed; a locally queued request is not active
    struct CwwProxy *dialog, *confinement, *locked_pointer, *relative_pointer, *exported;
    uint64_t modal_parent;
    char portal_parent[256];
    double edit_x, edit_y, edit_width, edit_height;
    CwHitMap hits;
    CwDrag drag;
    int dark, resizable, pressed; // pressed: pressed_time holds a press on a move region
    uint32_t pressed_time;
    double pressed_x, pressed_y;
};

static const CwwMessage cww_shell_events[] = {{"ping", "u", NULL}};
static const CwwMessage cww_surface_events[] = {{"configure", "u", NULL}};
static const CwwMessage cww_toplevel_events[] = {
    {"configure", "iia", NULL}, {"close", "", NULL}
};

static int cww_load(CwwApi *api) {
    api->lib = dlopen("libwayland-client.so.0", RTLD_LOCAL | RTLD_NOW);
    if (!api->lib) return 0;
#define CWW_FN(member, symbol) do { \
    void *p = dlsym(api->lib, symbol); \
    if (!p) return 0; \
    _Static_assert(sizeof(api->member) == sizeof(p), "Wayland function pointer ABI"); \
    memcpy(&api->member, &p, sizeof(p)); \
} while (0)
    CWW_FN(connect, "wl_display_connect");
    CWW_FN(disconnect, "wl_display_disconnect");
    CWW_FN(fd, "wl_display_get_fd");
    CWW_FN(roundtrip, "wl_display_roundtrip");
    CWW_FN(dispatch_pending, "wl_display_dispatch_pending");
    CWW_FN(prepare_read, "wl_display_prepare_read");
    CWW_FN(cancel_read, "wl_display_cancel_read");
    CWW_FN(read_events, "wl_display_read_events");
    CWW_FN(flush, "wl_display_flush");
    CWW_FN(listen, "wl_proxy_add_listener");
    CWW_FN(version, "wl_proxy_get_version");
    CWW_FN(destroy, "wl_proxy_destroy");
    CWW_FN(marshal, "wl_proxy_marshal_flags");
#undef CWW_FN
#define CWW_IF(member, symbol) do { api->member = dlsym(api->lib, symbol); if (!api->member) return 0; } while (0)
    CWW_IF(registry, "wl_registry_interface");
    CWW_IF(compositor, "wl_compositor_interface");
    CWW_IF(surface, "wl_surface_interface");
    CWW_IF(shm, "wl_shm_interface");
    CWW_IF(pool, "wl_shm_pool_interface");
    CWW_IF(buffer, "wl_buffer_interface");
    CWW_IF(seat, "wl_seat_interface");
    CWW_IF(pointer, "wl_pointer_interface");
    CWW_IF(keyboard, "wl_keyboard_interface");
    CWW_IF(touch, "wl_touch_interface");
    CWW_IF(output, "wl_output_interface");
    CWW_IF(region, "wl_region_interface");
    CWW_IF(data_manager, "wl_data_device_manager_interface");
    CWW_IF(data_device, "wl_data_device_interface");
    CWW_IF(data_source, "wl_data_source_interface");
#undef CWW_IF
    return 1;
}

// wl_proxy marshals the signature at the request's opcode. The unused requests
// are retained as named slots so later additions cannot shift a wire opcode.
static void cww_protocol(CwwLoop *loop) {
    loop->surface_constructor[0] = &loop->xdg_surface_type;
    loop->surface_constructor[1] = loop->api.surface;
    loop->toplevel_constructor[0] = &loop->toplevel_type;
    loop->shell_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->shell_methods[1] = (CwwMessage){"create_positioner", "n", NULL};
    loop->shell_methods[2] = (CwwMessage){"get_xdg_surface", "no", loop->surface_constructor};
    loop->shell_methods[3] = (CwwMessage){"pong", "u", NULL};
    loop->surface_methods[0] = (CwwMessage){"destroy", "", NULL};
    loop->surface_methods[1] = (CwwMessage){"get_toplevel", "n", loop->toplevel_constructor};
    loop->surface_methods[2] = (CwwMessage){"get_popup", "n?oo", NULL};
    loop->surface_methods[3] = (CwwMessage){"set_window_geometry", "iiii", NULL};
    loop->surface_methods[4] = (CwwMessage){"ack_configure", "u", NULL};
    const CwwMessage toplevel[] = {
        {"destroy", "", NULL}, {"set_parent", "?o", NULL},
        {"set_title", "s", NULL}, {"set_app_id", "s", NULL},
        {"show_window_menu", "ouii", NULL}, {"move", "ou", NULL},
        {"resize", "ouu", NULL}, {"set_max_size", "ii", NULL},
        {"set_min_size", "ii", NULL}, {"set_maximized", "", NULL},
        {"unset_maximized", "", NULL}, {"set_fullscreen", "?o", NULL},
        {"unset_fullscreen", "", NULL}, {"set_minimized", "", NULL}
    };
    memcpy(loop->toplevel_methods, toplevel, sizeof(toplevel));
    loop->toplevel_parent[0] = &loop->toplevel_type;
    loop->fullscreen_output[0] = loop->api.output;
    loop->toplevel_methods[1].types = loop->toplevel_parent;
    loop->toplevel_methods[11].types = loop->fullscreen_output;
    loop->toplevel_seat[0] = loop->api.seat;
    loop->toplevel_methods[5].types = loop->toplevel_methods[6].types = loop->toplevel_seat;
    loop->shell_type = (CwwInterface){"xdg_wm_base", 1, 4, loop->shell_methods, 1, cww_shell_events};
    loop->xdg_surface_type = (CwwInterface){"xdg_surface", 1, 5, loop->surface_methods, 1, cww_surface_events};
    loop->toplevel_type = (CwwInterface){"xdg_toplevel", 1, 14, loop->toplevel_methods, 2, cww_toplevel_events};
}

#define CWW_REQUEST(loop, proxy, opcode, ...) \
    (loop)->api.marshal(proxy, opcode, NULL, (loop)->api.version(proxy), 0, __VA_ARGS__)
#define CWW_REQUEST0(loop, proxy, opcode) \
    (loop)->api.marshal(proxy, opcode, NULL, (loop)->api.version(proxy), 0)

static void cww_dispose(CwwLoop *loop, struct CwwProxy *proxy, uint32_t opcode) {
    if (proxy) loop->api.marshal(proxy, opcode, NULL, loop->api.version(proxy), 1);
}

static void cww_ime_sync(CwwWindow *, int);
static void cww_clear_ime(CwwLoop *);
static void cww_clear_data_device(CwwLoop *);
static void cww_clip_close(CwwLoop *);
static int cww_pump(CwwLoop *);
static int cww_show_cursor(CwwWindow *);
static void cww_clear_pointer_cursor(CwwLoop *);
static void cww_release_confinement(CwwWindow *);
static void cww_release_lock(CwwWindow *);
static int cww_frame_press(CwwLoop *, uint32_t, uint32_t);
static int cww_dark_mode(void *);
#include "host_wayland_scale.h"
#include "host_wayland_input.h"
#include "host_wayland_ime.h"
#include "host_wayland_drop.h"
#include "host_wayland_clipboard.h"
#include "host_wayland_control.h"
#include "host_wayland_portal.h"
#include "host_wayland_frame.h"

static void cww_ping(void *data, struct CwwProxy *shell, uint32_t serial) {
    CwwLoop *loop = data;
    CWW_REQUEST(loop, shell, 3, serial);
}
static const struct { void (*ping)(void *, struct CwwProxy *, uint32_t); } cww_shell_listener = {cww_ping};

static void cww_shm_format(void *data, struct CwwProxy *shm, uint32_t format) {
    (void)data; (void)shm; (void)format;
}
static const struct { void (*format)(void *, struct CwwProxy *, uint32_t); } cww_shm_listener = {cww_shm_format};

static void cww_global(void *data, struct CwwProxy *registry, uint32_t name,
                       const char *interface, uint32_t version) {
    CwwLoop *loop = data;
    const CwwInterface *type = NULL;
    struct CwwProxy **slot = NULL;
    if (strcmp(interface, "wl_compositor") == 0) {
        type = loop->api.compositor;
        slot = &loop->compositor;
    } else if (strcmp(interface, "wl_shm") == 0) {
        type = loop->api.shm;
        slot = &loop->shm;
    } else if (strcmp(interface, "xdg_wm_base") == 0) {
        type = &loop->shell_type;
        slot = &loop->shell;
    }
    if (!slot && strcmp(interface, "wl_output") == 0) {
        if (version >= 1) cww_add_output(loop, registry, name, version);
        return;
    }
    if (!slot && strcmp(interface, "wp_viewporter") == 0) {
        type = &loop->viewporter_type;
        slot = &loop->viewporter;
    } else if (!slot && strcmp(interface, "wp_fractional_scale_manager_v1") == 0) {
        type = &loop->fraction_manager_type;
        slot = &loop->fraction_manager;
    }
    if (!slot && strcmp(interface, "zwp_text_input_manager_v3") == 0) {
        type = &loop->ime_manager_type;
        slot = &loop->ime_manager;
    }
    if (!slot && strcmp(interface, "wp_cursor_shape_manager_v1") == 0) {
        type = &loop->cursor_manager_type;
        slot = &loop->cursor_manager;
    }
    if (!slot && strcmp(interface, "xdg_wm_dialog_v1") == 0) {
        type = &loop->dialog_manager_type;
        slot = &loop->dialog_manager;
    } else if (!slot && strcmp(interface, "zwp_pointer_constraints_v1") == 0) {
        type = &loop->constraints_type;
        slot = &loop->constraints;
    } else if (!slot && strcmp(interface, "zwp_relative_pointer_manager_v1") == 0) {
        type = &loop->relative_manager_type;
        slot = &loop->relative_manager;
    }
    if (!slot && strcmp(interface, "zxdg_exporter_v2") == 0) {
        type = &loop->export_type;
        slot = &loop->exporter;
    }
    if (!slot && strcmp(interface, "wl_data_device_manager") == 0) {
        type = loop->api.data_manager;
        slot = &loop->data_manager;
    }
    if (!slot && strcmp(interface, "wl_seat") == 0 && !loop->seat && version >= 1) {
        uint32_t bind_version = version > 5 ? 5 : version;
        const CwwInterface *seat = loop->api.seat;
        loop->seat = loop->api.marshal(registry, 0, seat, bind_version, 0,
                                         name, seat->name, bind_version, NULL);
        if (loop->seat) {
            loop->seat_name = name;
            if (loop->api.listen(loop->seat, (void (**)(void))&cww_seat_listener, loop) < 0)
                cww_clear_seat(loop);
            else { cww_bind_ime(loop); cww_bind_data_device(loop); }
        }
        return;
    }
    if (!slot || *slot || version < 1) return;
    uint32_t bound_version = slot == &loop->compositor ? (version > 4 ? 4 : version) :
                             slot == &loop->data_manager ? (version > 3 ? 3 : version) : 1;
    *slot = loop->api.marshal(registry, 0, type, bound_version, 0,
                              name, type->name, bound_version, NULL);
    if (!*slot) return;
    if (slot == &loop->constraints) loop->constraints_name = name;
    if (slot == &loop->relative_manager) loop->relative_manager_name = name;
    if (slot == &loop->ime_manager) cww_bind_ime(loop);
    if (slot == &loop->data_manager) cww_bind_data_device(loop);
    if (slot == &loop->shell &&
        loop->api.listen(*slot, (void (**)(void))&cww_shell_listener, loop) < 0) {
        cww_dispose(loop, *slot, 0);
        *slot = NULL;
    } else if (slot == &loop->shm &&
               loop->api.listen(*slot, (void (**)(void))&cww_shm_listener, loop) < 0) {
        loop->api.destroy(*slot);
        *slot = NULL;
    }
}
static void cww_global_remove(void *data, struct CwwProxy *registry, uint32_t name) {
    (void)registry;
    CwwLoop *loop = data;
    if (loop->seat && loop->seat_name == name) cww_clear_seat(loop);
    if (loop->constraints && loop->constraints_name == name) {
        for (CwwWindow *w = loop->windows; w; w = w->next) {
            cww_release_lock(w);
            cww_release_confinement(w);
            if (w->cursor_grab == CWW_GRAB_CONFINED) w->cursor_grab = CWW_GRAB_NONE;
        }
        cww_dispose(loop, loop->constraints, 0);
        loop->constraints = NULL;
        loop->constraints_name = 0;
    }
    if (loop->relative_manager && loop->relative_manager_name == name) {
        for (CwwWindow *w = loop->windows; w; w = w->next) cww_release_lock(w);
        cww_dispose(loop, loop->relative_manager, 0);
        loop->relative_manager = NULL;
        loop->relative_manager_name = 0;
    }
    for (size_t i = 0; i < CWW_OUTPUT_CAP; i++)
        if (loop->outputs[i].proxy && loop->outputs[i].name == name) cww_remove_output(loop, i);
}
static const struct {
    void (*global)(void *, struct CwwProxy *, uint32_t, const char *, uint32_t);
    void (*remove)(void *, struct CwwProxy *, uint32_t);
} cww_registry_listener = {cww_global, cww_global_remove};

static void cww_clear_buffer(CwwLoop *loop, CwwBuffer *buffer) {
    cww_dispose(loop, buffer->proxy, 0);
    if (buffer->pixels) munmap(buffer->pixels, buffer->size);
    memset(buffer, 0, sizeof(*buffer));
}
static void cww_clear_window(CwwLoop *loop, CwwWindow *w) {
    cw_portal_retire(&loop->portal, w->token);
    cw_desktop_retire(&loop->desktop, w->token);
    cww_cancel_touches(loop, w->token, 0);
    if (loop->clipboard_serial_token == w->token) loop->clipboard_serial_token = 0;
    if (loop->drop_token == w->token) cww_reset_drop(loop);
    if (loop->drag_token == w->token) cww_drag_leave(loop, NULL);
    if (loop->ime_token == w->token) {
        w->edit_active = 0;
        cww_ime_sync(w, 0);
        loop->ime_token = 0;
    }
    for (size_t i = 0; i < 3; i++) cww_clear_buffer(loop, &w->buffers[i]);
    cww_release_lock(w);
    cww_release_confinement(w);
    cww_dispose(loop, w->exported, 0);
    cww_dispose(loop, w->dialog, 0);
    cww_dispose(loop, w->fraction, 0);
    cww_dispose(loop, w->viewport, 0);
    cww_dispose(loop, w->toplevel, 0);
    cww_dispose(loop, w->xdg_surface, 0);
    cww_dispose(loop, w->surface, 0);
    free(w);
}
static void cww_close(void *ctx) {
    CwwLoop *loop = ctx;
    cw_pad_close(&loop->gamepads);
    cw_portal_close(&loop->portal);
    cw_desktop_close(&loop->desktop);
    while (loop->windows) {
        CwwWindow *w = loop->windows;
        loop->windows = w->next;
        cww_clear_window(loop, w);
    }
    if (loop->display) {
        cww_clear_seat(loop);
        cww_clear_cursor(loop);
        cww_dispose(loop, loop->exporter, 0);
        cww_dispose(loop, loop->dialog_manager, 0);
        cww_dispose(loop, loop->relative_manager, 0);
        cww_dispose(loop, loop->constraints, 0);
        if (loop->data_manager) loop->api.destroy(loop->data_manager);
        cww_dispose(loop, loop->ime_manager, 0);
        for (size_t i = 0; i < CWW_OUTPUT_CAP; i++) cww_remove_output(loop, i);
        cww_dispose(loop, loop->fraction_manager, 0);
        cww_dispose(loop, loop->viewporter, 0);
        cww_dispose(loop, loop->shell, 0);
        if (loop->shm) loop->api.destroy(loop->shm);
        if (loop->compositor) loop->api.destroy(loop->compositor);
        if (loop->registry) loop->api.destroy(loop->registry);
        loop->api.disconnect(loop->display);
    }
    if (loop->xkb.lib) dlclose(loop->xkb.lib);
    if (loop->api.lib) dlclose(loop->api.lib);
    free(loop);
}
static void *cww_open(void) {
    CwwLoop *loop = calloc(1, sizeof(*loop));
    if (!loop) { cw_fail("could not allocate Wayland loop"); return NULL; }
    loop->drop_fd = -1;
    if (!cww_load(&loop->api)) {
        cw_fail("system Wayland client library is missing required symbols");
        cww_close(loop);
        return NULL;
    }
    cww_protocol(loop);
    cww_scale_protocol(loop);
    cww_ime_protocol(loop);
    cww_cursor_protocol(loop);
    cww_export_protocol(loop);
    loop->display = loop->api.connect(NULL);
    if (!loop->display) {
        cw_fail("could not connect to Wayland compositor");
        cww_close(loop);
        return NULL;
    }
    loop->registry = loop->api.marshal(loop->display, 1, loop->api.registry, 1, 0, NULL);
    if (!loop->registry ||
        loop->api.listen(loop->registry, (void (**)(void))&cww_registry_listener, loop) < 0 ||
        loop->api.roundtrip(loop->display) < 0 ||
        !loop->compositor || !loop->shm || !loop->shell) {
        cw_fail("Wayland compositor lacks required wl_compositor, wl_shm, or xdg_wm_base");
        cww_close(loop);
        return NULL;
    }
    cw_desktop_watch(&loop->desktop);
    return loop;
}

static void cww_toplevel_configure(void *data, struct CwwProxy *toplevel,
                                   int32_t width, int32_t height, const CwwArray *states) {
    (void)toplevel;
    CwwWindow *w = data;
    w->pending_width = width;
    w->pending_height = height;
    w->pending_maximized = 0;
    w->pending_focus = 0;
    if (states->size % sizeof(uint32_t) != 0) return;
    for (size_t offset = 0; offset < states->size; offset += sizeof(uint32_t)) {
        uint32_t state;
        memcpy(&state, (const uint8_t *)states->data + offset, sizeof(state));
        if (state == 1) w->pending_maximized = 1;
        if (state == 4) w->pending_focus = 1;
    }
}
static void cww_toplevel_close(void *data, struct CwwProxy *toplevel) {
    (void)toplevel;
    ((CwwWindow *)data)->close_requested = 1;
}
static const struct {
    void (*configure)(void *, struct CwwProxy *, int32_t, int32_t, const CwwArray *);
    void (*close)(void *, struct CwwProxy *);
} cww_toplevel_listener = {cww_toplevel_configure, cww_toplevel_close};

static void cww_configure(void *data, struct CwwProxy *xdg_surface, uint32_t serial) {
    CwwWindow *w = data;
    CWW_REQUEST(w->loop, xdg_surface, 4, serial);
    int width = w->pending_width > 0 ? w->pending_width : w->width;
    int height = w->pending_height > 0 ? w->pending_height : w->height;
    if (width != w->width || height != w->height || !w->configured) {
        w->width = width;
        w->height = height;
        w->resize = 1;
        cww_scale_geometry(w);
    }
    if (w->focused != w->pending_focus) {
        w->focused = w->pending_focus;
        if (!w->focused) cww_release_lock(w);
        w->focus = 1;
    }
    w->maximized = w->pending_maximized;
    w->configured = w->visible;
    w->redraw = w->visible;
}
static const struct { void (*configure)(void *, struct CwwProxy *, uint32_t); } cww_surface_listener = {cww_configure};

static void cww_limits(CwwWindow *w) {
    CWW_REQUEST(w->loop, w->toplevel, 7, w->max_width, w->max_height);
    CWW_REQUEST(w->loop, w->toplevel, 8, w->min_width, w->min_height);
}

static void *cww_create(void *ctx, const CwConfig *config) {
    CwwLoop *loop = ctx;
    if (config->flags & 32u) { cw_fail("Wayland xdg-shell has no always-on-top request"); return NULL; }
    CwwWindow *w = calloc(1, sizeof(*w));
    if (!w) { cw_fail("could not allocate Wayland window"); return NULL; }
    w->loop = loop;
    w->token = config->token;
    w->scale_120 = 120;
    w->dark = cww_dark_mode(loop);
    w->cursor_visible = 1;
    w->width = config->width;
    w->height = config->height;
    w->visible = (config->flags & 1u) != 0;
    int resize = w->resizable = (config->flags & 2u) != 0;
    w->min_width = resize ? config->min_width : config->width;
    w->min_height = resize ? config->min_height : config->height;
    w->max_width = resize ? config->max_width : config->width;
    w->max_height = resize ? config->max_height : config->height;
    uint32_t surface_version = loop->api.version(loop->compositor);
    w->surface = loop->api.marshal(loop->compositor, 0, loop->api.surface, surface_version, 0, NULL);
    if (w->surface)
        w->xdg_surface = loop->api.marshal(loop->shell, 2, &loop->xdg_surface_type,
                                           1, 0, NULL, w->surface);
    if (w->xdg_surface)
        w->toplevel = loop->api.marshal(w->xdg_surface, 1, &loop->toplevel_type, 1, 0, NULL);
    if (!w->toplevel ||
        loop->api.listen(w->surface, (void (**)(void))&cww_wl_surface_listener, w) < 0 ||
        loop->api.listen(w->xdg_surface, (void (**)(void))&cww_surface_listener, w) < 0 ||
        loop->api.listen(w->toplevel, (void (**)(void))&cww_toplevel_listener, w) < 0) {
        cww_clear_window(loop, w);
        cw_fail("could not create Wayland xdg-shell window");
        return NULL;
    }
    cww_attach_fractional_scale(w);
    cww_export_window(w);
    CWW_REQUEST(loop, w->toplevel, 2, config->title);
    cww_limits(w);
    // Set the initial role state before the first surface commit/configure.
    // Keep maximized metrics driven by the compositor's configure, not this request.
    if (config->flags & 16u) CWW_REQUEST0(loop, w->toplevel, 9);
    if (config->flags & CW_INITIAL_FULLSCREEN) w->fullscreen_request = 1;
    w->next = loop->windows;
    loop->windows = w;
    if (w->visible) {
        cww_apply_fullscreen(loop, w);
        CWW_REQUEST0(loop, w->surface, 6);
        if (loop->api.roundtrip) (void)loop->api.roundtrip(loop->display);
    }
    return w;
}

static void cww_destroy(void *ctx, void *window) {
    CwwLoop *loop = ctx;
    CwwWindow **link = &loop->windows;
    while (*link && *link != window) link = &(*link)->next;
    if (!*link) return;
    CwwWindow *w = *link;
    *link = w->next;
    if (loop->pointer_token == w->token) {
        loop->pointer_token = 0;
        loop->pointer_enter_serial = 0;
    }
    if (loop->keyboard_token == w->token) loop->keyboard_token = 0;
    cww_clear_window(loop, w);
}

static int cww_metrics(void *ctx, void *window, CwMetrics *out) {
    (void)ctx;
    const CwwWindow *w = window;
    // The compositor does not expose a toplevel's global position via xdg-shell.
    *out = (CwMetrics){.width = cww_pixels(w->width, w->scale_120),
                      .height = cww_pixels(w->height, w->scale_120),
                      .scale = (double)w->scale_120 / 120.0,
                       .visible = w->visible, .maximized = w->maximized};
    return 1;
}
static int cww_native(void *ctx, void *window, uint64_t out[4]) {
    const CwwLoop *loop = ctx;
    const CwwWindow *w = window;
    out[0] = (uint64_t)(uintptr_t)loop->display;
    out[1] = (uint64_t)(uintptr_t)w->surface;
    out[2] = out[3] = 0;
    return 1;
}
static int cww_title(void *ctx, void *window, const char *title) {
    CwwLoop *loop = ctx;
    CwwWindow *w = window;
    CWW_REQUEST(loop, w->toplevel, 2, title);
    return 1;
}
static int cww_size(void *ctx, void *window, int width, int height) {
    (void)ctx;
    CwwWindow *w = window;
    if (w->maximized)
        return cw_fail("Wayland compositor controls maximized window size");
    width = cww_logical(width, w->scale_120);
    height = cww_logical(height, w->scale_120);
    if (w->min_width > 0 && width < w->min_width) width = w->min_width;
    if (w->max_width > 0 && width > w->max_width) width = w->max_width;
    if (w->min_height > 0 && height < w->min_height) height = w->min_height;
    if (w->max_height > 0 && height > w->max_height) height = w->max_height;
    if (width != w->width || height != w->height) {
        w->width = width;
        w->height = height;
        if (w->surface) cww_scale_geometry(w);
        w->resize = w->redraw = 1;
    }
    return 1;
}
static int cww_visible(void *ctx, void *window, int visible) {
    CwwLoop *loop = ctx;
    CwwWindow *w = window;
    visible = visible != 0;
    if (visible == w->visible) return 1;
    w->visible = visible;
    w->configured = 0;
    w->redraw = 0;
    if (!visible) {
        cww_cancel_touches(loop, w->token, 1);
        cww_release_lock(w);
        cww_release_confinement(w);
        CWW_REQUEST(loop, w->surface, 1, NULL, 0, 0);
    } else {
        CwwWindow *parent = cww_find_token(loop, w->modal_parent);
        if (parent) cww_release_lock(parent);
        cww_limits(w);
        cww_apply_fullscreen(loop, w);
    }
    CWW_REQUEST0(loop, w->surface, 6);
    if (visible && loop->api.roundtrip) (void)loop->api.roundtrip(loop->display);
    return 1;
}

static void cww_release(void *data, struct CwwProxy *buffer) {
    (void)buffer;
    ((CwwBuffer *)data)->busy = 0;
}
static const struct { void (*release)(void *, struct CwwProxy *); } cww_buffer_listener = {cww_release};

// POSIX declarations can be hidden when the bundler compiles under -std=c11
// after another header has selected glibc's feature set.
extern int mkstemp(char *);
extern int ftruncate(int, off_t);

static int cww_allocate_buffer(CwwLoop *loop, CwwBuffer *buffer,
                               int width, int height, size_t length) {
    cww_clear_buffer(loop, buffer);
    char path[] = "/tmp/carrot-wayland-XXXXXX";
    int fd = mkstemp(path);
    if (fd < 0) return cw_fail("could not create Wayland buffer backing file");
    if (unlink(path) != 0 || fcntl(fd, F_SETFD, FD_CLOEXEC) < 0 ||
        ftruncate(fd, (off_t)length) != 0) {
        close(fd);
        return cw_fail("could not initialize Wayland buffer backing file");
    }
    void *pixels = mmap(NULL, length, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (pixels == MAP_FAILED) {
        close(fd);
        return cw_fail("could not map Wayland shared buffer");
    }
    struct CwwProxy *pool = loop->api.marshal(loop->shm, 0, loop->api.pool, 1, 0,
                                               NULL, fd, (int)length);
    close(fd);
    if (pool) {
        // wl_shm.format.xrgb8888: bytes B, G, R, unused in little endian.
        buffer->proxy = loop->api.marshal(pool, 0, loop->api.buffer, 1, 0,
                                           NULL, 0, width, height, width * 4, 1u);
        cww_dispose(loop, pool, 1);
    }
    if (!buffer->proxy ||
        loop->api.listen(buffer->proxy, (void (**)(void))&cww_buffer_listener, buffer) < 0) {
        cww_dispose(loop, buffer->proxy, 0);
        buffer->proxy = NULL;
        munmap(pixels, length);
        return cw_fail("could not create Wayland shm buffer");
    }
    buffer->pixels = pixels;
    buffer->size = length;
    buffer->width = width;
    buffer->height = height;
    return 1;
}
static void cww_opaque_pixel(uint8_t *out, const uint8_t *rgba) {
    unsigned alpha = rgba[3];
    out[0] = (uint8_t)((rgba[2] * alpha + 127u) / 255u);
    out[1] = (uint8_t)((rgba[1] * alpha + 127u) / 255u);
    out[2] = (uint8_t)((rgba[0] * alpha + 127u) / 255u);
    out[3] = 255u;
}

static int cww_present(void *ctx, void *window, int width, int height,
                       const uint8_t *rgba, size_t length) {
    CwwLoop *loop = ctx;
    CwwWindow *w = window;
    if (!w->configured || !w->visible) return CW_DEFERRED;
    if (width <= 0 || height <= 0 || width > INT_MAX / 4 ||
        (size_t)height > ((size_t)256 * 1024 * 1024) / ((size_t)width * 4) ||
        length != (size_t)width * (size_t)height * 4 || !rgba ||
        width != cww_pixels(w->width, w->scale_120) ||
        height != cww_pixels(w->height, w->scale_120))
        return cw_fail("Wayland software frame does not match the configured extent");
    CwwBuffer *buffer = NULL;
    for (size_t i = 0; i < 3; i++) {
        CwwBuffer *candidate = &w->buffers[i];
        if (candidate->busy) continue;
        if (!buffer) buffer = candidate;
        if (candidate->width == width && candidate->height == height) {
            buffer = candidate;
            break;
        }
    }
    if (!buffer) return CW_DEFERRED;
    if ((buffer->width != width || buffer->height != height) &&
        !cww_allocate_buffer(loop, buffer, width, height, length)) return 0;
    uint8_t *out = buffer->pixels;
    for (size_t i = 0; i < length; i += 4) cww_opaque_pixel(out + i, rgba + i);
    CWW_REQUEST(loop, w->surface, 1, buffer->proxy, 0, 0);
    if (loop->api.version(w->surface) >= 4)
        CWW_REQUEST(loop, w->surface, 9, 0, 0, width, height);
    else
        CWW_REQUEST(loop, w->surface, 2, 0, 0, w->width, w->height);
    CWW_REQUEST0(loop, w->surface, 6);
    buffer->busy = 1;
    return CW_SUBMITTED;
}

static int cww_pump(CwwLoop *loop) {
    int ready = 0;
    for (int attempts = 0; attempts < 4; attempts++) {
        if (loop->api.dispatch_pending(loop->display) < 0) return 0;
        if (loop->api.prepare_read(loop->display) == 0) { ready = 1; break; }
    }
    if (!ready) return 1;
    int flushed = loop->api.flush(loop->display);
    if (flushed < 0 && errno != EAGAIN && errno != EINTR) {
        loop->api.cancel_read(loop->display);
        return 0;
    }
    struct pollfd fd = {.fd = loop->api.fd(loop->display), .events = POLLIN};
    if (flushed < 0) fd.events |= POLLOUT;
    int result = poll(&fd, 1, 0);
    int interrupted = result < 0 && errno == EINTR;
    if (result <= 0 || !(fd.revents & POLLIN)) {
        loop->api.cancel_read(loop->display);
        if (interrupted) return 1;
        if (result < 0 || (fd.revents & (POLLERR | POLLHUP | POLLNVAL))) return 0;
        if ((fd.revents & POLLOUT) && loop->api.flush(loop->display) < 0 &&
            errno != EAGAIN && errno != EINTR) return 0;
        return 1;
    }
    if (loop->api.read_events(loop->display) < 0 && errno != EAGAIN && errno != EINTR)
        return 0;
    return loop->api.dispatch_pending(loop->display) >= 0;
}
static int cww_poll(void *ctx, CwEvent *out) {
    CwwLoop *loop = ctx;
    if (!cww_pump(loop)) {
        cw_fail("Wayland compositor disconnected or event dispatch failed");
        return -1;
    }
    cww_clip_send_pending(loop);
    cww_repeat_key(loop, cww_monotonic_ns());
    for (CwwWindow *w = loop->windows; w; w = w->next)
        if (cw_drag_next(&w->drag, w->token, out) ||
            cw_desktop_theme(&loop->desktop, &w->dark, w->token, out)) return 1;
    if (cww_emit_drop(loop, out)) return 1;
    if (cw_desktop_poll(&loop->desktop, out)) return 1;
    for (CwwWindow *w = loop->windows; w; w = w->next) {
        CwEvent event = {.window = w->token};
        if (w->close_requested) {
            w->close_requested = 0;
            event.kind = CW_CLOSE;
        } else if (w->scale_changed) {
            w->scale_changed = 0;
            event.kind = CW_SCALE;
            event.x = (double)w->scale_120 / 120.0;
            event.a = cww_pixels(w->width, w->scale_120);
            event.b = cww_pixels(w->height, w->scale_120);
        } else if (w->resize) {
            w->resize = 0;
            event.kind = CW_RESIZED;
            event.a = cww_pixels(w->width, w->scale_120);
            event.b = cww_pixels(w->height, w->scale_120);
        } else if (w->focus) {
            w->focus = 0;
            event.kind = CW_FOCUS;
            event.a = w->focused;
        } else if (w->redraw) {
            w->redraw = 0;
            event.kind = CW_REDRAW;
        } else continue;
        *out = event;
        return 1;
    }
    if (loop->input_overflow) {
        loop->input_head = loop->input_count = 0;
        loop->input_overflow = 0;
        cw_fail("Wayland input queue overflow");
        return -1;
    }
    while (loop->input_count) {
        CwEvent event = loop->input[loop->input_head];
        loop->input_head = (loop->input_head + 1) % CWW_INPUT_CAP;
        loop->input_count--;
        for (const CwwWindow *w = loop->windows; w; w = w->next) {
            if (w->token == event.window) {
                *out = event;
                return 1;
            }
        }
    }
    if (cw_portal_poll(&loop->portal, out)) return 1;
    uint64_t focus = 0;
    for (const CwwWindow *w = loop->windows; w; w = w->next) {
        if (w->visible && w->focused) { focus = w->token; break; }
    }
    return cw_pad_next(&loop->gamepads, cww_monotonic_ns(), focus, out);
}

static int cww_dark_mode(void *ctx) {
    return cw_desktop_dark(&((const CwwLoop *)ctx)->desktop, cw_linux_dark_mode());
}

static int cww_wait(void *ctx, int timeout_ms) {
    CwwLoop *loop = ctx;
    if (timeout_ms <= 0) return 0;
    if (loop->input_count > 0) return 1;
    for (const CwwWindow *w = loop->windows; w; w = w->next) {
        if (w->close_requested || w->scale_changed || w->resize || w->focus || w->redraw) return 1;
    }
    if (!loop->api.fd) return 0;
    int fd = loop->api.fd(loop->display);
    if (fd < 0) return 0;
    if (loop->api.flush) (void)loop->api.flush(loop->display);
    // D-Bus arrives on GIO's own descriptor; come back for it soon enough.
    if (loop->desktop.context && timeout_ms > 50) timeout_ms = 50;
    struct pollfd pfd = {.fd = fd, .events = POLLIN};
    int r = poll(&pfd, 1, timeout_ms);
    return r > 0 ? 1 : 0;
}

static const CwBackend *cw_wayland_backend(void) {
    static const CwBackend backend = {
        .capabilities = CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE |
                        CW_CAP_POINTER | CW_CAP_KEYBOARD | CW_CAP_TEXT | CW_CAP_HIDPI | CW_CAP_PREEDIT | CW_CAP_DROP | CW_CAP_CLIPBOARD | CW_CAP_DIALOGS |
                        CW_CAP_CURSOR | CW_CAP_MANAGE | CW_CAP_TOUCH | CW_CAP_GAMEPAD |
                        CW_CAP_TRAY | CW_CAP_IMAGE | CW_CAP_MESSAGE | CW_CAP_DRAG | CW_CAP_THEME | CW_CAP_HIT_REGIONS,
        .open = cww_open, .close = cww_close,
        .create = cww_create, .destroy = cww_destroy,
        .metrics = cww_metrics, .native = cww_native, .title = cww_title,
        .size = cww_size, .visible = cww_visible, .present = cww_present,
        .poll = cww_poll, .edit = cww_edit,
        .clipboard_get = cww_clipboard_get, .clipboard_set = cww_clipboard_set,
        .cursor = cww_cursor, .manage = cww_manage, .dialog = cww_dialog,
        .dark_mode = cww_dark_mode, .geometry = cww_geometry, .wait = cww_wait,
        .set_hit_regions = cww_set_hit_regions, .image_get = cww_image_get, .image_set = cww_image_set,
        .message = cww_message, .tray = cww_tray
    };
    return &backend;
}
#undef CWW_REQUEST
#undef CWW_REQUEST0
#undef CWW_INPUT_CAP
#undef CWW_OUTPUT_CAP
#undef CWW_OFFER_CAP
#undef CWW_CLIP_SEND_CAP
#undef CWW_TOUCH_CAP
#endif
