// The stable subset of the SDL 3.2 C ABI used by the desktop driver.
// No SDL, toolkit or display headers are required to build a headless client.
// tests/native_host.c can be compiled with -DCARROT_CHECK_SDL_ABI to check
// the declarations below against the upstream development headers.
#ifndef CARROT_UI_SDL_ABI_H
#define CARROT_UI_SDL_ABI_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct SDL_Window Window;
#ifdef CARROT_CHECK_SDL_ABI
#include <SDL3/SDL_dialog.h>
#else
// SDL retains these pointers until the dialog callback, unlike the
// temporary arguments of an ordinary synchronous service.
struct SDL_DialogFileFilter { const char *name, *pattern; };
#endif
typedef struct SDL_DialogFileFilter DialogFilter;
typedef struct SDL_Mutex Mutex;
typedef struct SDL_Surface Surface;
typedef struct SDL_Cursor Cursor;
typedef struct SDL_Tray Tray;
typedef struct SDL_TrayMenu TrayMenu;
typedef struct SDL_TrayEntry TrayEntry;
typedef struct { int x, y, w, h; } SRect;
typedef struct { int x, y; } HitPoint;
typedef int (*WindowHitTest)(Window *, const HitPoint *, void *);
typedef struct { uint32_t type, reserved; uint64_t time; uint32_t id; } EventPrefix;
// Spell out the common prefix: nesting EventPrefix would add tail padding.
#define UI_EVENT_PREFIX uint32_t type, reserved; uint64_t time; uint32_t id
typedef union {
    uint8_t bytes[128];
    EventPrefix window;
    struct { UI_EVENT_PREFIX; uint32_t which, scan, key; uint16_t mod, raw; bool down, repeat; } key;
    struct { UI_EVENT_PREFIX; const char *text; int32_t start, length; } edit;
    struct { UI_EVENT_PREFIX; uint32_t which, state; float x, y; } motion;
    struct { UI_EVENT_PREFIX; uint32_t which; uint8_t button; bool down; uint8_t clicks, pad; float x, y; } button;
    struct { UI_EVENT_PREFIX; uint32_t which; float x, y; uint32_t direction; float mouse_x, mouse_y; } wheel;
    struct { UI_EVENT_PREFIX; float x, y; const char *source, *data; } drop;
} HostEvent;
#undef UI_EVENT_PREFIX

enum {
    UI_QUIT = 0x100, UI_THEME = 0x108, UI_SHOWN_EVENT = 0x202, UI_HIDDEN_EVENT = 0x203,
    UI_EXPOSED = 0x204, UI_MOVED = 0x205,
    UI_RESIZED = 0x206, UI_PIXELS = 0x207, UI_METAL_PIXELS = 0x208,
    UI_MINIMIZE = 0x209, UI_MAXIMIZE = 0x20a, UI_RESTORED = 0x20b, UI_ENTER = 0x20c, UI_LEAVE = 0x20d,
    UI_FOCUS = 0x20e, UI_BLUR = 0x20f, UI_CLOSE = 0x210, UI_SCALE = 0x214,
    UI_ENTER_FULLSCREEN = 0x217, UI_LEAVE_FULLSCREEN = 0x218, UI_DESTROYED = 0x219,
    UI_KEYDOWN = 0x300, UI_KEYUP = 0x301, UI_PREEDIT = 0x302, UI_TEXT = 0x303,
    UI_MOVE = 0x400, UI_DOWN = 0x401, UI_UP = 0x402, UI_SCROLL = 0x403,
    UI_DROP_FILE = 0x1000, UI_DROP_TEXT = 0x1001, UI_DROP_BEGIN = 0x1002, UI_DROP_COMPLETE = 0x1003,
    UI_DROP_POSITION = 0x1004,
    UI_VIDEO = 0x20, UI_FULLSCREEN = 1, UI_HIDDEN = 8, UI_BORDERLESS = 0x10, UI_RESIZABLE = 0x20,
    UI_MINIMIZED = 0x40, UI_MAXIMIZED = 0x80,
    UI_FOCUSED = 0x200, UI_HIDPI = 0x2000, UI_ALWAYS_ON_TOP = 0x10000, UI_DARK = 2,
#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    UI_RGBA32 = 0x16462004
#else
    UI_RGBA32 = 0x16762004
#endif
};

typedef void (*FileSelection)(void *, const char *const *, int);
typedef const void *(*ClipboardProvider)(void *, const char *, size_t *);
typedef void (*ClipboardCleanup)(void *);
typedef void (*TrayCallback)(void *, TrayEntry *);

