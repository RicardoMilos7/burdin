// Hardware-free recording bridge fixture. Populate the native API table
// before calling the bridge; never load SDL or touch an audio device.
#include "../native/carrot_audio.c"
#include <assert.h>
#include <limits.h>

#ifdef CA_RECORDING_ENABLED
struct SDL_AudioStream {
    bool live, input, paused, in_callback;
    int raw, available;
    const int16_t *pending;
    CaCallback callback;
    void *userdata;
};
static CaStream input_stream, output_stream;
enum { DESK_INPUT = 70, USB_INPUT = 86, MOCK_OUTPUT = 45 };
static uint32_t selected_input_ids[2] = { DESK_INPUT, USB_INPUT };
static int selected_input_count = 2;
static unsigned metadata_reads, metadata_frees;
static uint32_t *unfreed_inputs;
static uint32_t last_opened;
static unsigned refs, init_calls, quit_calls, input_opens, input_closes, attaches, detaches, resumes, clears, reads;
static unsigned callbacks_during_close;
static bool valid_thread = true, fail_init, fail_open, fail_attach, fail_resume, fail_pause;
static int read_override = INT_MIN;

static int mock_version(void) { return 3002000; }
static bool mock_main(void) { return valid_thread; }
static void mock_ready(void) {}
static const char *mock_error(void) { return "mock authorization or device failure"; }
static bool mock_init(uint32_t mask) {
    assert(mask == CA_INIT_AUDIO);
    ++init_calls;
    if (fail_init) return false;
    ++refs;
    return true;
}
static void mock_quit(uint32_t mask) {
    assert(mask == CA_INIT_AUDIO && refs);
    --refs;
    ++quit_calls;
}
static CaStream *mock_open(uint32_t device, const CaSpec *spec, CaCallback callback, void *userdata) {
    assert(!callback && !userdata && refs && spec->freq == 48000);
    assert(spec->format == CA_S16LE || spec->format == CA_S16BE);
    assert(spec->channels == 1 || spec->channels == 2);
    assert(device == CA_RECORDING_DEFAULT || device == CA_OUTPUT_DEFAULT || device == DESK_INPUT || device == USB_INPUT);
    last_opened = device;
    const bool input = device != CA_OUTPUT_DEFAULT;
    CaStream *stream = input ? &input_stream : &output_stream;
    assert(!stream->live);
    if (input) {
        ++input_opens;
        if (fail_open) return NULL;
    }
    *stream = (CaStream){ .live = true, .input = input, .paused = true };
    return stream;
}
static bool mock_pause(CaStream *stream) {
    assert(stream->live && !stream->in_callback);
    if (stream->input && fail_pause) return false;
    stream->paused = true;
    return true;
}
static bool mock_set_put(CaStream *stream, CaCallback callback, void *userdata) {
    assert(stream == &input_stream && stream->live && stream->paused && !stream->in_callback);
    if (callback) {
        assert(userdata && !stream->callback);
        ++attaches;
        if (fail_attach) return false;
    } else {
        assert(!userdata);
        ++detaches;
    }
    stream->callback = callback;
    stream->userdata = userdata;
    return true;
}
static bool mock_resume(CaStream *stream) {
    assert(stream->live && !stream->in_callback);
    if (stream->input) {
        assert(stream->paused && stream->callback && stream->userdata);
        ++resumes;
        if (fail_resume) return false;
    }
    stream->paused = false;
    return true;
}
static int mock_queue(CaStream *stream) {
    assert(stream->live);
    if (stream->input) assert(stream->in_callback); // Never poll SDL from UI Pull.
    return stream->raw;
}
static int mock_available(CaStream *stream) {
    assert(stream == &input_stream && stream->in_callback);
    return stream->available;
}
static int mock_read(CaStream *stream, void *scratch, int length) {
    assert(stream == &input_stream && stream->in_callback && scratch && length > 0 &&
        length <= CA_CAPTURE_RING_FRAMES * 4 && length % (int)sizeof(int16_t) == 0);
    ++reads;
    if (read_override != INT_MIN) return read_override;
    int count = length < stream->available ? length : stream->available;
    assert(stream->pending && count % (int)sizeof(int16_t) == 0);
    memcpy(scratch, stream->pending, (size_t)count);
    stream->pending += count / (int)sizeof(int16_t);
    stream->available -= count;
    stream->raw = stream->raw > count ? stream->raw - count : 0;
    return count;
}
static bool mock_clear(CaStream *stream) {
    assert(stream == &input_stream && stream->in_callback);
    ++clears;
    stream->available = 0;
    stream->raw = 0;
    stream->pending = NULL;
    return true;
}
static void mock_feed(const int16_t *pcm, int bytes, int source_bytes) {
    assert(input_stream.live && !input_stream.paused && input_stream.callback && !input_stream.in_callback);
    input_stream.pending = pcm;
    input_stream.available = bytes;
    input_stream.raw = source_bytes;
    input_stream.in_callback = true;
    input_stream.callback(input_stream.userdata, &input_stream, 0, 123);
    input_stream.in_callback = false;
    input_stream.pending = NULL;
}
static void mock_destroy(CaStream *stream) {
    assert(stream->live && !stream->in_callback && refs);
    if (stream->input) {
        if (stream->callback) {
            // A failed pause keeps the handler and userdata valid until
            // Destroy finishes. Model one last packet before unbinding.
            assert(fail_pause && !stream->paused);
            unsigned before = clears;
            int16_t ending[2] = {111, -111};
            mock_feed(ending, (int)sizeof(ending), (int)sizeof(ending));
            assert(clears == before + 1);
            ++callbacks_during_close;
        } else {
            assert(stream->paused && !stream->userdata);
        }
        ++input_closes;
    }
    *stream = (CaStream){0};
}

