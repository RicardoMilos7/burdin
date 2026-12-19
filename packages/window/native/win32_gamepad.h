// Optional XInput, scoped to this event loop's foreground window. There
// is no background HID polling, global XInputEnable state, or extra DLL link.
#ifndef CARROT_WINDOW_WIN32_GAMEPAD_H
#define CARROT_WINDOW_WIN32_GAMEPAD_H

#include <math.h>
#include <stdio.h>

#define CW_WIN32_PAD_SAMPLE_MS UINT64_C(16)
#define CW_WIN32_PAD_PROBE_MS UINT64_C(2000)

static void cw_win32_load_gamepads(CwWin32Loop *loop) {
    static const wchar_t *const providers[] = {L"xinput1_4.dll", L"xinput9_1_0.dll"};
    for (size_t i = 0; i < sizeof(providers) / sizeof(*providers); ++i) {
        HMODULE library = LoadLibraryExW(providers[i], NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if (!library) continue;
        FARPROC get_state = GetProcAddress(library, "XInputGetState");
        if (get_state) {
            _Static_assert(sizeof(loop->gamepad_get) == sizeof(get_state), "Win32 function pointer size");
            memcpy(&loop->gamepad_get, &get_state, sizeof(get_state));
            // XInput 9.1.0 reports fixed rather than per-device capabilities.
            // Keep it as an input fallback, not a source of haptic support.
            if (i == 0) {
                FARPROC caps = GetProcAddress(library, "XInputGetCapabilities");
                FARPROC set = GetProcAddress(library, "XInputSetState");
                if (caps && set) {
                    _Static_assert(sizeof(loop->gamepad_caps) == sizeof(caps), "Win32 function pointer size");
                    _Static_assert(sizeof(loop->gamepad_set) == sizeof(set), "Win32 function pointer size");
                    memcpy(&loop->gamepad_caps, &caps, sizeof(caps));
                    memcpy(&loop->gamepad_set, &set, sizeof(set));
                }
            }
            loop->gamepad_library = library;
            return;
        }
        FreeLibrary(library);
    }
}

static void cw_win32_stick(SHORT raw_x, SHORT raw_y, double deadzone, double output[2]) {
    double x = raw_x, y = raw_y;
    double magnitude = sqrt(x * x + y * y);
    output[0] = output[1] = 0.0;
    if (magnitude <= deadzone) return;
    double limited = magnitude > 32767.0 ? 32767.0 : magnitude;
    double factor = (limited - deadzone) / ((32767.0 - deadzone) * magnitude);
    output[0] = x * factor;
    output[1] = y * factor; // XInput convention: up is positive
}

static double cw_win32_trigger(BYTE trigger) {
    return trigger > XINPUT_GAMEPAD_TRIGGER_THRESHOLD ?
        (double)(trigger - XINPUT_GAMEPAD_TRIGGER_THRESHOLD) / (255 - XINPUT_GAMEPAD_TRIGGER_THRESHOLD) : 0.0;
}

static uint32_t cw_win32_pad_buttons(const XINPUT_GAMEPAD *state) {
    // Indices follow the Carrot GamepadButton declaration. Standard XInput
    // doesn't report the guide/mode button (index 10).
    static const WORD masks[] = {
        XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y,
        XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_RIGHT_SHOULDER, 0, 0,
        XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_START, 0, XINPUT_GAMEPAD_LEFT_THUMB, XINPUT_GAMEPAD_RIGHT_THUMB,
        XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
    };
    uint32_t buttons = 0;
    for (size_t i = 0; i < sizeof(masks) / sizeof(*masks); ++i)
        if (state->wButtons & masks[i]) buttons |= UINT32_C(1) << i;
    if (state->bLeftTrigger > XINPUT_GAMEPAD_TRIGGER_THRESHOLD) buttons |= UINT32_C(1) << 6;
    if (state->bRightTrigger > XINPUT_GAMEPAD_TRIGGER_THRESHOLD) buttons |= UINT32_C(1) << 7;
    return buttons;
}

static void cw_win32_pad_connection(CwWin32Window *window, DWORD id, int connected) {
    CwEvent event = {.kind = CW_GAMEPAD, .a = connected ? 0 : 1, .code = id};
    if (connected) {
        int bytes = snprintf(event.text, sizeof(event.text), "XInput controller %lu", (unsigned long)id + 1);
        if (bytes > 0 && (size_t)bytes < sizeof(event.text)) event.length = (size_t)bytes;
    }
    cw_win32_queue(window, event);
}

static void cw_win32_pad_sample(CwWin32Window *window, DWORD id, CwWin32Pad *pad, const XINPUT_STATE *state) {
    if (pad->connected && pad->packet == state->dwPacketNumber) return;
    if (!pad->connected) cw_win32_pad_connection(window, id, 1);
    pad->connected = 1;
    pad->packet = state->dwPacketNumber;
    const XINPUT_GAMEPAD *gamepad = &state->Gamepad;
    double axes[6];
    cw_win32_stick(gamepad->sThumbLX, gamepad->sThumbLY, XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE, axes);
    cw_win32_stick(gamepad->sThumbRX, gamepad->sThumbRY, XINPUT_GAMEPAD_RIGHT_THUMB_DEADZONE, axes + 2);
    axes[4] = cw_win32_trigger(gamepad->bLeftTrigger);
    axes[5] = cw_win32_trigger(gamepad->bRightTrigger);
    uint32_t buttons = cw_win32_pad_buttons(gamepad);
    uint32_t changed = buttons ^ pad->buttons;
    for (uint32_t i = 0; i < 17; ++i) if (changed & (UINT32_C(1) << i)) {
        int pressed = (buttons & (UINT32_C(1) << i)) != 0;
        double value = i == 6 ? axes[4] : i == 7 ? axes[5] : (double)pressed;
        cw_win32_queue(window, (CwEvent){.kind = CW_GAMEPAD, .a = 2, .b = pressed, .code = id, .scan = i, .x = value});
    }
    for (uint32_t i = 0; i < 6; ++i) if (axes[i] != pad->axes[i])
        cw_win32_queue(window, (CwEvent){.kind = CW_GAMEPAD, .a = 3, .code = id, .scan = i, .x = axes[i]});
    pad->buttons = buttons;
    memcpy(pad->axes, axes, sizeof(axes));
}

static void cw_win32_stop_gamepad_rumbles(CwWin32Window *window) {
    CwWin32Loop *loop = window->loop;
    if (loop->gamepad_owner != window) return;
    for (DWORD i = 0; i < XUSER_MAX_COUNT; ++i) cw_win32_rumble_stop(&loop->rumbles[i]);
}

static void cw_win32_gamepad_leave(CwWin32Window *window, int notify) {
    CwWin32Loop *loop = window->loop;
    if (loop->gamepad_owner != window) return;
    cw_win32_stop_gamepad_rumbles(window);
    if (notify) for (DWORD i = 0; i < XUSER_MAX_COUNT; ++i)
        if (loop->gamepads[i].connected) cw_win32_pad_connection(window, i, 0);
    memset(loop->gamepads, 0, sizeof(loop->gamepads));
    loop->gamepad_owner = NULL;
    loop->gamepad_sample_at = loop->rumble_probe_at = 0;
}

static CwWin32Window *cw_win32_gamepad_target(CwWin32Loop *loop) {
    HWND foreground = GetForegroundWindow();
    CwWin32Window *target = NULL;
    if (foreground && GetFocus() == foreground && IsWindowVisible(foreground) &&
        IsWindowEnabled(foreground) && !IsIconic(foreground)) {
        for (CwWin32Window *w = loop->windows; w; w = w->next)
            if (w->hwnd == foreground && w->ready && !w->destroying && !w->native_dying) { target = w; break; }
    }
    return target;
}

static int cw_win32_gamepad_rumble_supported(void *state, void *owner, uint32_t device) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window) return -1;
    if (!loop->gamepad_caps || !loop->gamepad_set || device >= XUSER_MAX_COUNT ||
        loop->gamepad_owner != window || !loop->gamepads[device].connected ||
        cw_win32_gamepad_target(loop) != window) return 0;
    XINPUT_CAPABILITIES caps = {0};
    return loop->gamepad_caps(device, 0, &caps) == ERROR_SUCCESS &&
        (caps.Flags & XINPUT_CAPS_FFB_SUPPORTED) != 0;
}

