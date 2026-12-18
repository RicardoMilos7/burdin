// Hardware-free bridge fixture. No SDL library is loaded: the table below
// exercises the real production bridge around a deterministic in-memory queue.
#include "../native/carrot_audio.c"
#include <assert.h>
#include <math.h>
#include <stdint.h>
#ifdef _WIN32
#include <process.h>
#else
#include <pthread.h>
#endif

#ifndef CA_LOAD
#error The playback fixture is for a supported desktop build.
#endif

struct SDL_AudioStream {
    bool alive, paused, finished;
    float gain;
    int bytes;
    int16_t copied[32];
};

static CaStream streams[CA_MAX_OUTPUTS];
static unsigned init_calls, refs, put_calls, closes, quits;
static unsigned other_subsystem_refs = 1;
static bool on_main = true, fail_init, fail_open, fail_queue, fail_put;
enum { DESK_OUTPUT = 101, HEADPHONE_OUTPUT = 202 };
static uint32_t output_ids[CA_CATALOG_ROWS + 1] = { DESK_OUTPUT, HEADPHONE_OUTPUT };
static int output_count = 2;
static bool fail_catalog, long_label, missing_label;
static unsigned catalog_reads, catalog_frees, open_calls;
static uint32_t last_opened;
static char mock_label[CA_CATALOG_NAME_BYTES + 16];

static int mock_version(void) { return 3002000; }
static const char *mock_error(void) { return "mock unavailable\n"; }
static bool mock_main(void) { return on_main; }
static void mock_main_ready(void) {}
static bool mock_init(uint32_t flags) {
    assert(flags == CA_INIT_AUDIO && other_subsystem_refs == 1);
    ++init_calls;
    if (fail_init) return false;
    ++refs;
    return true;
}
static void mock_quit(uint32_t flags) {
    assert(flags == CA_INIT_AUDIO && other_subsystem_refs == 1 && refs);
    --refs;
    ++quits;
}
static CaStream *mock_open(uint32_t device, const CaSpec *spec, CaCallback callback, void *data) {
    assert((device == CA_OUTPUT_DEFAULT || device == DESK_OUTPUT || device == HEADPHONE_OUTPUT) &&
        !callback && !data && refs);
    ++open_calls;
    last_opened = device;
    const uint16_t one = 1;
    assert(spec->format == (*(const unsigned char *)&one ? CA_S16LE : CA_S16BE));
    assert(spec->freq == 48000 && spec->channels == 2);
    if (fail_open) return NULL;
    for (unsigned i = 0; i < CA_MAX_OUTPUTS; ++i) {
        if (streams[i].alive) continue;
        streams[i] = (CaStream){ .alive = true, .paused = true, .gain = 1.0f };
        return &streams[i];
    }
    assert(false);
    return NULL;
}
static void mock_destroy(CaStream *s) {
    assert(s->alive && refs);
    s->alive = false;
    ++closes;
}
static int mock_queued(CaStream *s) {
    assert(s->alive);
    return fail_queue ? -1 : s->bytes;
}
static bool mock_put(CaStream *s, const void *data, int bytes) {
    ++put_calls;
    assert(s->alive && bytes > 0 && bytes % 4 == 0);
    if (fail_put) return false;
    assert((size_t)(s->bytes + bytes) <= sizeof(s->copied));
    memcpy((char *)s->copied + s->bytes, data, (size_t)bytes);
    s->bytes += bytes;
    s->finished = false;
    return true;
}
static bool mock_pause(CaStream *s) {
    assert(s->alive);
    s->paused = true;
    return true;
}
static bool mock_resume(CaStream *s) {
    assert(s->alive);
    s->paused = false;
    return true;
}
static bool mock_clear(CaStream *s) {
    assert(s->alive);
    s->bytes = 0;
    s->finished = false;
    return true;
}
static bool mock_finish(CaStream *s) {
    assert(s->alive);
    s->finished = true;
    return true;
}
static bool mock_gain(CaStream *s, float gain) {
    assert(s->alive);
    s->gain = gain;
    return true;
}