static uint32_t *mock_outputs(int *count) {
    assert(refs);
    uint32_t *result = calloc(2, sizeof(*result));
    assert(result);
    *count = 1;
    result[0] = MOCK_OUTPUT;
    return result;
}
static const char *mock_device_name(uint32_t id) {
    if (id == MOCK_OUTPUT) return "Mock output";
    if (id == DESK_INPUT) return "Desk input";
    assert(id == USB_INPUT);
    return NULL;
}
static bool mock_is_physical(uint32_t id) {
    return id == MOCK_OUTPUT || id == DESK_INPUT || id == USB_INPUT;
}
static bool mock_is_playback(uint32_t id) { return id == MOCK_OUTPUT; }
static uint32_t *mock_inputs(int *count) {
    assert(refs && !unfreed_inputs);
    ++metadata_reads;
    unfreed_inputs = calloc(CA_CATALOG_ROWS + 2, sizeof(*unfreed_inputs));
    assert(unfreed_inputs);
    *count = selected_input_count;
    memcpy(unfreed_inputs, selected_input_ids, sizeof(selected_input_ids));
    return unfreed_inputs;
}
static void mock_free(void *ptr) {
    if (ptr == unfreed_inputs) {
        ++metadata_frees;
        unfreed_inputs = NULL;
    }
    free(ptr);
}

