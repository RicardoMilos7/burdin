// Private, provider-free PCM16 buffer. This is not a capture API. Exactly one
// producer writes/notes loss and one consumer reads. Initialize a valid,
// naturally aligned object before sharing it; never copy, reinitialize,
// relocate or destroy it while either thread can use it. Caller sample
// buffers and the optional loss flag must not alias the ring's storage.
#ifndef CARROT_CAPTURE_RING_H
#define CARROT_CAPTURE_RING_H

#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

enum { CA_CAPTURE_RING_FRAMES = 4096 };
enum { CA_CAPTURE_RING_INVALID = -1, CA_CAPTURE_RING_FULL = 0, CA_CAPTURE_RING_WRITTEN = 1 };

_Static_assert(CA_CAPTURE_RING_FRAMES > 0 &&
    (CA_CAPTURE_RING_FRAMES & (CA_CAPTURE_RING_FRAMES - 1)) == 0 &&
    CA_CAPTURE_RING_FRAMES < 0x80000000ULL, "capture ring needs a small power of two capacity");

// Explicit opt-out for the unsupported-platform fixture. It can disable but
// cannot enable atomics. Do not emit even a fallback atomic op on a weak C11
// implementation: on some such targets it would require an external lock.
#if !defined(CARROT_CAPTURE_RING_NO_ATOMICS)
#if defined(_WIN32) && (defined(_M_IX86) || defined(_M_X64) || defined(_M_ARM64) || \
    defined(__i386__) || defined(__x86_64__) || defined(__aarch64__))
#define CA_CAPTURE_RING_WIN_ATOMICS 1
#elif !defined(_WIN32) && !defined(__STDC_NO_ATOMICS__)
#include <stdatomic.h>
#if UINT_MAX == UINT32_MAX && ATOMIC_INT_LOCK_FREE == 2
#define CA_CAPTURE_RING_C11_ATOMICS 1
#endif
#endif
#endif

#if defined(CA_CAPTURE_RING_WIN_ATOMICS)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
typedef volatile LONG CaCaptureCounter;
_Static_assert(sizeof(LONG) == sizeof(uint32_t), "Interlocked counter size");

// Interlocked operations on supported Windows CPUs have full barriers.
// Their lock-free contract requires properly aligned 32-bit storage.
static inline bool ca_capture_counter_lock_free(CaCaptureCounter *counter) {
    return (uintptr_t)counter % 4 == 0;
}
static inline LONG ca_capture_counter_bits(uint32_t number) {
    LONG bits;
    memcpy(&bits, &number, sizeof(bits));
    return bits;
}
static inline void ca_capture_counter_init(CaCaptureCounter *counter, uint32_t number) {
    *counter = ca_capture_counter_bits(number); // exclusive, before publication
}
static inline uint32_t ca_capture_counter_acquire(CaCaptureCounter *counter) {
    return (uint32_t)InterlockedCompareExchange(counter, 0, 0);
}
static inline uint32_t ca_capture_counter_relaxed(CaCaptureCounter *counter) {
    return ca_capture_counter_acquire(counter); // Stronger ordering is fine.
}
static inline void ca_capture_counter_release(CaCaptureCounter *counter, uint32_t number) {
    (void)InterlockedExchange(counter, ca_capture_counter_bits(number));
}
static inline uint32_t ca_capture_counter_take(CaCaptureCounter *counter) {
    return (uint32_t)InterlockedExchange(counter, 0);
}

#elif defined(CA_CAPTURE_RING_C11_ATOMICS)
typedef _Atomic unsigned int CaCaptureCounter;

static inline bool ca_capture_counter_lock_free(CaCaptureCounter *counter) {
    return atomic_is_lock_free(counter);
}
static inline void ca_capture_counter_init(CaCaptureCounter *counter, uint32_t number) {
    atomic_init(counter, (unsigned int)number);
}
static inline uint32_t ca_capture_counter_acquire(CaCaptureCounter *counter) {
    return (uint32_t)atomic_load_explicit(counter, memory_order_acquire);
}
static inline uint32_t ca_capture_counter_relaxed(CaCaptureCounter *counter) {
    return (uint32_t)atomic_load_explicit(counter, memory_order_relaxed);
}
static inline void ca_capture_counter_release(CaCaptureCounter *counter, uint32_t number) {
    atomic_store_explicit(counter, (unsigned int)number, memory_order_release);
}
static inline uint32_t ca_capture_counter_take(CaCaptureCounter *counter) {
    return (uint32_t)atomic_exchange_explicit(counter, 0, memory_order_acq_rel);
}
#endif

#if defined(CA_CAPTURE_RING_WIN_ATOMICS) || defined(CA_CAPTURE_RING_C11_ATOMICS)
#define CA_CAPTURE_RING_ATOMICS 1

typedef struct {
    CaCaptureCounter read_seq, write_seq, loss_pending;
    unsigned channels;
    int16_t samples[CA_CAPTURE_RING_FRAMES * 2];
} CaCaptureRing;

static inline bool ca_capture_ring_init(CaCaptureRing *ring, unsigned channels) {
    if (!ring) return false;
    ring->channels = 0;
    if (channels != 1 && channels != 2) return false;
#ifdef CA_CAPTURE_RING_WIN_ATOMICS
    // Validate placement before the Windows atomic storage is initialized.
    if (!ca_capture_counter_lock_free(&ring->read_seq) || !ca_capture_counter_lock_free(&ring->write_seq) ||
        !ca_capture_counter_lock_free(&ring->loss_pending)) return false;
#endif
    ca_capture_counter_init(&ring->read_seq, 0);
    ca_capture_counter_init(&ring->write_seq, 0);
    ca_capture_counter_init(&ring->loss_pending, 0);
#ifdef CA_CAPTURE_RING_C11_ATOMICS
    // Enforce the runtime property for these actual counter objects too.
    if (!ca_capture_counter_lock_free(&ring->read_seq) || !ca_capture_counter_lock_free(&ring->write_seq) ||
        !ca_capture_counter_lock_free(&ring->loss_pending)) return false;
#endif
    ring->channels = channels;
    return true;
}