#define UI_SDL_FUNCTIONS(F) \
    F(int, GetVersion, (void)) \
    F(const char *, GetError, (void)) \
    F(void, SetMainReady, (void)) \
    F(bool, IsMainThread, (void)) \
    F(bool, InitSubSystem, (uint32_t)) \
    F(void, QuitSubSystem, (uint32_t)) \
    F(Window *, CreateWindow, (const char *, int, int, uint64_t)) \
    F(void, DestroyWindow, (Window *)) \
    F(uint32_t, GetWindowID, (Window *)) \
    F(Window *, GetWindowFromID, (uint32_t)) \
    F(uint64_t, GetWindowFlags, (Window *)) \
    F(uint32_t, GetWindowProperties, (Window *)) \
    F(void *, GetPointerProperty, (uint32_t, const char *, void *)) \
    F(int64_t, GetNumberProperty, (uint32_t, const char *, int64_t)) \
    F(bool, GetWindowSizeInPixels, (Window *, int *, int *)) \
    F(bool, GetWindowSize, (Window *, int *, int *)) \
    F(bool, GetWindowPosition, (Window *, int *, int *)) \
    F(bool, GetWindowBordersSize, (Window *, int *, int *, int *, int *)) \
    F(bool, SetWindowPosition, (Window *, int, int)) \
    F(bool, MaximizeWindow, (Window *)) \
    F(uint32_t, GetDisplayForRect, (const SRect *)) \
    F(bool, GetDisplayUsableBounds, (uint32_t, SRect *)) \
    F(float, GetWindowDisplayScale, (Window *)) \
    F(float, GetWindowPixelDensity, (Window *)) \
    F(bool, SetWindowTitle, (Window *, const char *)) \
    F(bool, SetWindowParent, (Window *, Window *)) \
    F(bool, SetWindowModal, (Window *, bool)) \
    F(bool, ShowWindow, (Window *)) \
    F(bool, StartTextInput, (Window *)) \
    F(bool, StopTextInput, (Window *)) \
    F(bool, SetTextInputArea, (Window *, const SRect *, int)) \
    F(int, GetSystemTheme, (void)) \
    F(const char *, GetWindowTitle, (Window *)) \
    F(Mutex *, CreateMutex, (void)) \
    F(void, LockMutex, (Mutex *)) \
    F(void, UnlockMutex, (Mutex *)) \
    F(uint32_t, RegisterEvents, (int)) \
    F(bool, PushEvent, (HostEvent *)) \
    F(bool, WaitEventTimeout, (HostEvent *, int32_t)) \
    F(bool, PollEvent, (HostEvent *)) \
    F(Surface *, GetWindowSurface, (Window *)) \
    F(Surface *, CreateSurfaceFrom, (int, int, uint32_t, void *, int)) \
    F(bool, SetSurfaceBlendMode, (Surface *, uint32_t)) \
    F(bool, BlitSurface, (Surface *, const SRect *, Surface *, const SRect *)) \
    F(void, DestroySurface, (Surface *)) \
    F(bool, UpdateWindowSurface, (Window *)) \
    F(bool, SetClipboardText, (const char *)) \
    F(char *, GetClipboardText, (void)) \
    F(bool, SetClipboardData, (ClipboardProvider, ClipboardCleanup, void *, const char **, size_t)) \
    F(void *, GetClipboardData, (const char *, size_t *)) \
    F(void, ShowOpenFileDialog, (FileSelection, void *, Window *, const DialogFilter *, int, const char *, bool)) \
    F(void, ShowSaveFileDialog, (FileSelection, void *, Window *, const DialogFilter *, int, const char *)) \
    F(bool, ShowSimpleMessageBox, (uint32_t, const char *, const char *, Window *)) \
    F(Tray *, CreateTray, (Surface *, const char *)) \
    F(TrayMenu *, CreateTrayMenu, (Tray *)) \
    F(TrayEntry *, InsertTrayEntryAt, (TrayMenu *, int, const char *, uint32_t)) \
    F(void, SetTrayEntryCallback, (TrayEntry *, TrayCallback, void *)) \
    F(void, DestroyTray, (Tray *)) \
    F(void, free, (void *))

// Window controls are independent of SDL host initialization. SDL can be
// built with reduced capabilities and still provide the historical API.
#define UI_SDL_WINDOW_FUNCTIONS(F) \
    F(void, SetTrayIcon, (Tray *, Surface *)) \
    F(void, SetTrayTooltip, (Tray *, const char *)) \
    F(void, RemoveTrayEntry, (TrayEntry *)) \
    F(void, SetTrayEntryLabel, (TrayEntry *, const char *)) \
    F(void, SetTrayEntryEnabled, (TrayEntry *, bool)) \
    F(void, SetTrayEntryChecked, (TrayEntry *, bool)) \
    F(const char *, GetCurrentVideoDriver, (void)) \
    F(bool, SetWindowSize, (Window *, int, int)) \
    F(bool, SetWindowMinimumSize, (Window *, int, int)) \
    F(bool, SetWindowMaximumSize, (Window *, int, int)) \
    F(bool, SetWindowFullscreen, (Window *, bool)) \
    F(bool, MinimizeWindow, (Window *)) \
    F(bool, RestoreWindow, (Window *)) \
    F(bool, RaiseWindow, (Window *)) \
    F(bool, SetWindowAlwaysOnTop, (Window *, bool)) \
    F(bool, SetWindowBordered, (Window *, bool)) \
    F(bool, SetWindowIcon, (Window *, Surface *)) \
    F(bool, SetWindowHitTest, (Window *, WindowHitTest, void *)) \
    F(Cursor *, CreateSystemCursor, (int)) \
    F(Cursor *, GetDefaultCursor, (void)) \
    F(Cursor *, GetCursor, (void)) \
    F(Window *, GetMouseFocus, (void)) \
    F(bool, SetCursor, (Cursor *)) \
    F(void, DestroyCursor, (Cursor *))

#ifdef __APPLE__
#define UI_SDL_METAL(F) \
    F(void *, Metal_CreateView, (Window *)) \
    F(void *, Metal_GetLayer, (void *)) \
    F(void, Metal_DestroyView, (void *))
#else
#define UI_SDL_METAL(F)
#endif

#define UI_DECLARE(result, name, parameters) result (*name) parameters;
typedef struct {
    UI_SDL_FUNCTIONS(UI_DECLARE)
    UI_SDL_METAL(UI_DECLARE)
    UI_SDL_WINDOW_FUNCTIONS(UI_DECLARE)
    // Some SDL builds expose only the file dialogs. Do not require this
    // symbol to initialize the rest of the desktop API.
    UI_DECLARE(void, ShowOpenFolderDialog, (FileSelection, void *, Window *, const char *, bool))
} Sdl;
#undef UI_DECLARE
#endif