static void check_no_implicit_recording_and_rollback(void) {
    int status = 0;
    assert(!carrot_audio_recording_start(0, 2, &status) && status == CA_INVALID);
    assert(!carrot_audio_recording_start(48000, 0, &status) && status == CA_INVALID);
    valid_thread = false;
    assert(!carrot_audio_recording_start(48000, 2, &status) && status == CA_WRONG_THREAD);
    valid_thread = true;
    ca_api.GetAudioStreamData = NULL;
    assert(!carrot_audio_recording_start(48000, 2, &status) && status == CA_UNAVAILABLE);
    assert(!init_calls && !refs && !input_opens);
    CaOutput *out = carrot_audio_open(48000, 2, 4, &status);
    assert(out && status == CA_OK && refs == 1 && !input_opens);
    uint32_t ids[CA_CATALOG_ROWS];
    unsigned char names[CA_CATALOG_ROWS * CA_CATALOG_NAME_BYTES];
    uint64_t generation = 0;
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &generation) == 1);
    assert(generation && ids[0] == 45 && refs == 2 && !input_opens);
    ca_api.GetAudioStreamData = mock_read;

    fail_init = true;
    assert(!carrot_audio_recording_start(48000, 1, &status) && status == CA_UNAVAILABLE);
    assert(!input_opens && refs == 2 && !quit_calls && !ca_recording_active);
    fail_init = false;
    fail_open = true;
    assert(!carrot_audio_recording_start(48000, 1, &status) && status == CA_BACKEND && input_opens == 1);
    assert(!input_closes && refs == 2 && quit_calls == 1 && !ca_recording_active);
    fail_open = false;
    fail_attach = true;
    assert(!carrot_audio_recording_start(48000, 1, &status) && status == CA_BACKEND && input_opens == 2);
    assert(input_closes == 1 && attaches == 1 && detaches == 1 && !resumes && refs == 2 && quit_calls == 2);
    fail_attach = false;
    fail_resume = true;
    assert(!carrot_audio_recording_start(48000, 2, &status) && status == CA_BACKEND && input_opens == 3);
    assert(input_closes == 2 && attaches == 2 && detaches == 2 && resumes == 1 && refs == 2 && quit_calls == 3);
    fail_resume = false;

    ca_api.GetAudioRecordingDevices = NULL; // Default Start never requires discovery.
    CaRecording *in = carrot_audio_recording_start(48000, 1, &status);
    assert(in && status == CA_OK && input_opens == 4 && refs == 3);
    ca_api.GetAudioRecordingDevices = mock_inputs;
    assert(!carrot_audio_recording_start(48000, 1, &status) && status == CA_RECORDING_BUSY && input_opens == 4);
    assert(refs == 3 && ca_recording_active && !input_stream.paused && !reads);
    carrot_audio_recording_close(in);
    assert(refs == 2 && !ca_recording_active && !input_stream.live && input_closes == 3 && !callbacks_during_close);
    assert(output_stream.live && carrot_audio_queued(out) == 0);
    carrot_audio_close(out);
    carrot_audio_output_drop(generation);
    assert(!refs && !output_stream.live && !ca_catalog_count);
    assert(init_calls == quit_calls + 1); // The failed Init owned no ref.
}

static void check_bounded_delivery_and_stop(void) {
    int status = 0;
    CaRecording *in = carrot_audio_recording_start(48000, 2, &status);
    assert(in && status == CA_OK && refs == 1);
    int overrun = 9;
    int16_t small[8] = {20, 21, 22, 23, 24, 25, 26, 27};
    int16_t source[6] = {INT16_MIN, INT16_MAX, 303, -303, 101, -101};
    assert(carrot_audio_recording_pull(in, small, 1, &overrun) == CA_INVALID && overrun == 9 && small[0] == 20);
    assert(carrot_audio_recording_pull(in, NULL, 2, &overrun) == CA_INVALID && overrun == 9);
    assert(carrot_audio_recording_pull(in, NULL, 0, &overrun) == 0 && !overrun && !reads);
    mock_feed(NULL, 0, 48); // Resampler lookahead without output.
    assert(input_stream.raw == 48 && !reads && !clears);
    mock_feed(source, (int)sizeof(source), (int)sizeof(source));
    source[0] = 0;
    assert(carrot_audio_recording_pull(in, small, 8, &overrun) == 3 && !overrun && reads == 1);
    assert(small[0] == INT16_MIN && small[1] == INT16_MAX && small[2] == 303 && small[5] == -101);
    assert(small[6] == 26 && small[7] == 27); // Destination suffix untouched.

    int16_t full[CA_CAPTURE_RING_FRAMES * 2];
    int16_t copy[CA_CAPTURE_RING_FRAMES * 2];
    for (size_t s = 0; s < sizeof(full) / sizeof(*full); ++s) full[s] = (int16_t)s;
    mock_feed(full, (int)sizeof(full), (int)sizeof(full));
    mock_feed(source, (int)sizeof(source), (int)sizeof(source));
    assert(clears == 1 && reads == 3 && !input_stream.raw);
    assert(carrot_audio_recording_pull(in, copy, sizeof(copy) / sizeof(*copy), &overrun) ==
        CA_CAPTURE_RING_FRAMES && overrun);
    assert(!memcmp(full, copy, sizeof(full)));
    assert(carrot_audio_recording_pull(in, NULL, 0, &overrun) == 0 && !overrun);

    mock_feed(NULL, 0, CA_RECORDING_RAW_QUEUE_LIMIT + 1);
    assert(clears == 2 && reads == 3 && !input_stream.raw);
    assert(carrot_audio_recording_pull(in, NULL, 0, &overrun) == 0 && overrun);
    int16_t more[CA_CAPTURE_RING_FRAMES * 2 + 2] = {55};
    mock_feed(more, (int)sizeof(more), (int)sizeof(more));
    assert(clears == 3 && reads == 4);
    assert(carrot_audio_recording_pull(in, copy, sizeof(copy) / sizeof(*copy), &overrun) ==
        CA_CAPTURE_RING_FRAMES && overrun && copy[0] == 55);

    read_override = 1; // Invalid partial frame result, no data written by the fake provider.
    mock_feed(source, (int)sizeof(source), (int)sizeof(source));
    assert(clears == 4 && reads == 5);
    small[0] = 192;
    overrun = 7;
    assert(carrot_audio_recording_pull(in, small, 2, &overrun) == CA_RECORDING_FAULT);
    assert(small[0] == 192 && overrun == 7);
    mock_feed(source, (int)sizeof(source), (int)sizeof(source));
    assert(clears == 5 && reads == 5); // Fail-closed producer does not publish again.
    read_override = INT_MIN;

    fail_pause = true;
    unsigned detach_before = detaches;
    carrot_audio_recording_close(in);
    assert(!refs && !ca_recording_active && !input_stream.live && callbacks_during_close == 1);
    assert(detaches == detach_before);
    fail_pause = false;
    carrot_audio_recording_close(NULL);

    in = carrot_audio_recording_start(48000, 1, &status);
    assert(in && status == CA_OK && refs == 1);
    carrot_audio_recording_close(in);
    assert(!refs && !input_stream.live && detaches == detach_before + 1);
}

