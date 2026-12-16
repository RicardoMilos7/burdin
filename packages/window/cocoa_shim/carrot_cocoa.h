/*
 * C ABI contract for the macOS Cocoa (AppKit) windowing shim (packages/window, #623).
 *
 * Build on macOS:
 *   clang -shared -fobjc-arc -framework Cocoa -o libcarrot_cocoa.dylib carrot_cocoa.m
 */
#ifndef CARROT_COCOA_H
#define CARROT_COCOA_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    uint64_t ns_window;
    uint64_t ns_view;
} CarrotCocoaHandles;

int32_t carrot_cocoa_create_window(
    const char *title_utf8,
    double width,
    double height,
    int32_t visible,
    int32_t resizable,
    int32_t decorations,
    CarrotCocoaHandles *out_handles
);

void carrot_cocoa_destroy_window(uint64_t ns_window);
void carrot_cocoa_set_title(uint64_t ns_window, const char *title_utf8);
void carrot_cocoa_set_size(uint64_t ns_window, double width, double height);
void carrot_cocoa_set_visible(uint64_t ns_window, int32_t visible);
double carrot_cocoa_scale_factor(uint64_t ns_window);

#ifdef __cplusplus
}
#endif

#endif /* CARROT_COCOA_H */
