// Linux smoke: cc -std=c11 -Wall -Wextra -Werror -pedantic wayland_backend.c -ldl -o wayland_backend
// Run with XDG_RUNTIME_DIR=/nonexistent WAYLAND_DISPLAY=carrot-absent ./wayland_backend.
#include <assert.h>
#include <stdio.h>
#include "../host_wayland.h"

static const char *last_error;
static int cw_fail(const char *message) {
    last_error = message;
    return 0;
}

int main(void) {
    CwwLoop loop = {0};
    assert(cww_load(&loop.api));
    cww_protocol(&loop);
    assert(strcmp(loop.shell_type.name, "xdg_wm_base") == 0);
    assert(strcmp(loop.shell_type.methods[2].signature, "no") == 0);
    assert(loop.shell_type.methods[2].types[1] == loop.api.surface);
    assert(strcmp(loop.xdg_surface_type.methods[4].name, "ack_configure") == 0);
    assert(strcmp(loop.toplevel_type.events[0].signature, "iia") == 0);
    dlclose(loop.api.lib);

    const CwBackend *backend = cw_wayland_backend();
    assert((backend->capabilities & (CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE)) ==
           (CW_CAP_LIFECYCLE | CW_CAP_HANDLES | CW_CAP_SOFTWARE));
    CwwWindow window = {.width = 16, .height = 8, .min_width = 4, .max_width = 24};
    CwMetrics metrics;
    assert(backend->size(&loop, &window, 32, 10));
    assert(backend->metrics(&loop, &window, &metrics));
    assert(metrics.width == 24 && metrics.height == 10 && metrics.scale == 1.0);
    assert(!backend->present(&loop, &window, 24, 10, NULL, 0));
    assert(strstr(last_error, "initial configure"));
    window.configured = 1;
    window.visible = 1;
    uint8_t byte = 0;
    assert(!backend->present(&loop, &window, INT_MAX, 8, &byte, 1));
    assert(strstr(last_error, "configured extent"));

    assert(!backend->open());
    assert(strstr(last_error, "could not connect"));
    puts("Wayland client ABI, size limits and missing-display checks passed");
}
