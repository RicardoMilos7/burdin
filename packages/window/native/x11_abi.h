// Minimal public Xlib ABI from X.Org libX11 1.8.12 (Xlib.h, Xutil.h).
// This keeps the compiler independent of platform development headers. The
// optional ABI test compares these declarations with upstream installed headers.
// Copyright 1984-1994, 1998 The Open Group
// Permission to use, copy, modify, distribute, and sell this software and its
// documentation for any purpose is hereby granted without fee, provided that
// the above copyright notice appear in all copies and that both that copyright
// notice and this permission notice appear in supporting documentation.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// OPEN GROUP BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN
// ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
// WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
// Except as contained in this notice, the name of The Open Group shall not be
// used in advertising or otherwise to promote the sale, use or other dealings
// in this Software without prior written authorization from The Open Group.
#ifndef CARROT_WINDOW_X11_ABI_H
#define CARROT_WINDOW_X11_ABI_H
#include <stddef.h>
#include <wchar.h>
typedef struct _XDisplay CwxDisplay;
typedef unsigned long CwxWindow;
typedef unsigned long CwxAtom;
typedef unsigned long CwxKeySym;
typedef void *CwxGC;
typedef struct { unsigned long pixel; unsigned short red, green, blue; char flags, pad; } CwxColor;
typedef void *CwxIM;
typedef void *CwxIC;
typedef struct CwxVisual {
    void *ext_data;
    unsigned long visualid;
    int visual_class;
    unsigned long red_mask, green_mask, blue_mask;
    int bits_per_rgb, map_entries;
} CwxVisual;
#define CWX_EVENT_HEADER int type; unsigned long serial; int send_event; CwxDisplay *display
#define CWX_POINTER_HEADER CWX_EVENT_HEADER; CwxWindow window, root, subwindow; unsigned long time; int x, y, x_root, y_root; unsigned int state

typedef struct { CWX_EVENT_HEADER; CwxWindow window; } CwxAnyEvent;
typedef struct { CWX_POINTER_HEADER; unsigned int keycode; int same_screen; } CwxKeyEvent;
typedef struct { CWX_POINTER_HEADER; unsigned int button; int same_screen; } CwxButtonEvent;
typedef struct { CWX_POINTER_HEADER; char is_hint; int same_screen; } CwxMotionEvent;
typedef struct { CWX_EVENT_HEADER; CwxWindow event, window; int x, y, width, height, border_width; CwxWindow above; int override_redirect; } CwxConfigureEvent;
typedef struct { CWX_EVENT_HEADER; CwxWindow event, window; } CwxDestroyEvent;
typedef struct { CWX_EVENT_HEADER; CwxWindow event, window; int from_configure; } CwxUnmapEvent;
typedef struct { CWX_EVENT_HEADER; CwxWindow event, window; int override_redirect; } CwxMapEvent;
typedef struct { CWX_EVENT_HEADER; CwxWindow window; CwxAtom message_type; int format; union { char b[20]; short s[10]; long l[5]; } data; } CwxClientEvent;
typedef struct { int type; CwxDisplay *display; unsigned long resourceid, serial; unsigned char error_code, request_code, minor_code; } CwxErrorEvent;
typedef struct { CWX_EVENT_HEADER; CwxWindow window; CwxAtom atom; unsigned long time; int state; } CwxPropertyEvent;
typedef struct { CWX_EVENT_HEADER; CwxWindow window; CwxAtom selection; unsigned long time; } CwxSelectionClear;
typedef struct { CWX_EVENT_HEADER; CwxWindow owner, requestor; CwxAtom selection, target, property; unsigned long time; } CwxSelectionRequest;
typedef struct { CWX_EVENT_HEADER; CwxWindow requestor; CwxAtom selection, target, property; unsigned long time; } CwxSelectionEvent;
typedef struct { int type; unsigned long serial; int send_event; CwxDisplay *display; int extension, evtype; unsigned int cookie; void *data; } CwxCookie;
typedef union {
    int type;
    CwxAnyEvent any;
    CwxKeyEvent key;
    CwxButtonEvent button;
    CwxMotionEvent motion;
    CwxConfigureEvent configure;
    CwxDestroyEvent destroy;
    CwxUnmapEvent unmap;
    CwxMapEvent map;
    CwxClientEvent client;
    CwxPropertyEvent property;
    CwxSelectionClear selection_clear;
    CwxSelectionRequest selection_request;
    CwxSelectionEvent selection;
    CwxCookie cookie;
    long pad[24];
} CwxEvent;
#undef CWX_POINTER_HEADER
#undef CWX_EVENT_HEADER

