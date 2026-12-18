#define _POSIX_C_SOURCE 200809L
// Linux smoke: cc -std=c11 -Wall -Wextra -Werror -pedantic wayland_backend.c -ldl -pthread -o wayland_backend
// Run with XDG_RUNTIME_DIR=/nonexistent WAYLAND_DISPLAY=carrot-absent ./wayland_backend.
#include <assert.h>
#include <stdio.h>
#include <stdarg.h>
#include "../host_wayland.h"

static const char *last_error;
static int cw_fail(const char *message) {
    last_error = message;
    return 0;
}

static int fake_compositor, fake_shell, fake_surface, fake_xdg, fake_toplevel;
static unsigned startup_order, maximized_at, fullscreen_at, exit_at, commit_at, minimized_at, construction_calls;
static uint32_t startup_version(struct CwwProxy *p) { (void)p; return 1; }
static int startup_listen(struct CwwProxy *p, void (**listener)(void), void *data) {
    assert(p && listener && data); return 0;
}
static struct CwwProxy *startup_marshal(struct CwwProxy *p, uint32_t opcode,
        const CwwInterface *type, uint32_t version, uint32_t flags, ...) {
    (void)version;
    ++startup_order;
    if (flags) return NULL; // destructor
    if (type) {
        ++construction_calls;
        if (p == (void *)&fake_compositor) return (void *)&fake_surface;
        if (p == (void *)&fake_shell) return (void *)&fake_xdg;
        if (p == (void *)&fake_xdg) return (void *)&fake_toplevel;
        assert(0);
    }
    if (p == (void *)&fake_toplevel && opcode == 9) maximized_at = startup_order;
    if (p == (void *)&fake_toplevel && opcode == 11) {
        va_list args;
        va_start(args, flags);
        assert(!va_arg(args, void *)); // compositor picks the output
        va_end(args);
        fullscreen_at = startup_order;
    }
    if (p == (void *)&fake_toplevel && opcode == 12) exit_at = startup_order;
    if (p == (void *)&fake_toplevel && opcode == 13) minimized_at = startup_order;
    if (p == (void *)&fake_surface && opcode == 6) commit_at = startup_order;
    return NULL;
}
static void startup_tests(void) {
    CwwLoop loop = {.drop_fd = -1};
    loop.compositor = (void *)&fake_compositor; loop.shell = (void *)&fake_shell;
    static const CwwInterface surface_type = {"wl_surface", 1, 0, NULL, 0, NULL};
    loop.api.surface = &surface_type;
    loop.api.version = startup_version; loop.api.listen = startup_listen; loop.api.marshal = startup_marshal;
    CwConfig config = {.token = 71, .title = "Native managed state", .width = 320, .height = 200,
                       .flags = 7u | 16u};
    CwwWindow *window = cww_create(&loop, &config);
    assert(window && construction_calls == 3 && maximized_at && commit_at > maximized_at);
    assert(!window->maximized); // Compositor configure, not request, is authoritative.
    unsigned before_minimize = startup_order, previous_commit = commit_at;
    assert(!cww_manage(&loop, window, CW_MANAGE_MINIMIZE, 0, 0)); // awaiting configure
    window->configured = 1;
    assert(!cww_manage(&loop, window, CW_MANAGE_MINIMIZE, 0, 1));
    assert(!minimized_at && startup_order == before_minimize);
    assert(cww_manage(&loop, window, CW_MANAGE_MINIMIZE, 0, 0));
    assert(minimized_at == before_minimize + 1 && startup_order == minimized_at);
    assert(commit_at == previous_commit && window->visible && window->configured && !window->maximized);
    cww_destroy(&loop, window); assert(!loop.windows);
    config.flags = 6u | 16u;
    maximized_at = commit_at = 0;
    window = cww_create(&loop, &config);
    assert(window && maximized_at && !commit_at && !window->visible);
    before_minimize = startup_order;
    assert(!cww_manage(&loop, window, CW_MANAGE_MINIMIZE, 0, 0) && startup_order == before_minimize);
    assert(cww_visible(&loop, window, 1) && commit_at > maximized_at);
    cww_destroy(&loop, window);
    config.flags = 7u | CW_INITIAL_FULLSCREEN;
    maximized_at = fullscreen_at = commit_at = 0;
    window = cww_create(&loop, &config);
    assert(window && fullscreen_at && commit_at > fullscreen_at && !maximized_at);
    assert(!window->configured && window->width == 320 && window->height == 200);
    cww_destroy(&loop, window);
    config.flags = 6u | CW_INITIAL_FULLSCREEN;
    fullscreen_at = commit_at = 0;
    window = cww_create(&loop, &config);
    assert(window && !fullscreen_at && !commit_at && !window->visible);
    assert(cww_visible(&loop, window, 1) && fullscreen_at && commit_at > fullscreen_at);
    assert(cww_visible(&loop, window, 0));
    fullscreen_at = commit_at = 0;
    assert(cww_visible(&loop, window, 1) && fullscreen_at && commit_at > fullscreen_at);
    cww_destroy(&loop, window);
    fullscreen_at = exit_at = commit_at = 0;
    window = cww_create(&loop, &config);
    assert(window && !fullscreen_at && !commit_at);
    assert(cww_manage(&loop, window, 2, 0, 0) && !exit_at);
    assert(cww_visible(&loop, window, 1) && !fullscreen_at && exit_at && commit_at > exit_at);
    cww_destroy(&loop, window);
    config.flags = 7u | 32u;
    unsigned before = construction_calls;
    assert(!cww_create(&loop, &config) && construction_calls == before && !loop.windows);
    assert(strstr(last_error, "always-on-top"));
}

