// Build replacements off-screen, then atomically replace the installed menu.
// On Linux the bar is in the Carrot client area. All three ports deliver
// DesktopAction.Command IDs; accelerators work even with submenus closed.
#include "host_keyboard.h"

typedef struct Shortcut {
    struct Shortcut *next;
    uint32_t symbol, mods, command;
} Shortcut;

struct NativeMenu {
    Shortcut *keys;
#ifdef _WIN32
    HMENU root, section;
#elif defined(__APPLE__)
    Obj root, section;
#endif
};

#ifdef _WIN32
#include <commctrl.h>
static struct {
    BOOL (WINAPI *install)(HWND, SUBCLASSPROC, UINT_PTR, DWORD_PTR);
    BOOL (WINAPI *remove)(HWND, SUBCLASSPROC, UINT_PTR);
    LRESULT (WINAPI *next)(HWND, UINT, WPARAM, LPARAM);
} menu_hooks;

static bool load_menu_hooks(void) {
    if (menu_hooks.install) return true;
    Library lib = open_library("comctl32.dll");
    if (!lib) return false;
#define MENU_PROC(field, symbol) do { \
    FARPROC f = UI_SYMBOL(lib, #symbol); \
    if (!f) { memset(&menu_hooks, 0, sizeof(menu_hooks)); UI_UNLOAD(lib); return false; } \
    memcpy(&menu_hooks.field, &f, sizeof(f)); \
} while (0)
    MENU_PROC(install, SetWindowSubclass);
    MENU_PROC(remove, RemoveWindowSubclass);
    MENU_PROC(next, DefSubclassProc);
#undef MENU_PROC
    return true;
}

static LRESULT CALLBACK menu_proc(HWND window, UINT message, WPARAM w, LPARAM l, UINT_PTR key, DWORD_PTR token) {
    (void)key;
    if (message == WM_COMMAND && !l && !HIWORD(w) && LOWORD(w)) {
        post((uint32_t)token, UI_COMMAND, LOWORD(w), 0, NULL);
        return 0;
    }
    return menu_hooks.next(window, message, w, l);
}
#elif defined(__APPLE__)
static Obj menu_target, main_menu;
static void menu_chosen(Obj target, Obj method, Obj sender) {
    (void)target;
    (void)method;
    uintptr_t value = ((uintptr_t (*)(Obj, Obj))objc.send)(sender, objc.sel("tag"));
    post((uint32_t)(value >> 32), UI_COMMAND, (uint32_t)value, 0, NULL);
}
static Obj app_object(void) { return get_object(objc.get("NSApplication"), "sharedApplication"); }
static bool init_mac_menus(void) {
    if (menu_target) return true;
    if (!load_objc()) return false;
    Obj cls = objc.new_class(objc.get("NSObject"), "CarrotDesktopMenuTarget", 0);
    if (!cls || !objc.add(cls, objc.sel("carrotCommand:"), (void (*)(void))menu_chosen, "v@:@")) return false;
    objc.register_class(cls);
    menu_target = get_object(cls, "new");
    main_menu = get_object(get_object(app_object(), "mainMenu"), "retain");
    return menu_target != NULL;
}
static void mac_action(Obj item, const char *method, uintptr_t number) {
    ((void (*)(Obj, Obj, uintptr_t))objc.send)(item, objc.sel(method), number);
}
static Obj mac_item(const char *title, Obj action, const char *key) {
    Obj item = get_object(objc.get("NSMenuItem"), "alloc");
    return ((Obj (*)(Obj, Obj, Obj, Obj, Obj))objc.send)(item, objc.sel("initWithTitle:action:keyEquivalent:"),
                                                        ns_string(title), action, ns_string(key));
}
#endif

static void destroy_menu(NativeMenu *menu) {
    if (!menu) return;
#ifdef _WIN32
    if (menu->root) DestroyMenu(menu->root);
#elif defined(__APPLE__)
    send_void(menu->root, "release");
#endif
    while (menu->keys) {
        Shortcut *next = menu->keys->next;
        free(menu->keys);
        menu->keys = next;
    }
    free(menu);
}

static void focus_menu(Host *h) {
#ifdef __APPLE__
    if (menu_target) set_object(app_object(), "setMainMenu:", h->menu ? h->menu->root : main_menu);
#else
    (void)h;
#endif
}

static void clear_menu(Host *h) {
    if (h->menu) {
#ifdef _WIN32
        if (h->window) {
            HWND hwnd = native_hwnd(h);
            menu_hooks.remove(hwnd, menu_proc, 1);
            SetMenu(hwnd, NULL);
            DrawMenuBar(hwnd);
        } else {
            // Windows already destroyed the attached menu with its HWND.
            h->menu->root = NULL;
        }
#elif defined(__APPLE__)
        if (get_object(app_object(), "mainMenu") == h->menu->root)
            set_object(app_object(), "setMainMenu:", main_menu);
#endif
    }
    destroy_menu(h->menu);
    destroy_menu(h->pending_menu);
    h->menu = h->pending_menu = NULL;
}

void carrot_ui_menu_clear(uint32_t id) {
    Host *h = lookup(id);
    if (h) clear_menu(h);
}