static void check_warm_input_choices(void) {
    uint32_t ids[CA_CATALOG_ROWS] = {0};
    unsigned char names[CA_CATALOG_ROWS * CA_CATALOG_NAME_BYTES];
    uint64_t first_scope = 0, second_scope = 0, snapshot = 99;
    int status = 0;
    const unsigned before_opens = input_opens, initial_inits = init_calls;
    assert(carrot_audio_input_scan(0, ids, CA_CATALOG_ROWS, names, sizeof(names), &snapshot) == CA_UNAVAILABLE);
    assert(!snapshot && !refs && !metadata_reads && init_calls == initial_inits && input_opens == before_opens);

    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &first_scope) == 1);
    assert(carrot_audio_output_scan(ids, CA_CATALOG_ROWS, names, sizeof(names), &second_scope) == 1);
    assert(first_scope && second_scope > first_scope && refs == 2);
    const unsigned warm_inits = init_calls, warm_quits = quit_calls;
    valid_thread = false;
    assert(carrot_audio_input_scan(first_scope, ids, CA_CATALOG_ROWS, names, sizeof(names), &snapshot) == CA_WRONG_THREAD);
    valid_thread = true;
    ca_api.GetAudioRecordingDevices = NULL;
    assert(carrot_audio_input_scan(first_scope, ids, CA_CATALOG_ROWS, names, sizeof(names), &snapshot) == CA_UNAVAILABLE);
    ca_api.GetAudioRecordingDevices = mock_inputs;
    assert(!snapshot && !metadata_reads && !metadata_frees);

    assert(carrot_audio_input_scan(first_scope, ids, CA_CATALOG_ROWS, names, sizeof(names), &snapshot) == 2);
    assert(snapshot && ids[0] == DESK_INPUT && ids[1] == USB_INPUT);
    assert(!strcmp((const char *)names, "Desk input") && !names[CA_CATALOG_NAME_BYTES]);
    assert(metadata_reads == 1 && metadata_frees == 1 && refs == 2);
    assert(input_opens == before_opens && init_calls == warm_inits && quit_calls == warm_quits);
    uint64_t rejected = 99;
    selected_input_count = CA_CATALOG_ROWS + 1;
    assert(carrot_audio_input_scan(first_scope, ids, CA_CATALOG_ROWS, names, sizeof(names), &rejected) == CA_BACKEND);
    selected_input_count = 2;
    selected_input_ids[1] = MOCK_OUTPUT;
    assert(carrot_audio_input_scan(first_scope, ids, CA_CATALOG_ROWS, names, sizeof(names), &rejected) == CA_BACKEND);
    selected_input_ids[1] = DESK_INPUT;
    assert(carrot_audio_input_scan(first_scope, ids, CA_CATALOG_ROWS, names, sizeof(names), &rejected) == CA_BACKEND);
    assert(!rejected && metadata_reads == 4 && metadata_frees == 4 && ids[1] == USB_INPUT);
    selected_input_ids[1] = USB_INPUT;

    assert(!carrot_audio_recording_start_device(second_scope, snapshot, USB_INPUT, 48000, 1, &status) && status == CA_INVALID);
    assert(!carrot_audio_recording_start_device(first_scope, snapshot, CA_RECORDING_DEFAULT, 48000, 1, &status) &&
        status == CA_INVALID);
    assert(!carrot_audio_recording_start_device(first_scope, snapshot + 1, USB_INPUT, 48000, 1, &status) &&
        status == CA_INVALID);
    assert(metadata_reads == 4 && input_opens == before_opens && init_calls == warm_inits);
    selected_input_ids[0] = USB_INPUT;
    selected_input_count = 1;
    assert(!carrot_audio_recording_start_device(first_scope, snapshot, DESK_INPUT, 48000, 1, &status) && status == CA_BACKEND);
    assert(strstr(carrot_audio_error(), "no longer connected"));
    assert(metadata_reads == 5 && metadata_frees == 5 && input_opens == before_opens && init_calls == warm_inits);

    fail_open = true;
    assert(!carrot_audio_recording_start_device(first_scope, snapshot, USB_INPUT, 48000, 1, &status) && status == CA_BACKEND);
    assert(last_opened == USB_INPUT && refs == 2 && input_opens == before_opens + 1 && !ca_recording_active);
    fail_open = false;
    CaRecording *selected = carrot_audio_recording_start_device(first_scope, snapshot, USB_INPUT, 48000, 1, &status);
    assert(selected && status == CA_OK && refs == 3 && last_opened == USB_INPUT && input_opens == before_opens + 2);
    carrot_audio_input_drop(snapshot + 1);
    assert(ca_input_snapshot(snapshot) && refs == 3);
    carrot_audio_input_drop(snapshot);
    carrot_audio_input_drop(snapshot);
    assert(!ca_input_snapshot(snapshot) && refs == 3);
    carrot_audio_output_drop(first_scope);
    assert(refs == 2 && input_stream.live);
    assert(carrot_audio_input_scan(first_scope, ids, CA_CATALOG_ROWS, names, sizeof(names), &rejected) == CA_UNAVAILABLE);
    assert(!rejected && metadata_reads == 7 && metadata_frees == 7);
    selected_input_count = 0;
    assert(carrot_audio_input_scan(second_scope, ids, CA_CATALOG_ROWS, names, sizeof(names), &rejected) == 0);
    assert(rejected && metadata_reads == 8 && metadata_frees == 8 && refs == 2 && input_stream.live);
    carrot_audio_input_drop(rejected);
    carrot_audio_output_drop(first_scope);
    carrot_audio_output_drop(second_scope);
    assert(refs == 1 && input_stream.live && !ca_catalog_count);
    carrot_audio_recording_close(selected);
    assert(!refs && !input_stream.live && !unfreed_inputs);
}
#endif

