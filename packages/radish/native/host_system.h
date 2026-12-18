// Clipboard allocations are owned by SDL until transferred to the caller.
// The caller copies bytes and releases them with carrot_ui_free, never libc.
void carrot_ui_free(void *memory) { sdl.free(memory); }

int carrot_ui_set_text(uint32_t id, const char *text) {
    return lookup(id) && (sdl.SetClipboardText(text) || sdl_error());
}

char *carrot_ui_text(uint32_t id) {
    if (!lookup(id)) return NULL;
    char *value = sdl.GetClipboardText();
    if (!value) sdl_error();
    return value;
}

#ifdef _WIN32
// SDL converts a BMP file to/from CF_DIB for the native Windows clipboard.
#define UI_IMAGE_TYPE "image/bmp"
#else
#define UI_IMAGE_TYPE "image/png"
#endif

typedef struct {
    size_t size;
    uint8_t bytes[];
} ClipboardImage;

static const void *clipboard_data(void *data, const char *mime, size_t *size) {
    ClipboardImage *image = data;
    if (strcmp(mime, UI_IMAGE_TYPE)) { *size = 0; return NULL; }
    *size = image->size;
    return image->bytes;
}

int carrot_ui_set_image(uint32_t id, const uint8_t *bytes, size_t size) {
    if (!lookup(id)) return 0;
    if (!bytes || !size || size > 256u * 1024 * 1024) return fail("Clipboard image exceeds 256 MiB or is empty");
    ClipboardImage *image = malloc(sizeof(*image) + size);
    if (!image) return fail("Cannot allocate clipboard image");
    image->size = size;
    memcpy(image->bytes, bytes, size);
    const char *mime = UI_IMAGE_TYPE;
    // With a valid video subsystem and these arguments, SDL takes ownership
    // of userdata even if a platform operation subsequently fails.
    return sdl.SetClipboardData(clipboard_data, free, image, &mime, 1) || sdl_error();
}

uint8_t *carrot_ui_image(uint32_t id, size_t *size) {
    if (!lookup(id)) return NULL;
    uint8_t *data = sdl.GetClipboardData(UI_IMAGE_TYPE, size);
    if (!data || !*size || *size > 256u * 1024 * 1024) {
        sdl.free(data);
        fail("No supported clipboard image or image exceeds 256 MiB");
        return NULL;
    }
    return data;
}

int carrot_ui_message(uint32_t id, uint32_t style, const char *title, const char *body) {
    Host *h = lookup(id);
    return h && (sdl.ShowSimpleMessageBox(style, title, body, h->window) || sdl_error());
}

typedef struct {
    uint32_t token, request;
    bool multiple;
    DialogFilter filters[];
} Dialog;

typedef enum { DIALOG_OPEN, DIALOG_SAVE, DIALOG_FOLDER, DIALOG_OPEN_MULTIPLE } DialogKind;

static void files_selected(Dialog *d, const char *const *paths) {
    if (!paths) {
        const char *error = sdl.GetError();
        post(d->token, UI_DIALOG_FILES, d->request, 2, error && *error ? error : "File chooser failed");
    } else if (!paths[0]) {
        post(d->token, UI_DIALOG_FILES, d->request, 0, NULL);
    } else {
        DropBatch *batch = NULL;
        for (size_t i = 0; paths[i]; ++i) {
            if (i == DROP_MAX_PATHS || !append_path(&batch, paths[i], true)) {
                free(batch);
                post(d->token, UI_DIALOG_FILES, d->request, 2,
                     "Could not copy the full selection: paths must be UTF-8, at most 256 paths and 1 MiB");
                return;
            }
        }
        post_payload(d->token, UI_DIALOG_FILES, d->request, 1, NULL, (double)batch->count, batch);
    }
}

