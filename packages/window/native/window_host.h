// Private native-window transport ABI. No platform structs or pointers cross
// the Carrot boundary. All calls are made on the process main thread.
#ifndef CARROT_WINDOW_HOST_H
#define CARROT_WINDOW_HOST_H
#include <stddef.h>
#include <stdint.h>

// Backend codes match NativeEventLoop: 1 Win32, 2 AppKit, 3 Wayland, 4 X11.
// Tokens are assigned by the common frontend and never reused in a process.
enum { CW_INITIAL_FULLSCREEN = 64 };
typedef struct CwConfig {
    uint64_t token;
    const char *title;
    int width, height, min_width, min_height, max_width, max_height; // initial logical units
    int x, y; // native global desktop coordinates
    unsigned flags; // visible=1, resizable=2, decorations=4, positioned=8, maximized=16, topmost=32, borderless fullscreen=64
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
    CW_DROP_BEGIN, CW_DROP_FILE, CW_DROP_END, CW_DIALOG, CW_IME_COMMIT, CW_TOUCH, CW_GAMEPAD,
    CW_RELATIVE_MOTION = 23,
    CW_DRAG_ENTER, CW_DRAG_MOVE, CW_DRAG_LEAVE, CW_THEME, CW_TRAY_COMMAND
};
// Modifiers: shift=1, ctrl=2, alt=4, super=8, caps=16, num=32.
// KEY a=pressed, b=repeat, code=native virtual key/keysym, scan=scan code.
// BUTTON a: 1 left, 2 middle, 3 right, 4 back, 5 forward; b=pressed.
// WHEEL a=0 lines/1 pixels, x/y are signed deltas.
// RELATIVE_MOTION x/y are signed, fractional physical-pixel deltas, not a position.
// TEXT/PREEDIT length bytes are valid UTF-8, excluding the final terminator.
// TEXT/PREEDIT/IME_COMMIT code=1 continuation, 0 final. Fragments are UTF-8
// scalar-aligned. PREEDIT final a/b are full byte cursor offsets (-1 unknown).
// TOUCH a=0 start/1 move/2 end/3 cancel, code=contact id, x/y physical.
// GAMEPAD a=0 connect/1 disconnect/2 button/3 axis, code=device id,
// scan=button/axis declaration order, b=pressed, x=normalized value.
// DROP_FILE a=1 continuation / a=0 final UTF-8 path fragment. Backends stage
// the complete bounded gesture before BEGIN; no truncated paths are published.
// DIALOG code=request, a=1 selected/0 cancelled/-1 failed; b=1 continuation,
// b=0 final. Selected path fragments must end on a UTF-8 codepoint boundary.
// DRAG_ENTER/DRAG_MOVE x/y are the physical client position of an external file
// drag, with at most one unread position per window. DRAG_LEAVE ends every
// reported drag: the pointer left, the source cancelled, or files were dropped
// (then DROP_BEGIN follows if the batch is valid).
// THEME a=1 dark/0 light, once per window and only when the value changes.
// TRAY_COMMAND code=command id of an enabled item in that window's tray.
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
    CW_CAP_CLIPBOARD = 256, CW_CAP_DIALOGS = 512, CW_CAP_DROP = 1024,
    CW_CAP_CURSOR = 2048, CW_CAP_MANAGE = 4096, CW_CAP_TOUCH = 8192, CW_CAP_GAMEPAD = 16384,
    CW_CAP_TRAY = 32768, CW_CAP_IMAGE = 65536, CW_CAP_MESSAGE = 131072,
    CW_CAP_DRAG = 262144, CW_CAP_THEME = 524288, CW_CAP_HIT_REGIONS = 1048576
};

