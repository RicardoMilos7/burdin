// Provider-free fixture: synthetic PCM and an ordinary OS producer thread.
// No SDL declarations, link input, provider, microphone, files or network.
#include "../native/capture_ring.h"

#include <assert.h>
#include <stdio.h>
#ifdef NDEBUG
#error Run the capture ring fixture with assertions enabled.
#endif

#ifdef CA_CAPTURE_RING_ATOMICS
#ifdef _WIN32
#include <process.h>
#else
#include <pthread.h>
#include <sched.h>
#endif

static void check_frames_and_bounds(void) {
    CaCaptureRing ring;
    int16_t output[8] = {10, 11, 12, 13, 14, 15, 16, 17};
    int16_t stereo[6] = {INT16_MIN, INT16_MAX, 1234, -1234, 17, -29};
    int16_t oversized[CA_CAPTURE_RING_FRAMES * 2 + 2] = {0};
    bool loss = true;

    assert(!ca_capture_ring_init(NULL, 2));
    assert(!ca_capture_ring_init(&ring, 0));
    assert(ca_capture_ring_try_write(&ring, stereo, 2) == CA_CAPTURE_RING_INVALID);
    assert(ca_capture_ring_try_read(&ring, output, 2, &loss) == CA_CAPTURE_RING_INVALID);
    assert(output[0] == 10 && loss);
    assert(!ca_capture_ring_init(&ring, 3));

    assert(ca_capture_ring_init(&ring, 2));
    assert(ca_capture_ring_try_write(&ring, NULL, 0) == CA_CAPTURE_RING_WRITTEN);
    assert(ca_capture_ring_try_write(&ring, NULL, 2) == CA_CAPTURE_RING_INVALID);
    assert(ca_capture_ring_try_write(&ring, stereo, 1) == CA_CAPTURE_RING_INVALID);
    assert(ca_capture_ring_try_write(&ring, oversized, sizeof(oversized) / sizeof(*oversized)) == CA_CAPTURE_RING_INVALID);
    assert(ca_capture_ring_try_read(&ring, NULL, 2, &loss) == CA_CAPTURE_RING_INVALID);
    assert(ca_capture_ring_try_read(&ring, output, 1, &loss) == CA_CAPTURE_RING_INVALID);
    assert(ca_capture_ring_try_read(&ring, oversized, sizeof(oversized) / sizeof(*oversized), &loss) ==
        CA_CAPTURE_RING_INVALID);
    assert(output[0] == 10 && loss);
    assert(ca_capture_ring_try_read(&ring, NULL, 0, &loss) == 0 && !loss);

    assert(ca_capture_ring_try_write(&ring, stereo, 6) == CA_CAPTURE_RING_WRITTEN);
    stereo[0] = 0; // It was copied into the ring, not retained.
    assert(ca_capture_ring_try_read(&ring, output, 4, &loss) == 2 && !loss);
    assert(output[0] == INT16_MIN && output[1] == INT16_MAX && output[2] == 1234 && output[3] == -1234);
    assert(output[4] == 14 && output[5] == 15 && output[6] == 16 && output[7] == 17);
    assert(ca_capture_ring_try_read(&ring, output + 4, 4, &loss) == 1 && !loss);
    assert(output[4] == 17 && output[5] == -29 && output[6] == 16 && output[7] == 17);
    assert(ca_capture_ring_try_read(&ring, output + 6, 2, &loss) == 0 && !loss);
    assert(output[6] == 16 && output[7] == 17);
}

