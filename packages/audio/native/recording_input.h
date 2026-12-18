// Included only by carrot_audio.c. Opening a paused SDL recording stream can
// already open the physical input; only the explicit Start entry calls it.
#include "capture_ring.h"

typedef struct CaRecording CaRecording;
enum { CA_RECORDING_FAULT = -5, CA_RECORDING_BUSY = -6 };

#if defined(CA_LOAD) && defined(CA_CAPTURE_RING_ATOMICS)
#define CA_RECORDING_ENABLED 1
#endif

#include "input_catalog.h"

#ifdef CA_RECORDING_ENABLED
enum { CA_RECORDING_RAW_QUEUE_LIMIT = 64 * 1024 };

struct CaRecording {
    CaStream *stream;
    CaCaptureRing ring;
    CaCaptureCounter fault_or_stopping;
    int bytes_per_frame;
    int16_t scratch[CA_CAPTURE_RING_FRAMES * 2];
};

static bool ca_recording_active; // Only accessed on the validated main thread.

static void ca_recording_fault(CaRecording *in, CaStream *stream) {
    ca_capture_counter_release(&in->fault_or_stopping, 1);
    (void)ca_api.ClearAudioStream(stream);
}

static void ca_recording_overrun(CaRecording *in, CaStream *stream) {
    ca_capture_ring_note_loss(&in->ring);
    if (!ca_api.ClearAudioStream(stream)) ca_capture_counter_release(&in->fault_or_stopping, 1);
}

// SDL serializes this stream's put callbacks using its own recursive stream
// mutex. They act as one producer even if the default input moves between
// backend threads. This callback does not call Carrot, wait for the UI, hold
// an app mutex, operate on the device lifecycle, or persist captured PCM.
static void ca_recording_put(void *data, CaStream *stream, int added, int total) {
    (void)added;
    (void)total; // SDL's hints are not exact converted frame counts.
    CaRecording *in = data;
    if (ca_capture_counter_acquire(&in->fault_or_stopping)) {
        (void)ca_api.ClearAudioStream(stream);
        return;
    }
    int raw = ca_api.GetAudioStreamQueued(stream);
    if (raw < 0) {
        ca_recording_fault(in, stream);
        return;
    }
    if (raw > CA_RECORDING_RAW_QUEUE_LIMIT) {
        // Cap the *retained* source queue even when no one polls the ring.
        // SDL may have allocated its current backend packet before entering.
        ca_recording_overrun(in, stream);
        return;
    }
    int available = ca_api.GetAudioStreamAvailable(stream);
    if (available < 0) {
        ca_recording_fault(in, stream);
        return;
    }
    const int frame_bytes = in->bytes_per_frame;
    const int max_bytes = CA_CAPTURE_RING_FRAMES * frame_bytes;
    int whole = available - available % frame_bytes;
    const int wanted = whole < max_bytes ? whole : max_bytes;
    if (!wanted) return; // May be source data held for resampling lookahead.

    // SDL explicitly permits GetAudioStreamData from a put callback. It
    // converts to the destination PCM16 spec into this fixed scratch block.
    int read = ca_api.GetAudioStreamData(stream, in->scratch, wanted);
    if (read < 0 || read > wanted || read % frame_bytes) {
        ca_recording_fault(in, stream);
        return;
    }
    int stored = ca_capture_ring_try_write(&in->ring, in->scratch, (size_t)read / sizeof(int16_t));
    if (stored == CA_CAPTURE_RING_INVALID) {
        ca_recording_fault(in, stream);
        return;
    }
    // Prefer existing unread PCM over an incoming block we cannot retain.
    // Also shed excess source data if this callback exhausted its work cap.
    if (stored == CA_CAPTURE_RING_FULL || whole > wanted) ca_recording_overrun(in, stream);
}

static void ca_recording_scrub(void *bytes, size_t count) {
    volatile unsigned char *out = bytes;
    for (size_t i = 0; i < count; ++i) out[i] = 0;
}

static void ca_recording_release(CaRecording *in) {
    // No samples are published by a newly entered callback during shutdown.
    ca_capture_counter_release(&in->fault_or_stopping, 1);
    if (in->stream) {
        // Pause only to stop SDL queueing between detach and close. A paused
        // stream can still have the physical input open; it is NOT Stop.
        if (ca_api.PauseAudioStreamDevice(in->stream)) {
            // SDL's setter waits out the in-flight put callback under the
            // stream lock. NULL prevents any subsequent invocation.
            (void)ca_api.SetAudioStreamPutCallback(in->stream, NULL, NULL);
        }
        // If pause failed, leave the draining callback intact through
        // Destroy. Destroy unbinds/closes the paired device, synchronizing
        // with its callback before the userdata can be freed.
        ca_api.DestroyAudioStream(in->stream);
    }
    ca_api.QuitSubSystem(CA_INIT_AUDIO);
    ca_recording_scrub(in->ring.samples, sizeof(in->ring.samples));
    ca_recording_scrub(in->scratch, sizeof(in->scratch));
    free(in);
    ca_recording_active = false;
}
#endif