// A submitted frame was accepted by the transport, not measured on a display.
enum { CW_SUBMITTED = 1, CW_DEFERRED = 2 };
enum { CW_RUMBLE_MAX_MS = 2000 };
// Additive management opcodes; no change to the callback or event ABI.
enum {
    CW_MANAGE_MINIMIZE = 7,
    CW_MANAGE_MIN_SIZE = 8,
    CW_MANAGE_MAX_SIZE = 9,
    CW_MANAGE_RESTORE = 10,
    CW_MANAGE_DECORATIONS = 11
};
// Geometry flags matching Radish WindowGeometry bitmask.
enum {
    CW_GEOM_POSITION = 1,
    CW_GEOM_MINIMIZED = 2,
    CW_GEOM_MAXIMIZED = 4,
    CW_GEOM_FULLSCREEN = 8,
    CW_GEOM_TOPMOST = 16,
    CW_GEOM_DECORATED = 32
};
// Separate work-area query status, not event or capability IDs. Only success
// publishes four signed half-open edges in the queried backend's units.
enum {
    CW_WORK_AREA_UNSUPPORTED = -2, CW_WORK_AREA_ERROR = -1,
    CW_WORK_AREA_NONE = 0, CW_WORK_AREA_FOUND = 1, CW_WORK_AREA_COORDS = 4
};

// Hit-region roles, in the public declaration order.
enum {
    CW_HIT_CLIENT, CW_HIT_MOVE, CW_HIT_RESIZE_NW, CW_HIT_RESIZE_N, CW_HIT_RESIZE_NE, CW_HIT_RESIZE_E,
    CW_HIT_RESIZE_SE, CW_HIT_RESIZE_S, CW_HIT_RESIZE_SW, CW_HIT_RESIZE_W,
    CW_HIT_LIMIT = 16
};
typedef struct CwHitMap { size_t count; int32_t regions[CW_HIT_LIMIT][5]; } CwHitMap;
typedef struct CwDrag { int active, entered, moved, left; double x, y; } CwDrag;

// The common registry owns and validates this model. A backend reads the whole
// current state; `change` only says what it may skip. The pointer stays valid
// until CW_TRAY_HIDE, which also runs before the window is destroyed.
enum {
    CW_TRAY_ITEM_LIMIT = 256, CW_TRAY_LABEL_BYTES = 1024, CW_TRAY_TIP_BYTES = 4096, CW_TRAY_ICON_LIMIT = 1024
};
enum { CW_TRAY_SHOW = 1, CW_TRAY_ICON, CW_TRAY_TOOLTIP, CW_TRAY_MENU, CW_TRAY_HIDE };
typedef struct CwTrayItem {
    uint32_t id, command; // id 0 is an append-only entry
    int enabled, checked; // checked: -1 command, 0/1 checkbox
    char *label;
    uint32_t serial; // never reused within one tray, unlike a position
} CwTrayItem;
typedef struct CwTray {
    int width, height;
    uint8_t *rgba;
    char *tooltip;
    size_t count;
    uint32_t serials;
    CwTrayItem items[CW_TRAY_ITEM_LIMIT];
} CwTray;

// Images cross the clipboard as PNG, which every platform but Win32 stores
// natively, or as straight RGBA8 rows from the top when only a bitmap exists.
#define CW_IMAGE_PNG_BYTES ((size_t)64 * 1024 * 1024)
#define CW_IMAGE_PIXEL_BYTES ((size_t)256 * 1024 * 1024)
enum { CW_IMAGE_PNG = 1, CW_IMAGE_RGBA = 2 };
typedef struct CwImage {
    int format, width, height; // the extent is meaningful only for RGBA
    uint8_t *bytes;            // allocated with malloc, owned by the caller
    size_t length;
} CwImage;