static uint32_t *mock_outputs(int *count) {
    assert(refs);
    ++catalog_reads;
    if (fail_catalog) { *count = 0; return NULL; }
    assert(output_count >= 0 && output_count <= CA_CATALOG_ROWS + 1);
    uint32_t *copy = calloc((size_t)output_count + 1, sizeof(*copy));
    assert(copy);
    *count = output_count;
    memcpy(copy, output_ids, (size_t)output_count * sizeof(*copy));
    return copy;
}

static void mock_sdl_free(void *list) {
    assert(list && refs);
    ++catalog_frees;
    free(list);
}

static const char *mock_output_name(uint32_t id) {
    assert(refs && (id == DESK_OUTPUT || id == HEADPHONE_OUTPUT));
    if (id == HEADPHONE_OUTPUT && missing_label) return NULL;
    // Reuse one backing buffer between calls: every name must be copied.
    if (id == DESK_OUTPUT && long_label) {
        memset(mock_label, 'A', sizeof(mock_label) - 1);
        mock_label[sizeof(mock_label) - 1] = '\0';
    } else {
        snprintf(mock_label, sizeof(mock_label), "%s", id == DESK_OUTPUT ? "Desk speakers" : "Headphones");
    }
    return mock_label;
}

static void check_output_catalog(void) {
    uint32_t ids[CA_CATALOG_ROWS] = {0};
    unsigned char names[CA_CATALOG_ROWS * CA_CATALOG_NAME_BYTES];
    uint64_t first_generation = 0, generation = 0;
    int status = 0;
    unsigned opens = open_calls;

    // Explicit choices cannot forward a capture sentinel or use a past raw ID
    // without a live catalog. Default output still has its own route.
    assert(!carrot_audio_open_device(CA_RECORDING_DEFAULT, 48000, 2, 4, &status) && status == CA_INVALID);
    assert(!carrot_audio_open_device(CA_OUTPUT_DEFAULT, 48000, 2, 4, &status) && status == CA_INVALID);
    assert(!carrot_audio_open_device(DESK_OUTPUT, 48000, 2, 4, &status) && status == CA_BACKEND);
    assert(!refs && !ca_catalog_count && !catalog_reads && opens == open_calls);

    ca_api.GetAudioDeviceName = NULL;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == CA_UNAVAILABLE);
    assert(!generation && !refs && !catalog_reads);
    CaOutput *legacy = carrot_audio_open(48000, 2, 4, &status);
    assert(legacy && status == CA_OK && last_opened == CA_OUTPUT_DEFAULT);
    carrot_audio_close(legacy);
    assert(!refs && !catalog_reads);
    ca_api.GetAudioDeviceName = mock_output_name;
    opens = open_calls;

    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &first_generation) == 2);
    assert(first_generation && refs == 1 && ca_catalog_count == 1 && open_calls == opens);
    assert(catalog_reads == 1 && catalog_frees == 1);
    assert(ids[0] == DESK_OUTPUT && ids[1] == HEADPHONE_OUTPUT);
    assert(!strcmp((const char *)names, "Desk speakers"));
    assert(!strcmp((const char *)names + CA_CATALOG_NAME_BYTES, "Headphones"));

    // A fresh list is used for selection; a disconnected choice does not
    // try to open default output instead.
    output_ids[0] = HEADPHONE_OUTPUT;
    output_count = 1;
    assert(!carrot_audio_open_device(DESK_OUTPUT, 48000, 2, 4, &status) && status == CA_BACKEND);
    assert(strstr(carrot_audio_error(), "no longer connected"));
    assert(refs == 1 && open_calls == opens && catalog_reads == 2 && catalog_frees == 2);

    fail_open = true;
    assert(!carrot_audio_open_device(HEADPHONE_OUTPUT, 48000, 2, 4, &status) && status == CA_BACKEND);
    assert(refs == 1 && ca_catalog_count == 1 && last_opened == HEADPHONE_OUTPUT);
    fail_open = false;
    CaOutput *selected = carrot_audio_open_device(HEADPHONE_OUTPUT, 48000, 2, 4, &status);
    assert(selected && status == CA_OK && selected->stream->paused && last_opened == HEADPHONE_OUTPUT);
    assert(refs == 2 && catalog_reads == 4 && catalog_frees == 4);
    carrot_audio_output_drop(first_generation);
    carrot_audio_output_drop(first_generation); // Retired token cannot release another ref.
    assert(!ca_catalog_count && refs == 1 && carrot_audio_queued(selected) == 0);
    carrot_audio_close(selected);
    assert(!refs);

    // Empty is a successful catalog. Count failures and null SDL results
    // roll back their own AUDIO refs. Never retain the SDL array on error.
    output_count = 0;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == 0);
    assert(generation > first_generation && refs == 1 && catalog_reads == 5 && catalog_frees == 5);
    carrot_audio_output_drop(generation);
    output_count = CA_CATALOG_ROWS + 1;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == CA_BACKEND);
    assert(!generation && !refs && catalog_reads == 6 && catalog_frees == 6);
    output_count = 2;
    output_ids[0] = HEADPHONE_OUTPUT;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == CA_BACKEND);
    assert(!generation && !refs && catalog_reads == 7 && catalog_frees == 7);
    output_ids[0] = CA_RECORDING_DEFAULT;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == CA_BACKEND);
    assert(!generation && !refs && catalog_reads == 8 && catalog_frees == 8);
    fail_catalog = true;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == CA_BACKEND);
    assert(!generation && !refs && catalog_reads == 9 && catalog_frees == 8);
    fail_catalog = false;

    output_ids[0] = DESK_OUTPUT;
    long_label = true;
    missing_label = true;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == 2);
    assert(generation > first_generation && catalog_reads == 10 && catalog_frees == 9);
    assert(strlen((const char *)names) == CA_CATALOG_NAME_BYTES - 1 && !names[CA_CATALOG_NAME_BYTES]);
    carrot_audio_output_drop(generation);
    assert(!refs && !ca_catalog_count && other_subsystem_refs == 1);
}

