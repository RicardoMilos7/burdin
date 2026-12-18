// Verify hidden-window sizing without a compositor or SDL runtime.
// cc -std=c11 -O2 -Wall -Wextra -Werror tests/startup_scale.c -ldl -o startup-scale && ./startup-scale
#include <assert.h>
#include "../native/carrot_ui.c"

struct SDL_Window { int w, h, vw, vh; float scale; };
static unsigned resized;
static bool allow = true, measured = true;
static const char *error(void) { return "test window refused to resize"; }
static bool size(Window *w, int *x, int *y) { *x = w->w; *y = w->h; return measured; }
static bool pixels(Window *w, int *x, int *y) { *x = w->vw; *y = w->vh; return measured; }
static float scale(Window *w) { return w->scale; }
static bool resize(Window *w, int x, int y) { ++resized; w->w = x; w->h = y; return allow; }

int main(void) {
    assert(startup_axis(900, 900, 900, 1.25f, START_LOGICAL) == 1125);
    assert(startup_axis(600, 600, 600, 1.5f, START_LOGICAL) == 900);
    assert(startup_axis(900, 1800, 900, 2.0f, START_LOGICAL) == 900);
    assert(startup_axis(900, 1800, 900, 1.0f, START_PHYSICAL) == 450);
    assert(!startup_axis(900, 0, 900, 2.0f, START_LOGICAL));
    assert(!startup_axis(900, 900, 900, NAN, START_LOGICAL));
    assert(!startup_axis(32000, 32000, 32000, 2.0f, START_LOGICAL));
    sdl = (Sdl){.GetError = error, .GetWindowSize = size, .GetWindowSizeInPixels = pixels,
        .GetWindowDisplayScale = scale, .SetWindowSize = resize};
    Window w = {900, 600, 900, 600, 1.25f};
    Host h = {.window = &w};
    int x = 900, y = 600;
    assert(startup_size(&h, &x, &y, START_LOGICAL));
    assert(x == 1125 && y == 750 && resized == 1);
    x = 900; y = 600;
    assert(startup_size(&h, &x, &y, START_RAW)); // stored window geometry never rescaled
    assert(x == 900 && y == 600 && resized == 1);
    measured = false;
    assert(startup_size(&h, &x, &y, START_LOGICAL));
    assert(!startup_size(&h, &x, &y, START_PHYSICAL));
    assert(x == 900 && y == 600 && resized == 1);
    measured = true; allow = false;
    assert(!startup_size(&h, &x, &y, START_LOGICAL));
    assert(strstr(carrot_ui_error(), "refused"));
    return 0;
}