static void check_full_is_atomic_and_loss_is_sticky(void) {
    CaCaptureRing ring;
    int16_t filled[CA_CAPTURE_RING_FRAMES];
    int16_t drained[CA_CAPTURE_RING_FRAMES] = {0};
    int16_t extra[2] = {313, -919};
    bool loss = false;
    for (size_t i = 0; i < CA_CAPTURE_RING_FRAMES; ++i) filled[i] = (int16_t)i;
    assert(ca_capture_ring_init(&ring, 1));

    // One free frame, two requested: none of the offered frames fit.
    assert(ca_capture_ring_try_write(&ring, filled, CA_CAPTURE_RING_FRAMES - 1) == CA_CAPTURE_RING_WRITTEN);
    assert(ca_capture_ring_try_write(&ring, extra, 2) == CA_CAPTURE_RING_FULL);
    assert(ca_capture_ring_try_read(&ring, drained, CA_CAPTURE_RING_FRAMES, &loss) ==
        CA_CAPTURE_RING_FRAMES - 1 && loss);
    assert(!memcmp(filled, drained, (CA_CAPTURE_RING_FRAMES - 1) * sizeof(*filled)));
    assert(drained[CA_CAPTURE_RING_FRAMES - 1] == 0);
    assert(ca_capture_ring_try_read(&ring, NULL, 0, &loss) == 0 && !loss);

    // All 4096 slots are usable; full and empty are not inferred from the
    // masked index. Passing no loss flag keeps the pending notification.
    assert(ca_capture_ring_try_write(&ring, filled, CA_CAPTURE_RING_FRAMES) == CA_CAPTURE_RING_WRITTEN);
    assert(ca_capture_ring_try_write(&ring, extra, 1) == CA_CAPTURE_RING_FULL);
    assert(ca_capture_ring_try_write(&ring, extra, 2) == CA_CAPTURE_RING_FULL);
    assert(ca_capture_ring_try_read(&ring, drained, CA_CAPTURE_RING_FRAMES, NULL) == CA_CAPTURE_RING_FRAMES);
    assert(!memcmp(filled, drained, sizeof(filled)));
    assert(ca_capture_ring_try_read(&ring, NULL, 0, &loss) == 0 && loss);
    assert(ca_capture_ring_try_read(&ring, NULL, 0, &loss) == 0 && !loss);

    ca_capture_ring_note_loss(&ring);
    assert(ca_capture_ring_try_read(&ring, NULL, 1, &loss) == CA_CAPTURE_RING_INVALID && !loss);
    assert(ca_capture_ring_try_read(&ring, NULL, 0, &loss) == 0 && loss);
    assert(ca_capture_ring_try_write(&ring, extra, 2) == CA_CAPTURE_RING_WRITTEN);
    assert(ca_capture_ring_try_read(&ring, drained, 2, &loss) == 2 && !loss);
    assert(drained[0] == 313 && drained[1] == -919);
}

static void check_ring_and_cursor_wrap(void) {
    CaCaptureRing ring;
    int16_t input[8] = {11, -11, 12, -12, 13, -13, 14, -14};
    int16_t output[8] = {0};
    bool loss = true;
    assert(ca_capture_ring_init(&ring, 2));
    // Seed a logically empty ring with two physical frames before the end;
    // publication of four frames crosses the ring end and UINT32_MAX.
    ca_capture_counter_release(&ring.read_seq, UINT32_MAX - 1u);
    ca_capture_counter_release(&ring.write_seq, UINT32_MAX - 1u);
    assert(ca_capture_ring_try_write(&ring, input, 8) == CA_CAPTURE_RING_WRITTEN);
    assert(ca_capture_counter_acquire(&ring.write_seq) == 2);
    assert(ca_capture_ring_try_read(&ring, output, 6, &loss) == 3 && !loss);
    assert(ca_capture_counter_acquire(&ring.read_seq) == 1);
    assert(!memcmp(input, output, 6 * sizeof(*input)));
    assert(output[6] == 0 && output[7] == 0);
    assert(ca_capture_ring_try_read(&ring, output + 6, 2, &loss) == 1 && !loss);
    assert(ca_capture_counter_acquire(&ring.read_seq) == 2);
    assert(!memcmp(input, output, sizeof(input)));
}

enum { STRESS_FRAMES = 49159, PRODUCER_BATCH = 17, CONSUMER_BATCH = 37, MAX_IDLE_YIELDS = 2000000 };

