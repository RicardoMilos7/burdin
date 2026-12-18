// Deterministic NativeRunner/AccessKit ABI test. No display, SDL or AT-SPI
// service is required. Build twice; one mode is the pinned-symbol fake provider.
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

#ifdef CARROT_TEST_ACCESSKIT_PROVIDER
#include "../native/accesskit.h"
struct accesskit_node {
    accesskit_role role;
    accesskit_node_id id, child;
    accesskit_rect bounds;
    char label[80], description[80];
    bool invalid;
};
struct accesskit_tree_info { accesskit_node_id root; };
struct accesskit_tree_update {
    size_t count, used;
    accesskit_node_id focus;
    accesskit_tree_info *tree;
    accesskit_node *nodes[];
};
struct accesskit_unix_adapter {
    accesskit_activation_handler_callback activate;
    accesskit_deactivation_handler_callback deactivate;
    accesskit_action_handler_callback action;
    void *state;
};
static accesskit_unix_adapter adapters[8];
static size_t created, released, nodes_alive, trees_alive, commits, frees, focuses, geometry;
static int update_mode;
static accesskit_unix_adapter *interrupt_request;
static accesskit_node_id last_focus;
static accesskit_rect last_bounds;
static char last_root[80], last_label[80], last_description[80];
static bool last_invalid;
accesskit_node *accesskit_node_new(accesskit_role role) {
    accesskit_node *node = calloc(1, sizeof(*node));
    assert(node); node->role = role; ++nodes_alive;
    return node;
}
void accesskit_node_free(accesskit_node *node) { assert(node); --nodes_alive; free(node); }
void accesskit_node_push_child(accesskit_node *node, accesskit_node_id id) { node->child = id; }
void accesskit_node_set_label(accesskit_node *node, const char *label) { snprintf(node->label, sizeof(node->label), "%s", label); }
void accesskit_node_set_description(accesskit_node *node, const char *description) { snprintf(node->description, sizeof(node->description), "%s", description); }
void accesskit_node_set_invalid(accesskit_node *node, accesskit_invalid invalid) {
    assert(invalid == ACCESSKIT_INVALID_TRUE);
    node->invalid = true;
}
void accesskit_node_set_bounds(accesskit_node *node, accesskit_rect bounds) { node->bounds = bounds; }
void accesskit_node_set_disabled(accesskit_node *node) { (void)node; }
#define MOCK_FIELD(name, type) void accesskit_node_set_##name(accesskit_node *node, type value) { (void)node; (void)value; }
MOCK_FIELD(value, const char *)
MOCK_FIELD(selected, bool)
MOCK_FIELD(expanded, bool)
MOCK_FIELD(level, size_t)
MOCK_FIELD(toggled, accesskit_toggled)
MOCK_FIELD(scroll_x, double)
MOCK_FIELD(scroll_y, double)
MOCK_FIELD(scroll_x_min, double)
MOCK_FIELD(scroll_y_min, double)
MOCK_FIELD(scroll_x_max, double)
MOCK_FIELD(scroll_y_max, double)
MOCK_FIELD(numeric_value, double)
MOCK_FIELD(min_numeric_value, double)
MOCK_FIELD(max_numeric_value, double)
MOCK_FIELD(numeric_value_step, double)
MOCK_FIELD(live, accesskit_live)
#undef MOCK_FIELD
void accesskit_node_set_modal(accesskit_node *node) { (void)node; }
void accesskit_node_add_action(accesskit_node *node, accesskit_action action) { (void)node; (void)action; }
accesskit_tree_info *accesskit_tree_info_new(accesskit_node_id root) {
    accesskit_tree_info *info = malloc(sizeof(*info)); assert(info); info->root = root; return info;
}
accesskit_tree_update *accesskit_tree_update_with_capacity_and_focus(size_t count, accesskit_node_id focus) {
    accesskit_tree_update *update = calloc(1, sizeof(*update) + count * sizeof(*update->nodes));
    assert(update); ++trees_alive; update->count = count; update->focus = focus;
    return update;
}
void accesskit_tree_update_set_tree_info(accesskit_tree_update *update, accesskit_tree_info *tree) { update->tree = tree; }
void accesskit_tree_update_push_node(accesskit_tree_update *update, accesskit_node_id id, accesskit_node *node) {
    assert(update->used < update->count); node->id = id; update->nodes[update->used++] = node;
}
void accesskit_tree_update_free(accesskit_tree_update *update) {
    assert(update); --trees_alive;
    for (size_t i = 0; i < update->used; ++i) accesskit_node_free(update->nodes[i]);
    free(update->tree); free(update);
}
void accesskit_action_request_free(accesskit_action_request *request) {
    ++frees;
    if (request->data.has_value && request->data.value.tag == ACCESSKIT_ACTION_DATA_VALUE) {
        char *value = request->data.value.value;
        memset(value, 'x', strlen(value)); // prove the bridge truly copied it
        free(value);
    }
    free(request);
    if (interrupt_request) {
        accesskit_unix_adapter *adapter = interrupt_request;
        interrupt_request = NULL;
        adapter->deactivate(adapter->state);
        assert(!adapter->activate(adapter->state));
    }
}
accesskit_unix_adapter *accesskit_unix_adapter_new(accesskit_activation_handler_callback activate, void *activation_data,
    accesskit_action_handler_callback action, void *action_data, accesskit_deactivation_handler_callback deactivate, void *deactivation_data) {
    assert(activation_data == action_data && action_data == deactivation_data);
    assert(created < sizeof(adapters) / sizeof(*adapters));
    accesskit_unix_adapter *adapter = &adapters[created++];
    *adapter = (accesskit_unix_adapter){activate, deactivate, action, activation_data};
    return adapter;
}
void accesskit_unix_adapter_free(accesskit_unix_adapter *adapter) {
    ++released;
    assert(!adapter->activate(adapter->state)); // provider callbacks during retirement
}
void accesskit_unix_adapter_update_window_focus_state(accesskit_unix_adapter *adapter, bool focused) { (void)adapter; (void)focused; ++focuses; }
void accesskit_unix_adapter_set_root_window_bounds(accesskit_unix_adapter *adapter, accesskit_rect outer, accesskit_rect inner) {
    (void)adapter; assert(outer.x0 == inner.x0 && outer.y1 == inner.y1); ++geometry; last_bounds = inner;
}
void accesskit_unix_adapter_update_if_active(accesskit_unix_adapter *adapter,
    accesskit_tree_update_factory factory, void *state) {
    if (update_mode == 1) return; // lost activation after the UI checked
    if (update_mode == 2) assert(!adapter->activate(adapter->state));
    accesskit_tree_update *update = factory(state);
    assert(update && update->tree && update->tree->root == 0 && update->used == update->count);
    assert(update->nodes[0]->role == ACCESSKIT_ROLE_WINDOW && update->nodes[0]->id == 0);
    last_focus = update->focus;
    strcpy(last_root, update->nodes[0]->label);
    if (update->used > 1) {
        assert(update->nodes[0]->child == update->nodes[1]->id);
        strcpy(last_label, update->nodes[1]->label);
        strcpy(last_description, update->nodes[1]->description);
        last_invalid = update->nodes[1]->invalid;
    }
    ++commits;
    accesskit_tree_update_free(update);
}
void test_accesskit_activate(size_t slot) { assert(!adapters[slot].activate(adapters[slot].state)); }
void test_accesskit_deactivate(size_t slot) { adapters[slot].deactivate(adapters[slot].state); }
void test_accesskit_send(size_t slot, accesskit_action action, uint64_t target, const char *text, double number) {
    accesskit_action_request *request = calloc(1, sizeof(*request));
    assert(request); request->action = action; request->target_node = target;
    if (text) {
        request->data.has_value = true;
        request->data.value.tag = ACCESSKIT_ACTION_DATA_VALUE;
        request->data.value.value = malloc(strlen(text) + 1);
        assert(request->data.value.value); strcpy(request->data.value.value, text);
    } else if (action == ACCESSKIT_ACTION_SET_VALUE) {
        request->data.has_value = true;
        request->data.value.tag = ACCESSKIT_ACTION_DATA_NUMERIC_VALUE;
        request->data.value.numeric_value = number;
    }
    adapters[slot].action(request, adapters[slot].state);
}
void test_accesskit_update_mode(int mode) { update_mode = mode; }
void test_accesskit_interrupt(size_t slot) { interrupt_request = &adapters[slot]; }
size_t test_accesskit_stat(size_t index) {
    const size_t stats[] = {created, released, nodes_alive, trees_alive, commits, frees, focuses, geometry};
    return stats[index];
}
void test_accesskit_assert_update(accesskit_node_id expected_focus, bool expected_invalid) {
    assert(last_focus == expected_focus && last_invalid == expected_invalid);
    assert(strcmp(last_root, "Owned window") == 0);
    assert(strcmp(last_label, "Name 🥕") == 0);
    assert(strcmp(last_description, "A description é") == 0);
    assert(last_bounds.x0 == -15 && last_bounds.y0 == -5 && last_bounds.x1 == 625 && last_bounds.y1 == 395);
}
#else
#include "../native/carrot_ui.c"
#define LOAD(out, symbol) do { \
    void (*fn)(void) = (void (*)(void))UI_SYMBOL(provider, "test_accesskit_" #symbol); \
    assert(fn); memcpy(&(out), &fn, sizeof(out)); \
} while (0)
static void (*activate)(size_t), (*deactivate)(size_t), (*update_mode)(int), (*interrupt)(size_t);
static void (*send_action)(size_t, accesskit_action, uint64_t, const char *, double);
static void (*assert_update)(accesskit_node_id, bool);
static size_t (*stat)(size_t);
static const uint64_t large_id = UINT64_C(9007199254740997);
static void *reader_thread(void *arg) {
    uint64_t token = *(const uint64_t *)arg;
    assert(carrot_ui_native_access_status(token) == 0); // owner APIs stay on their thread
    carrot_ui_native_access_close(token); // wrong-thread close must not retire it
    activate(0);
    send_action(0, ACCESSKIT_ACTION_SET_VALUE, large_id, "Name é 🥕\nnext", 0);
    return NULL;
}
static int field_node(uint64_t token, uint64_t id, size_t parent, bool invalid) {
    uint32_t flags = 2 | 256 | (invalid ? UI_ACCESS_INVALID_FIELD : 0);
    return carrot_ui_native_access_node(token, id, parent, 15, flags, "Name 🥕", "A description é", "Value", 0, 3, 5, 120, 25, 0);
}
static int node(uint64_t token, uint64_t id, size_t parent) {
    return field_node(token, id, parent, false);
}
static int submit_field(uint64_t token, bool invalid) {
    return carrot_ui_native_access_begin(token, 1, large_id) &&
        field_node(token, large_id, 0, invalid) && carrot_ui_native_access_commit(token);
}
static int submit(uint64_t token) {
    return submit_field(token, false);
}
int main(int argc, char **argv) {
    if (argc > 1) {
        (void)argv;
        assert(carrot_ui_native_access_open(ACCESS_X11, 1, 2, "No provider") == 0);
        assert(!sdl.GetVersion);
        puts("Native AccessKit unavailable without blocking the host");
        return 0;
    }
    const char *path = getenv("CARROT_ACCESSKIT_LIBRARY");
    assert(path && *path == '/');
    Library provider = open_library(path);
    assert(provider);
    LOAD(activate, activate); LOAD(deactivate, deactivate); LOAD(send_action, send);
    LOAD(update_mode, update_mode); LOAD(interrupt, interrupt); LOAD(stat, stat); LOAD(assert_update, assert_update);
    assert(carrot_ui_native_access_open(ACCESS_WIN32, 1, 2, "Not this platform") == 0);
    char title[] = "Owned window";
    uint64_t a = carrot_ui_native_access_open(ACCESS_X11, 1, 2, title);
    uint64_t b = carrot_ui_native_access_open(ACCESS_WAYLAND, 3, 4, "Second");
    assert(a && b && a != b && stat(0) == 2 && !sdl.GetVersion);
    title[0] = 'x';
    assert(carrot_ui_native_access_status(a) == 1 && !carrot_ui_native_access_pending(a));
    assert(!carrot_ui_native_access_begin(a, 1, large_id));
    pthread_t reader;
    assert(pthread_create(&reader, NULL, reader_thread, &a) == 0);
    assert(pthread_join(reader, NULL) == 0);
    assert(carrot_ui_native_access_status(a) == 2 && carrot_ui_native_access_pending(a));
    assert(carrot_ui_native_access_status(b) == 1 && !carrot_ui_native_access_pending(b));
    carrot_ui_native_access_window(a, 1, -15, -5, 640, 400);
    carrot_ui_native_access_window(a, 1, -15, -5, 640, 400); // no duplicate focus or bounds notifications
    carrot_ui_native_access_window(b, 1, 0, 0, 640, 400); // no Wayland global coordinate guess
    assert(stat(6) == 2 && stat(7) == 1);
    assert(submit_field(a, true) && !carrot_ui_native_access_pending(a));
    assert_update(large_id, true);
    uint64_t target = 0; double number = 0; const char *text = NULL;
    assert(!carrot_ui_native_access_next(b, &target, &number, &text));
    assert(carrot_ui_native_access_next(a, &target, &number, &text) == 5);
    assert(target == large_id && strcmp(text, "Name é 🥕\nnext") == 0);
    send_action(0, ACCESSKIT_ACTION_SET_VALUE, large_id, NULL, 18.5);
    assert(carrot_ui_native_access_next(a, &target, &number, &text) == 6 && number == 18.5);
    send_action(0, ACCESSKIT_ACTION_SET_VALUE, large_id, NULL, NAN);
    assert(!carrot_ui_native_access_next(a, &target, &number, &text));
    assert(stat(5) == 3);
    activate(0); assert(carrot_ui_native_access_pending(a));
    update_mode(1); assert(!submit(a) && carrot_ui_native_access_pending(a));
    assert(!stat(2) && !stat(3)); // refused update frees all owned projection nodes
    void (*saved_invalid)(accesskit_node *, accesskit_invalid) = ak.node_set_invalid;
    ak.node_set_invalid = NULL; // A provider missing the optional setter still gets the description.
    update_mode(2); assert(submit_field(a, true) && carrot_ui_native_access_pending(a)); // newer activation survives
    assert_update(large_id, false);
    ak.node_set_invalid = saved_invalid;
    update_mode(0); assert(submit(a) && !carrot_ui_native_access_pending(a));
    assert_update(large_id, false);
    assert(carrot_ui_native_access_begin(a, 2, large_id) && node(a, large_id, 0) && node(a, large_id, 1));
    assert(!carrot_ui_native_access_commit(a) && !stat(2));
    assert(carrot_ui_native_access_begin(a, 1, 123) && node(a, large_id, 0));
    assert(!carrot_ui_native_access_commit(a) && !stat(2));
    assert(!carrot_ui_native_access_begin(a, ACCESS_MAX_NODES + 1u, 0));
    assert(carrot_ui_native_access_begin(a, 1, large_id) && node(a, large_id, 0));
    deactivate(0); assert(!carrot_ui_native_access_commit(a) && !stat(2));
    assert(carrot_ui_native_access_status(a) == 1 && !carrot_ui_native_access_pending(a));
    activate(0); interrupt(0);
    send_action(0, ACCESSKIT_ACTION_CLICK, large_id, NULL, 0); // reading revision changed during copy/free
    assert(!carrot_ui_native_access_next(a, &target, &number, &text));
    for (size_t i = 0; i < ACCESS_MAX_MESSAGES + 1u; ++i) send_action(0, ACCESSKIT_ACTION_CLICK, large_id + i, NULL, 0);
    assert(carrot_ui_native_access_next(a, &target, &number, &text) == -1);
    for (size_t i = 0; i < ACCESS_MAX_MESSAGES; ++i)
        assert(carrot_ui_native_access_next(a, &target, &number, &text) == 2 && target == large_id + i);
    assert(!carrot_ui_native_access_next(a, &target, &number, &text));
    char *oversized = malloc(ACCESS_MAX_TEXT + 2u); assert(oversized);
    memset(oversized, 'x', ACCESS_MAX_TEXT + 1u); oversized[ACCESS_MAX_TEXT + 1u] = 0;
    send_action(0, ACCESSKIT_ACTION_SET_VALUE, large_id, oversized, 0); free(oversized);
    assert(carrot_ui_native_access_next(a, &target, &number, &text) == -1);
    send_action(0, ACCESSKIT_ACTION_CLICK, large_id, NULL, 0);
    carrot_ui_native_access_close(a);
    uint64_t c = carrot_ui_native_access_open(ACCESS_X11, 1, 2, "Replacement");
    assert(c && c != a && c != b);
    activate(0); send_action(0, ACCESSKIT_ACTION_CLICK, large_id, NULL, 0);
    assert(!carrot_ui_native_access_status(a) && carrot_ui_native_access_status(c) == 1);
    assert(!carrot_ui_native_access_next(c, &target, &number, &text));
    carrot_ui_native_access_close(c); carrot_ui_native_access_close(b); carrot_ui_native_access_close(a);
    assert(stat(1) == 3 && !stat(2) && !stat(3) && stat(4) == 3 && !sdl.GetVersion);
    UI_UNLOAD(provider);
    puts("Native AccessKit: owner-only handles, worker activation/action, geometry, projection and retirement passed without SDL");
    return 0;
}
#endif
