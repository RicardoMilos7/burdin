// File-drop gestures belong to one live host. SDL owns each incoming
// path only until the next pump. Copy it into an arena before polling.
enum { DROP_MAX_PATHS = 256, DROP_MAX_BYTES = 1024 * 1024 };

struct DropBatch {
    size_t count, used, capacity;
    uint32_t offsets[DROP_MAX_PATHS];
    char paths[];
};

// Borrowed by the typed adapter only until the next pump or host close.
// Both the pending and the delivered allocation are owned by their host.
static Host *current_drop;

static void clear_drop(Host *h) {
    if (current_drop == h) current_drop = NULL;
    free(h->drop);
    h->drop = NULL;
    h->drop_stage = DROP_IDLE;
}

const char *carrot_ui_event_drop_path(size_t index) {
    if (!current_drop || index >= current_drop->drop->count) return NULL;
    const DropBatch *batch = current_drop->drop;
    return batch->paths + batch->offsets[index];
}

static bool append_drop(Host *h, const char *path) {
    DropBatch *batch = h->drop;
    if (!path || (batch && batch->count == DROP_MAX_PATHS)) return false;
    const size_t used = batch ? batch->used : 0;
    const size_t available = DROP_MAX_BYTES - used;
    size_t length = 0;
    // Stop on NUL or at the byte limit without reading past either.
    while (length < available && path[length]) ++length;
    if (!length || length == available) return false;
    const size_t needed = used + length + 1;
    const bool first = !batch;
    size_t capacity = first ? 256 : batch->capacity;
    while (capacity < needed) capacity *= 2;
    if (first || batch->capacity != capacity) {
        batch = realloc(batch, sizeof(*batch) + capacity);
        if (!batch) return false;
        if (first) batch->count = 0;
        batch->capacity = capacity;
        h->drop = batch;
    }
    batch->offsets[batch->count++] = (uint32_t)used;
    memcpy(batch->paths + used, path, length + 1);
    batch->used = needed;
    return true;
}

static uint32_t file_drop_event(Host *h, const HostEvent *event, double *out) {
    if (sdl.GetWindowFromID(h->id) != h->window) {
        clear_drop(h);
        return 1;
    }
    switch (event->window.type) {
    case UI_DROP_BEGIN:
        clear_drop(h);
        h->drop_stage = DROP_ACTIVE;
        return 1;
    case UI_DROP_COMPLETE:
        if (!h->drop) {
            h->drop_stage = DROP_IDLE;
            return 1;
        }
        current_drop = h;
        h->drop_stage = DROP_IDLE;
        out[1] = (double)h->drop->count;
        return UI_DROP_FILES;
    default: // UI_DROP_FILE
        if (h->drop_stage == DROP_IDLE) return UI_DROP_FILE;
        if (h->drop_stage == DROP_ACTIVE && !append_drop(h, event->drop.data)) {
            clear_drop(h);
            // Suppress the rest of this gesture, not just its prefix.
            h->drop_stage = DROP_REJECTED;
        }
        return 1;
    }
}

// Preview is optional per live native window, independent of batch collection.
// No polling or operating-system acceptance behavior changes when enabled.
void carrot_ui_enable_drop_preview(uint32_t id) {
    Host *h = lookup(id);
    if (!h || h->drop_preview || sdl.GetWindowFromID(id) != h->window) return;
    uint64_t flags = sdl.GetWindowFlags(h->window);
    h->drop_preview = true;
    h->preview_hidden = (flags & UI_HIDDEN) != 0;
    h->preview_minimized = (flags & UI_MINIMIZED) != 0;
}

static uint32_t drop_preview_position(Host *h, const HostEvent *event, double *out) {
    if (!h->drop_preview || h->preview_hidden || h->preview_minimized ||
        sdl.GetWindowFromID(h->id) != h->window) return 1;
    if (sdl.GetWindowFlags(h->window) & (UI_HIDDEN | UI_MINIMIZED)) return 1;
    double x = event->drop.x;
    double y = event->drop.y;
    double density = sdl.GetWindowPixelDensity(h->window);
    double scale = sdl.GetWindowDisplayScale(h->window);
    if (!isfinite(x) || !isfinite(y) || !(density > 0) || !isfinite(density) ||
        !(scale > 0) || !isfinite(scale)) return 1;
    // Match the ordinary pointer path: first physical pixels, then logical.
    out[1] = x * density;
    out[2] = y * density;
    out[5] = scale;
    return UI_DROP_POSITION;
}