static int16_t sample_for(size_t frame) {
    return (int16_t)((int32_t)(frame % 65535u) - 32767);
}
static void yield_fixture_thread(void) {
#ifdef _WIN32
    Sleep(0);
#else
    (void)sched_yield();
#endif
}
static void produce(CaCaptureRing *ring) {
    size_t sent = 0;
    unsigned idle = 0;
    while (sent < STRESS_FRAMES) {
        size_t n = STRESS_FRAMES - sent;
        if (n > PRODUCER_BATCH) n = PRODUCER_BATCH;
        int16_t samples[PRODUCER_BATCH * 2];
        for (size_t i = 0; i < n; ++i) {
            const int16_t left = sample_for(sent + i);
            samples[2 * i] = left;
            samples[2 * i + 1] = (int16_t)(-(int32_t)left);
        }
        int result = ca_capture_ring_try_write(ring, samples, n * 2);
        if (result == CA_CAPTURE_RING_FULL) {
            assert(++idle < MAX_IDLE_YIELDS);
            yield_fixture_thread();
        } else {
            assert(result == CA_CAPTURE_RING_WRITTEN);
            sent += n;
            idle = 0;
        }
    }
}
#ifdef _WIN32
static unsigned __stdcall producer_thread(void *data) {
    produce(data);
    return 0;
}
#else
static void *producer_thread(void *data) {
    produce(data);
    return NULL;
}
#endif
static void check_concurrent_order(void) {
    CaCaptureRing ring;
    assert(ca_capture_ring_init(&ring, 2));
    ca_capture_counter_release(&ring.read_seq, UINT32_MAX - 73u);
    ca_capture_counter_release(&ring.write_seq, UINT32_MAX - 73u);
#ifdef _WIN32
    uintptr_t writer = _beginthreadex(NULL, 0, producer_thread, &ring, 0, NULL);
    assert(writer);
#else
    pthread_t writer;
    assert(pthread_create(&writer, NULL, producer_thread, &ring) == 0);
#endif
    size_t received = 0;
    unsigned idle = 0;
    while (received < STRESS_FRAMES) {
        int16_t output[CONSUMER_BATCH * 2];
        int count = ca_capture_ring_try_read(&ring, output, CONSUMER_BATCH * 2, NULL);
        assert(count >= 0 && count <= CONSUMER_BATCH);
        if (!count) {
            assert(++idle < MAX_IDLE_YIELDS);
            yield_fixture_thread();
            continue;
        }
        assert((size_t)count <= STRESS_FRAMES - received);
        for (int i = 0; i < count; ++i) {
            int16_t left = sample_for(received + (size_t)i);
            assert(output[2 * i] == left && output[2 * i + 1] == (int16_t)(-(int32_t)left));
        }
        received += (size_t)count;
        idle = 0;
    }
#ifdef _WIN32
    assert(WaitForSingleObject((HANDLE)writer, INFINITE) == WAIT_OBJECT_0);
    assert(CloseHandle((HANDLE)writer));
#else
    assert(pthread_join(writer, NULL) == 0);
#endif
    assert(ca_capture_ring_try_read(&ring, NULL, 0, NULL) == 0);
}
#endif

int main(void) {
#ifdef CA_CAPTURE_RING_ATOMICS
    check_frames_and_bounds();
    check_full_is_atomic_and_loss_is_sticky();
    check_ring_and_cursor_wrap();
    check_concurrent_order();
    puts("capture ring: whole frames, bounded overrun, wraparound and SPSC order passed");
#else
    CaCaptureRing ring = {0};
    int16_t sample = 42;
    bool loss = true;
    assert(!ca_capture_ring_init(&ring, 1));
    ca_capture_ring_note_loss(&ring);
    assert(ca_capture_ring_try_write(&ring, &sample, 1) == CA_CAPTURE_RING_INVALID);
    assert(ca_capture_ring_try_read(&ring, &sample, 1, &loss) == CA_CAPTURE_RING_INVALID);
    assert(sample == 42 && loss);
    puts("capture ring: unsupported lock-free atomics fail closed");
#endif
    return 0;
}