int main(void) {
    startup_tests();
    CwwLoop loop = {.drop_fd = -1};
    assert(cww_load(&loop.api));
    cww_protocol(&loop);
    cww_ime_protocol(&loop);
    cww_cursor_protocol(&loop);
    cww_export_protocol(&loop);
    assert(strcmp(loop.export_type.methods[1].types[1]->name, "wl_surface") == 0);
    assert(cww_shape(0) == 1 && cww_shape(21) == 34 && !cww_shape(22));
    assert(strcmp(loop.cursor_manager_type.methods[1].signature, "no") == 0);
    assert(strcmp(loop.constraints_type.methods[2].signature, "noo?ou") == 0);
    assert(strcmp(loop.dialog_manager_type.methods[1].types[1]->name, "xdg_toplevel") == 0);
    assert(strcmp(loop.ime_events[0].types[0]->name, "wl_surface") == 0);
    assert(strcmp(loop.ime_type.methods[6].signature, "iiii") == 0);
    assert(strcmp(loop.shell_type.name, "xdg_wm_base") == 0);
    assert(strcmp(loop.shell_type.methods[2].signature, "no") == 0);
    assert(loop.shell_type.methods[2].types[1] == loop.api.surface);
    assert(strcmp(loop.xdg_surface_type.methods[4].name, "ack_configure") == 0);
    assert(strcmp(loop.toplevel_type.events[0].signature, "iia") == 0);
    assert(strcmp(loop.toplevel_type.methods[13].name, "set_minimized") == 0);
    dlclose(loop.api.lib);

    uint8_t out[4];
    cww_opaque_pixel(out, (uint8_t[4]){200, 150, 100, 128});
    assert(out[0] == 50 && out[1] == 75 && out[2] == 100 && out[3] == 255);
    cww_opaque_pixel(out, (uint8_t[4]){200, 150, 100, 0});
    assert(out[0] == 0 && out[1] == 0 && out[2] == 0 && out[3] == 255);

    const CwBackend *backend = cw_wayland_backend();
    assert((backend->capabilities & (CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE)) ==
           (CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE));
    CwwWindow window = {
        .loop = &loop, .width = 16, .height = 8, .min_width = 4, .max_width = 24, .scale_120 = 120
    };
    CwMetrics metrics;
    assert(backend->size(&loop, &window, 32, 10));
    assert(backend->metrics(&loop, &window, &metrics));
    assert(metrics.width == 24 && metrics.height == 10 && metrics.scale == 1.0);
    window.scale_120 = 150;
    assert(backend->metrics(&loop, &window, &metrics));
    assert(metrics.width == 30 && metrics.height == 13 && metrics.scale == 1.25);
    assert(cww_logical(30, 150) == 24);
    window.scale_120 = 120;
    uint8_t test_frame[24u * 10u * 4u] = {0};
    assert(backend->present(&loop, &window, 24, 10, test_frame, sizeof(test_frame)) == CW_DEFERRED);
    window.configured = 1;
    window.visible = 1;
    uint8_t byte = 0;
    assert(!backend->present(&loop, &window, INT_MAX, 8, &byte, 1));
    assert(strstr(last_error, "configured extent"));
    for (size_t i = 0; i < 3; i++) window.buffers[i].busy = 1;
    assert(backend->present(&loop, &window, 24, 10, test_frame, sizeof(test_frame)) == CW_DEFERRED);
    for (size_t i = 0; i < 3; i++) window.buffers[i].busy = 0;

    struct CwwProxy *surface = (struct CwwProxy *)&window;
    window.token = 41;
    window.surface = surface;
    loop.windows = &window;
    cww_pointer_enter(&loop, NULL, 1, surface, 384, -640);
    cww_pointer_motion(&loop, NULL, 2, 256, 512);
    cww_pointer_motion(&loop, NULL, 3, 512, 768);
    cww_pointer_button(&loop, NULL, 4, 5, 0x112, 1);
    cww_pointer_axis(&loop, NULL, 6, 0, -256);
    cww_keyboard_enter(&loop, NULL, 7, surface, NULL);
    cww_keyboard_key(&loop, NULL, 8, 9, 30, 1);
    cww_pointer_leave(&loop, NULL, 10, surface);
    assert(loop.input_count == 6);
    assert(loop.input[0].kind == CW_ENTER && loop.input[0].x == 1.5 && loop.input[0].y == -2.5);
    assert(loop.input[1].kind == CW_MOTION && loop.input[1].x == 2.0 && loop.input[1].y == 3.0);
    assert(loop.input[2].kind == CW_BUTTON && loop.input[2].a == 2 && loop.input[2].b == 1);
    assert(loop.input[3].kind == CW_WHEEL && loop.input[3].a == 1 && loop.input[3].y == -1.0);
    assert(loop.input[4].kind == CW_KEY && loop.input[4].scan == 30 && loop.input[4].a == 1);
    assert(loop.input[5].kind == CW_LEAVE && loop.pointer_token == 0);
    loop.input_count = loop.input_head = 0;
    cww_keyboard_repeat(&loop, NULL, 25, 300);
    loop.repeat_token = window.token;
    loop.repeat_scan = 30;
    loop.repeat_at = 100;
    cww_repeat_key(&loop, 99);
    assert(loop.input_count == 0);
    cww_repeat_key(&loop, 1000000000u);
    cww_repeat_key(&loop, 1000000000u);
    assert(loop.input_count == 1 && loop.input[0].b == 1);
    assert(loop.repeat_at == 1040000000u);
    cww_keyboard_leave(&loop, NULL, 11, surface);
    assert(!loop.repeat_token);

    loop.input_count = loop.input_head = 0;
    loop.ime_token = window.token;
    loop.ime_enabled = 1;
    cww_ime_preedit(&loop, NULL, "e\xcc\x81", 2, 3);
    cww_ime_done(&loop, NULL, 1);
    assert(loop.input_count == 1 && loop.input[0].kind == CW_PREEDIT);
    assert(loop.input[0].a == -1 && loop.input[0].b == 3 && loop.input[0].length == 3);
    cww_ime_commit(&loop, NULL, "\xc3\xa9");
    cww_ime_done(&loop, NULL, 1);
    assert(loop.input_count == 3 && !loop.ime_composing);
    assert(loop.input[1].kind == CW_PREEDIT && loop.input[1].length == 0);
    assert(loop.input[2].kind == CW_IME_COMMIT && loop.input[2].length == 2);

    loop.input_count = loop.input_head = 0;
    char long_commit[1040];
    memset(long_commit, 'a', sizeof(long_commit) - 1);
    memcpy(long_commit + 1021, "\xf0\x9f\xa5\x95", 4);
    long_commit[sizeof(long_commit) - 1] = '\0';
    cww_ime_commit(&loop, NULL, long_commit);
    cww_ime_done(&loop, NULL, 2);
    assert(loop.input_count == 2 && loop.input[0].length == 1021);
    assert(loop.input[0].code == 1 && loop.input[1].code == 0);
    assert(loop.input[0].length + loop.input[1].length == sizeof(long_commit) - 1);
    assert(!memcmp(loop.input[1].text, "\xf0\x9f\xa5\x95", 4));

    loop.input_count = loop.input_head = 0;
    window.scale_120 = 150;
    cww_touch_down(&loop, NULL, 21, 0, surface, -1, 512, 1024);
    cww_touch_down(&loop, NULL, 22, 0, surface, 1, 1024, 512);
    cww_touch_motion(&loop, NULL, 1, -1, 1024, 2048);
    cww_touch_up(&loop, NULL, 23, 2, 1);
    cww_touch_cancel(&loop, NULL);
    assert(loop.input_count == 5);
    assert(loop.input[0].kind == CW_TOUCH && loop.input[0].a == 0 &&
           loop.input[0].code == 1 && loop.input[0].x == 2.5);
    assert(loop.input[1].code == 2 && loop.input[2].code == 1 && loop.input[2].y == 10.0);
    assert(loop.input[3].a == 2 && loop.input[3].code == 2);
    assert(loop.input[4].a == 3 && loop.input[4].code == 1);
    assert(!cww_find_touch(&loop, -1) && !cww_find_touch(&loop, 1));
    loop.windows = NULL;

    int drop_pipe[2];
    assert(cww_pipe(drop_pipe));
    const char uris[] = "file:///tmp/first%20file\r\nfile:///tmp/%C3%A9";
    assert(write(drop_pipe[1], uris, sizeof(uris) - 1) == (ssize_t)(sizeof(uris) - 1));
    close(drop_pipe[1]);
    loop.drop_fd = drop_pipe[0];
    loop.drop_token = 41;
    loop.drop_bytes = malloc(CW_URI_MAX_BYTES + 1u);
    assert(loop.drop_bytes);
    CwEvent drop;
    assert(cww_emit_drop(&loop, &drop) && drop.kind == CW_DROP_BEGIN && drop.window == 41);
    assert(cww_emit_drop(&loop, &drop) && drop.kind == CW_DROP_FILE && !strcmp(drop.text, "/tmp/first file"));
    assert(cww_emit_drop(&loop, &drop) && drop.kind == CW_DROP_FILE && !strcmp(drop.text, "/tmp/é"));
    assert(cww_emit_drop(&loop, &drop) && drop.kind == CW_DROP_END && drop.window == 41);
    assert(!cww_emit_drop(&loop, &drop) && !loop.drop_bytes);

    int closed_pipe[2];
    assert(cww_pipe(closed_pipe));
    close(closed_pipe[0]);
    assert(cww_clip_write(closed_pipe[1], "x", 1) == -1 && errno == EPIPE);
    close(closed_pipe[1]);
    assert(loop.clipboard_serial == 22 && loop.clipboard_serial_token == 41);
    assert(!backend->clipboard_set(&loop, &window, "text", 4));

    assert(!backend->cursor(&loop, &window, 0, 1, 2));
    assert(!backend->cursor(&loop, &window, 0, 1, 1));
    assert(backend->cursor(&loop, &window, 21, 0, 0));
    assert(window.cursor_icon == 21 && !window.cursor_visible);
    assert(!backend->manage(&loop, &window, 1, 100, 100));
    assert(!backend->manage(&loop, &window, 6, 42, 0));
    CwGamepads pads = {.target = 41, .scan_after = UINT64_MAX};
    assert(cw_pad_candidate("event12") && !cw_pad_candidate("event../0"));
    assert(cw_pad_button(KEY_A) == -1 && cw_pad_button(BTN_SOUTH) == 0);
    CwPad pad = {.id = 3, .name = "Test pad", .axis_mask = 3u};
    pad.axes[0] = (struct input_absinfo){.minimum = -100, .maximum = 100, .flat = 10};
    pad.axes[1] = pad.axes[0];
    assert(cw_pad_axis_value(&pad.axes[0], 5, 0) == 0.0);
    assert(cw_pad_axis_value(&pad.axes[0], 100, 0) == 1.0);
    assert(cw_pad_axis_value(&pad.axes[0], -100, 0) == -1.0);
    cw_pad_connect(&pads, &pad, 41);
    cw_pad_input(&pads, &pad, &(struct input_event){.type = EV_KEY, .code = KEY_A, .value = 1});
    cw_pad_input(&pads, &pad, &(struct input_event){.type = EV_KEY, .code = BTN_SOUTH, .value = 1});
    cw_pad_input(&pads, &pad, &(struct input_event){.type = EV_ABS, .code = ABS_X, .value = -100});
    cw_pad_input(&pads, &pad, &(struct input_event){.type = EV_ABS, .code = ABS_Y, .value = 100});
    cw_pad_disconnect(&pads, &pad);
    assert(pads.event_count == 5);
    CwEvent gamepad;
    assert(cw_pad_next(&pads, 1, 41, &gamepad) && gamepad.a == 0 && !strcmp(gamepad.text, "Test pad"));
    assert(cw_pad_next(&pads, 1, 41, &gamepad) && gamepad.a == 2 && gamepad.b == 1 && gamepad.scan == 0);
    assert(cw_pad_next(&pads, 1, 41, &gamepad) && gamepad.a == 3 && gamepad.x == -1.0);
    assert(cw_pad_next(&pads, 1, 41, &gamepad) && gamepad.a == 3 && gamepad.scan == 1 && gamepad.x == -1.0);
    assert(cw_pad_next(&pads, 1, 41, &gamepad) && gamepad.a == 1);
    cw_pad_close(&pads);

    cww_export_handle(&window, NULL, "demo-handle");
    assert(!strcmp(window.portal_parent, "wayland:demo-handle"));
    cww_export_handle(&window, NULL, "bad\nhandle");
    assert(!window.portal_parent[0]);
    assert(!backend->open());
    assert(strstr(last_error, "could not connect"));
    puts("Wayland client ABI, size limits, input routing and missing-display checks passed");
}
