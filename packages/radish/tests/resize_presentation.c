// Exercise managed and strict SDL presentation without a display or SDL binary.
// cc -std=c11 -O2 -Wall -Wextra -Werror tests/resize_presentation.c -ldl -o resize && ./resize
#include <assert.h>
#include "../native/carrot_ui.c"

struct SDL_Window { int w, h; };
struct SDL_Surface { bool source; };
static Window window = {2, 2};
static Surface source = {true}, destination;
static unsigned created, destroyed, blits, updates;
static bool missing_surface, reject_blit, reject_update, resize_on_update, stop_pixel_query;
static const char *last_error;

static const char *error(void) { return last_error; }
static bool get_pixels(Window *w, int *x, int *y) {
    if (stop_pixel_query) { last_error = "Size unavailable"; return false; }
    *x = w->w; *y = w->h; return true;
}
static Surface *get_surface(Window *w) {
    (void)w;
    if (missing_surface) { last_error = "Surface unavailable"; return NULL; }
    return &destination;
}
static Surface *wrap(int w, int h, uint32_t format, void *pixels, int pitch) {
    assert(w == window.w && h == window.h && format == UI_RGBA32 && pixels && pitch == w * 4);
    ++created;
    return &source;
}
static void free_surface(Surface *s) { assert(s->source); ++destroyed; }
static bool blend(Surface *s, uint32_t mode) { assert(s->source && !mode); return true; }
static bool blit(Surface *s, const SRect *a, Surface *d, const SRect *b) {
    assert(s->source && d == &destination && !a && !b);
    ++blits;
    if (reject_blit) { last_error = "Blit rejected"; stop_pixel_query = true; return false; }
    return true;
}
static bool update(Window *w) {
    ++updates;
    if (resize_on_update) { w->w = 3; last_error = "Drawable replaced"; return false; }
    if (reject_update) { last_error = "Presentation failed"; return false; }
    return true;
}

int main(void) {
    Host host = {.id = 1, .window = &window};
    hosts = &host;
    sdl = (Sdl){ .GetError = error, .GetWindowSizeInPixels = get_pixels, .GetWindowSurface = get_surface,
        .CreateSurfaceFrom = wrap, .DestroySurface = free_surface, .SetSurfaceBlendMode = blend,
        .BlitSurface = blit, .UpdateWindowSurface = update };
    uint8_t bytes[24] = {0};
    assert(carrot_ui_try_present(1, 2, 2, bytes, 15) == 0);
    assert(strstr(carrot_ui_error(), "RGBA8"));
    assert(carrot_ui_try_present(1, 3, 2, bytes, 24) == -1);
    assert(!carrot_ui_present(1, 3, 2, bytes, 24));
    assert(strstr(carrot_ui_error(), "resized"));
    assert(!created && !blits && !updates);
    missing_surface = true;
    assert(carrot_ui_try_present(1, 2, 2, bytes, 16) == 0);
    assert(!strcmp(carrot_ui_error(), "Surface unavailable"));
    missing_surface = false;
    reject_blit = true;
    assert(carrot_ui_try_present(1, 2, 2, bytes, 16) == 0);
    assert(!strcmp(carrot_ui_error(), "Blit rejected") && created == destroyed && !updates);
    reject_blit = stop_pixel_query = false;
    reject_update = true;
    assert(carrot_ui_try_present(1, 2, 2, bytes, 16) == 0);
    assert(!strcmp(carrot_ui_error(), "Presentation failed") && created == destroyed);
    reject_update = false;
    resize_on_update = true;
    assert(carrot_ui_try_present(1, 2, 2, bytes, 16) == -1);
    assert(created == destroyed && window.w == 3);
    resize_on_update = false;
    assert(carrot_ui_try_present(1, 3, 2, bytes, 24) == 1);
    assert(carrot_ui_present(1, 3, 2, bytes, 24) == 1);
    assert(created == destroyed && blits == 5 && updates == 4);
    return 0;
}