static CaRecording *ca_recording_start_for(uint64_t scope, uint64_t generation, uint32_t device,
    int rate, int channels, int *status) {
    if (!status) return NULL;
    if (rate < 8000 || rate > 192000 || (channels != 1 && channels != 2)) {
        *status = ca_fail(CA_INVALID, "start recording", "invalid PCM16 format");
        return NULL;
    }
#ifndef CA_RECORDING_ENABLED
    (void)scope;
    (void)generation;
    (void)device;
    *status = ca_fail(CA_UNAVAILABLE, "start recording", "no supported provider and lock-free capture ring for this target");
    return NULL;
#else
    const bool use_default = device == CA_RECORDING_DEFAULT;
    *status = use_default ? ca_audio_ready("start recording") : ca_check_selected_input(scope, generation, device);
    if (*status < 0) return NULL;
    if (!ca_api.GetAudioStreamAvailable || !ca_api.GetAudioStreamData || !ca_api.SetAudioStreamPutCallback) {
        *status = ca_fail(CA_UNAVAILABLE, "start recording", "SDL provider lacks recording stream functions");
        return NULL;
    }
    if (ca_recording_active) {
        *status = CA_RECORDING_BUSY;
        return NULL;
    }

    CaRecording *in = calloc(1, sizeof(*in));
    if (!in) {
        *status = ca_fail(CA_BACKEND, "start recording", "cannot allocate bounded recording buffers");
        return NULL;
    }
    ca_capture_counter_init(&in->fault_or_stopping, 0);
    if (!ca_capture_counter_lock_free(&in->fault_or_stopping) ||
        !ca_capture_ring_init(&in->ring, (unsigned)channels)) {
        *status = ca_fail(CA_UNAVAILABLE, "start recording", "capture atomics are not lock-free");
        free(in);
        return NULL;
    }
    in->bytes_per_frame = channels * (int)sizeof(int16_t);
    ca_recording_active = true;
    *status = ca_init_audio();
    if (*status < 0) {
        ca_recording_active = false;
        free(in); // Failed initialization supplied no owned AUDIO reference.
        return NULL;
    }

    const uint16_t one = 1;
    CaSpec spec = { *(const unsigned char *)&one ? CA_S16LE : CA_S16BE, channels, rate };
    in->stream = ca_api.OpenAudioDeviceStream(device, &spec, NULL, NULL);
    if (!in->stream) {
        *status = ca_fail(CA_BACKEND, use_default ? "open default recording input" : "open selected recording input",
            ca_api.GetError());
    } else if (!ca_api.SetAudioStreamPutCallback(in->stream, ca_recording_put, in)) {
        *status = ca_fail(CA_BACKEND, "attach recording callback", ca_api.GetError());
    } else if (!ca_api.ResumeAudioStreamDevice(in->stream)) {
        *status = ca_fail(CA_BACKEND, use_default ? "start capture on default input" : "start capture on selected input",
            ca_api.GetError());
    } else {
        *status = CA_OK;
        return in;
    }

    // Error text is copied above, before rollback can overwrite SDL_GetError.
    ca_recording_release(in);
    return NULL;
#endif
}

CaRecording *carrot_audio_recording_start(int rate, int channels, int *status) {
    return ca_recording_start_for(0, 0, CA_RECORDING_DEFAULT, rate, channels, status);
}

CaRecording *carrot_audio_recording_start_device(uint64_t scope, uint64_t generation, uint32_t device,
    int rate, int channels, int *status) {
    if (!status) return NULL;
    // The physical choice path must never reach the default sentinel.
    if (!ca_nondefault_device_id(device)) {
        *status = ca_fail(CA_INVALID, "start selected recording", "invalid physical input ID");
        return NULL;
    }
    return ca_recording_start_for(scope, generation, device, rate, channels, status);
}

int carrot_audio_recording_pull(CaRecording *in, int16_t *samples, size_t count, int *overrun) {
#ifdef CA_RECORDING_ENABLED
    if (!in || !overrun || !ca_capture_ring_buffer_ok(&in->ring, samples, count)) return CA_INVALID;
    if (ca_capture_counter_acquire(&in->fault_or_stopping)) return CA_RECORDING_FAULT;
    bool lost = false;
    int frames = ca_capture_ring_try_read(&in->ring, samples, count, &lost);
    if (frames < 0) return CA_RECORDING_FAULT;
    *overrun = lost ? 1 : 0;
    return frames;
#else
    (void)in;
    (void)samples;
    (void)count;
    (void)overrun;
    return CA_UNAVAILABLE;
#endif
}

void carrot_audio_recording_close(CaRecording *in) {
#ifdef CA_RECORDING_ENABLED
    // The Carrot owner is !Send/!Sync and closes on the same main thread.
    if (in) ca_recording_release(in);
#else
    (void)in;
#endif
}
