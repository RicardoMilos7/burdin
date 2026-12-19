// Preferred layout scale from authoritative XSETTINGS/Xft resources only.
// Physical monitor millimeters and EDID are deliberately not guessed into a UI
// scale. A screen-wide setting cannot invent per-output compositor preferences.
#ifndef CARROT_WINDOW_X11_SCALE_H
#define CARROT_WINDOW_X11_SCALE_H
#define CWX_SETTINGS_MAX ((size_t)1024 * 1024)
static uint32_t cwx_setting_u32(const unsigned char *p, int order) {
    if (!order) return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | p[3];
}
static int cwx_setting_name(const unsigned char *text, size_t length) {
    int first = 1;
    if (!length || text[length - 1] == '/') return 0;
    for (size_t i = 0; i < length; ++i) {
        unsigned c = text[i];
        if (c == '/') { if (first) return 0; first = 1; continue; }
        if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '_' || (!first && c >= '0' && c <= '9'))) return 0;
        first = 0;
    }
    return 1;
}
// -1 malformed, 0 valid without usable preferred-scale keys, 1 complete value.
static int cwx_settings_scale(const unsigned char *bytes, size_t length, double *out) {
    if (!bytes || length < 12 || length > CWX_SETTINGS_MAX || bytes[0] > 1) return -1;
    int order = bytes[0]; uint32_t count = cwx_setting_u32(bytes + 8, order);
    if (count > 4096) return -1;
    size_t at = 12; int window = 0, dpi = 0, saw_window = 0, saw_dpi = 0;
    for (uint32_t i = 0; i < count; ++i) {
        if (length - at < 4) return -1;
        unsigned type = bytes[at];
        size_t name_length = order ? ((size_t)bytes[at + 2] << 8) | bytes[at + 3] : bytes[at + 2] | ((size_t)bytes[at + 3] << 8);
        at += 4;
        if (name_length > length - at || !cwx_setting_name(bytes + at, name_length)) return -1;
        int is_window = name_length == strlen("Gdk/WindowScalingFactor") && !memcmp(bytes + at, "Gdk/WindowScalingFactor", name_length);
        int is_dpi = name_length == strlen("Xft/DPI") && !memcmp(bytes + at, "Xft/DPI", name_length);
        at = (at + name_length + 3) & ~(size_t)3;
        if (at > length || length - at < 4) return -1;
        at += 4; // last-change serial; parse all settings before applying any
        if (type == 0) {
            if (length - at < 4) return -1;
            int32_t value = (int32_t)cwx_setting_u32(bytes + at, order); at += 4;
            if (is_window) { if (saw_window++) return -1; if (value >= 1 && value <= 16) window = value; }
            if (is_dpi) { if (saw_dpi++) return -1; if (value >= 24 * 1024 && value <= 1536 * 1024) dpi = value; }
        } else if (type == 1) {
            if (length - at < 4) return -1;
            size_t n = cwx_setting_u32(bytes + at, order); at += 4;
            if (n > length - at) return -1;
            at = (at + n + 3) & ~(size_t)3;
            if (at > length) return -1;
        } else if (type == 2) { if (length - at < 8) return -1; at += 8; }
        else return -1;
    }
    if (at != length) return -1;
    if (window) { *out = window; return 1; }
    if (dpi) { *out = (double)dpi / (96.0 * 1024.0); return 1; }
    return 0;
}
static double cwx_resource_scale(const unsigned char *bytes, size_t length) {
    if (!bytes || length > CWX_SETTINGS_MAX) return 0.0;
    size_t at = 0; double preferred = 0.0;
    while (at < length) {
        size_t end = at; while (end < length && bytes[end] != '\n') ++end;
        size_t p = at; while (p < end && (bytes[p] == ' ' || bytes[p] == '\t')) ++p;
        if (end - p >= 8 && !memcmp(bytes + p, "Xft.dpi", 7)) {
            p += 7; while (p < end && (bytes[p] == ' ' || bytes[p] == '\t')) ++p;
            if (p < end && bytes[p++] == ':') {
                while (p < end && (bytes[p] == ' ' || bytes[p] == '\t')) ++p;
                double value = 0.0, place = 0.1; unsigned digits = 0;
                while (p < end && bytes[p] >= '0' && bytes[p] <= '9' && digits < 6) { value = value * 10.0 + bytes[p++] - '0'; ++digits; }
                if (p < end && bytes[p] == '.') { ++p; while (p < end && bytes[p] >= '0' && bytes[p] <= '9') { value += (bytes[p++] - '0') * place; place *= 0.1; } }
                while (p < end && (bytes[p] == ' ' || bytes[p] == '\t' || bytes[p] == '\r')) ++p;
                if (digits && p == end && value >= 24.0 && value <= 1536.0) preferred = value / 96.0;
            }
        }
        at = end < length ? end + 1 : end;
    }
    return preferred;
}
static int cwx_scale_round(double logical, double scale) {
    double value = logical * scale;
    if (!(value > 0.0 && value <= 32768.0)) return -1;
    int rounded = (int)(value + 0.5); return rounded ? rounded : 1;
}
static int cwx_scale_window(CwxLoop *loop, CwxHost *host, const CwConfig *config) {
    host->scale = loop->preferred_scale > 0.0 ? loop->preferred_scale : 1.0;
    host->resizable = (config->flags & 2) != 0;
    host->logical_min_width = config->min_width; host->logical_min_height = config->min_height;
    host->logical_max_width = config->max_width; host->logical_max_height = config->max_height;
    host->width = cwx_scale_round(config->width, host->scale); host->height = cwx_scale_round(config->height, host->scale);
    host->min_width = config->min_width ? cwx_scale_round(config->min_width, host->scale) : 0;
    host->min_height = config->min_height ? cwx_scale_round(config->min_height, host->scale) : 0;
    host->max_width = config->max_width ? cwx_scale_round(config->max_width, host->scale) : 0;
    host->max_height = config->max_height ? cwx_scale_round(config->max_height, host->scale) : 0;
    if (host->width < 1 || host->height < 1 || host->min_width < 0 || host->min_height < 0 || host->max_width < 0 || host->max_height < 0)
        return cw_fail("Scaled X11 geometry exceeds the native physical extent budget");
    return 1;
}
static void cwx_scale_request(CwxLoop *loop, CwxHost *host, double scale) {
    if (!host->window || scale == host->pending_scale || (scale == host->scale && !host->pending_scale)) return;
    double old = host->scale > 0.0 ? host->scale : 1.0;
    int width = cwx_scale_round((double)host->width / old, scale), height = cwx_scale_round((double)host->height / old, scale);
    int min_w = host->logical_min_width ? cwx_scale_round(host->logical_min_width, scale) : 0;
    int min_h = host->logical_min_height ? cwx_scale_round(host->logical_min_height, scale) : 0;
    int max_w = host->logical_max_width ? cwx_scale_round(host->logical_max_width, scale) : 0;
    int max_h = host->logical_max_height ? cwx_scale_round(host->logical_max_height, scale) : 0;
    if (width < 1 || height < 1 || min_w < 0 || min_h < 0 || max_w < 0 || max_h < 0) {
        loop->text_failed = 1; cw_fail("Preferred X11 scale exceeds native geometry limits"); return;
    }
    CwxSizeHints hints = {0}; hints.flags = 16L | 32L;
    hints.min_width = min_w ? min_w : 1; hints.min_height = min_h ? min_h : 1;
    hints.max_width = max_w ? max_w : 32768; hints.max_height = max_h ? max_h : 32768;
    if (!host->resizable) { hints.min_width = hints.max_width = width; hints.min_height = hints.max_height = height; }
    loop->api.SetWMNormalHints(loop->display, host->window, &hints);
    host->min_width = min_w; host->min_height = min_h; host->max_width = max_w; host->max_height = max_h;
    int in_flight = host->pending_scale > 0.0;
    host->pending_scale = scale;
    // Do not announce a guessed framebuffer size before native ConfigureNotify.
    // A previous scale request may still be queued at the window manager even
    // when the latest preference rounds back to our current size: send the
    // compensating resize and ignore ConfigureNotify from older requests.
    if (width == host->width && height == host->height && !in_flight) {
        host->scale_serial = 0;
        cwx_scale_configure(loop, host, width, height, 0);
    } else {
        host->scale_serial = loop->api.NextRequest(loop->display);
        loop->api.ResizeWindow(loop->display, host->window, (unsigned)width, (unsigned)height);
    }
}
static void cwx_scale_configure(CwxLoop *loop, CwxHost *host, int width, int height, unsigned long serial) {
    if (!host->pending_scale || width <= 0 || height <= 0 || width > 32768 || height > 32768) return;
    // Xlib extends protocol request serials to unsigned long. Use modular order
    // so old queued events cannot acknowledge a newer preferred-scale request.
    if (host->scale_serial && serial - host->scale_serial > ULONG_MAX / 2) return;
    host->scale = host->pending_scale; host->pending_scale = 0.0; host->scale_serial = 0;
    if (!cwx_queue(loop, (CwEvent){.window = host->token, .kind = CW_SCALE, .a = width, .b = height, .x = host->scale})) loop->text_failed = 1;
}
static void cwx_scale_subscribe(CwxLoop *loop) {
    // Root MANAGER notifications are selected before lookup. Revalidate after
    // subscription rather than locking the server: a conforming replacement
    // cannot be missed, including a destroyed/reused settings-window XID.
    for (unsigned attempt = 0; attempt < 4; ++attempt) {
        CwxWindow owner = loop->api.GetSelectionOwner(loop->display, loop->settings_selection);
        if (owner) {
            long mask = 131072L | 4194304L;
            CwxHost *host = cwx_find(loop, owner); if (host) mask |= host->event_mask;
            if (owner == loop->root) mask |= loop->root_mask;
            loop->api.SelectInput(loop->display, owner, mask);
        }
        loop->api.Sync(loop->display, 0);
        CwxWindow after = loop->api.GetSelectionOwner(loop->display, loop->settings_selection);
        if (owner == after) { loop->settings_owner = owner; return; }
    }
    // Churning managers are retried on their already-subscribed root MANAGER
    // message. Do not retain a stale owner or manufacture a new scale.
    loop->settings_owner = 0;
}
static int cwx_scale_property(CwxLoop *loop, CwxWindow owner, CwxAtom property, CwxAtom expected, unsigned char **bytes, unsigned long *length) {
    CwxAtom actual = 0; int format = 0; unsigned long after = 0;
    *bytes = NULL; *length = 0;
    int ok = loop->api.GetWindowProperty(loop->display, owner, property, 0, CWX_SETTINGS_MAX / 4, 0, expected,
                                         &actual, &format, length, &after, bytes) == 0;
    return ok && actual == expected && format == 8 && !after && *length <= CWX_SETTINGS_MAX;
}
static void cwx_scale_refresh(CwxLoop *loop, int subscribe) {
    CwxWindow previous_owner = loop->settings_owner;
    int prior_error = loop->trapped_error;
    if (subscribe) cwx_scale_subscribe(loop);
    double preferred = 0.0;
    int malformed = 0;
    if (loop->settings_owner) {
        unsigned char *bytes = NULL; unsigned long length = 0;
        if (cwx_scale_property(loop, loop->settings_owner, loop->settings_property, loop->settings_property, &bytes, &length))
            malformed = cwx_settings_scale(bytes, (size_t)length, &preferred) < 0;
        if (bytes) loop->api.Free(bytes);
    }
    if (!preferred && !malformed) {
        unsigned char *bytes = NULL; unsigned long length = 0;
        if (cwx_scale_property(loop, loop->root, loop->resource_property, 31, &bytes, &length)) preferred = cwx_resource_scale(bytes, (size_t)length);
        if (bytes) loop->api.Free(bytes);
    }
    loop->api.Sync(loop->display, 0);
    // The settings-owner window is allowed to disappear at any point. Its
    // BadWindow is not a failure of the application's own native windows.
    if (!prior_error && loop->trapped_error == 3) loop->trapped_error = 0;
    if (malformed && previous_owner == loop->settings_owner) return;
    if (!(preferred >= 0.25 && preferred <= 16.0)) preferred = 1.0;
    if (loop->preferred_scale == preferred) return;
    loop->preferred_scale = preferred;
    for (CwxHost *host = loop->hosts; host; host = host->next) cwx_scale_request(loop, host, preferred);
}
static void cwx_scale_open(CwxLoop *loop) {
    loop->preferred_scale = 1.0;
    cwx_begin(loop);
    char name[64]; snprintf(name, sizeof(name), "_XSETTINGS_S%d", loop->screen);
    loop->settings_selection = loop->api.InternAtom(loop->display, name, 0);
    loop->settings_property = loop->api.InternAtom(loop->display, "_XSETTINGS_SETTINGS", 0);
    loop->settings_manager = loop->api.InternAtom(loop->display, "MANAGER", 0);
    loop->resource_property = loop->api.InternAtom(loop->display, "RESOURCE_MANAGER", 0);
    loop->root_mask = 131072L | 4194304L;
    loop->api.SelectInput(loop->display, loop->root, loop->root_mask);
    cwx_scale_refresh(loop, 1);
    (void)cwx_end(loop);
}
static int cwx_scale_event(CwxLoop *loop, CwxEvent *event) {
    if (!loop->settings_selection) return 0;
    int update = 0, subscribe = 0, consumed = 1;
    if (event->type == 33 && event->client.window == loop->root && event->client.format == 32 && event->client.message_type == loop->settings_manager &&
        (CwxAtom)event->client.data.l[1] == loop->settings_selection) update = subscribe = 1;
    else if (event->type == 28 && ((event->property.window == loop->root && event->property.atom == loop->resource_property) ||
             (event->property.window == loop->settings_owner && event->property.atom == loop->settings_property))) update = 1;
    else if (event->type == 17 && event->destroy.window == loop->settings_owner) { update = subscribe = 1; consumed = cwx_find(loop, event->destroy.window) == NULL; }
    if (!update) return 0;
    cwx_scale_refresh(loop, subscribe);
    return consumed;
}
#endif