int carrot_ui_menu_begin(uint32_t id) {
    Host *h = lookup(id);
    if (!h) return 0;
    destroy_menu(h->pending_menu);
    NativeMenu *menu = h->pending_menu = calloc(1, sizeof(*menu));
    if (!menu) return fail("Cannot allocate window menu");
#ifdef _WIN32
    if (!load_menu_hooks() || !(menu->root = CreateMenu())) return fail("Cannot create Windows menu");
#elif defined(__APPLE__)
    if (!init_mac_menus()) return fail("Cannot initialize Cocoa menu");
    menu->root = main_menu ? get_object(main_menu, "copy") : get_object(objc.get("NSMenu"), "new");
    if (!menu->root) return fail("Cannot create Cocoa menu");
#endif
    return 1;
}

int carrot_ui_menu_section(uint32_t id, const char *title) {
    Host *h = lookup(id);
    if (!h || !h->pending_menu) return fail("Menu has not been started");
#ifdef _WIN32
    NativeMenu *menu = h->pending_menu;
    menu->section = CreatePopupMenu();
    wchar_t *text = wide(title);
    bool ok = text && menu->section && AppendMenuW(menu->root, MF_POPUP, (UINT_PTR)menu->section, text);
    free(text);
    if (!ok) {
        if (menu->section) DestroyMenu(menu->section);
        menu->section = NULL;
        return fail("Cannot append Windows submenu");
    }
#elif defined(__APPLE__)
    NativeMenu *menu = h->pending_menu;
    Obj pool = get_object(objc.get("NSAutoreleasePool"), "new");
    Obj item = mac_item(title, NULL, "");
    menu->section = get_object(objc.get("NSMenu"), "new");
    set_object(menu->section, "setTitle:", ns_string(title));
    ((void (*)(Obj, Obj, bool))objc.send)(menu->section, objc.sel("setAutoenablesItems:"), false);
    set_object(item, "setSubmenu:", menu->section);
    set_object(menu->root, "addItem:", item);
    send_void(menu->section, "release");
    send_void(item, "release");
    send_void(pool, "drain");
    if (!item || !menu->section) return fail("Cannot append Cocoa submenu");
#else
    (void)title;
#endif
    return 1;
}

int carrot_ui_menu_item(uint32_t id, const char *label, uint32_t command, uint32_t symbol, uint32_t mods, int enabled) {
    Host *h = lookup(id);
    if (!h || !h->pending_menu || !command || command > 65535) return fail("Invalid window menu item");
    NativeMenu *menu = h->pending_menu;
    if (symbol && ui_menu_key_code(0, symbol) != symbol) return fail("Invalid window menu shortcut");
    bool sdl_shortcut = true;
#ifdef _WIN32
    wchar_t *text = wide(label);
    bool ok = text && menu->section && AppendMenuW(menu->section, MF_STRING | (enabled ? 0 : MF_GRAYED), command, text);
    free(text);
    if (!ok) return fail("Cannot append Windows menu item");
#elif defined(__APPLE__)
    if (!menu->section) return fail("Missing Cocoa submenu");
    Obj pool = get_object(objc.get("NSAutoreleasePool"), "new");
    char key[4];
    sdl_shortcut = !ui_cocoa_key_equivalent(symbol, key);
    Obj item = mac_item(label, objc.sel("carrotCommand:"), key);
    set_object(item, "setTarget:", menu_target);
    mac_action(item, "setTag:", ((uintptr_t)h->token << 32) | command);
    mac_action(item, "setKeyEquivalentModifierMask:", (uintptr_t)mods << 17);
    ((void (*)(Obj, Obj, bool))objc.send)(item, objc.sel("setEnabled:"), !!enabled);
    set_object(menu->section, "addItem:", item);
    send_void(item, "release");
    send_void(pool, "drain");
    if (!item) return fail("Cannot append Cocoa menu item");
#else
    (void)label;
#endif
    if (symbol && enabled && sdl_shortcut) {
        Shortcut *key = malloc(sizeof(*key));
        if (!key) return fail("Cannot allocate menu shortcut");
        *key = (Shortcut){menu->keys, symbol, mods, command};
        menu->keys = key;
    }
    return 1;
}

int carrot_ui_menu_commit(uint32_t id) {
    Host *h = lookup(id);
    if (!h || !h->pending_menu) return fail("No pending menu");
#ifdef _WIN32
    HWND hwnd = native_hwnd(h);
    if (!hwnd || !menu_hooks.install(hwnd, menu_proc, 1, h->token)) return fail("Cannot route Windows commands");
    if (!SetMenu(hwnd, h->pending_menu->root)) {
        if (!h->menu) menu_hooks.remove(hwnd, menu_proc, 1);
        return fail("Cannot install Windows menu");
    }
    DrawMenuBar(hwnd);
#endif
    NativeMenu *previous = h->menu;
    h->menu = h->pending_menu;
    h->pending_menu = NULL;
    if (sdl.GetWindowFlags(h->window) & UI_FOCUSED) focus_menu(h);
    destroy_menu(previous);
    return 1;
}

static bool menu_key(Host *h, HostEvent *ev, double *out) {
    if (!h->menu || h->children || ev->key.repeat) return false;
    uint32_t bits = ev->key.mod;
    uint32_t mods = ((bits & 3) ? 1 : 0) | ((bits & 0xC0) ? 2 : 0) |
                    ((bits & 0x300) ? 4 : 0) | ((bits & 0xC00) ? 8 : 0);
    uint32_t symbol = ui_menu_key_code(ev->key.scan, ev->key.key);
    if (!symbol) return false;
    for (Shortcut *key = h->menu->keys; key; key = key->next) {
        if (key->symbol == symbol && key->mods == mods) {
            out[1] = key->command;
            return true;
        }
    }
    return false;
}
