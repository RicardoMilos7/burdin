// Private native-window transport ABI. No platform structs or pointers cross
// the Carrot boundary. All calls are made on the process main thread.
#ifndef CARROT_WINDOW_HOST_H
#define CARROT_WINDOW_HOST_H
#include <stddef.h>
#include <stdint.h>

// Backend codes match NativeEventLoop: 1 Win32, 2 AppKit, 3 Wayland, 4 X11.
// Tokens are assigned by the common frontend and never reused in a process.
typedef struct CwConfig {
    uint64_t token;
    const char *title;
    int width, height, min_width, min_height, max_width, max_height;
    int x, y;
    unsigned flags; // visible=1, resizable=2, decorations=4, positioned=8
} CwConfig;

typedef struct CwMetrics {
    int width, height, x, y;
    double scale;
    int visible, maximized;
} CwMetrics;

enum {
    CW_CLOSE = 1, CW_DESTROYED, CW_RESIZED, CW_MOVED, CW_FOCUS,
    CW_REDRAW, CW_KEY, CW_MOTION, CW_ENTER, CW_LEAVE, CW_BUTTON,
    CW_WHEEL, CW_TEXT, CW_PREEDIT, CW_SCALE,
    CW_DROP_BEGIN, CW_DROP_FILE, CW_DROP_END
};
// Modifiers: shift=1, ctrl=2, alt=4, super=8, caps=16, num=32.
// KEY a=pressed, b=repeat, code=native virtual key/keysym, scan=scan code.
// BUTTON a: 1 left, 2 middle, 3 right, 4 back, 5 forward; b=pressed.
// WHEEL a=0 lines/1 pixels, x/y are signed deltas.
// TEXT/PREEDIT length bytes are valid UTF-8, excluding the final terminator.
// PREEDIT a/b are UTF-8 byte cursor offsets (-1 means unknown).
typedef struct CwEvent {
    uint64_t window;
    int kind, a, b;
    uint32_t modifiers, code, scan;
    double x, y;
    size_t length;
    char text[1024];
} CwEvent;

enum {
    CW_CAP_LIFECYCLE = 1, CW_CAP_HANDLES = 2, CW_CAP_SOFTWARE = 4,
    CW_CAP_POINTER = 8, CW_CAP_KEYBOARD = 16, CW_CAP_TEXT = 32,
    CW_CAP_PREEDIT = 64, CW_CAP_HIDPI = 128,
    CW_CAP_CLIPBOARD = 256, CW_CAP_DIALOGS = 512, CW_CAP_DROP = 1024
};

typedef struct CwBackend {
    unsigned capabilities;
    void *(*open)(void);
    void (*close)(void *loop);
    void *(*create)(void *loop, const CwConfig *config);
    void (*destroy)(void *loop, void *window);
    int (*metrics)(void *loop, void *window, CwMetrics *out);
    // Win32 hwnd/hinstance; AppKit nswindow/nsview/layer; Wayland display/surface;
    // X11 display/window/visual/screen. Handles borrow the live window/loop.
    int (*native)(void *loop, void *window, uint64_t out[4]);
    int (*title)(void *loop, void *window, const char *title);
    int (*size)(void *loop, void *window, int width, int height);
    int (*visible)(void *loop, void *window, int visible);
    int (*present)(void *loop, void *window, int width, int height,
                   const uint8_t *rgba, size_t length);
    // -1 error, 0 no event available, 1 event. Never blocks waiting for input.
    int (*poll)(void *loop, CwEvent *out);
} CwBackend;

// Sets the common thread-local last-error text; returns 0 for convenience.
static int cw_fail(const char *message);
#endif