static void check_optional_gain(void) {
    int status = 0;
    ca_api.SetAudioStreamGain = NULL;
    CaOutput *quiet = carrot_audio_open(48000, 2, 4, &status);
    assert(quiet && status == CA_OK && quiet->stream->paused && quiet->stream->gain == 1.0f);
    CaOutput *other = carrot_audio_open(48000, 2, 4, &status);
    assert(other && status == CA_OK && refs == 2 && other->stream->gain == 1.0f);
    const int16_t source[2] = {300, -300};
    assert(carrot_audio_push(quiet, source, 2) == CA_OK);
    const unsigned old_inits = init_calls, old_opens = open_calls, old_quits = quits;
    assert(carrot_audio_control(quiet, CA_GAIN, 0.25f) == CA_UNAVAILABLE);
    assert(strstr(carrot_audio_error(), "per-stream gain"));
    assert(carrot_audio_control(quiet, CA_GAIN, NAN) == CA_INVALID);
    assert(quiet->stream->paused && quiet->stream->gain == 1.0f && carrot_audio_queued(quiet) == 1);

    ca_api.SetAudioStreamGain = mock_gain;
    assert(carrot_audio_control(other, CA_RESUME, 0.0f) == CA_OK);
    assert(carrot_audio_control(quiet, CA_GAIN, 0.25f) == CA_OK);
    assert(quiet->stream->paused && quiet->stream->gain == 0.25f && carrot_audio_queued(quiet) == 1);
    assert(quiet->stream->copied[0] == 300 && quiet->stream->copied[1] == -300);
    assert(!other->stream->paused && other->stream->gain == 1.0f && carrot_audio_queued(other) == 0);
    assert(carrot_audio_control(quiet, CA_GAIN, -0.1f) == CA_INVALID);
    assert(carrot_audio_control(quiet, CA_GAIN, 1.1f) == CA_INVALID);
    assert(carrot_audio_control(quiet, CA_GAIN, INFINITY) == CA_INVALID);
    assert(carrot_audio_control(quiet, CA_GAIN, -INFINITY) == CA_INVALID);
    assert(quiet->stream->gain == 0.25f);
    assert(carrot_audio_control(quiet, CA_GAIN, 0.0f) == CA_OK && quiet->stream->gain == 0.0f);
    assert(carrot_audio_control(quiet, CA_GAIN, 1.0f) == CA_OK && quiet->stream->gain == 1.0f);
    assert(init_calls == old_inits && open_calls == old_opens && quits == old_quits && refs == 2);
    carrot_audio_close(quiet);
    carrot_audio_close(other);
    assert(!refs && other_subsystem_refs == 1);
}