static void file_selected(void *userdata, const char *const *paths, int filter) {
    (void)filter;
    Dialog *d = userdata;
    // SDL owns the path strings only until this callback returns.
    if (d->multiple) files_selected(d, paths);
    else if (!paths) post(d->token, UI_DIALOG_RESULT, d->request, 2, sdl.GetError());
    else if (!paths[0]) post(d->token, UI_DIALOG_RESULT, d->request, 0, NULL);
    else post(d->token, UI_DIALOG_RESULT, d->request, 1, paths[0]);
    free(d);
}

// Read the private label\0pattern\0 encoding from our own bounded copy.
// FileFilter.new already checks extension grammar and UTF-8 labels.
static const char *dialog_field(const char **cursor, size_t *remaining) {
    const char *start = *cursor;
    const char *end = memchr(start, '\0', *remaining);
    if (!end || end == start || end - start > 255) return NULL;
    *cursor = end + 1;
    *remaining -= (size_t)(end - start) + 1;
    return start;
}

static int show_dialog(uint32_t id, uint32_t request, DialogKind kind, const char *location,
                       const uint8_t *data, size_t size, size_t count) {
    Host *h = lookup(id);
    if (!h) return 0;
    if (kind == DIALOG_FOLDER && !sdl.ShowOpenFolderDialog) {
        fail("SDL does not provide a folder picker");
        return -1; // Unsupported, rather than a failed launch.
    }
    // No pointer into the caller may escape this call. The filter table,
    // strings and optional starting path share one callback-owned allocation.
    if (!location || count > 32 || size < count * 4 || size > count * 512 || (size && !data))
        return fail("Invalid file dialog arguments");
    size_t fixed = sizeof(Dialog) + count * sizeof(DialogFilter) + size;
    size_t length = strlen(location);
    if (length >= SIZE_MAX - fixed) return fail("Path is too long");
    Dialog *d = malloc(fixed + length + 1);
    if (!d) return fail("Cannot allocate file dialog");
    d->token = h->token;
    d->request = request;
    d->multiple = kind == DIALOG_OPEN_MULTIPLE;
    char *payload = (char *)(d + 1) + count * sizeof(DialogFilter);
    if (size) memcpy(payload, data, size);
    memcpy(payload + size, location, length + 1);
    const char *start = length ? payload + size : NULL;
    const char *cursor = payload;
    size_t remaining = size;
    for (size_t i = 0; i < count; ++i) {
        d->filters[i].name = dialog_field(&cursor, &remaining);
        d->filters[i].pattern = dialog_field(&cursor, &remaining);
        if (!d->filters[i].name || !d->filters[i].pattern) goto invalid;
    }
    if (remaining) goto invalid;
    const DialogFilter *filters = count ? d->filters : NULL;
    // SDL uses the XDG desktop portal first on Linux, with Zenity fallback.
    // The callback can run synchronously on failure. Never touch d afterward.
    switch (kind) {
    case DIALOG_FOLDER:
        sdl.ShowOpenFolderDialog(file_selected, d, h->window, start, false);
        break;
    case DIALOG_SAVE:
        sdl.ShowSaveFileDialog(file_selected, d, h->window, filters, (int)count, start);
        break;
    case DIALOG_OPEN:
    case DIALOG_OPEN_MULTIPLE:
        sdl.ShowOpenFileDialog(file_selected, d, h->window, filters, (int)count, start, d->multiple);
        break;
    }
    return 1;
invalid:
    free(d);
    return fail("Malformed file dialog filters");
}

int carrot_ui_open_multiple(uint32_t id, uint32_t request, const char *location,
                            const uint8_t *filters, size_t size, size_t count) {
    return show_dialog(id, request, DIALOG_OPEN_MULTIPLE, location, filters, size, count);
}

int carrot_ui_folder_dialog(uint32_t id, uint32_t request, const char *location) {
    return show_dialog(id, request, DIALOG_FOLDER, location, NULL, 0, 0);
}

int carrot_ui_filtered_dialog(uint32_t id, uint32_t request, int save, const char *location,
                              const uint8_t *data, size_t size, size_t count) {
    return show_dialog(id, request, save ? DIALOG_SAVE : DIALOG_OPEN, location, data, size, count);
}