static inline bool ca_capture_ring_buffer_ok(const CaCaptureRing *ring, const void *buffer, size_t count) {
    return ring && (ring->channels == 1 || ring->channels == 2) && (buffer || !count) &&
        count <= CA_CAPTURE_RING_FRAMES * ring->channels && count % ring->channels == 0;
}

// Coalesce one or more losses. A producer can mark loss outside a write if
// it discards input before it reaches this ring.
static inline void ca_capture_ring_note_loss(CaCaptureRing *ring) {
    if (ring && ring->channels) ca_capture_counter_release(&ring->loss_pending, 1);
}

// Count is samples, not bytes or frames. Copy the whole request or none of
// it. On FULL, preserve unread samples and mark a discontinuity. INVALID
// does not change the ring or the loss flag. An empty write is a no-op.
static inline int ca_capture_ring_try_write(CaCaptureRing *ring, const int16_t *source, size_t count) {
    if (!ca_capture_ring_buffer_ok(ring, source, count)) return CA_CAPTURE_RING_INVALID;
    if (!count) return CA_CAPTURE_RING_WRITTEN;
    const size_t channels = ring->channels;
    const size_t frames = count / channels;
    const uint32_t write = ca_capture_counter_relaxed(&ring->write_seq);
    const uint32_t read = ca_capture_counter_acquire(&ring->read_seq);
    const uint32_t occupied = write - read; // Modulo 2^32, never a signed delta.
    if (occupied > CA_CAPTURE_RING_FRAMES) return CA_CAPTURE_RING_INVALID;
    if (frames > CA_CAPTURE_RING_FRAMES - occupied) {
        ca_capture_ring_note_loss(ring);
        return CA_CAPTURE_RING_FULL;
    }

    const size_t start = write & (CA_CAPTURE_RING_FRAMES - 1u);
    const size_t contiguous = CA_CAPTURE_RING_FRAMES - start;
    const size_t first = frames < contiguous ? frames : contiguous;
    memcpy(ring->samples + start * channels, source, first * channels * sizeof(*source));
    if (frames > first) {
        memcpy(ring->samples, source + first * channels, (frames - first) * channels * sizeof(*source));
    }
    // Publish the whole write only after its samples are visible.
    ca_capture_counter_release(&ring->write_seq, write + (uint32_t)frames);
    return CA_CAPTURE_RING_WRITTEN;
}

// Request capacity in samples. Return whole frames or INVALID. Only the
// returned prefix is written; remaining frames stay queued. A valid read
// with loss!=NULL takes the sticky flag, even with zero frames. The flag
// does not timestamp a gap; a concurrent loss can appear on the next read.
static inline int ca_capture_ring_try_read(CaCaptureRing *ring, int16_t *dest, size_t count, bool *loss) {
    if (!ca_capture_ring_buffer_ok(ring, dest, count)) return CA_CAPTURE_RING_INVALID;
    const size_t channels = ring->channels;
    const uint32_t read = ca_capture_counter_relaxed(&ring->read_seq);
    const uint32_t write = ca_capture_counter_acquire(&ring->write_seq);
    const uint32_t occupied = write - read;
    if (occupied > CA_CAPTURE_RING_FRAMES) return CA_CAPTURE_RING_INVALID;
    const size_t requested = count / channels;
    const size_t frames = requested < occupied ? requested : occupied;
    if (frames) {
        const size_t start = read & (CA_CAPTURE_RING_FRAMES - 1u);
        const size_t contiguous = CA_CAPTURE_RING_FRAMES - start;
        const size_t first = frames < contiguous ? frames : contiguous;
        memcpy(dest, ring->samples + start * channels, first * channels * sizeof(*dest));
        if (frames > first) {
            memcpy(dest + first * channels, ring->samples, (frames - first) * channels * sizeof(*dest));
        }
        // Slots become writable only after the consumer finished copying.
        ca_capture_counter_release(&ring->read_seq, read + (uint32_t)frames);
    }
    if (loss) *loss = ca_capture_counter_take(&ring->loss_pending) != 0;
    return (int)frames;
}

#else
// No mutex fallback. Keep the idle type usable so a future caller can
// report unsupported without opening a provider or starting capture.
typedef struct { unsigned unavailable; } CaCaptureRing;
static inline bool ca_capture_ring_init(CaCaptureRing *ring, unsigned channels) {
    (void)ring;
    (void)channels;
    return false;
}
static inline void ca_capture_ring_note_loss(CaCaptureRing *ring) { (void)ring; }
static inline int ca_capture_ring_try_write(CaCaptureRing *ring, const int16_t *source, size_t count) {
    (void)ring;
    (void)source;
    (void)count;
    return CA_CAPTURE_RING_INVALID;
}
static inline int ca_capture_ring_try_read(CaCaptureRing *ring, int16_t *dest, size_t count, bool *loss) {
    (void)ring;
    (void)dest;
    (void)count;
    (void)loss;
    return CA_CAPTURE_RING_INVALID;
}
#endif

#endif
