// SDL reports the system colour scheme. The high-contrast and motion
// settings need a small platform-specific query. These calls are only
// made on startup and preference changes, not for each paint.
enum { UI_HIGH_CONTRAST = 1, UI_REDUCED_MOTION = 2 };

#if defined(_WIN32)
#include <shellapi.h>

static HWND native_hwnd(Host *h) {
    return sdl.GetPointerProperty(sdl.GetWindowProperties(h->window), "SDL.window.win32.hwnd", NULL);
}

static wchar_t *wide(const char *text) {
    int count = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, -1, NULL, 0);
    if (!count) return NULL;
    wchar_t *out = calloc((size_t)count, sizeof(wchar_t));
    if (!out) return NULL;
    if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, -1, out, count)) {
        free(out);
        return NULL;
    }
    return out;
}

static int preference_flags(void) {
    HIGHCONTRASTW contrast = {0};
    contrast.cbSize = sizeof(contrast);
    BOOL animations = TRUE;
    int flags = 0;
    if (SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(contrast), &contrast, 0) &&
        (contrast.dwFlags & HCF_HIGHCONTRASTON)) flags |= UI_HIGH_CONTRAST;
    if (SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animations, 0) && !animations)
        flags |= UI_REDUCED_MOTION;
    return flags;
}

static NOTIFYICONDATAW notification_icon(Host *h) {
    NOTIFYICONDATAW icon = {0};
    icon.cbSize = sizeof(icon);
    icon.hWnd = native_hwnd(h);
    icon.uID = 0x43545549;
    return icon;
}

static void clear_notification(Host *h) {
    if (!h->notifying) return;
    NOTIFYICONDATAW icon = notification_icon(h);
    Shell_NotifyIconW(NIM_DELETE, &icon);
    h->notifying = false;
}

static int notify_platform(Host *h, const char *title, const char *message) {
    NOTIFYICONDATAW icon = notification_icon(h);
    if (!icon.hWnd) return fail("No HWND for notification");
    wchar_t *a = wide(title), *b = wide(message);
    if (!a || !b || wcslen(a) >= sizeof(icon.szInfoTitle) / sizeof(*a) ||
        wcslen(b) >= sizeof(icon.szInfo) / sizeof(*b)) {
        free(a);
        free(b);
        return fail("Invalid or oversized Windows notification");
    }
    memcpy(icon.szInfoTitle, a, (wcslen(a) + 1) * sizeof(*a));
    memcpy(icon.szInfo, b, (wcslen(b) + 1) * sizeof(*b));
    free(a);
    free(b);
    icon.uFlags = NIF_INFO | NIF_ICON;
    icon.dwInfoFlags = NIIF_INFO;
    icon.hIcon = LoadIconW(NULL, MAKEINTRESOURCEW(32512));
    if (!Shell_NotifyIconW(h->notifying ? NIM_MODIFY : NIM_ADD, &icon)) return fail("Shell notification failed");
    h->notifying = true;
    return 1;
}

#elif defined(__APPLE__)
// SDL has already initialized AppKit. Calling the public Objective-C runtime
// keeps the bridge compilable by a C11 compiler, without an Objective-C target.
typedef void *Obj;
static struct {
    Obj (*get)(const char *);
    Obj (*sel)(const char *);
    void (*send)(void);
    Obj (*new_class)(Obj, const char *, size_t);
    bool (*add)(Obj, Obj, void (*)(void), const char *);
    void (*register_class)(Obj);
} objc;
static bool load_objc(void) {
    if (objc.get) return true;
    Library lib = open_library("/usr/lib/libobjc.A.dylib");
    if (!lib) return false;
#define UI_OBJC(member, symbol) do { \
    void *ptr = UI_SYMBOL(lib, #symbol); \
    if (!ptr) { memset(&objc, 0, sizeof(objc)); UI_UNLOAD(lib); return false; } \
    memcpy(&objc.member, &ptr, sizeof(ptr)); \
} while (0)
    UI_OBJC(get, objc_getClass);
    UI_OBJC(sel, sel_registerName);
    UI_OBJC(send, objc_msgSend);
    UI_OBJC(new_class, objc_allocateClassPair);
    UI_OBJC(add, class_addMethod);
    UI_OBJC(register_class, objc_registerClassPair);
#undef UI_OBJC
    return true;
}
static Obj get_object(Obj object, const char *method) {
    return ((Obj (*)(Obj, Obj))objc.send)(object, objc.sel(method));
}
static void set_object(Obj object, const char *method, Obj value) {
    ((void (*)(Obj, Obj, Obj))objc.send)(object, objc.sel(method), value);
}
static void send_void(Obj object, const char *method) {
    ((void (*)(Obj, Obj))objc.send)(object, objc.sel(method));
}
static Obj ns_string(const char *value) {
    return ((Obj (*)(Obj, Obj, const char *))objc.send)(objc.get("NSString"), objc.sel("stringWithUTF8String:"), value);
}
static bool get_bool(Obj object, const char *method) {
    Obj selector = objc.sel(method);
    if (!((bool (*)(Obj, Obj, Obj))objc.send)(object, objc.sel("respondsToSelector:"), selector)) return false;
    return ((bool (*)(Obj, Obj))objc.send)(object, selector);
}
static int preference_flags(void) {
    if (!load_objc()) return 0;
    Obj workspace = get_object(objc.get("NSWorkspace"), "sharedWorkspace");
    int flags = 0;
    if (get_bool(workspace, "accessibilityDisplayShouldIncreaseContrast")) flags |= UI_HIGH_CONTRAST;
    if (get_bool(workspace, "accessibilityDisplayShouldReduceMotion")) flags |= UI_REDUCED_MOTION;
    return flags;
}
static int notify_platform(Host *h, const char *title, const char *message) {
    (void)h;
    if (!load_objc()) return fail("Objective-C runtime unavailable");
    Obj pool = get_object(objc.get("NSAutoreleasePool"), "new");
    Obj bundle = get_object(objc.get("NSBundle"), "mainBundle");
    // Command-line programs may lack the bundle identity required by macOS.
    Obj center = get_object(bundle, "bundleIdentifier") ?
        get_object(objc.get("NSUserNotificationCenter"), "defaultUserNotificationCenter") : NULL;
    Obj note = get_object(objc.get("NSUserNotification"), "new");
    if (center && note) {
        set_object(note, "setTitle:", ns_string(title));
        set_object(note, "setInformativeText:", ns_string(message));
        set_object(center, "deliverNotification:", note);
    }
    send_void(note, "release");
    send_void(pool, "drain");
    return (center && note) || fail("Native notifications require an application bundle");
}
static void clear_notification(Host *h) { (void)h; }