int carrot_ui_file_dialog(uint32_t id, uint32_t request, int save, const char *location) {
    return carrot_ui_filtered_dialog(id, request, save, location, NULL, 0, 0);
}

struct MenuItem {
    struct MenuItem *next;
    TrayEntry *entry;
    uint32_t token, command, item_id;
    bool checkable, enabled;
};

static void tray_selected(void *userdata, TrayEntry *entry) {
    MenuItem *item = userdata;
    if (item->entry == entry && item->enabled) post(item->token, UI_COMMAND, item->command, 0, NULL);
}

static void clear_tray(Host *h) {
    if (h->tray) sdl.DestroyTray(h->tray);
    h->tray = NULL;
    h->tray_menu = NULL;
    while (h->tray_actions) {
        MenuItem *next = h->tray_actions->next;
        free(h->tray_actions);
        h->tray_actions = next;
    }
}

void carrot_ui_hide_tray(uint32_t id) {
    Host *h = lookup(id);
    if (h) clear_tray(h);
}

static Surface *tray_surface(const uint8_t *rgba, size_t length, int w, int height) {
    if (!rgba || w < 1 || height < 1 || w > 1024 || height > 1024 || length != (size_t)w * height * 4) {
        fail("Expected a non-empty RGBA8 tray icon no larger than 1024x1024");
        return NULL;
    }
    Surface *surface = sdl.CreateSurfaceFrom(w, height, UI_RGBA32, (void *)rgba, w * 4);
    if (!surface) sdl_error();
    return surface;
}

int carrot_ui_tray(uint32_t id, const char *tip, const uint8_t *rgba, size_t length, int w, int height) {
    Host *h = lookup(id);
    if (!h) return 0;
    Surface *surface = tray_surface(rgba, length, w, height);
    if (!surface) return 0;
    Tray *tray = sdl.CreateTray(surface, tip);
    sdl.DestroySurface(surface);
    if (!tray) return sdl_error();
    TrayMenu *menu = sdl.CreateTrayMenu(tray);
    if (!menu) {
        sdl_error();
        sdl.DestroyTray(tray);
        return 0;
    }
    clear_tray(h);
    h->tray = tray;
    h->tray_menu = menu;
    return 1;
}

static Host *live_tray_for_update(uint32_t id) {
    if (!sdl.IsMainThread || !sdl.IsMainThread()) {
        fail("Update the tray on the desktop thread");
        return NULL;
    }
    Host *h = lookup(id);
    if (!h) return NULL;
    if (sdl.GetWindowFromID(id) != h->window) {
        fail("Window closed or unknown");
        return NULL;
    }
    if (!h->tray) {
        fail("No system tray icon");
        return NULL;
    }
    return h;
}

int carrot_ui_set_tray_icon(uint32_t id, const uint8_t *rgba, size_t length, int w, int height) {
    Host *h = live_tray_for_update(id);
    if (!h) return 0;
    if (!sdl.SetTrayIcon) {
        fail("This SDL build does not provide a tray icon setter");
        return -1;
    }
    Surface *surface = tray_surface(rgba, length, w, height);
    if (!surface) return 0;
    // SDL uses the surface during the call. No Radish menu state is touched.
    sdl.SetTrayIcon(h->tray, surface);
    sdl.DestroySurface(surface);
    return 1;
}

int carrot_ui_set_tray_tooltip(uint32_t id, const char *tip) {
    Host *h = live_tray_for_update(id);
    if (!h) return 0;
    if (!tip) return fail("Expected tray tooltip text");
    if (!sdl.SetTrayTooltip) {
        fail("This SDL build does not provide a tray tooltip setter");
        return -1;
    }
    sdl.SetTrayTooltip(h->tray, tip);
    return 1;
}

