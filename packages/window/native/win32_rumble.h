// Private XInput output. The watchdog touches only this slot, never a window,
// UI queue, or application callback. Start/retire calls belong to the UI thread.
#ifndef CARROT_WINDOW_WIN32_RUMBLE_H
#define CARROT_WINDOW_WIN32_RUMBLE_H

typedef DWORD (WINAPI *CwWin32RumbleSet)(DWORD, XINPUT_VIBRATION *);
typedef struct CwWin32Rumble {
    PTP_TIMER timer;
    CwWin32RumbleSet set;
    DWORD device;
    ULONGLONG started;
    uint32_t milliseconds;
} CwWin32Rumble;

// XInput slots are shared across Win32 loops, including loops on other UI
// threads. Serialize output and allow only the latest owner of each slot to
// stop it. No process-wide XInputEnable state or nonzero background output.
static SRWLOCK cw_win32_rumble_lock = SRWLOCK_INIT;
static CwWin32Rumble *cw_win32_rumble_owners[XUSER_MAX_COUNT];

static void cw_win32_rumble_arm(CwWin32Rumble *pulse, uint32_t milliseconds) {
    // Relative time in 100 ns units, encoded as a negative FILETIME.
    uint64_t relative = UINT64_C(0) - (uint64_t)milliseconds * UINT64_C(10000);
    FILETIME due = {(DWORD)relative, (DWORD)(relative >> 32)};
    SetThreadpoolTimer(pulse->timer, &due, 0, 0);
}

static int cw_win32_rumble_stop_locked(CwWin32Rumble *pulse) {
    if (cw_win32_rumble_owners[pulse->device] != pulse) return 1;
    XINPUT_VIBRATION zero = {0};
    DWORD status = pulse->set(pulse->device, &zero);
    cw_win32_rumble_owners[pulse->device] = NULL;
    SetThreadpoolTimer(pulse->timer, NULL, 0, 0);
    return status == ERROR_SUCCESS || status == ERROR_DEVICE_NOT_CONNECTED;
}

static VOID CALLBACK cw_win32_rumble_expire(PTP_CALLBACK_INSTANCE instance, void *context, PTP_TIMER timer) {
    (void)instance;
    (void)timer;
    CwWin32Rumble *pulse = context;
    AcquireSRWLockExclusive(&cw_win32_rumble_lock);
    if (cw_win32_rumble_owners[pulse->device] == pulse) {
        ULONGLONG elapsed = GetTickCount64() - pulse->started;
        // An earlier callback may already have been queued when this same
        // slot was re-armed. It must respect the current pulse's deadline.
        if (elapsed >= pulse->milliseconds) cw_win32_rumble_stop_locked(pulse);
        else cw_win32_rumble_arm(pulse, pulse->milliseconds - (uint32_t)elapsed);
    }
    ReleaseSRWLockExclusive(&cw_win32_rumble_lock);
}

static int cw_win32_rumble_start(CwWin32Rumble *pulse, CwWin32RumbleSet set, DWORD device,
                                uint16_t low, uint16_t high, uint32_t milliseconds) {
    if (!set || device >= XUSER_MAX_COUNT || (!low && !high) ||
        !milliseconds || milliseconds > CW_RUMBLE_MAX_MS) return 0;
    if (!pulse->timer) {
        pulse->set = set;
        pulse->device = device;
        pulse->timer = CreateThreadpoolTimer(cw_win32_rumble_expire, pulse, NULL);
        if (!pulse->timer) return 0; // no watchdog, so do not touch either motor
    }
    if (pulse->device != device || pulse->set != set) return 0;
    AcquireSRWLockExclusive(&cw_win32_rumble_lock);
    pulse->started = GetTickCount64();
    pulse->milliseconds = milliseconds;
    // The valid timer is armed before any nonzero command can be attempted.
    cw_win32_rumble_arm(pulse, milliseconds);
    XINPUT_VIBRATION speeds = {low, high};
    int ok = set(device, &speeds) == ERROR_SUCCESS;
    if (ok) cw_win32_rumble_owners[device] = pulse;
    else if (cw_win32_rumble_owners[device] == pulse) cw_win32_rumble_stop_locked(pulse);
    else SetThreadpoolTimer(pulse->timer, NULL, 0, 0);
    ReleaseSRWLockExclusive(&cw_win32_rumble_lock);
    return ok;
}

static int cw_win32_rumble_running(CwWin32Rumble *pulse) {
    if (!pulse->timer) return 0;
    AcquireSRWLockShared(&cw_win32_rumble_lock);
    int running = cw_win32_rumble_owners[pulse->device] == pulse;
    ReleaseSRWLockShared(&cw_win32_rumble_lock);
    return running;
}

static int cw_win32_rumble_stop(CwWin32Rumble *pulse) {
    if (!pulse->timer) return 1;
    AcquireSRWLockExclusive(&cw_win32_rumble_lock);
    int ok = cw_win32_rumble_stop_locked(pulse);
    ReleaseSRWLockExclusive(&cw_win32_rumble_lock);
    return ok;
}

static void cw_win32_rumble_dispose(CwWin32Rumble *pulse) {
    if (!pulse->timer) return;
    cw_win32_rumble_stop(pulse);
    SetThreadpoolTimer(pulse->timer, NULL, 0, 0);
    // A stale callback may need the lock once more. Never wait while holding it.
    WaitForThreadpoolTimerCallbacks(pulse->timer, TRUE);
    CloseThreadpoolTimer(pulse->timer);
    pulse->timer = NULL;
}

#endif
