// Probe only an explicit controlled provider; never opens SDL, a window or AT.
#define _POSIX_C_SOURCE 200809L
#include "../native/carrot_ui.c"
#include <assert.h>

static void *read_loaded_status(void *unused) {
    (void)unused;
    for (size_t i = 0; i < 64; ++i) {
        char message[AK_PROVIDER_DETAIL];
        assert(carrot_ui_access_provider_info(0, message, sizeof(message)) == AK_PROVIDER_AVAILABLE);
        assert(strstr(message, "symbol set loaded") && !sdl.GetVersion);
    }
    return NULL;
}
int main(int argc, char **argv) {
    assert(argc >= 2);
    char detail[AK_PROVIDER_DETAIL];
    assert(carrot_ui_access_provider_info(0, detail, sizeof(detail)) == AK_PROVIDER_NOT_PROBED);
    assert(strstr(detail, "not probed") && strstr(detail, AK_LIBRARY) && !sdl.GetVersion);
    int expected = atoi(argv[1]);
    if (!expected) { puts(detail); return 0; }
    assert(carrot_ui_access_provider_info(1, detail, sizeof(detail)) == expected);
    assert(*detail && !sdl.GetVersion);
    if (expected == AK_PROVIDER_INVALID_PATH) assert(strstr(detail, "absolute local path"));
    if (expected == AK_PROVIDER_LOAD_FAILED) assert(strstr(detail, "Cannot load") && strstr(detail, "CARROT_ACCESSKIT_LIBRARY"));
    if (expected == AK_PROVIDER_MISSING_SYMBOL) assert(strstr(detail, "missing accesskit_node_new"));
    if (expected == AK_PROVIDER_AVAILABLE) assert(strstr(detail, "symbol set loaded") && strstr(detail, "separate checks"));
    puts(detail);
    if (argc > 2) {
        assert(setenv("CARROT_ACCESSKIT_LIBRARY", argv[2], 1) == 0);
        assert(carrot_ui_access_provider_info(1, detail, sizeof(detail)) == AK_PROVIDER_AVAILABLE);
        assert(!sdl.GetVersion);
        puts("Failed provider probe retried successfully; no SDL/window/adapter created");
    }
    assert(carrot_ui_access_provider_info(0, detail, sizeof(detail)) == (argc > 2 ? AK_PROVIDER_AVAILABLE : expected));
    char small = 'x';
    assert(carrot_ui_access_provider_info(0, &small, 1) == -1 && small == 'x');
    assert(carrot_ui_access_provider_info(0, NULL, AK_PROVIDER_DETAIL) == -1);
    if (expected == AK_PROVIDER_AVAILABLE || argc > 2) {
        assert(setenv("CARROT_ACCESSKIT_LIBRARY", "retained-provider-must-not-be-replaced", 1) == 0);
        assert(carrot_ui_access_provider_info(1, detail, sizeof(detail)) == AK_PROVIDER_AVAILABLE);
        pthread_t threads[4];
        for (size_t i = 0; i < 4; ++i) assert(!pthread_create(&threads[i], NULL, read_loaded_status, NULL));
        for (size_t i = 0; i < 4; ++i) assert(!pthread_join(threads[i], NULL));
    }
    return 0;
}