static bool tray_label(const char *label) {
    if (!label) return false;
    bool ink = false;
    for (const unsigned char *p = (const unsigned char *)label; *p; ++p) {
        if (*p == '\n' || *p == '\r' || *p == '\t') return false;
        if (*p > ' ' && *p != 127) ink = true;
    }
    return ink;
}

static MenuItem **tray_slot(Host *host, uint32_t item_id) {
    MenuItem **slot = &host->tray_actions;
    while (*slot && (*slot)->item_id != item_id) slot = &(*slot)->next;
    return slot;
}

static int add_tray_item(uint32_t id, uint32_t item_id, const char *label, uint32_t command, int enabled, int checked) {
    if (!command || command > 65535 || !tray_label(label)) return fail("Invalid tray label or command ID");
    Host *h = lookup(id);
    if (!h || !h->tray_menu) return fail("No system tray menu");
    if (item_id && *tray_slot(h, item_id)) return fail("Tray item ID is already in use");
    MenuItem *item = malloc(sizeof(*item));
    if (!item) return fail("Cannot allocate tray action");
    uint32_t flags = checked < 0 ? 1u : 2u; // BUTTON or CHECKBOX; SDL toggles checkboxes on activation
    if (!enabled) flags |= 0x80000000u;
    if (checked > 0) flags |= 0x40000000u;
    TrayEntry *entry = sdl.InsertTrayEntryAt(h->tray_menu, -1, label, flags);
    if (!entry) {
        free(item);
        return sdl_error();
    }
    item->token = h->token;
    item->command = command;
    item->entry = entry;
    item->item_id = item_id;
    item->checkable = checked >= 0;
    item->enabled = enabled != 0;
    item->next = h->tray_actions;
    h->tray_actions = item;
    sdl.SetTrayEntryCallback(entry, tray_selected, item);
    return 1;
}

int carrot_ui_tray_item(uint32_t id, const char *label, uint32_t command, int enabled) {
    return add_tray_item(id, 0, label, command, enabled, -1);
}

int carrot_ui_add_tray_item(uint32_t id, uint32_t item_id, const char *label, uint32_t command, int enabled, int checked) {
    if (!item_id || item_id > 65535 || checked < -1 || checked > 1) return fail("Invalid tray item ID or kind");
    return add_tray_item(id, item_id, label, command, enabled, checked);
}

int carrot_ui_update_tray_item(uint32_t id, uint32_t item_id, const char *label, int enabled, int checked) {
    if (!item_id || item_id > 65535 || checked < -1 || checked > 1 || !tray_label(label))
        return fail("Invalid tray label, item ID or kind");
    Host *h = lookup(id);
    MenuItem *item = h ? *tray_slot(h, item_id) : NULL;
    if (!item) return fail("No tray item with this ID");
    if (checked >= 0 && !item->checkable) return fail("Only a tray checkbox can be checked");
    if (!sdl.SetTrayEntryLabel || !sdl.SetTrayEntryEnabled || (checked >= 0 && !sdl.SetTrayEntryChecked))
        return fail("This SDL build does not support updating tray entries");
    item->enabled = enabled != 0;
    sdl.SetTrayEntryLabel(item->entry, label);
    sdl.SetTrayEntryEnabled(item->entry, item->enabled);
    if (checked >= 0) sdl.SetTrayEntryChecked(item->entry, checked != 0);
    return 1;
}

int carrot_ui_remove_tray_item(uint32_t id, uint32_t item_id) {
    if (!item_id || item_id > 65535) return fail("Invalid tray item ID");
    Host *h = lookup(id);
    MenuItem **slot = h ? tray_slot(h, item_id) : NULL;
    if (!slot || !*slot) return fail("No tray item with this ID");
    if (!sdl.RemoveTrayEntry) return fail("This SDL build does not support removing tray entries");
    MenuItem *item = *slot;
    *slot = item->next;
    sdl.SetTrayEntryCallback(item->entry, NULL, NULL);
    sdl.RemoveTrayEntry(item->entry);
    free(item);
    return 1;
}