static int cw_win32_gamepad_rumble(void *state, void *owner, uint32_t device,
                                  uint16_t low, uint16_t high, uint32_t milliseconds) {
    CwWin32Loop *loop = state;
    CwWin32Window *window = cw_win32_live(loop, owner);
    if (!window) return -1;
    if (!loop->gamepad_caps || !loop->gamepad_set) return 0;
    if (device >= XUSER_MAX_COUNT || loop->gamepad_owner != window) {
        cw_fail("Gamepad rumble requires a controller routed to this Win32 window");
        return -1;
    }
    if (milliseconds == 0) {
        if (cw_win32_rumble_stop(&loop->rumbles[device])) return 1;
        cw_fail("XInput rejected the gamepad rumble stop");
        return -1;
    }
    int supported = cw_win32_gamepad_rumble_supported(state, owner, device);
    if (supported != 1) return supported;
    if (cw_win32_rumble_start(&loop->rumbles[device], loop->gamepad_set, device, low, high, milliseconds)) return 1;
    cw_fail("Cannot arm or send the bounded XInput rumble pulse");
    return -1;
}

// If drops, dialogs, or a saturated queue prevent emitting a gamepad sample,
// still stop motors on focus loss or disconnect. Do not mutate input state or
// publish events here; the normal poll reports disconnect when space returns.
static void cw_win32_check_gamepad_rumbles(CwWin32Loop *loop) {
    if (!loop->gamepad_owner || !loop->gamepad_set) return;
    ULONGLONG now = GetTickCount64();
    if (now < loop->rumble_probe_at) return;
    loop->rumble_probe_at = now + CW_WIN32_PAD_SAMPLE_MS;
    for (DWORD device = 0; device < XUSER_MAX_COUNT; ++device) {
        if (!cw_win32_rumble_running(&loop->rumbles[device])) continue;
        if (cw_win32_gamepad_target(loop) != loop->gamepad_owner) {
            cw_win32_stop_gamepad_rumbles(loop->gamepad_owner);
            return;
        }
        XINPUT_STATE state = {0};
        if (loop->gamepad_get(device, &state) != ERROR_SUCCESS) cw_win32_rumble_stop(&loop->rumbles[device]);
    }
}