typedef struct CwxImage CwxImage;
struct CwxImage {
    int width, height, xoffset, format;
    char *data;
    int byte_order, bitmap_unit, bitmap_bit_order, bitmap_pad, depth, bytes_per_line, bits_per_pixel;
    unsigned long red_mask, green_mask, blue_mask;
    char *obdata;
    struct {
        CwxImage *(*create_image)(CwxDisplay *, CwxVisual *, unsigned int, int, int, char *, unsigned int, unsigned int, int, int);
        int (*destroy_image)(CwxImage *);
        unsigned long (*get_pixel)(CwxImage *, int, int);
        int (*put_pixel)(CwxImage *, int, int, unsigned long);
        CwxImage *(*sub_image)(CwxImage *, int, int, unsigned int, unsigned int);
        int (*add_pixel)(CwxImage *, long);
    } f;
};
typedef struct {
    long flags;
    int x, y, width, height, min_width, min_height, max_width, max_height, width_inc, height_inc;
    struct { int x, y; } min_aspect, max_aspect;
    int base_width, base_height, win_gravity;
} CwxSizeHints;
typedef struct { char *client_data; void (*callback)(void *, char *, void *); } CwxImCallback;
typedef struct { unsigned short count; unsigned long *styles; } CwxImStyles;
typedef struct { unsigned short length; unsigned long *feedback; int wide; union { char *bytes; wchar_t *characters; } text; } CwxImText;
typedef struct { int caret, first, removed; CwxImText *text; } CwxImDraw;
typedef struct { int position, direction, style; } CwxImCaret;
typedef struct { short x, y; } CwxPoint;
typedef int (*CwxErrorHandler)(CwxDisplay *, CwxErrorEvent *);

