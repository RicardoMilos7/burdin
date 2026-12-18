// Deterministic Win32 haptic ownership/watchdog tests, with no Windows API,
// devices, timers, threads, sleeping, or desktop. Simulate expired callbacks.
#include <assert.h>
#include <stddef.h>
#include <stdint.h>

#define WINAPI
#define CALLBACK
#define TRUE 1
#define ERROR_SUCCESS 0u
#define ERROR_DEVICE_NOT_CONNECTED 1167u
#define XUSER_MAX_COUNT 4u
#define SRWLOCK_INIT 0

enum { CW_RUMBLE_MAX_MS = 2000 };
typedef void VOID;
typedef uint32_t DWORD;
typedef uint64_t ULONGLONG;
typedef int SRWLOCK;
typedef void *PTP_CALLBACK_INSTANCE;
typedef struct FILETIME { DWORD low, high; } FILETIME;
typedef struct XINPUT_VIBRATION { uint16_t low, high; } XINPUT_VIBRATION;
typedef struct FakeTimer *PTP_TIMER;
typedef void (*FakeCallback)(PTP_CALLBACK_INSTANCE, void *, PTP_TIMER);
typedef struct FakeTimer {
    FakeCallback callback;
    void *context;
    uint64_t delay;
    int drained, closed;
} FakeTimer;

static ULONGLONG clock_ms;
static FakeTimer timers[4];
static size_t timer_count;
static int locked, fail_timer, late_callback;
static void AcquireSRWLockExclusive(SRWLOCK *lock) { assert(!*lock && !locked); *lock = locked = 1; }
static void ReleaseSRWLockExclusive(SRWLOCK *lock) { assert(*lock && locked); *lock = locked = 0; }
static void AcquireSRWLockShared(SRWLOCK *lock) { AcquireSRWLockExclusive(lock); }
static void ReleaseSRWLockShared(SRWLOCK *lock) { ReleaseSRWLockExclusive(lock); }
static ULONGLONG GetTickCount64(void) { return clock_ms; }
static PTP_TIMER CreateThreadpoolTimer(FakeCallback callback, void *context, void *environment) {
    assert(!environment && !locked);
    if (fail_timer) return NULL;
    assert(timer_count < sizeof(timers) / sizeof(*timers));
    PTP_TIMER timer = &timers[timer_count++];
    *timer = (FakeTimer){.callback = callback, .context = context};
    return timer;
}
static void SetThreadpoolTimer(PTP_TIMER timer, const FILETIME *due, DWORD period, DWORD tolerance) {
    assert(timer && !timer->closed && !period && !tolerance);
    timer->delay = due ? (UINT64_C(0) - (due->low | ((uint64_t)due->high << 32))) / 10000 : 0;
    if (due) assert(locked && timer->delay && timer->delay <= CW_RUMBLE_MAX_MS);
}
static void fire(PTP_TIMER timer) {
    assert(!locked && timer && !timer->closed);
    timer->delay = 0;
    timer->callback(NULL, timer->context, timer);
}
static void WaitForThreadpoolTimerCallbacks(PTP_TIMER timer, int cancel) {
    assert(cancel && !locked && !timer->delay && !timer->closed);
    if (late_callback) fire(timer); // callback already in flight on close
    timer->drained = 1;
}
static void CloseThreadpoolTimer(PTP_TIMER timer) {
    assert(!locked && timer->drained && !timer->delay && !timer->closed);
    timer->closed = 1;
}

#include "../win32_rumble.h"

static XINPUT_VIBRATION motors[XUSER_MAX_COUNT];
static DWORD last_device;
static unsigned writes;
static int refuse_nonzero, disconnected;
static DWORD record(DWORD device, XINPUT_VIBRATION *pulse) {
    assert(device < XUSER_MAX_COUNT && locked);
    last_device = device;
    ++writes;
    if (disconnected) return ERROR_DEVICE_NOT_CONNECTED;
    if ((pulse->low || pulse->high) && refuse_nonzero) return 1;
    motors[device] = *pulse;
    return ERROR_SUCCESS;
}

int main(void) {
    CwWin32Rumble a = {0}, b = {0}, c = {0};
    assert(!cw_win32_rumble_running(&a) && cw_win32_rumble_stop(&a));
    assert(!cw_win32_rumble_start(&a, record, 0, 10, 10, 2001));
    fail_timer = 1;
    assert(!cw_win32_rumble_start(&a, record, 0, 10, 10, 100));
    assert(!writes && !a.timer);
    fail_timer = 0;

    clock_ms = 100;
    assert(cw_win32_rumble_start(&a, record, 0, 100, 200, 50));
    assert(writes == 1 && a.timer->delay == 50 && cw_win32_rumble_running(&a));
    assert(motors[0].low == 100 && motors[0].high == 200);
    clock_ms = 130;
    assert(cw_win32_rumble_start(&a, record, 0, 300, 400, 100)); // same slot, renewed
    clock_ms = 150;
    fire(a.timer); // old expiry must reschedule without a zero request
    assert(writes == 2 && a.timer->delay == 80 && motors[0].low == 300);
    assert(cw_win32_rumble_start(&b, record, 0, 500, 600, 80)); // another loop owns slot 0
    assert(cw_win32_rumble_start(&c, record, 1, 700, 0, 150)); // independent slot
    assert(last_device == 1 && cw_win32_rumble_running(&b) && !cw_win32_rumble_running(&a));

    clock_ms = 230;
    fire(a.timer); // old owner's expiry cannot zero anyone's motor
    assert(writes == 4 && motors[0].low == 500 && motors[1].low == 700);
    late_callback = 1;
    PTP_TIMER before = a.timer;
    cw_win32_rumble_dispose(&a); // drains before close, including losing-owner callback
    assert(before->closed && !a.timer && writes == 4 && motors[0].low == 500);
    fire(b.timer); // independent expiry without a UI pump
    assert(writes == 5 && !motors[0].low && !motors[0].high && motors[1].low == 700);
    assert(!cw_win32_rumble_running(&b) && cw_win32_rumble_stop(&b) && writes == 5);

    assert(cw_win32_rumble_stop(&c) && writes == 6 && !motors[1].low);
    assert(cw_win32_rumble_start(&c, record, 1, 11, 0, 100));
    disconnected = 1;
    assert(cw_win32_rumble_stop(&c) && !cw_win32_rumble_running(&c));
    disconnected = 0;
    assert(cw_win32_rumble_start(&c, record, 1, 99, 0, 100));
    refuse_nonzero = 1;
    assert(!cw_win32_rumble_start(&c, record, 1, 33, 0, 100));
    assert(!cw_win32_rumble_running(&c) && !motors[1].low); // failed replacement stopped old request
    refuse_nonzero = 0;
    assert(cw_win32_rumble_start(&c, record, 1, 55, 0, 2000));
    before = c.timer;
    cw_win32_rumble_dispose(&c); // active owner stops before timer/DLL retirement
    assert(!c.timer && before->drained && before->closed && !motors[1].low);
    cw_win32_rumble_dispose(&b);
    assert(!locked && !cw_win32_rumble_owners[0] && !cw_win32_rumble_owners[1]);
    return 0;
}