enum { CW_MESSAGE_INFO, CW_MESSAGE_WARNING, CW_MESSAGE_ERROR, CW_MESSAGE_BYTES = 65536 };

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
    // 0 failure, CW_SUBMITTED accepted, CW_DEFERRED retry on a later pump.
    int (*present)(void *loop, void *window, int width, int height,
                   const uint8_t *rgba, size_t length);
    // -1 error, 0 no event available, 1 event. Never blocks waiting for input.
    int (*poll)(void *loop, CwEvent *out);
    // Optional services. NULL means not implemented; capability bits must agree.
    // get: -1 error, 0 no text format, 1 snapshot (including empty); max 1 MiB.
    int (*clipboard_get)(void *loop, void *owner, char *out, size_t capacity, size_t *written);
    int (*clipboard_set)(void *loop, void *owner, const char *text, size_t length);
    // Caret rectangle in physical client pixels; active=0 disables composition.
    int (*edit)(void *loop, void *owner, int active, double x, double y, double width, double height);
    // Asynchronous open=1/save=2/folder=3. NUL-delimited label/pattern pairs;
    // at most 32 pairs/16 KiB, caller validated. Empty filters means no hint.
    int (*dialog)(void *loop, void *owner, uint32_t request, int kind,
                  const char *filters, size_t filters_length, const char *location);
    // Explicit Metal lease. Raw native() handle queries never acquire a layer.
    // acquire=0 releases after every GPU surface using it has been destroyed.
    int (*metal)(void *loop, void *owner, int acquire, uint64_t *layer);
    // CursorIcon declaration order 0..21; grab: 0 none, 1 confined, 2 locked.
    // Unsupported icons/grabs fail explicitly, never silently approximate a lock.
    int (*cursor)(void *loop, void *owner, int icon, int visible, int grab);
    // action1=move(a,b native desktop coords),2=fullscreen(a0none/1borderless),
    // 3=maximize(a bool),4=topmost(a bool),5=request foreground,
    // 6=modal parent token split a=low32,b=high32; zero detaches parent.
    // 7=request minimize of a shown toplevel; a=b=0, no synthetic state.
    // Common registry validates parent membership/cycles and child lifetimes.
    int (*manage)(void *loop, void *owner, int action, int a, int b);
    // Optional gamepad haptics, using the same device ID as CW_GAMEPAD.
    // Both return -1 error, 0 unavailable, 1 supported/accepted. A probe
    // never sets motor speeds. All zero arguments explicitly stop an owned pulse.
    int (*gamepad_rumble_supported)(void *loop, void *owner, uint32_t device);
    int (*gamepad_rumble)(void *loop, void *owner, uint32_t device,
                         uint16_t low, uint16_t high, uint32_t milliseconds);
    // Optional system/window extensions (NULL means unsupported / default).
    // dark_mode: 1 dark, 0 light, -1 unknown.
    int (*dark_mode)(void *loop);
    // geometry: out[0..4] = x, y, width, height, flags (CW_GEOM_*). Returns 1 on success.
    int (*geometry)(void *loop, void *owner, int32_t out[5]);
    // set_icon: square RGBA icon (size x size, length == size*size*4). Returns 1 ok, 0 err, -1 unsupported.
    int (*set_icon)(void *loop, void *owner, int32_t size, const uint8_t *rgba, size_t length);
    // set_hit_regions: count regions of 5 int32s (x, y, w, h, role). count==0 clears. Returns 1 ok, 0 err, -1 unsupported.
    int (*set_hit_regions)(void *loop, void *owner, const int32_t *regions, size_t count);
    // wait: block up to timeout_ms waiting for OS events (0 = no wait). Returns 1 ready/woken, 0 timeout, -1 error.
    int (*wait)(void *loop, int timeout_ms);
    // image_get: -1 error, 0 no image on the clipboard, 1 with out filled in.
    int (*image_get)(void *loop, void *owner, CwImage *out);
    // Both encodings of one picture; a backend publishes what its system reads.
    int (*image_set)(void *loop, void *owner, int width, int height, const uint8_t *rgba, size_t rgba_length,
                     const uint8_t *png, size_t png_length);
    // A modal box with one button. Returns when it is dismissed: 1 shown, 0 failure.
    int (*message)(void *loop, void *owner, int style, const char *title, const char *text);
    // Apply the current tray state. 1 accepted by the shell, 0 failure.
    int (*tray)(void *loop, void *owner, const CwTray *tray, int change);
} CwBackend;

// Sets the common thread-local last-error text; returns 0 for convenience.
static int cw_fail(const char *message);
#endif