#define CWX_FUNCTIONS(X) \
    X(CwxDisplay *, OpenDisplay, (const char *)) \
    X(int, CloseDisplay, (CwxDisplay *)) \
    X(int, DefaultScreen, (CwxDisplay *)) \
    X(CwxWindow, RootWindow, (CwxDisplay *, int)) \
    X(CwxVisual *, DefaultVisual, (CwxDisplay *, int)) \
    X(int, DefaultDepth, (CwxDisplay *, int)) \
    X(CwxWindow, CreateSimpleWindow, (CwxDisplay *, CwxWindow, int, int, unsigned int, unsigned int, unsigned int, unsigned long, unsigned long)) \
    X(int, DestroyWindow, (CwxDisplay *, CwxWindow)) \
    X(int, SelectInput, (CwxDisplay *, CwxWindow, long)) \
    X(int, QueryExtension, (CwxDisplay *, const char *, int *, int *, int *)) \
    X(int, GetEventData, (CwxDisplay *, CwxCookie *)) \
    X(void, FreeEventData, (CwxDisplay *, CwxCookie *)) \
    X(unsigned long, CreateFontCursor, (CwxDisplay *, unsigned int)) \
    X(unsigned long, CreateBitmapFromData, (CwxDisplay *, CwxWindow, const char *, unsigned int, unsigned int)) \
    X(unsigned long, CreatePixmapCursor, (CwxDisplay *, unsigned long, unsigned long, CwxColor *, CwxColor *, unsigned int, unsigned int)) \
    X(int, FreeCursor, (CwxDisplay *, unsigned long)) \
    X(int, FreePixmap, (CwxDisplay *, unsigned long)) \
    X(int, DefineCursor, (CwxDisplay *, CwxWindow, unsigned long)) \
    X(int, UndefineCursor, (CwxDisplay *, CwxWindow)) \
    X(int, GrabPointer, (CwxDisplay *, CwxWindow, int, unsigned int, int, int, CwxWindow, unsigned long, unsigned long)) \
    X(int, UngrabPointer, (CwxDisplay *, unsigned long)) \
    X(int, GetInputFocus, (CwxDisplay *, CwxWindow *, int *)) \
    X(int, SetTransientForHint, (CwxDisplay *, CwxWindow, CwxWindow)) \
    X(int, Free, (void *)) \
    X(int, ConnectionNumber, (CwxDisplay *)) \
    X(CwxWindow, GetSelectionOwner, (CwxDisplay *, CwxAtom)) \
    X(int, SetSelectionOwner, (CwxDisplay *, CwxAtom, CwxWindow, unsigned long)) \
    X(int, ConvertSelection, (CwxDisplay *, CwxAtom, CwxAtom, CwxAtom, CwxWindow, unsigned long)) \
    X(int, GetWindowProperty, (CwxDisplay *, CwxWindow, CwxAtom, long, long, int, CwxAtom, CwxAtom *, int *, unsigned long *, unsigned long *, unsigned char **)) \
    X(int, DeleteProperty, (CwxDisplay *, CwxWindow, CwxAtom)) \
    X(int, SendEvent, (CwxDisplay *, CwxWindow, int, long, CwxEvent *)) \
    X(int, StoreName, (CwxDisplay *, CwxWindow, const char *)) \
    X(int, ChangeProperty, (CwxDisplay *, CwxWindow, CwxAtom, CwxAtom, int, int, const unsigned char *, int)) \
    X(CwxAtom, InternAtom, (CwxDisplay *, const char *, int)) \
    X(int, SetWMProtocols, (CwxDisplay *, CwxWindow, CwxAtom *, int)) \
    X(void, SetWMNormalHints, (CwxDisplay *, CwxWindow, CwxSizeHints *)) \
    X(int, MapWindow, (CwxDisplay *, CwxWindow)) \
    X(int, UnmapWindow, (CwxDisplay *, CwxWindow)) \
    X(int, ResizeWindow, (CwxDisplay *, CwxWindow, unsigned int, unsigned int)) \
    X(int, GetGeometry, (CwxDisplay *, CwxWindow, CwxWindow *, int *, int *, unsigned int *, unsigned int *, unsigned int *, unsigned int *)) \
    X(int, TranslateCoordinates, (CwxDisplay *, CwxWindow, CwxWindow, int, int, int *, int *, CwxWindow *)) \
    X(CwxGC, CreateGC, (CwxDisplay *, CwxWindow, unsigned long, void *)) \
    X(int, FreeGC, (CwxDisplay *, CwxGC)) \
    X(CwxImage *, CreateImage, (CwxDisplay *, CwxVisual *, unsigned int, int, int, char *, unsigned int, unsigned int, int, int)) \
    X(int, DestroyImage, (CwxImage *)) \
    X(int, PutImage, (CwxDisplay *, CwxWindow, CwxGC, CwxImage *, int, int, int, int, unsigned int, unsigned int)) \
    X(int, Pending, (CwxDisplay *)) \
    X(int, NextEvent, (CwxDisplay *, CwxEvent *)) \
    X(unsigned long, NextRequest, (CwxDisplay *)) \
    X(int, PeekEvent, (CwxDisplay *, CwxEvent *)) \
    X(CwxKeySym, LookupKeysym, (CwxKeyEvent *, int)) \
    X(int, LookupString, (CwxKeyEvent *, char *, int, CwxKeySym *, void *)) \
    X(int, Flush, (CwxDisplay *)) \
    X(int, Sync, (CwxDisplay *, int)) \
    X(CwxErrorHandler, SetErrorHandler, (CwxErrorHandler))

typedef struct CwxApi {
#define CWX_FIELD(result, name, args) result (*name) args;
    CWX_FUNCTIONS(CWX_FIELD)
#undef CWX_FIELD
    // XIM is optional: core keyboard and Latin-1 text remain available without it.
    char *(*SetIMValues)(CwxIM, ...);
    char *(*GetIMValues)(CwxIM, ...);
    char *(*SetICValues)(CwxIC, ...);
    char *(*GetICValues)(CwxIC, ...);
    void *(*VaCreateNestedList)(int, ...);
    char *(*utf8ResetIC)(CwxIC);
    char *(*SetLocaleModifiers)(const char *);
    CwxIM (*OpenIM)(CwxDisplay *, void *, char *, char *);
    int (*CloseIM)(CwxIM);
    CwxIC (*CreateIC)(CwxIM, ...);
    void (*DestroyIC)(CwxIC);
    void (*SetICFocus)(CwxIC);
    void (*UnsetICFocus)(CwxIC);
    int (*FilterEvent)(CwxEvent *, CwxWindow);
    int (*utf8LookupString)(CwxIC, CwxKeyEvent *, char *, int, CwxKeySym *, int *);
} CwxApi;
#endif
