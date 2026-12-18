// Deterministic transport/pixel/event tests. No display server or SDL needed.
#define _POSIX_C_SOURCE 200809L
#include "../native/carrot_window.c"
#include <assert.h>
#include <locale.h>

static unsigned destroyed;
static CwConfig captured;
static CwEvent fake_event;
static int fake_pending;
static void *fake_create(void *state, const CwConfig *config) {
    (void)state; captured = *config;
    int *window = malloc(sizeof(*window)); assert(window); *window = config->width; return window;
}
static void fake_destroy(void *state, void *window) { (void)state; ++destroyed; free(window); }
static void fake_close(void *state) { (void)state; }
static int fake_metrics(void *state, void *window, CwMetrics *out) {
    (void)state; out->width = *(int *)window; out->height = 8; out->x = -20;
    out->y = 7; out->scale = 1.5; out->visible = 1; return 1;
}
static int fake_native(void *state, void *window, uint64_t out[4]) {
    (void)state; (void)window; out[0] = 123; out[1] = 456; return 1;
}
static int fake_title(void *state, void *window, const char *title) {
    (void)state; (void)window; return *title == 'x';
}
static int fake_size(void *state, void *window, int width, int height) {
    (void)state; (void)height; *(int *)window = width; return 1;
}
static int fake_visible(void *state, void *window, int visible) { (void)state; (void)window; return visible == 0; }
static int fake_present(void *state, void *window, int width, int height, const uint8_t *rgba, size_t length) {
    (void)state; (void)window; (void)width; (void)height; (void)rgba; return length == 4;
}
static int fake_poll(void *state, CwEvent *out) {
    (void)state; if (!fake_pending) return 0; *out = fake_event; fake_pending = 0; return 1;
}
static const CwBackend fake_api = {
    .capabilities = CW_CAP_LIFECYCLE | CW_CAP_SOFTWARE,
    .close = fake_close, .create = fake_create, .destroy = fake_destroy,
    .metrics = fake_metrics, .native = fake_native, .title = fake_title, .size = fake_size,
    .visible = fake_visible, .present = fake_present, .poll = fake_poll,
};
static unsigned minimize_calls;
static unsigned mode_calls;
static int last_mode_action, last_mode_enabled;
static int fake_manage(void *state, void *window, int action, int a, int b) {
    (void)state;
    if (action == 6) return 1;
    if (action == 2 || action == 3) { // fullscreen / maximize
        assert((a == 0 || a == 1) && !b && *(int *)window == 6);
        last_mode_action = action;
        last_mode_enabled = a;
        ++mode_calls;
        return 1;
    }
    assert(action == CW_MANAGE_MINIMIZE && !a && !b && *(int *)window == 6);
    ++minimize_calls;
    return 1;
}
static unsigned rumble_calls;
static int fake_rumble_supported(void *state, void *window, uint32_t id) {
    (void)state;
    return *(int *)window == 6 && id == 41;
}
static int fake_rumble(void *state, void *window, uint32_t id, uint16_t low, uint16_t high, uint32_t ms) {
    if (!fake_rumble_supported(state, window, id)) return 0;
    assert((low == 65535 && high == 11000 && ms == 2000) || (!low && !high && !ms));
    ++rumble_calls;
    return 1;
}
static uint64_t fake_loop(void) {
    CwLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    loop->token = cw_token(); loop->owner = &cw_thread; loop->api = &fake_api;
    loop->next = cw_loops; cw_loops = loop; ++cw_loop_count; return loop->token;
}
static void registry_tests(void) {
    assert(!carrot_window_supported(0)); assert(!carrot_window_open(0));
    uint64_t loop = fake_loop(), other = fake_loop();
#if defined(__linux__)
    // Refuse implicit locale mutation once any native owner exists.
    const char *locale = setlocale(LC_CTYPE, NULL);
    assert(!carrot_window_x11_text_locale()); assert(!strcmp(locale, setlocale(LC_CTYPE, NULL)));
#endif
    int config[9] = {4, 8, 6, 2, 20, 40, -7, 9, 7};
    assert(!carrot_window_create(loop, "", config, 8));
    config[0] = 0; assert(!carrot_window_create(loop, "", config, 9)); config[0] = 4;
    config[8] = 128; assert(!carrot_window_create(loop, "", config, 9));
    config[8] = CW_INITIAL_FULLSCREEN | 16 | 7; assert(!carrot_window_create(loop, "", config, 9));
    config[8] = 16 | 4; assert(!carrot_window_create(loop, "", config, 9));
    config[8] = 16 | 32 | 7;
    config[4] = 2; assert(!carrot_window_create(loop, "", config, 9)); config[4] = 20;
    uint64_t first = carrot_window_create(loop, "first", config, 9);
    assert(captured.flags == (16u | 32u | 7u));
    config[8] = CW_INITIAL_FULLSCREEN | 6;
    uint64_t second = carrot_window_create(loop, "second", config, 9);
    assert(first && second && first != second); assert(captured.width == 6);
    assert(captured.token == second && captured.x == -7 && captured.y == 9);
    assert(captured.flags == (CW_INITIAL_FULLSCREEN | 6u));
    assert(carrot_window_capabilities(loop) == (CW_CAP_LIFECYCLE | CW_CAP_SOFTWARE));
    assert(!carrot_window_gamepad_rumble_supported(loop, first, 41));
    assert(!carrot_window_gamepad_rumble(loop, first, 41, 1, 1, 100));
    assert(carrot_window_gamepad_rumble_supported(other, first, 41) < 0);
    assert(carrot_window_gamepad_rumble(other, first, 41, 1, 1, 100) < 0);
    assert(!carrot_window_manage(loop, first, CW_MANAGE_MINIMIZE, 0, 0)); // no native management hook
    CwBackend haptics = fake_api;
    haptics.manage = fake_manage;
    haptics.gamepad_rumble_supported = fake_rumble_supported;
    haptics.gamepad_rumble = fake_rumble;
    cw_loop(loop)->api = &haptics;
    assert(carrot_window_gamepad_rumble_supported(loop, first, 41) == 1);
    assert(!carrot_window_gamepad_rumble_supported(loop, first, 42) && !rumble_calls);
    assert(carrot_window_gamepad_rumble(loop, first, 41, 1, 1, 2001) < 0);
    assert(carrot_window_gamepad_rumble(loop, first, 41, 1, 1, 0) < 0);
    assert(carrot_window_gamepad_rumble(loop, first, 41, 0, 0, 1) < 0 && !rumble_calls);
    assert(carrot_window_gamepad_rumble(loop, first, 41, 65535, 11000, 2000) == 1);
    assert(carrot_window_gamepad_rumble(loop, first, 41, 0, 0, 0) == 1 && rumble_calls == 2);
    assert(!carrot_window_manage(other, first, CW_MANAGE_MINIMIZE, 0, 0));
    assert(!carrot_window_manage(loop, first, CW_MANAGE_MINIMIZE, 1, 0));
    assert(!carrot_window_manage(loop, first, CW_MANAGE_MINIMIZE, 0, -1));
    assert(!carrot_window_manage(loop, first, CW_MANAGE_DECORATIONS + 1, 0, 0));
    assert(carrot_window_manage(loop, second, 6, (int)(uint32_t)first, (int)(first >> 32)));
    assert(!carrot_window_manage(loop, first, CW_MANAGE_MINIMIZE, 0, 0));
    assert(!carrot_window_manage(loop, second, CW_MANAGE_MINIMIZE, 0, 0) && !minimize_calls);
    assert(carrot_window_manage(loop, second, 6, 0, 0));
    assert(carrot_window_manage(loop, first, CW_MANAGE_MINIMIZE, 0, 0) && minimize_calls == 1);
    assert(!carrot_window_manage(other, first, 2, 1, 0)); // never dispatch to the foreign id
    assert(!carrot_window_manage(loop, first, 2, 2, 0));  // no exclusive mode in this ABI
    assert(!carrot_window_manage(loop, first, 3, -1, 0) && !mode_calls);
    for (int action = 2; action <= 3; ++action) {
        assert(carrot_window_manage(loop, first, action, 1, 0) && last_mode_action == action && last_mode_enabled);
        assert(carrot_window_manage(loop, first, action, 0, 0) && last_mode_action == action && !last_mode_enabled);
    }
    assert(mode_calls == 4);
    cw_loop(loop)->api = &fake_api;
    uint64_t handles[4]; assert(carrot_window_handles(loop, first, handles));
    assert(handles[0] == 123 && handles[1] == 456 && handles[2] == 0 && handles[3] == 0);
    assert(!carrot_window_handles(other, first, handles));
    double metrics[7]; assert(carrot_window_metrics(loop, first, metrics));
    assert(metrics[0] == 6 && metrics[2] == -20 && metrics[3] == 7 && metrics[4] == 1.5);
    assert(!carrot_window_metrics(other, first, metrics)); // foreign owner
    int32_t work_area[CW_WORK_AREA_COORDS] = {1, 2, 3, 4};
    const int32_t empty_area[CW_WORK_AREA_COORDS] = {0};
    assert(carrot_window_monitor_work_area(loop, first, work_area, 3) == CW_WORK_AREA_ERROR);
    assert(work_area[0] == 1 && work_area[3] == 4); // invalid capacity, no writes
    assert(carrot_window_monitor_work_area(loop, first, work_area, CW_WORK_AREA_COORDS) == CW_WORK_AREA_UNSUPPORTED);
    assert(memcmp(work_area, empty_area, sizeof(work_area)) == 0);
    work_area[2] = 3;
    assert(carrot_window_monitor_work_area(other, first, work_area, CW_WORK_AREA_COORDS) == CW_WORK_AREA_ERROR);
    assert(memcmp(work_area, empty_area, sizeof(work_area)) == 0);
    double screen_area[CW_WORK_AREA_COORDS] = {1.0, 2.0, 3.0, 4.0};
    const double empty_screen_area[CW_WORK_AREA_COORDS] = {0.0};
    assert(carrot_window_appkit_screen_work_area(loop, first, screen_area, 3) == CW_WORK_AREA_ERROR);
    assert(screen_area[0] == 1.0 && screen_area[3] == 4.0);
    assert(carrot_window_appkit_screen_work_area(loop, first, screen_area, CW_WORK_AREA_COORDS) == CW_WORK_AREA_UNSUPPORTED);
    assert(memcmp(screen_area, empty_screen_area, sizeof(screen_area)) == 0);
    screen_area[1] = -7.5;
    assert(carrot_window_appkit_screen_work_area(other, first, screen_area, CW_WORK_AREA_COORDS) == CW_WORK_AREA_ERROR);
    assert(memcmp(screen_area, empty_screen_area, sizeof(screen_area)) == 0);
    assert(carrot_window_title(loop, first, "x")); assert(!carrot_window_title(loop, first, NULL));
    assert(!carrot_window_size(loop, first, 0, 3)); assert(carrot_window_size(loop, first, 10, 3));
    assert(carrot_window_visible(loop, first, 0));
    uint8_t pixel[4] = {1, 2, 3, 255};
    assert(carrot_window_present(loop, first, 1, 1, pixel, 4));
    assert(!carrot_window_present(loop, first, 1, 1, pixel, 3));
    assert(!carrot_window_present(loop, first, 32768, 32768, pixel, (size_t)32768 * 32768 * 4));
    int64_t values[8]; double coords[2]; char text[1024];
    assert(carrot_window_poll(loop, values, coords, text, sizeof(text)) == 0);
    fake_event = (CwEvent){0}; fake_event.window = first; fake_event.kind = CW_TEXT;
    memcpy(fake_event.text, "hello", 5); fake_event.length = 5; fake_pending = 1;
    assert(carrot_window_poll(loop, values, coords, text, sizeof(text)) == 1);
    assert((uint64_t)values[0] == first && values[1] == CW_TEXT && values[7] == 5 && !strcmp(text, "hello"));
    assert(carrot_window_poll(loop, values, coords, text, 2) == -1);
    fake_event = (CwEvent){.window = second, .kind = CW_RELATIVE_MOTION, .x = -0.625, .y = 3.125};
    fake_pending = 1;
    assert(carrot_window_poll(loop, values, coords, text, sizeof(text)) == 1);
    assert((uint64_t)values[0] == second && values[1] == CW_RELATIVE_MOTION && !values[7] && !text[0]);
    assert(coords[0] == -0.625 && coords[1] == 3.125);
    fake_event.kind = CW_TEXT;
    fake_event.length = 1024; fake_pending = 1;
    assert(carrot_window_poll(loop, values, coords, text, sizeof(text)) == -1);
    assert(carrot_window_destroy(loop, first)); assert(!carrot_window_destroy(loop, first));
    assert(!carrot_window_metrics(loop, first, metrics)); // retired ID
    work_area[0] = -20;
    assert(carrot_window_monitor_work_area(loop, first, work_area, CW_WORK_AREA_COORDS) == CW_WORK_AREA_ERROR);
    assert(memcmp(work_area, empty_area, sizeof(work_area)) == 0);
    screen_area[2] = 4.25;
    assert(carrot_window_appkit_screen_work_area(loop, first, screen_area, CW_WORK_AREA_COORDS) == CW_WORK_AREA_ERROR);
    assert(memcmp(screen_area, empty_screen_area, sizeof(screen_area)) == 0);
    assert(!carrot_window_manage(loop, first, CW_MANAGE_MINIMIZE, 0, 0) && minimize_calls == 1);
    assert(!carrot_window_manage(loop, first, 2, 1, 0) && mode_calls == 4);
    fake_event.window = first; fake_event.kind = CW_CLOSE; fake_event.length = 0; fake_pending = 1;
    assert(carrot_window_poll(loop, values, coords, text, sizeof(text)) == 0);
    uint64_t replacement = carrot_window_create(loop, "new", config, 9);
    assert(replacement > second && replacement != first);
    CwLoop *native = cw_loop(loop); const void *owner = native->owner; unsigned char foreign;
    native->owner = &foreign; assert(!carrot_window_size(loop, second, 3, 3)); native->owner = owner;
    carrot_window_close(loop); assert(!carrot_window_handles(loop, second, handles));
    carrot_window_close(other); assert(cw_loop_count == 0 && !cw_loops && destroyed == 3);
    uint64_t next = cw_next_token; cw_next_token = INT64_MAX; assert(!cw_token()); cw_next_token = next;
}
#if defined(__linux__)
static void pixel_tests(void) {
    uint8_t rgba[8] = {255, 0, 0, 255, 0, 255, 0, 128};
    unsigned char data[12]; memset(data, 0xAA, sizeof(data));
    CwxImage image = {0}; image.width = 2; image.height = 1; image.data = (char *)data;
    image.bytes_per_line = 12; image.bits_per_pixel = 32;
    image.red_mask = 0xFF0000; image.green_mask = 0x00FF00; image.blue_mask = 0x0000FF;
    assert(cwx_fill(&image, rgba, 2, 1, sizeof(rgba)));
    assert(data[0] == 0 && data[1] == 0 && data[2] == 255 && data[3] == 0);
    assert(data[4] == 0 && data[5] == 128 && data[6] == 0 && data[7] == 0 && data[8] == 0xAA);
    image.byte_order = 1; assert(cwx_fill(&image, rgba, 2, 1, sizeof(rgba)));
    assert(data[0] == 0 && data[1] == 255 && data[2] == 0 && data[3] == 0);
    image.bits_per_pixel = 16; image.bytes_per_line = 4;
    image.red_mask = 0xF800; image.green_mask = 0x07E0; image.blue_mask = 0x001F;
    assert(cwx_fill(&image, rgba, 2, 1, sizeof(rgba))); assert(data[0] == 0xF8 && data[1] == 0);
    image.bits_per_pixel = 24; image.bytes_per_line = 6;
    image.red_mask = 0xFF0000; image.green_mask = 0x00FF00; image.blue_mask = 0x0000FF;
    assert(cwx_fill(&image, rgba, 2, 1, sizeof(rgba))); assert(data[0] == 255 && data[1] == 0 && data[2] == 0);
    image.bytes_per_line = 5; assert(!cwx_fill(&image, rgba, 2, 1, sizeof(rgba)));
    image.bytes_per_line = 6; image.blue_mask = image.red_mask; assert(!cwx_fill(&image, rgba, 2, 1, sizeof(rgba)));
    image.blue_mask = 0x0000FF; image.red_mask = 0xF10000; assert(!cwx_fill(&image, rgba, 2, 1, sizeof(rgba)));
    assert(!cwx_fill(&image, rgba, 2, 1, 7));
}
static int no_pending(CwxDisplay *display) { (void)display; return 0; }
static CwxKeySym key_a(CwxKeyEvent *key, int index) { (void)key; (void)index; return 'a'; }
static int latin1(CwxKeyEvent *key, char *out, int length, CwxKeySym *symbol, void *compose) {
    (void)key; (void)length; (void)symbol; (void)compose; out[0] = (char)0xE9; return 1;
}
static void event_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost first = {.visible = 1}, second = {.visible = 1}; first.window = 42; first.token = 7;
    first.width = 10; first.height = 20; first.next = &second;
    second.window = 43; second.token = 8; loop->hosts = &first;
    loop->protocols = 100; loop->delete_window = 200;
    loop->api.Pending = no_pending; loop->api.LookupKeysym = key_a; loop->api.LookupString = latin1;
    CwxEvent event = {0}; event.client.type = 33; event.client.window = 42;
    event.client.message_type = 100; event.client.format = 32; event.client.data.l[0] = 201;
    cwx_decode(loop, &event); assert(!loop->count);
    event.client.data.l[0] = 200; cwx_decode(loop, &event);
    assert(loop->count == 1 && loop->queue[0].window == 7 && loop->queue[0].kind == CW_CLOSE);
    loop->count = 0;
    event = (CwxEvent){0}; event.configure.type = 22; event.configure.event = 999;
    event.configure.window = 43; event.configure.send_event = 1; event.configure.width = 30; event.configure.height = 40;
    event.configure.x = -12; event.configure.y = 4; cwx_decode(loop, &event);
    assert(loop->count == 2 && loop->queue[0].window == 8 && loop->queue[0].kind == CW_RESIZED);
    assert(loop->queue[1].kind == CW_MOVED && loop->queue[1].a == -12);
    loop->count = 0;
    event = (CwxEvent){0}; event.button.type = 4; event.button.window = 42; event.button.button = 4;
    event.button.state = 1 | 4 | 64; cwx_decode(loop, &event);
    assert(loop->count == 1 && loop->queue[0].kind == CW_WHEEL && loop->queue[0].y == 1);
    assert(loop->queue[0].modifiers == (1 | 2 | 8));
    event.button.type = 5; cwx_decode(loop, &event); assert(loop->count == 1);
    loop->count = 0;
    event = (CwxEvent){0}; event.key.type = 2; event.key.window = 42; event.key.keycode = 38;
    cwx_decode(loop, &event); assert(loop->count == 2);
    assert(loop->queue[0].kind == CW_KEY && loop->queue[0].code == 'a' && loop->queue[0].scan == 38);
    assert(loop->queue[1].kind == CW_TEXT && loop->queue[1].length == 2);
    assert((unsigned char)loop->queue[1].text[0] == 0xC3 && (unsigned char)loop->queue[1].text[1] == 0xA9);
    loop->count = 0;
    event = (CwxEvent){0}; event.destroy.type = 17; event.destroy.event = 999; event.destroy.window = 42;
    cwx_decode(loop, &event); assert(loop->count == 1 && first.window == 0);
    loop->count = CWX_QUEUE; assert(!cwx_queue(loop, (CwEvent){0})); free(loop);
}
static CwxAtom selected_type;
static int selected_format, selected_length, notify_count;
static unsigned char selected_bytes[8192];
static CwxEvent selection_notify;
static CwxWindow selection_owner;
static int record_property(CwxDisplay *display, CwxWindow window, CwxAtom property,
        CwxAtom type, int format, int mode, const unsigned char *data, int count) {
    (void)display; (void)window; (void)property; (void)mode;
    selected_type = type; selected_format = format; selected_length = count;
    if (format == 8 && count) { assert(count <= 8192); memcpy(selected_bytes, data, (size_t)count); }
    return 1;
}
static CwxWindow notify_target;
static int notify_propagate;
static long notify_mask;
static int record_notify(CwxDisplay *display, CwxWindow window, int propagate, long mask, CwxEvent *event) {
    (void)display;
    notify_target = window; notify_propagate = propagate; notify_mask = mask;
    selection_notify = *event; ++notify_count; return 1;
}
static int select_input(CwxDisplay *display, CwxWindow window, long mask) { (void)display; (void)window; (void)mask; return 1; }
static int flush(CwxDisplay *display) { (void)display; return 1; }
static CwxWindow current_owner(CwxDisplay *display, CwxAtom selection) { (void)display; (void)selection; return selection_owner; }
static void clipboard_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost host = {0}; host.window = 42; loop->hosts = &host;
    loop->utf8 = 99; loop->api.ChangeProperty = record_property; loop->api.SendEvent = record_notify;
    loop->api.SelectInput = select_input; loop->api.Flush = flush; loop->api.GetSelectionOwner = current_owner;
    CwxClipboard *clipboard = calloc(1, sizeof(*clipboard)); assert(clipboard); loop->clipboard = clipboard;
    clipboard->selection = 10; clipboard->targets = 11; clipboard->incr = 12; clipboard->text = 13;
    clipboard->owner = &host; clipboard->bytes = malloc(10001); assert(clipboard->bytes);
    memset(clipboard->bytes, 'x', 10000); clipboard->bytes[10000] = 0; clipboard->length = 10000;
    CwxSelectionRequest request = {0}; request.owner = 42; request.requestor = 90;
    request.selection = 10; request.target = 11; request.property = 50;
    cwx_selection_request(loop, &request);
    assert(selected_format == 32 && selected_type == 4 && selected_length == 3);
    assert(selection_notify.type == 31 && selection_notify.selection.requestor == 90 && selection_notify.selection.property == 50);
    request.target = 999; cwx_selection_request(loop, &request); assert(selection_notify.selection.property == 0);
    request.target = 99; cwx_selection_request(loop, &request);
    assert(selected_type == 12 && selected_format == 32 && selected_length == 1 && clipboard->transfers == 1);
    assert(clipboard->sending && clipboard->sending->length == 10000);
    clipboard->bytes[0] = 'y'; // INCR keeps an independent immutable snapshot.
    CwxEvent event = {0}; event.property.type = 28; event.property.window = 90; event.property.atom = 50; event.property.state = 1;
    assert(cwx_clipboard_event(loop, &event));
    assert(selected_type == 99 && selected_format == 8 && selected_length == 8192 && selected_bytes[0] == 'x');
    assert(cwx_clipboard_event(loop, &event)); assert(selected_length == 1808);
    assert(cwx_clipboard_event(loop, &event)); assert(selected_length == 0 && !clipboard->sending && !clipboard->transfers);
    event = (CwxEvent){0}; event.selection_clear.type = 29; event.selection_clear.window = 42; event.selection_clear.selection = 10;
    selection_owner = 42; assert(cwx_clipboard_event(loop, &event)); assert(clipboard->owner == &host);
    selection_owner = 0; assert(cwx_clipboard_event(loop, &event)); assert(!clipboard->owner && !clipboard->bytes);
    assert(notify_count == 3);
    cwx_clipboard_dispose(loop); assert(!loop->clipboard); free(loop);
}
static CwxWindow drop_requestor = 700;
static unsigned drop_destroyed, drop_converted, drop_property_reads;
static CwxAtom drop_property_type;
static int drop_property_format;
static const unsigned char *drop_property_bytes;
static size_t drop_property_length;
static unsigned long drop_property_after;
static CwxWindow drop_create(CwxDisplay *display, CwxWindow parent, int x, int y, unsigned width, unsigned height,
        unsigned border, unsigned long foreground, unsigned long background) {
    (void)display; (void)parent; (void)x; (void)y; (void)border; (void)foreground; (void)background;
    assert(width == 1 && height == 1); return ++drop_requestor;
}
static int drop_destroy(CwxDisplay *display, CwxWindow window) { (void)display; assert(window >= 701); ++drop_destroyed; return 1; }
static int drop_convert(CwxDisplay *display, CwxAtom selection, CwxAtom target, CwxAtom property, CwxWindow requestor, unsigned long time) {
    (void)display; assert(selection == 108 && target == 106 && property == 110 && requestor >= 701 && time == 123); ++drop_converted; return 1;
}
static int drop_read(CwxDisplay *display, CwxWindow window, CwxAtom property, long offset, long maximum, int remove,
        CwxAtom requested, CwxAtom *type, int *format, unsigned long *count, unsigned long *after, unsigned char **bytes) {
    (void)display; assert(window >= 701 && property == 110 && !offset && maximum > 0 && remove && !requested);
    *type = drop_property_type; *format = drop_property_format;
    *count = drop_property_format == 32 ? drop_property_length / sizeof(unsigned long) : drop_property_length;
    *after = drop_property_after; *bytes = NULL;
    if (drop_property_length) { *bytes = malloc(drop_property_length); assert(*bytes); memcpy(*bytes, drop_property_bytes, drop_property_length); }
    ++drop_property_reads; return 0;
}
static int drop_free(void *bytes) { free(bytes); return 0; }
static void drop_payload(CwxAtom type, int format, const void *bytes, size_t length) {
    drop_property_type = type; drop_property_format = format; drop_property_bytes = bytes;
    drop_property_length = length; drop_property_after = 0;
}
static void drop_start(CwxLoop *loop, CwxHost *host) {
    CwxEvent event = {0}; event.client.type = 33; event.client.format = 32; event.client.window = host->window;
    event.client.message_type = 100; event.client.data.l[0] = 90; event.client.data.l[1] = 5L << 24; event.client.data.l[2] = 106;
    assert(cwx_drop_event(loop, &event)); assert(host->drop->accepted);
    event.client.message_type = 104; event.client.data.l[2] = 123;
    assert(cwx_drop_event(loop, &event)); assert(host->drop->pending && host->drop->requestor >= 701 && !host->drop->stage);
}
static CwxEvent drop_selection(CwxWindow requestor) {
    CwxEvent event = {0}; event.selection.type = 31; event.selection.requestor = requestor;
    event.selection.selection = 108; event.selection.target = 106; event.selection.property = 110; return event;
}
static CwxEvent drop_chunk(CwxWindow requestor) {
    CwxEvent event = {0}; event.property.type = 28; event.property.window = requestor; event.property.atom = 110; return event;
}
static void async_drop_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost first = {.window = 42, .token = 7, .visible = 1}, second = {.window = 43, .token = 8, .visible = 1};
    first.next = &second; loop->hosts = &first;
    first.drop = calloc(1, sizeof(*first.drop)); second.drop = calloc(1, sizeof(*second.drop)); assert(first.drop && second.drop);
    CwxDropAtoms atoms = {.enter = 100, .position = 101, .status = 102, .leave = 103, .drop = 104, .finished = 105,
        .uri = 106, .copy = 107, .selection = 108, .types = 109, .property = 110, .incr = 111}; loop->drop_atoms = &atoms;
    loop->api.CreateSimpleWindow = drop_create; loop->api.DestroyWindow = drop_destroy;
    loop->api.SelectInput = select_input; loop->api.ConvertSelection = drop_convert;
    loop->api.GetWindowProperty = drop_read; loop->api.GetSelectionOwner = current_owner; loop->api.Free = drop_free;
    loop->api.SendEvent = record_notify; loop->api.Flush = flush;
    selection_owner = 90; drop_start(loop, &first); CwxWindow old = first.drop->requestor;
    CwEvent out; assert(!cwx_drop_next(loop, &out)); // no wait, recursive pump, or partial BEGIN
    loop->api.Pending = no_pending; loop->api.LookupKeysym = key_a; loop->api.LookupString = latin1;
    CwxEvent key = {0}; key.key.type = 2; key.key.window = 42; key.key.keycode = 38;
    cwx_decode(loop, &key); assert(loop->count == 2 && loop->queue[0].kind == CW_KEY && first.drop->pending); loop->count = 0;
    const char normal[] = "file:///first%20path\nfile:///second%0Aline\n";
    drop_payload(106, 8, normal, sizeof(normal) - 1); CwxEvent event = drop_selection(old);
    assert(cwx_drop_event(loop, &event)); assert(first.drop->stage == 1 && !first.drop->requestor && !first.drop->pending);
    assert(selection_notify.client.message_type == 105 && selection_notify.client.data.l[1] == 1);
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_BEGIN);
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_FILE && out.length == 11 && !memcmp(out.text, "/first path", 11));
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_FILE && out.length == 12 && !memcmp(out.text, "/second\nline", 12));
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_END && !loop->drop_bytes);
    assert(!cwx_drop_event(loop, &event)); // retired requestor cannot satisfy another gesture

    drop_start(loop, &first); CwxWindow incremental = first.drop->requestor;
    unsigned long hint = 64; drop_payload(111, 32, &hint, sizeof(hint)); event = drop_selection(incremental);
    assert(cwx_drop_event(loop, &event) && first.drop->incremental && first.drop->pending && !first.drop->stage);
    unsigned prior_reads = drop_property_reads;
    event = drop_chunk(incremental); event.property.state = 1; assert(cwx_drop_event(loop, &event) && drop_property_reads == prior_reads);
    const char chunk1[] = "file:///%F0%9F", chunk2[] = "%A5%95\n";
    drop_payload(106, 8, chunk1, sizeof(chunk1) - 1); event.property.state = 0; assert(cwx_drop_event(loop, &event));
    assert(first.drop->pending && !cwx_drop_next(loop, &out));
    drop_start(loop, &second); CwxWindow other = second.drop->requestor;
    drop_payload(106, 8, normal, sizeof(normal) - 1); event = drop_selection(other); assert(cwx_drop_event(loop, &event) && second.drop->stage == 1);
    drop_payload(106, 8, chunk2, sizeof(chunk2) - 1); event = drop_chunk(incremental); assert(cwx_drop_event(loop, &event) && first.drop->pending);
    drop_payload(106, 8, NULL, 0); assert(cwx_drop_event(loop, &event));
    assert(first.drop->stage == 1 && first.drop->batch.count == 1 && first.drop->batch.length[0] == 5);
    assert(!memcmp(first.drop->bytes, "/\xF0\x9F\xA5\x95", 5));
    cwx_drop_reset(loop, &first); cwx_drop_reset(loop, &second); assert(!loop->drop_bytes);

    drop_start(loop, &first); old = first.drop->requestor;
    cwx_drop_cancel(loop, &first); assert(!first.drop->pending && !first.drop->requestor);
    drop_start(loop, &first); event = drop_selection(old); assert(!cwx_drop_event(loop, &event) && first.drop->pending);
    cwx_drop_expire(loop, first.drop->deadline); assert(!first.drop->pending && !first.drop->stage && !loop->drop_bytes);
    assert(selection_notify.client.message_type == 105 && !selection_notify.client.data.l[1]);

    drop_start(loop, &first); event = drop_selection(first.drop->requestor); hint = CW_URI_MAX_BYTES + 1;
    drop_payload(111, 32, &hint, sizeof(hint)); assert(cwx_drop_event(loop, &event) && !first.drop->pending);
    drop_start(loop, &first); event = drop_selection(first.drop->requestor);
    drop_payload(106, 8, normal, sizeof(normal) - 1); drop_property_after = 4;
    assert(cwx_drop_event(loop, &event) && !first.drop->stage && !loop->drop_bytes);
    drop_start(loop, &first); event = drop_selection(first.drop->requestor); selection_owner = 91;
    drop_payload(106, 8, normal, sizeof(normal) - 1); assert(cwx_drop_event(loop, &event) && !first.drop->stage && !loop->drop_bytes); selection_owner = 90;
    drop_start(loop, &first); event = drop_selection(first.drop->requestor); event.selection.property = 0;
    assert(cwx_drop_event(loop, &event) && !first.drop->pending);
    loop->drop_bytes = 4 * (size_t)CW_URI_MAX_BYTES;
    assert(!cwx_drop_append(loop, first.drop, (const unsigned char *)"x", 1) && !first.drop->allocation); loop->drop_bytes = 0;
    drop_start(loop, &first); first.visible = 0; cwx_drop_expire(loop, cwx_milliseconds());
    assert(!first.drop->pending && !first.drop->stage); first.visible = 1;
    drop_start(loop, &first); second.modal_parent = 7; cwx_drop_expire(loop, cwx_milliseconds());
    assert(!first.drop->pending && !first.drop->stage); second.modal_parent = 0;
    drop_start(loop, &first); first.drop->boundaries = 8192; event = drop_selection(first.drop->requestor);
    assert(cwx_drop_event(loop, &event) && !first.drop->pending && !first.drop->stage);
    drop_start(loop, &first); first.drop->deadline = 1; event = drop_selection(first.drop->requestor);
    assert(cwx_drop_event(loop, &event) && !first.drop->pending && !first.drop->stage);
    drop_start(loop, &first); first.drop->deadline = 1;
    event = (CwxEvent){0}; event.destroy.type = 17; event.destroy.window = first.drop->requestor;
    unsigned prior_destroyed = drop_destroyed;
    assert(cwx_drop_event(loop, &event) && !first.drop->pending && drop_destroyed == prior_destroyed);
    unsigned char *large = malloc(CW_URI_MAX_BYTES); assert(large); memset(large, 'x', CW_URI_MAX_BYTES);
    assert(cwx_drop_append(loop, first.drop, large, CW_URI_MAX_BYTES));
    assert(!cwx_drop_append(loop, first.drop, (const unsigned char *)"x", 1)); free(large);
    cwx_drop_reset(loop, &first); assert(!loop->drop_bytes);
    // Churn uses pure Xlib stubs, not real windows or source applications.
    for (unsigned repeat = 0; repeat < 1000; ++repeat) { drop_start(loop, &first); cwx_drop_cancel(loop, &first); }
    drop_start(loop, &first); old = first.drop->requestor;
    event = (CwxEvent){0}; event.destroy.type = 17; event.destroy.window = first.window;
    cwx_decode(loop, &event); assert(!first.window && !first.drop->pending && !loop->drop_bytes);
    event = drop_selection(old); assert(!cwx_drop_event(loop, &event));
    assert(drop_destroyed + 1 == drop_converted && drop_converted >= 1015);
    cwx_drop_retire(loop, &first); cwx_drop_retire(loop, &second); assert(!loop->drop_bytes); free(loop);
}
static void drop_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost host = {0}; host.window = 42; host.token = 7; host.visible = 1; loop->hosts = &host;
    CwxDropAtoms atoms = {0}; atoms.enter = 100; atoms.position = 101; atoms.status = 102;
    atoms.leave = 103; atoms.drop = 104; atoms.finished = 105; atoms.uri = 106; atoms.copy = 107;
    loop->drop_atoms = &atoms; host.drop = calloc(1, sizeof(*host.drop)); assert(host.drop);
    loop->api.SendEvent = record_notify; loop->api.Flush = flush;
    CwxEvent event = {0}; event.client.type = 33; event.client.format = 32; event.client.window = 42;
    event.client.message_type = atoms.enter; event.client.data.l[0] = 90;
    event.client.data.l[1] = 5L << 24; event.client.data.l[2] = 106;
    assert(cwx_drop_event(loop, &event)); assert(host.drop->accepted && host.drop->source == 90);
    uint64_t generation = host.drop->generation;
    event.client.message_type = atoms.position; event.client.data.l[0] = 91;
    int previous = notify_count; assert(cwx_drop_event(loop, &event)); assert(notify_count == previous);
    event.client.data.l[0] = 90; assert(cwx_drop_event(loop, &event));
    assert(selection_notify.client.message_type == atoms.status && selection_notify.client.data.l[1] == 3);
    event.client.message_type = atoms.leave; assert(cwx_drop_event(loop, &event));
    assert(!host.drop->accepted && !host.drop->source && host.drop->generation > generation);
    char *payload = malloc(4096); assert(payload); strcpy(payload, "file:///");
    memset(payload + 8, 'a', 1021); size_t length = 8 + 1021;
    const char *suffix = "%F0%9F%A5%95\nfile:///second%20path%0Aline\n";
    strcpy(payload + length, suffix); length += strlen(suffix);
    assert(cw_decode_uri_list(payload, length, &host.drop->batch));
    host.drop->bytes = payload; host.drop->allocation = length; loop->drop_bytes = length; host.drop->stage = 1;
    CwEvent out;
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_BEGIN && out.window == 7);
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_FILE && out.a == 1 && out.length == 1022);
    assert(cw_file_utf8(out.text, out.length));
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_FILE && !out.a && out.length == 4);
    assert(cw_file_utf8(out.text, out.length));
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_FILE && !out.a);
    assert(out.length == strlen("/second path\nline") && !memcmp(out.text, "/second path\nline", out.length));
    assert(cwx_drop_next(loop, &out) && out.kind == CW_DROP_END && !loop->drop_bytes && !host.drop->bytes);
    cwx_drop_retire(loop, &host); assert(!host.drop); free(loop);
}
static CwxErrorHandler test_error_handler;
static int supports_protocols = 1, defined_cursor, confined, released, transient;
static CwxAtom atom_name(CwxDisplay *display, const char *name, int only) {
    (void)display; (void)only; unsigned long hash = 5381;
    for (const unsigned char *p = (const unsigned char *)name; *p; ++p) hash = hash * 33 + *p;
    return hash & UINT32_MAX;
}
static CwxErrorHandler error_handler(CwxErrorHandler handler) { CwxErrorHandler old = test_error_handler; test_error_handler = handler; return old; }
static int synced(CwxDisplay *display, int discard) { (void)display; (void)discard; return 1; }
static int free_property(void *data) { free(data); return 0; }
static int wm_property(CwxDisplay *display, CwxWindow window, CwxAtom property, long offset, long length, int delete,
        CwxAtom requested, CwxAtom *type, int *format, unsigned long *count, unsigned long *after, unsigned char **bytes) {
    (void)window; (void)offset; (void)length; (void)delete; (void)requested;
    static const char *names[] = {"_NET_WM_STATE", "_NET_WM_STATE_FULLSCREEN", "_NET_WM_STATE_MAXIMIZED_VERT", "_NET_WM_STATE_MAXIMIZED_HORZ", "_NET_WM_STATE_ABOVE", "_NET_WM_STATE_MODAL", "_NET_MOVERESIZE_WINDOW", "_NET_ACTIVE_WINDOW"};
    *type = 4; *format = 32; *after = 0; *count = 0; *bytes = NULL;
    if (!supports_protocols) return 0;
    size_t n = property == atom_name(display, "_NET_SUPPORTED", 0) ? 8 : 2;
    unsigned long *atoms = malloc(n * sizeof(*atoms)); assert(atoms);
    if (n == 8) {
        for (size_t i = 0; i < n; ++i) atoms[i] = atom_name(display, names[i], 0);
        if (supports_protocols == 2) atoms[4] = 0; // WM has maximize, but not above.
        if (supports_protocols == 3) atoms[1] = 0; // WM has state, but no fullscreen.
    }
    else { atoms[0] = atom_name(display, names[2], 0); atoms[1] = atom_name(display, names[3], 0); }
    *count = (unsigned long)n; *bytes = (unsigned char *)atoms; return 0;
}
static int defined(CwxDisplay *display, CwxWindow window, unsigned long cursor) { (void)display; assert(window == 42); defined_cursor = (int)cursor; return 1; }
static int undefined(CwxDisplay *display, CwxWindow window) { (void)display; assert(window == 42); defined_cursor = 0; return 1; }
static int focused(CwxDisplay *display, CwxWindow *window, int *revert) { (void)display; *window = 42; *revert = 0; return 1; }
static int grab_pointer(CwxDisplay *display, CwxWindow window, int owner, unsigned mask, int pointer_mode, int keyboard_mode, CwxWindow confine, unsigned long cursor, unsigned long time) {
    (void)display; (void)owner; (void)mask; (void)pointer_mode; (void)keyboard_mode; (void)cursor; (void)time;
    assert(window == 42 && confine == 42); ++confined; return 0;
}
static int ungrab_pointer(CwxDisplay *display, unsigned long time) { (void)display; (void)time; ++released; return 1; }
static int transient_for(CwxDisplay *display, CwxWindow window, CwxWindow parent) { (void)display; assert(window == 43 && parent == 42); ++transient; return 1; }
static int startup_properties, startup_removed;
static int startup_delete(CwxDisplay *display, CwxWindow window, CwxAtom property) {
    assert(window == 42 && property == atom_name(display, "_NET_WM_STATE", 0));
    ++startup_removed; return 1;
}
static unsigned long startup_atoms[3];
static int initial_property(CwxDisplay *display, CwxWindow window, CwxAtom property,
        CwxAtom type, int format, int mode, const unsigned char *data, int count) {
    assert(window == 42 && property == atom_name(display, "_NET_WM_STATE", 0));
    assert(type == 4 && format == 32 && mode == 0 && count >= 1 && count <= 3);
    ++startup_properties;
    memcpy(startup_atoms, data, (size_t)count * sizeof(*startup_atoms));
    return 1;
}
static void control_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost parent = {0}, child = {0}; parent.window = 42; parent.token = 1; parent.visible = 1; parent.cursor_visible = 1;
    child.window = 43; child.token = 2; child.visible = 0; parent.next = &child; loop->hosts = &parent;
    loop->root = 100; loop->hidden_cursor = 77;
    loop->api.InternAtom = atom_name; loop->api.SetErrorHandler = error_handler; loop->api.Sync = synced;
    loop->api.GetWindowProperty = wm_property; loop->api.Free = free_property; loop->api.SendEvent = record_notify;
    loop->api.DefineCursor = defined; loop->api.UndefineCursor = undefined; loop->api.GetInputFocus = focused;
    loop->api.GrabPointer = grab_pointer; loop->api.UngrabPointer = ungrab_pointer; loop->api.Flush = flush;
    loop->api.SetTransientForHint = transient_for;
    loop->api.ChangeProperty = initial_property;
    loop->api.DeleteProperty = startup_delete;
    assert(cwx_initial_state(loop, &parent, 7) && !startup_properties);
    assert(cwx_initial_state(loop, &parent, 7 | 16 | 32) && startup_properties == 1);
    assert(startup_atoms[0] == atom_name(NULL, "_NET_WM_STATE_MAXIMIZED_VERT", 0));
    assert(startup_atoms[1] == atom_name(NULL, "_NET_WM_STATE_MAXIMIZED_HORZ", 0));
    assert(startup_atoms[2] == atom_name(NULL, "_NET_WM_STATE_ABOVE", 0));
    supports_protocols = 2;
    assert(!cwx_initial_state(loop, &parent, 7 | 16 | 32) && startup_properties == 1);
    assert(cwx_initial_state(loop, &parent, 7 | 16) && startup_properties == 2);
    supports_protocols = 0;
    assert(!cwx_initial_state(loop, &parent, 7 | 16 | 32) && startup_properties == 2);
    supports_protocols = 1;
    assert(cwx_initial_state(loop, &parent, 6 | 32 | CW_INITIAL_FULLSCREEN) && startup_properties == 3);
    assert(startup_atoms[0] == atom_name(NULL, "_NET_WM_STATE_ABOVE", 0));
    assert(startup_atoms[1] == atom_name(NULL, "_NET_WM_STATE_FULLSCREEN", 0));
    supports_protocols = 3;
    assert(!cwx_initial_state(loop, &parent, 7 | CW_INITIAL_FULLSCREEN) && startup_properties == 3);
    supports_protocols = 1;
    assert(cwx_manage(loop, &parent, 2, 0, 0) && startup_properties == 4 && parent.initial_states == 32);
    assert(cwx_initial_state(loop, &parent, CW_INITIAL_FULLSCREEN) && startup_properties == 5);
    assert(cwx_manage(loop, &parent, 2, 0, 0) && startup_removed == 1 && !parent.initial_states);
    parent.ever_mapped = 1;
    assert(cwx_font_cursor(2) == 152 && cwx_font_cursor(21) == 0);
    assert(cwx_cursor(loop, &parent, 0, 0, 0) && defined_cursor == 77);
    assert(cwx_cursor(loop, &parent, 0, 1, 0) && defined_cursor == 0);
    assert(!cwx_cursor(loop, &parent, 0, 1, 2));
    assert(cwx_cursor(loop, &parent, 0, 1, 1) && confined == 1 && loop->grabbed == &parent);
    CwxEvent blur = {0}; blur.any.type = 10; blur.any.window = 42; cwx_decode(loop, &blur);
    assert(!loop->grabbed && released == 1 && !parent.cursor_grab); loop->count = 0;
    assert(cwx_manage(loop, &child, 6, 1, 0) && transient == 1 && child.modal_parent == 1);
    child.visible = 1; assert(!cwx_accepts_input(loop, &parent) && cwx_accepts_input(loop, &child));
    CwxEvent key = {0}; key.key.type = 2; key.key.window = 42; cwx_decode(loop, &key); assert(!loop->count);
    assert(!cwx_manage(loop, &parent, 6, 2, 0));
    child.visible = 0; assert(cwx_accepts_input(loop, &parent));
    assert(cwx_manage(loop, &parent, 2, 1, 0));
    assert(selection_notify.client.data.l[0] == 1 && selection_notify.client.data.l[3] == 1);
    assert(cwx_manage(loop, &parent, 1, -22, 40));
    assert(selection_notify.client.data.l[1] == -22 && selection_notify.client.data.l[2] == 40);
    CwMetrics metrics = {0}; cwx_control_metrics(loop, &parent, &metrics); assert(metrics.maximized);
    supports_protocols = 0; assert(!cwx_manage(loop, &parent, 2, 1, 0));
    int before_minimize = notify_count;
    child.visible = 1;
    assert(!cwx_manage(loop, &parent, CW_MANAGE_MINIMIZE, 0, 0)); // blocked by child
    assert(!cwx_manage(loop, &child, CW_MANAGE_MINIMIZE, 0, 0));
    child.visible = 0; parent.visible = 0;
    assert(!cwx_manage(loop, &parent, CW_MANAGE_MINIMIZE, 0, 0) && notify_count == before_minimize);
    parent.visible = 1;
    assert(cwx_manage(loop, &parent, CW_MANAGE_MINIMIZE, 0, 0)); // independent of EWMH
    assert(notify_count == before_minimize + 1 && parent.visible && !loop->count);
    assert(notify_target == loop->root && !notify_propagate && notify_mask == ((1L << 20) | (1L << 19)));
    assert(selection_notify.client.type == 33 && selection_notify.client.format == 32 && selection_notify.client.window == parent.window);
    assert(selection_notify.client.message_type == atom_name(NULL, "WM_CHANGE_STATE", 0) && selection_notify.client.data.l[0] == 3);
    for (size_t i = 1; i < 5; ++i) assert(selection_notify.client.data.l[i] == 0);
    supports_protocols = 1;
    assert(!test_error_handler); free(loop);
}
static void ime_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost host = {0}; host.window = 42; host.token = 7; host.visible = 1; loop->hosts = &host;
    CwxIme *ime = calloc(1, sizeof(*ime)); assert(ime); ime->loop = loop; ime->host = &host;
    ime->active = ime->focused = 1; host.ime = ime;
    assert(cwx_ime_start(NULL, (char *)ime, NULL) == (int)CWX_IME_CHARS);
    CwEvent event; assert(cwx_text_next(loop, &event) && event.kind == CW_PREEDIT && !event.length);
    wchar_t text[3] = {L'A', (wchar_t)0x1F955, L'B'};
    CwxImText inserted = {.length = 3, .wide = 1, .text.characters = text};
    CwxImDraw draw = {.caret = 2, .first = 0, .removed = 0, .text = &inserted};
    cwx_ime_draw(NULL, (char *)ime, &draw);
    assert(ime->length == 3 && ime->caret == 2 && loop->ime_bytes == 128);
    assert(cwx_text_next(loop, &event) && event.a == 5 && event.b == 5 && event.length == 6);
    assert(!memcmp(event.text, "A\xf0\x9f\xa5\x95" "B", 6));
    wchar_t replacement = (wchar_t)0xE9; inserted.length = 1; inserted.text.characters = &replacement;
    draw = (CwxImDraw){.caret = 2, .first = 1, .removed = 1, .text = &inserted};
    cwx_ime_draw(NULL, (char *)ime, &draw);
    assert(cwx_text_next(loop, &event) && event.length == 4 && event.a == 3 && !memcmp(event.text, "A\xc3\xa9" "B", 4));
    draw = (CwxImDraw){.caret = 1, .first = 0, .removed = 1, .text = NULL};
    cwx_ime_draw(NULL, (char *)ime, &draw);
    assert(cwx_text_next(loop, &event) && event.length == 3 && event.a == 2);
    CwxImText feedback = {.length = 2, .wide = 1, .text.characters = NULL};
    draw = (CwxImDraw){.caret = 1, .first = 0, .removed = 1, .text = &feedback};
    cwx_ime_draw(NULL, (char *)ime, &draw); assert(ime->length == 2);
    assert(cwx_text_next(loop, &event) && event.length == 3);
    CwxImCaret caret = {.position = 0, .direction = 1, .style = 1};
    cwx_ime_caret(NULL, (char *)ime, &caret); assert(!caret.position);
    assert(cwx_text_next(loop, &event) && event.a == 0);
    caret = (CwxImCaret){.position = 2, .direction = 10, .style = 1};
    cwx_ime_caret(NULL, (char *)ime, &caret); assert(caret.position == 2);
    assert(cwx_text_next(loop, &event) && event.a == 3);
    draw.first = 999; cwx_ime_draw(NULL, (char *)ime, &draw);
    assert(!ime->length && !loop->ime_bytes && loop->text_failed);
    assert(cwx_text_next(loop, &event) && !event.length); loop->text_failed = 0;
    ime->focused = 0; draw.first = 0; draw.removed = 0;
    cwx_ime_draw(NULL, (char *)ime, &draw); assert(!loop->count);
    uint32_t *decoded = NULL; size_t length = 0;
    CwxImText ascii = {.length = 3, .text.bytes = "abc"};
    assert(cwx_ime_decode(&ascii, &decoded, &length) && length == 3 && decoded[2] == 'c'); free(decoded);
    wchar_t bad = (wchar_t)0xD800; inserted.text.characters = &bad;
    assert(!cwx_ime_decode(&inserted, &decoded, &length));
    const char *current = setlocale(LC_CTYPE, NULL); char *saved = malloc(strlen(current) + 1); assert(saved); strcpy(saved, current);
    if (setlocale(LC_CTYPE, "C.UTF-8")) {
        CwxImText unicode = {.length = 2, .text.bytes = "\xc3\xb1\xf0\x9f\xa5\x95"};
        assert(cwx_ime_decode(&unicode, &decoded, &length) && length == 2 && decoded[0] == 0xF1 && decoded[1] == 0x1F955); free(decoded);
    }
    assert(setlocale(LC_CTYPE, saved)); free(saved);
    cwx_im_destroyed(NULL, (char *)loop, NULL); assert(!loop->im && !host.ic && !ime->active);
    assert(cwx_text_next(loop, &event) && !event.length);
    cwx_ime_retire(loop, &host); assert(!host.ime && !loop->ime_bytes); free(loop);
}
static void long_text_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost host = {0}; host.window = 42; host.token = 7;
    char text[4096]; memset(text, 'a', 1022); memcpy(text + 1022, "\xf0\x9f\xa5\x95", 4); memset(text + 1026, 'b', sizeof(text) - 1026);
    assert(cwx_text_packet(loop, &host, CW_IME_COMMIT, text, sizeof(text), 0, 0));
    CwEvent key = {.window = 7, .kind = CW_KEY, .code = 0xFF0D}; assert(cwx_queue(loop, key));
    CwEvent event; size_t count = 0;
    while (count < sizeof(text)) {
        assert(cwx_text_next(loop, &event) && event.kind == CW_IME_COMMIT && event.length <= 1023);
        assert(cw_file_utf8(event.text, event.length));
        if (!count) assert(event.length == 1022 && event.code == 1);
        assert(!memcmp(event.text, text + count, event.length)); count += event.length;
        assert(event.code == (count < sizeof(text)));
    }
    assert(!loop->text_bytes && cwx_text_next(loop, &event) && event.kind == CW_KEY);
    assert(!cwx_text_next(loop, &event));
    assert(cwx_text_packet(loop, &host, CW_PREEDIT, text, sizeof(text), 2048, 2048));
    assert(cwx_text_next(loop, &event) && event.a == 2048 && event.b == 2048 && event.code == 1);
    cwx_text_retire(loop, host.token); assert(!loop->text_bytes && !loop->count);
    assert(!cwx_text_packet(loop, &host, CW_TEXT, text, CWX_TEXT_MAX + 1, 0, 0) && loop->text_failed);
    free(loop);
}
static void gamepad_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost first = {0}, second = {0}; first.window = 42; first.token = 7; first.visible = 1;
    second.window = 43; second.token = 8; second.visible = 1; first.next = &second; loop->hosts = &first;
    loop->focused = 7; assert(cwx_gamepad_focus(loop) == 7);
    second.modal_parent = 7; assert(!cwx_gamepad_focus(loop));
    second.visible = 0; assert(cwx_gamepad_focus(loop) == 7);
    first.visible = 0; assert(!cwx_gamepad_focus(loop)); first.visible = 1;
    loop->focused = 8; assert(!cwx_gamepad_focus(loop));
    CwPad pad = {0}; pad.id = 9; pad.announced = 7; pad.axis_mask = 2;
    pad.axes[1] = (struct input_absinfo){.minimum = -100, .maximum = 100};
    struct input_event input = {.type = EV_ABS, .code = ABS_Y, .value = -100};
    cw_pad_input(&loop->gamepads, &pad, &input);
    assert(loop->gamepads.event_count == 1 && loop->gamepads.queue[0].kind == CW_GAMEPAD);
    assert(loop->gamepads.queue[0].window == 7 && loop->gamepads.queue[0].code == 9 && loop->gamepads.queue[0].scan == 1 && loop->gamepads.queue[0].x == 1.0);
    input = (struct input_event){.type = EV_KEY, .code = KEY_A, .value = 1};
    cw_pad_input(&loop->gamepads, &pad, &input); assert(loop->gamepads.event_count == 1);
    input.code = BTN_SOUTH; cw_pad_input(&loop->gamepads, &pad, &input);
    assert(loop->gamepads.event_count == 2 && loop->gamepads.queue[1].scan == 0 && loop->gamepads.queue[1].b == 1);
    cw_pad_close(&loop->gamepads); free(loop);
}
static int xi_selected, xi_selection_failed, xi_cookie_freed;
static int xi_select(CwxDisplay *display, CwxWindow window, CwxXiMask *masks, int count) {
    (void)display; assert(window == 42 && count == 1 && masks[0].device == 1 && masks[0].length == 3);
    assert(masks[0].mask[4 / 8] & (1u << (4 % 8)));
    assert(masks[0].mask[18 / 8] & (1u << (18 % 8)));
    assert(masks[0].mask[20 / 8] & (1u << (20 % 8))); ++xi_selected; return xi_selection_failed;
}
static int xi_data(CwxDisplay *display, CwxCookie *cookie) { (void)display; (void)cookie; return 1; }
static void xi_free(CwxDisplay *display, CwxCookie *cookie) { (void)display; (void)cookie; ++xi_cookie_freed; }
static void xi_touch_tests(void) {
    _Static_assert(sizeof(CwxXiDeviceEvent) == 200 && offsetof(CwxXiDeviceEvent, mods) == 168, "XInput2 LP64 device event ABI");
    _Static_assert(sizeof(CwxXiScroll) == 32 && sizeof(CwxXiValuator) == 56 && sizeof(CwxXiDevice) == 40, "XInput2 LP64 class/query ABI");
    _Static_assert(sizeof(CwxCookie) == 56 && offsetof(CwxCookie, data) == 48, "Xlib generic event cookie ABI");
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost first = {0}, second = {0}; first.window = 42; first.token = 7; first.visible = 1;
    first.event_mask = 1 | 2 | 4 | 8 | 16 | 32 | 64; second.window = 43; second.token = 8; second.visible = 1; second.xi_pointer = 1;
    first.next = &second; loop->hosts = &first;
    CwxXi *xi = calloc(1, sizeof(*xi)); assert(xi); loop->xi = xi; xi->enabled = xi->touch = 1; xi->opcode = 131; xi->select = xi_select;
    loop->api.SetErrorHandler = error_handler; loop->api.Sync = synced; loop->api.SelectInput = select_input;
    loop->api.GetEventData = xi_data; loop->api.FreeEventData = xi_free;
    cwx_touch_setup(loop, &first); assert(xi_selected == 1 && first.xi_pointer && !(first.event_mask & (4 | 8 | 64)));
    first.event_mask = 1 | 2 | 4 | 8 | 64; first.xi_pointer = 0; xi_selection_failed = 1;
    cwx_touch_setup(loop, &first); assert(!first.xi_pointer && first.event_mask == (1 | 2 | 4 | 8 | 64));
    xi_selection_failed = 0; first.xi_pointer = 1;
    CwxXiDeviceEvent native = {.extension = 131, .evtype = 18, .source = 31, .detail = (int)UINT32_C(0xF0000000), .event = 42, .x = 10.5, .y = 20.25, .flags = 1 << 17};
    CwxEvent cookie = {0}; cookie.cookie.type = 35; cookie.cookie.extension = 131; cookie.cookie.evtype = 18; cookie.cookie.data = &native;
    assert(cwx_touch_event(loop, &cookie) && xi_cookie_freed == 1 && loop->count == 1);
    assert(loop->queue[0].kind == CW_TOUCH && loop->queue[0].a == 0 && loop->queue[0].code == 1 && loop->queue[0].window == 7);
    assert(loop->queue[0].x == 10.5 && loop->queue[0].y == 20.25); loop->count = 0;
    native.detail = 2; cwx_xi_decode(loop, &native); assert(loop->queue[0].code == 2); loop->count = 0;
    native.detail = (int)UINT32_C(0xF0000000); native.evtype = 19; native.x = 11.5; cwx_xi_decode(loop, &native);
    assert(loop->queue[0].a == 1 && loop->queue[0].code == 1 && loop->queue[0].x == 11.5); loop->count = 0;
    native.event = 43; cwx_xi_decode(loop, &native); assert(!loop->count); native.event = 42;
    native.evtype = 4; native.detail = 1; native.flags = 1 << 16; cwx_xi_decode(loop, &native); assert(!loop->count);
    native.evtype = 20; native.detail = (int)UINT32_C(0xF0000000); native.flags = 0; cwx_xi_decode(loop, &native);
    assert(loop->queue[0].a == 2 && loop->queue[0].code == 1); loop->count = 0;
    native.evtype = 5; native.detail = 1; native.flags = 1 << 16; cwx_xi_decode(loop, &native); assert(!loop->count);
    native.source = 32; native.evtype = 4; native.flags = 0; cwx_xi_decode(loop, &native); assert(loop->queue[0].kind == CW_BUTTON); loop->count = 0;
    cwx_touch_cancel(loop, &first); assert(loop->count == 1 && loop->queue[0].kind == CW_TOUCH && loop->queue[0].a == 3 && loop->queue[0].code == 2); loop->count = 0;
    CwxXiScrollState *scroll = cwx_xi_source(loop, 32); scroll->valid[1] = scroll->seeded[1] = 1; scroll->number[1] = 2; scroll->increment[1] = 15.0;
    unsigned char mask = 1u << 2; double value = 15.0;
    native.evtype = 6; native.valuators = (CwxXiValuators){1, &mask, &value}; native.mods.effective = 1;
    cwx_xi_decode(loop, &native); assert(loop->count == 2 && loop->queue[0].kind == CW_MOTION && loop->queue[1].kind == CW_WHEEL);
    assert(loop->queue[1].y == -1.0 && loop->queue[1].modifiers == 1); loop->count = 0;
    native.evtype = 4; native.detail = 5; native.flags = 1 << 16; cwx_xi_decode(loop, &native); assert(!loop->count);
    native.flags = 0; native.detail = 4; cwx_xi_decode(loop, &native); assert(loop->queue[0].kind == CW_WHEEL && loop->queue[0].y == 1.0); loop->count = 0;
    cookie.cookie.evtype = 11; cookie.cookie.data = NULL; assert(cwx_touch_event(loop, &cookie) && xi_cookie_freed == 2);
    for (size_t i = 0; i < CWX_CONTACTS; ++i) assert(!xi->contacts[i].active);
    cookie.cookie.extension = 999; assert(!cwx_touch_event(loop, &cookie) && xi_cookie_freed == 2);
    cwx_touch_close(loop); assert(!loop->xi); free(loop);
}
static void setting_u32(unsigned char *out, uint32_t value, int order) {
    for (unsigned i = 0; i < 4; ++i) out[i] = (unsigned char)(value >> (order ? 24 - i * 8 : i * 8));
}
static size_t setting_int(unsigned char *out, size_t at, const char *name, int32_t value, int order) {
    size_t n = strlen(name); out[at] = 0; out[at + 1] = 0;
    out[at + 2] = (unsigned char)(order ? n >> 8 : n); out[at + 3] = (unsigned char)(order ? n : n >> 8); at += 4;
    memcpy(out + at, name, n); at = (at + n + 3) & ~(size_t)3;
    setting_u32(out + at, 1, order); setting_u32(out + at + 4, (uint32_t)value, order); return at + 8;
}
static int scale_width, scale_height, scale_resize_count;
static unsigned long scale_serial = 100;
static unsigned long scale_next_request(CwxDisplay *display) { (void)display; return scale_serial++; }
static void scale_hints(CwxDisplay *display, CwxWindow window, CwxSizeHints *hints) { (void)display; assert(window == 42); assert(hints->min_width > 0 && hints->max_width <= 32768); }
static int scale_resize(CwxDisplay *display, CwxWindow window, unsigned width, unsigned height) {
    (void)display; assert(window == 42); scale_width = (int)width; scale_height = (int)height; ++scale_resize_count; return 1;
}
static unsigned subscription_calls;
static CwxWindow scale_owner(CwxDisplay *display, CwxAtom selection) { (void)display; (void)selection; return subscription_calls++ == 0 ? 99 : 100; }
static void scale_tests(void) {
    unsigned char bytes[256] = {0}; double scale = 0.0;
    for (int order = 0; order < 2; ++order) {
        memset(bytes, 0, sizeof(bytes)); bytes[0] = (unsigned char)order; setting_u32(bytes + 8, 2, order);
        size_t length = setting_int(bytes, 12, "Xft/DPI", 144 * 1024, order);
        length = setting_int(bytes, length, "Gdk/WindowScalingFactor", 2, order);
        assert(cwx_settings_scale(bytes, length, &scale) == 1 && scale == 2.0);
        for (size_t n = 0; n < length; ++n) assert(cwx_settings_scale(bytes, n, &scale) == -1);
        memset(bytes, 0, sizeof(bytes)); bytes[0] = (unsigned char)order; setting_u32(bytes + 8, 1, order);
        length = setting_int(bytes, 12, "Xft/DPI", 144 * 1024, order);
        assert(cwx_settings_scale(bytes, length, &scale) == 1 && scale == 1.5);
    }
    memset(bytes, 0, sizeof(bytes)); setting_u32(bytes + 8, 2, 0);
    size_t length = setting_int(bytes, 12, "Gdk/WindowScalingFactor", 2, 0);
    length = setting_int(bytes, length, "Gdk/WindowScalingFactor", 3, 0);
    assert(cwx_settings_scale(bytes, length, &scale) == -1);
    bytes[0] = 2; assert(cwx_settings_scale(bytes, length, &scale) == -1);
    memset(bytes, 0, sizeof(bytes)); setting_u32(bytes + 8, 1, 0);
    length = setting_int(bytes, 12, "/invalid", 2, 0); assert(cwx_settings_scale(bytes, length, &scale) == -1);
    const unsigned char resource[] = "! comment\nXft.dpi:\t144.0\nOther: 42\n";
    assert(cwx_resource_scale(resource, sizeof(resource) - 1) == 1.5);
    const unsigned char nan_dpi[] = "Xft.dpi: nan\n", negative_dpi[] = "Xft.dpi: -96\n", extra_dpi[] = "Xft.dpi: 144 extra\n";
    assert(cwx_resource_scale(nan_dpi, sizeof(nan_dpi) - 1) == 0.0);
    assert(cwx_resource_scale(negative_dpi, sizeof(negative_dpi) - 1) == 0.0);
    assert(cwx_resource_scale(extra_dpi, sizeof(extra_dpi) - 1) == 0.0);
    const unsigned char duplicate_dpi[] = "Xft.dpi: 96\nXft.dpi: 144\n";
    assert(cwx_resource_scale(duplicate_dpi, sizeof(duplicate_dpi) - 1) == 1.5);
    uint32_t random = 17;
    for (unsigned trial = 0; trial < 5000; ++trial) {
        for (size_t i = 0; i < sizeof(bytes); ++i) { random = random * 1664525u + 1013904223u; bytes[i] = (unsigned char)(random >> 24); }
        int result = cwx_settings_scale(bytes, trial % sizeof(bytes), &scale); assert(result >= -1 && result <= 1);
    }
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop); loop->preferred_scale = 2.0;
    CwxHost host = {0}; CwConfig config = {.width = 640, .height = 480, .min_width = 160, .min_height = 100, .flags = 7};
    assert(cwx_scale_window(loop, &host, &config) && host.width == 1280 && host.height == 960 && host.min_width == 320 && host.scale == 2.0);
    config.width = 32768; assert(!cwx_scale_window(loop, &host, &config));
    host = (CwxHost){.window = 42, .token = 7, .width = 640, .height = 480, .scale = 1.0, .resizable = 1, .logical_min_width = 160, .logical_min_height = 100}; loop->hosts = &host;
    loop->api.SetWMNormalHints = scale_hints; loop->api.ResizeWindow = scale_resize; loop->api.NextRequest = scale_next_request;
    cwx_scale_request(loop, &host, 2.0);
    assert(host.scale == 1.0 && host.pending_scale == 2.0 && !loop->count && scale_width == 1280 && scale_height == 960 && scale_resize_count == 1);
    cwx_scale_configure(loop, &host, 640, 480, 99); assert(host.scale == 1.0 && !loop->count);
    cwx_scale_configure(loop, &host, 1280, 960, 100);
    assert(host.scale == 2.0 && !host.pending_scale && loop->count == 1 && loop->queue[0].kind == CW_SCALE);
    assert(loop->queue[0].x == 2.0 && loop->queue[0].a == 1280 && loop->queue[0].b == 960); loop->count = 0;
    host.width = 640; host.height = 480; host.scale = 1.0;
    cwx_scale_request(loop, &host, 2.0); assert(host.scale_serial == 101);
    cwx_scale_request(loop, &host, 1.0); assert(host.scale_serial == 102 && scale_width == 640 && scale_height == 480);
    cwx_scale_configure(loop, &host, 1280, 960, 101); assert(host.pending_scale == 1.0 && !loop->count);
    cwx_scale_configure(loop, &host, 640, 480, 102); assert(host.scale == 1.0 && !host.pending_scale && loop->count == 1); loop->count = 0;
    host.width = host.height = 1; host.scale = 1.0; host.logical_min_width = host.logical_min_height = 0;
    cwx_scale_request(loop, &host, 0.5); assert(host.scale == 0.5 && !host.pending_scale && loop->count == 1);
    loop->api.GetSelectionOwner = scale_owner; loop->api.SelectInput = select_input; loop->api.Sync = synced;
    cwx_scale_subscribe(loop); assert(subscription_calls == 4 && loop->settings_owner == 100);
    free(loop);
}
static int translated_count, translation_success = 1;
static int translate_root(CwxDisplay *display, CwxWindow source, CwxWindow destination, int x, int y, int *out_x, int *out_y, CwxWindow *child) {
    (void)display; assert(source == 42 && destination == 99 && !x && !y);
    ++translated_count; *out_x = -700; *out_y = 50; *child = 0; return translation_success;
}
static unsigned unmap_unset;
static void unmap_ime_unset(CwxIC ic) { assert(ic == (CwxIC)(uintptr_t)1); ++unmap_unset; }
static int fixed_width, fixed_height;
static void fixed_hints(CwxDisplay *display, CwxWindow window, CwxSizeHints *hints) {
    (void)display; assert(window == 42 && hints->flags == (16L | 32L));
    assert(hints->min_width == hints->max_width && hints->min_height == hints->max_height);
    fixed_width = hints->min_width; fixed_height = hints->min_height;
}
static void x11_lifecycle_tests(void) {
    CwxLoop *loop = calloc(1, sizeof(*loop)); assert(loop);
    CwxHost host = {.window = 42, .token = 7, .visible = 1, .width = 640, .height = 480};
    loop->hosts = &host; loop->root = 99; loop->api.TranslateCoordinates = translate_root;
    CwxEvent event = {0}; event.configure.type = 22; event.configure.event = 900; event.configure.window = 42;
    event.configure.x = 2; event.configure.y = 3; event.configure.width = 640; event.configure.height = 480;
    cwx_decode(loop, &event); assert(translated_count == 1 && loop->count == 1);
    assert(loop->queue[0].kind == CW_MOVED && loop->queue[0].a == -700 && loop->queue[0].b == 50);
    loop->count = loop->read = 0;
    event.configure.send_event = 1; event.configure.x = -20; event.configure.y = 80;
    cwx_decode(loop, &event); assert(translated_count == 1 && loop->count == 1 && host.x == -20 && host.y == 80);
    loop->count = loop->read = 0;
    translation_success = 0; event.configure.send_event = 0;
    cwx_decode(loop, &event); assert(!loop->count && host.x == -20 && host.y == 80); translation_success = 1;

    loop->api.SetErrorHandler = error_handler; loop->api.Sync = synced;
    loop->api.SetWMNormalHints = fixed_hints; loop->api.ResizeWindow = scale_resize;
    assert(cwx_size(loop, &host, 720, 540) && fixed_width == 720 && fixed_height == 540);
    assert(scale_width == 720 && scale_height == 540);
    loop->focused = 7; loop->grabbed = &host; host.cursor_grab = 1;
    host.repeated_key = 38; host.repeated_time = 123;
    loop->api.UngrabPointer = ungrab_pointer; loop->api.Flush = flush;
    loop->xi = calloc(1, sizeof(*loop->xi)); assert(loop->xi);
    loop->xi->contacts[0] = (CwxContact){.active = 1, .source = 2, .detail = 3, .id = 4, .window = 7, .x = 10, .y = 20};
    host.ime = calloc(1, sizeof(*host.ime)); assert(host.ime); host.ic = (CwxIC)(uintptr_t)1;
    host.ime->host = &host; host.ime->loop = loop; host.ime->active = host.ime->focused = host.ime->composing = 1;
    host.ime->characters = malloc(sizeof(uint32_t)); assert(host.ime->characters); host.ime->characters[0] = 'A';
    host.ime->capacity = host.ime->length = host.ime->caret = 1; loop->ime_bytes = sizeof(uint32_t);
    loop->api.UnsetICFocus = unmap_ime_unset;
    event = (CwxEvent){0}; event.unmap.type = 18; event.unmap.event = 900; event.unmap.window = 42;
    cwx_decode(loop, &event);
    assert(!host.visible && !loop->focused && !loop->grabbed && !host.cursor_grab && !host.repeated_key);
    assert(!loop->xi->contacts[0].active && !host.ime->focused && !host.ime->composing && !loop->ime_bytes && unmap_unset == 1);
    CwEvent out; assert(cwx_text_next(loop, &out) && out.kind == CW_PREEDIT && !out.length);
    assert(cwx_text_next(loop, &out) && out.kind == CW_TOUCH && out.a == 3 && out.code == 4);
    event = (CwxEvent){0}; event.key.type = 2; event.key.window = 42;
    cwx_dispatch(loop, &event); assert(!loop->count); // stale hidden-window keys cannot fall back to text
    cwx_ime_focus(loop, &host, 1); assert(!host.ime->focused && !loop->count);
    event = (CwxEvent){0}; event.map.type = 19; event.map.event = 900; event.map.window = 42;
    cwx_decode(loop, &event); assert(host.visible && !loop->focused);
    host.ic = NULL; cwx_ime_retire(loop, &host); cwx_touch_close(loop); free(loop);
}
static void native_x11(void) {
    uint64_t loop = carrot_window_open(4);
    if (!loop) { fprintf(stderr, "%s\n", carrot_window_error()); exit(1); }
    int config[9] = {32, 24, 1, 1, 128, 128, 0, 0, 6};
    uint64_t first = carrot_window_create(loop, "Carrot native test", config, 9);
    uint64_t second = carrot_window_create(loop, "Second native test", config, 9);
    assert(first && second && first != second);
    uint64_t a[4], b[4]; assert(carrot_window_handles(loop, first, a)); assert(carrot_window_handles(loop, second, b));
    assert(a[0] && a[1] && a[2] && a[0] == b[0] && a[1] != b[1]);
    uint8_t pixels[32 * 24 * 4]; for (size_t i = 0; i < sizeof(pixels); i += 4) {
        pixels[i] = 240; pixels[i + 1] = 40; pixels[i + 2] = 80; pixels[i + 3] = 255;
    }
    assert(carrot_window_present(loop, first, 32, 24, pixels, sizeof(pixels)));
    assert(!carrot_window_present(loop, first, 31, 24, pixels, sizeof(pixels)));
    assert(carrot_window_size(loop, second, 48, 36));
    double metrics[7]; assert(carrot_window_metrics(loop, second, metrics)); assert(metrics[0] == 48 && metrics[1] == 36);
    assert(carrot_window_destroy(loop, first)); assert(!carrot_window_present(loop, first, 32, 24, pixels, sizeof(pixels)));
    assert(carrot_window_metrics(loop, second, metrics));
    carrot_window_close(loop); puts("Native X11 lifecycle and software submission passed (not GPU or compositor verification)");
}
#endif
int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "--registry-only")) {
        registry_tests();
        puts("Native window registry and management requests passed (no desktop opened)");
        return 0;
    }
#if defined(__linux__)
    if (argc == 2 && !strcmp(argv[1], "--native-x11")) { native_x11(); return 0; }
    if (argc == 2 && !strcmp(argv[1], "--locale-helper")) {
        assert(carrot_window_x11_text_locale()); puts("Explicit X11 startup locale configured (no display opened)"); return 0;
    }
    assert(setenv("DISPLAY", ":invalid-carrot-test", 1) == 0);
    assert(!carrot_window_open(4)); assert(*carrot_window_error());
    pixel_tests(); event_tests(); clipboard_tests(); drop_tests(); async_drop_tests(); control_tests(); ime_tests(); long_text_tests(); gamepad_tests(); xi_touch_tests(); scale_tests(); x11_lifecycle_tests();
#else
    (void)argc; (void)argv;
#endif
    registry_tests(); puts("Native transport registry, pixels and events passed (no display opened)");
    return 0;
}