#else
// Query only schemas and keys that actually exist. GSettings aborts when
// asked to construct a missing schema, common on minimal desktops and CI.
static int desktop_setting(Library gio, const char *schema, const char *key, int fallback) {
    void *(*source)(void) = UI_SYMBOL(gio, "g_settings_schema_source_get_default");
    void *(*lookup_schema)(void *, const char *, int) = UI_SYMBOL(gio, "g_settings_schema_source_lookup");
    int (*has)(void *, const char *) = UI_SYMBOL(gio, "g_settings_schema_has_key");
    void *(*create)(void *, void *, const char *) = UI_SYMBOL(gio, "g_settings_new_full");
    int (*read_boolean)(void *, const char *) = UI_SYMBOL(gio, "g_settings_get_boolean");
    void (*drop_schema)(void *) = UI_SYMBOL(gio, "g_settings_schema_unref");
    void (*unref)(void *) = UI_SYMBOL(gio, "g_object_unref");
    if (!source || !lookup_schema || !has || !create || !read_boolean || !drop_schema || !unref) return fallback;
    void *schemas = source();
    if (!schemas) return fallback;
    void *definition = lookup_schema(schemas, schema, 1);
    if (!definition) return fallback;
    int result = fallback;
    if (has(definition, key)) {
        void *settings = create(definition, NULL, NULL);
        if (settings) { result = read_boolean(settings, key); unref(settings); }
    }
    drop_schema(definition);
    return result;
}

static int preference_flags(void) {
    static Library gio;
    if (!gio) gio = open_library("libgio-2.0.so.0");
    const char *theme = getenv("GTK_THEME");
    int flags = theme && strstr(theme, "HighContrast") ? UI_HIGH_CONTRAST : 0;
    if (gio) {
        if (desktop_setting(gio, "org.gnome.desktop.a11y.interface", "high-contrast", 0))
            flags |= UI_HIGH_CONTRAST;
        if (!desktop_setting(gio, "org.gnome.desktop.interface", "enable-animations", 1))
            flags |= UI_REDUCED_MOTION;
    }
    return flags;
}
static int notify_platform(Host *h, const char *title, const char *message) {
    static Library lib;
    if (!lib) lib = open_library("libnotify.so.4");
    if (!lib) return fail("libnotify is unavailable");
    int (*init)(const char *) = UI_SYMBOL(lib, "notify_init");
    void *(*create)(const char *, const char *, const char *) = UI_SYMBOL(lib, "notify_notification_new");
    int (*show)(void *, void *) = UI_SYMBOL(lib, "notify_notification_show");
    void (*unref)(void *) = UI_SYMBOL(lib, "g_object_unref");
    char *(*escape)(const char *, ptrdiff_t) = UI_SYMBOL(lib, "g_markup_escape_text");
    void (*release)(void *) = UI_SYMBOL(lib, "g_free");
    if (!init || !create || !show || !unref || !escape || !release ||
        !init(sdl.GetWindowTitle(h->window))) return fail("Desktop notification service unavailable");
    char *body = escape(message, -1);
    void *note = create(title, body, NULL);
    release(body);
    if (!note) return fail("Cannot create desktop notification");
    int ok = show(note, NULL);
    unref(note);
    return ok || fail("Notification service rejected request");
}
static void clear_notification(Host *h) { (void)h; }
#endif

int carrot_ui_preferences(uint32_t id) { return lookup(id) ? preference_flags() : 0; }

int carrot_ui_notify(uint32_t id, const char *title, const char *message) {
    Host *h = lookup(id);
    return h && notify_platform(h, title, message);
}