int main(void) {
#ifdef CA_RECORDING_ENABLED
    ca_api = (CaApi){
        .GetVersion = mock_version, .GetError = mock_error, .IsMainThread = mock_main,
        .SetMainReady = mock_ready, .InitSubSystem = mock_init, .QuitSubSystem = mock_quit,
        .OpenAudioDeviceStream = mock_open, .DestroyAudioStream = mock_destroy,
        .GetAudioStreamQueued = mock_queue, .PauseAudioStreamDevice = mock_pause,
        .ResumeAudioStreamDevice = mock_resume, .ClearAudioStream = mock_clear,
        .GetAudioStreamAvailable = mock_available, .GetAudioStreamData = mock_read,
        .SetAudioStreamPutCallback = mock_set_put, .GetAudioPlaybackDevices = mock_outputs,
        .GetAudioDeviceName = mock_device_name, .free = mock_free,
        .GetAudioRecordingDevices = mock_inputs, .IsAudioDevicePhysical = mock_is_physical,
        .IsAudioDevicePlayback = mock_is_playback,
    };
    check_no_implicit_recording_and_rollback();
    check_bounded_delivery_and_stop();
    check_warm_input_choices();
    puts("recording mock: passive input catalog, explicit start, bounded frames, and independent scoped stop");
#else
    int status = 0;
    assert(!carrot_audio_recording_start(48000, 1, &status) && status == CA_UNAVAILABLE);
    carrot_audio_recording_close(NULL);
    puts("recording mock: unsupported target fails closed before provider access");
#endif
    return 0;
}