static void cw_win32_poll_gamepads(CwWin32Loop *loop) {
    if (!loop->gamepad_get) return;
    if (loop->event_count > CW_WIN32_QUEUE_CAPACITY - XUSER_MAX_COUNT * 24 || loop->overflowed) {
        cw_win32_check_gamepad_rumbles(loop);
        return;
    }
    ULONGLONG now = GetTickCount64();
    if (now < loop->gamepad_sample_at) return;
    loop->gamepad_sample_at = now + CW_WIN32_PAD_SAMPLE_MS;
    CwWin32Window *target = cw_win32_gamepad_target(loop);
    if (loop->gamepad_owner != target) {
        if (loop->gamepad_owner) cw_win32_gamepad_leave(loop->gamepad_owner, 1);
        loop->gamepad_owner = target;
        loop->gamepad_sample_at = now + CW_WIN32_PAD_SAMPLE_MS;
    }
    if (!target) return;
    for (DWORD id = 0; id < XUSER_MAX_COUNT; ++id) {
        CwWin32Pad *pad = &loop->gamepads[id];
        if (!pad->connected && now < pad->next_probe) continue;
        XINPUT_STATE state = {0};
        if (loop->gamepad_get(id, &state) == ERROR_SUCCESS) cw_win32_pad_sample(target, id, pad, &state);
        else {
            cw_win32_rumble_stop(&loop->rumbles[id]);
            if (pad->connected) cw_win32_pad_connection(target, id, 0);
            memset(pad, 0, sizeof(*pad));
            // Avoid probing every absent XInput slot on every frame.
            pad->next_probe = now + CW_WIN32_PAD_PROBE_MS;
        }
    }
}

#endif