static void reject_foreign_thread(void) {
    int status = 0;
    assert(!carrot_audio_open(48000, 2, 4, &status) && status == CA_WRONG_THREAD);
    assert(strstr(carrot_audio_error(), "process main thread"));
    uint32_t ids[CA_CATALOG_ROWS];
    unsigned char names[CA_CATALOG_ROWS * CA_CATALOG_NAME_BYTES];
    uint64_t generation = 0;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == CA_WRONG_THREAD);
    assert(!generation);
}
#ifdef _WIN32
static unsigned __stdcall foreign_worker(void *ignored) {
    (void)ignored;
    reject_foreign_thread();
    return 0;
}
#else
static void *foreign_worker(void *ignored) {
    (void)ignored;
    reject_foreign_thread();
    return NULL;
}
#endif

int main(void) {
    assert(ca_version_ok(3002000) && ca_version_ok(3002999));
    assert(!ca_version_ok(3001999) && !ca_version_ok(4000000));
    ca_api = (CaApi){
        .GetVersion = mock_version, .GetError = mock_error, .IsMainThread = mock_main,
        .SetMainReady = mock_main_ready, .InitSubSystem = mock_init, .QuitSubSystem = mock_quit,
        .OpenAudioDeviceStream = mock_open, .DestroyAudioStream = mock_destroy,
        .GetAudioStreamQueued = mock_queued, .PutAudioStreamData = mock_put,
        .PauseAudioStreamDevice = mock_pause, .ResumeAudioStreamDevice = mock_resume,
        .ClearAudioStream = mock_clear, .FlushAudioStream = mock_finish, .SetAudioStreamGain = mock_gain,
        .GetAudioPlaybackDevices = mock_outputs, .GetAudioDeviceName = mock_output_name, .free = mock_sdl_free,
    };
    int status = 42;
    assert(!carrot_audio_open(0, 2, 4, &status) && status == CA_INVALID);
    assert(!carrot_audio_open(48000, 2, 96001, &status) && status == CA_INVALID);
    on_main = false;
    assert(!carrot_audio_open(48000, 2, 4, &status) && status == CA_WRONG_THREAD);
    assert(!init_calls && !refs);
    on_main = true;
#ifdef _WIN32
    uintptr_t worker = _beginthreadex(NULL, 0, foreign_worker, NULL, 0, NULL);
    assert(worker);
    assert(WaitForSingleObject((HANDLE)worker, INFINITE) == WAIT_OBJECT_0);
    assert(CloseHandle((HANDLE)worker));
#else
    pthread_t worker;
    assert(pthread_create(&worker, NULL, foreign_worker, NULL) == 0);
    assert(pthread_join(worker, NULL) == 0);
#endif
    assert(!init_calls && !refs);

    fail_init = true;
    assert(!carrot_audio_open(48000, 2, 4, &status) && status == CA_UNAVAILABLE);
    assert(strstr(carrot_audio_error(), "initialize SDL audio") && !strchr(carrot_audio_error(), '\n'));
    assert(init_calls == 1 && refs == 0 && quits == 0);
    fail_init = false;
    fail_open = true;
    assert(!carrot_audio_open(48000, 2, 4, &status) && status == CA_BACKEND);
    assert(strstr(carrot_audio_error(), "open default output"));
    assert(init_calls == 2 && refs == 0 && quits == 1 && closes == 0);
    fail_open = false;

    CaOutput *first = carrot_audio_open(48000, 2, 4, &status);
    assert(first && status == CA_OK && first->stream->paused);
    CaOutput *second = carrot_audio_open(48000, 2, 4, &status);
    assert(second && status == CA_OK && second->stream->paused && second->stream != first->stream);
    assert(refs == 2 && carrot_audio_queued(first) == 0);
    int16_t samples[10] = { 1000, -1000, 500, -500, 100, -100, 25, -25, 0, 0 };
    assert(carrot_audio_push(first, NULL, 0) == CA_OK);
    assert(carrot_audio_push(first, samples, 3) == CA_INVALID);
    assert(carrot_audio_push(first, samples, 10) == CA_INVALID);
    assert(carrot_audio_push(first, samples, SIZE_MAX) == CA_INVALID);
    assert(put_calls == 0);
    assert(carrot_audio_push(first, samples, 6) == CA_OK);
    assert(put_calls == 1 && carrot_audio_queued(first) == 3 && carrot_audio_queued(second) == 0);
    samples[0] = 99;
    assert(first->stream->copied[0] == 1000 && first->stream->copied[5] == -100);
    assert(carrot_audio_push(first, samples, 4) == CA_FULL);
    assert(put_calls == 1 && carrot_audio_queued(first) == 3);
    assert(carrot_audio_push(first, samples, 2) == CA_OK && carrot_audio_queued(first) == 4);
    assert(carrot_audio_control(first, CA_FINISH, 0.0f) == CA_OK && first->stream->finished);
    assert(carrot_audio_control(first, CA_RESUME, 0.0f) == CA_OK && !first->stream->paused);
    assert(carrot_audio_control(first, CA_GAIN, 0.25f) == CA_OK && first->stream->gain == 0.25f);
    assert(carrot_audio_control(first, CA_GAIN, -1.0f) == CA_INVALID && first->stream->gain == 0.25f);
    assert(carrot_audio_control(first, CA_PAUSE, 0.0f) == CA_OK && first->stream->paused);
    assert(carrot_audio_queued(first) == 4);
    assert(carrot_audio_control(first, CA_CLEAR, 0.0f) == CA_OK && carrot_audio_queued(first) == 0);
    fail_queue = true;
    assert(carrot_audio_queued(first) == CA_BACKEND);
    assert(carrot_audio_push(first, samples, 2) == CA_BACKEND && put_calls == 2);
    fail_queue = false;
    first->stream->bytes = 3;
    assert(carrot_audio_queued(first) == CA_BACKEND);
    first->stream->bytes = 0;
    fail_put = true;
    assert(carrot_audio_push(first, samples, 2) == CA_BACKEND && put_calls == 3);
    fail_put = false;

    carrot_audio_close(first);
    assert(refs == 1 && quits == 2 && closes == 1 && carrot_audio_queued(second) == 0);
    assert(carrot_audio_push(second, samples, 2) == CA_OK);
    carrot_audio_close(second);
    carrot_audio_close(NULL);
    assert(!refs && !ca_open_count && quits == 3 && closes == 2);
    assert(other_subsystem_refs == 1);
    check_output_catalog();
    check_optional_gain();
    puts("audio bridge mock: copied PCM, catalog selection, backpressure, paused start, and scoped teardown");
    return 0;
}
