// Hardware-free bridge fixture. No SDL library is loaded: the table below
// exercises the real production bridge around a deterministic in-memory queue.
#include "../native/carrot_audio.c"
#include <assert.h>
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
    assert(device == CA_OUTPUT_DEFAULT && !callback && !data && refs);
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

static void reject_foreign_thread(void) {
    int status = 0;
    assert(!carrot_audio_open(48000, 2, 4, &status) && status == CA_WRONG_THREAD);
    assert(strstr(carrot_audio_error(), "process main thread"));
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
    puts("audio bridge mock: copied PCM, backpressure, paused start, and scoped teardown");
    return 0;
}
