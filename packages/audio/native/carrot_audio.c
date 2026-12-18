// Playback and explicitly started recording. No callbacks into Carrot, video initialization or global SDL_Quit.
#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#endif
#include "sdl_audio_abi.h"
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0602
#endif
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
typedef HMODULE CaLibrary;
#define CA_DEFAULT_LIBRARY "SDL3.dll"
#define CA_LOAD() LoadLibraryExA(CA_DEFAULT_LIBRARY, NULL, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)
#define CA_SYMBOL(lib, name) GetProcAddress(lib, name)
#define CA_UNLOAD(lib) FreeLibrary(lib)

// Windows has no pthread_main_np. Capture the C runtime startup thread rather
// than letting the first attempted SDL call (possibly a worker) choose it.
// This package is a standalone executable surface, not a DLL host service.
static DWORD ca_start_thread;
static void __cdecl ca_record_start_thread(void) { ca_start_thread = GetCurrentThreadId(); }
#ifdef _MSC_VER
#pragma section(".CRT$XCU", read)
__declspec(allocate(".CRT$XCU"))
void (__cdecl *const carrot_audio_startup)(void) = ca_record_start_thread;
#else
void (__cdecl *const carrot_audio_startup)(void) __attribute__((used, section(".CRT$XCU"))) = ca_record_start_thread;
#endif
static bool ca_on_main_thread(void) {
    if (!ca_start_thread || ca_start_thread != GetCurrentThreadId()) return false;
    // A DLL initializer runs on its loading thread, not necessarily process
    // entry. Require the captured address to live in the main executable.
    MEMORY_BASIC_INFORMATION region;
    return VirtualQuery(&ca_start_thread, &region, sizeof(region)) == sizeof(region) &&
        region.Type == MEM_IMAGE && region.AllocationBase == (void *)GetModuleHandleW(NULL);
}
#elif (defined(__linux__) && !defined(__ANDROID__)) || defined(__APPLE__)
#include <dlfcn.h>
typedef void *CaLibrary;
#ifdef __APPLE__
#include <pthread.h>
#define CA_DEFAULT_LIBRARY "libSDL3.dylib"
static bool ca_on_main_thread(void) { return pthread_main_np() != 0; }
#else
#include <sys/syscall.h>
#include <unistd.h>
#define CA_DEFAULT_LIBRARY "libSDL3.so.0"
static bool ca_on_main_thread(void) { return syscall(SYS_gettid) == (long)getpid(); }
#endif
#define CA_LOAD() dlopen(CA_DEFAULT_LIBRARY, RTLD_NOW | RTLD_LOCAL)
#define CA_SYMBOL(lib, name) dlsym(lib, name)
#define CA_UNLOAD(lib) dlclose(lib)
#endif

#ifdef _MSC_VER
#define CA_LOCAL __declspec(thread)
#else
#define CA_LOCAL _Thread_local
#endif

enum { CA_OK = 1, CA_FULL = 0, CA_BACKEND = -1, CA_UNAVAILABLE = -2, CA_WRONG_THREAD = -3, CA_INVALID = -4 };
enum { CA_RESUME, CA_PAUSE, CA_CLEAR, CA_FINISH, CA_GAIN };
enum { CA_MAX_BLOCK_FRAMES = 16384, CA_MAX_OUTPUTS = 16 };
enum { CA_MAX_CATALOGS = 8, CA_CATALOG_ROWS = 64, CA_CATALOG_NAME_BYTES = 256 };

typedef struct {
    CaStream *stream;
    size_t bytes_per_frame, capacity_bytes;
} CaOutput;

// Lifecycle calls reach these globals only from the process main thread.
static CaApi ca_api;
static unsigned ca_open_count;
static CA_LOCAL char ca_error[512];

static int ca_fail(int status, const char *operation, const char *detail) {
    snprintf(ca_error, sizeof(ca_error), "%s: %s", operation, detail && *detail ? detail : "operation failed");
    // SDL errors are for local diagnostics. Keep control characters and a
    // truncated non-ASCII sequence from entering a Carrot UTF-8 string.
    for (unsigned char *p = (unsigned char *)ca_error; *p; ++p) {
        if (*p < 32 || *p >= 127) *p = '?';
    }
    return status;
}

const char *carrot_audio_error(void) { return ca_error; }

#ifdef CA_LOAD
static bool ca_version_ok(int version) { return version >= 3002000 && version < 4000000; }

// Resolve an audio-only table and pin the successful library for process
// lifetime, like Radish. Failed resolution can be retried. Do not borrow
// symbols/tokens from an active video host or change SDL hints.
static bool ca_load(void) {
    if (ca_api.GetVersion) return true;
    CaLibrary lib = CA_LOAD();
    if (!lib) {
        ca_fail(CA_UNAVAILABLE, "audio provider", "cannot load " CA_DEFAULT_LIBRARY " (SDL 3.2+ required)");
        return false;
    }
    CaApi api = {0};
#define CA_GET(ret, name, args) do { \
    void (*fn)(void) = (void (*)(void))CA_SYMBOL(lib, "SDL_" #name); \
    _Static_assert(sizeof(api.name) == sizeof(fn), "SDL function pointer size"); \
    if (!fn) { \
        CA_UNLOAD(lib); \
        ca_fail(CA_UNAVAILABLE, "audio provider", "missing SDL_" #name); \
        return false; \
    } \
    memcpy(&api.name, &fn, sizeof(fn)); \
} while (0);
    CA_AUDIO_API(CA_GET)
#undef CA_GET
#define CA_TRY_GET(ret, name, args) do { \
    void (*fn)(void) = (void (*)(void))CA_SYMBOL(lib, "SDL_" #name); \
    _Static_assert(sizeof(api.name) == sizeof(fn), "SDL function pointer size"); \
    if (fn) memcpy(&api.name, &fn, sizeof(fn)); \
} while (0);
    CA_PLAYBACK_GAIN_API(CA_TRY_GET)
    CA_CATALOG_API(CA_TRY_GET)
    CA_RECORDING_API(CA_TRY_GET)
    CA_INPUT_CATALOG_API(CA_TRY_GET)
#undef CA_TRY_GET
    if (!ca_version_ok(api.GetVersion())) {
        CA_UNLOAD(lib);
        ca_fail(CA_UNAVAILABLE, "audio provider", "expected SDL major 3, version 3.2 or newer");
        return false;
    }
    ca_api = api;
    return true;
}

static int ca_audio_ready(const char *operation) {
    if (!ca_on_main_thread())
        return ca_fail(CA_WRONG_THREAD, operation, "use playback setup on the process main thread");
    if (!ca_load()) return CA_UNAVAILABLE;
    if (!ca_api.IsMainThread())
        return ca_fail(CA_WRONG_THREAD, operation, "SDL belongs to a different main thread");
    return CA_OK;
}

static int ca_init_audio(void) {
    ca_api.SetMainReady();
    if (!ca_api.InitSubSystem(CA_INIT_AUDIO))
        return ca_fail(CA_UNAVAILABLE, "initialize SDL audio", ca_api.GetError());
    return CA_OK;
}
#endif

#include "output_catalog.h"
#include "recording_input.h"

static CaOutput *ca_open(uint32_t device, int rate, int channels, int capacity_frames, int *status) {
    if (!status) return NULL;
    if (rate < 8000 || rate > 192000 || (channels != 1 && channels != 2) ||
        capacity_frames < 1 || capacity_frames > rate * 2) {
        *status = ca_fail(CA_INVALID, "audio open", "invalid PCM16 spec or queue capacity");
        return NULL;
    }
#ifndef CA_LOAD
    (void)device;
    *status = ca_fail(CA_UNAVAILABLE, "audio open", "playback is unavailable for this target");
    return NULL;
#else
    *status = ca_audio_ready("audio open");
    if (*status < 0) return NULL;
    if (device != CA_OUTPUT_DEFAULT) {
        *status = ca_check_selected_output(device);
        if (*status < 0) return NULL;
    }
    if (ca_open_count >= CA_MAX_OUTPUTS) {
        *status = ca_fail(CA_BACKEND, "audio open", "at most 16 playback streams may be open");
        return NULL;
    }
    CaOutput *out = calloc(1, sizeof(*out));
    if (!out) {
        *status = ca_fail(CA_BACKEND, "audio open", "cannot allocate playback owner");
        return NULL;
    }
    *status = ca_init_audio();
    if (*status < 0) {
        free(out); // We do not own an initialization reference after failure.
        return NULL;
    }
    const uint16_t one = 1;
    CaSpec spec = { *(const unsigned char *)&one ? CA_S16LE : CA_S16BE, channels, rate };
    out->stream = ca_api.OpenAudioDeviceStream(device, &spec, NULL, NULL);
    if (!out->stream) {
        *status = ca_fail(CA_BACKEND, device == CA_OUTPUT_DEFAULT ? "open default output" : "open selected output",
            ca_api.GetError());
        ca_api.QuitSubSystem(CA_INIT_AUDIO);
        free(out);
        return NULL;
    }
    out->bytes_per_frame = sizeof(int16_t) * (size_t)channels;
    out->capacity_bytes = (size_t)capacity_frames * out->bytes_per_frame;
    ++ca_open_count;
    *status = CA_OK;
    return out; // SDL opens the logical device paused.
#endif
}

CaOutput *carrot_audio_open(int rate, int channels, int capacity_frames, int *status) {
    return ca_open(CA_OUTPUT_DEFAULT, rate, channels, capacity_frames, status);
}

CaOutput *carrot_audio_open_device(uint32_t device, int rate, int channels, int capacity_frames, int *status) {
    if (!status) return NULL;
    if (!ca_nondefault_device_id(device)) {
        *status = ca_fail(CA_INVALID, "open selected output", "invalid physical output ID");
        return NULL;
    }
    return ca_open(device, rate, channels, capacity_frames, status);
}

void carrot_audio_close(CaOutput *out) {
    if (!out) return;
    // The Carrot owner is !Send/!Sync: this pairs exactly one successful
    // SDL_INIT_AUDIO ref on the same main thread; a stream closes its device.
    ca_api.DestroyAudioStream(out->stream);
    ca_api.QuitSubSystem(CA_INIT_AUDIO);
    --ca_open_count;
    free(out);
}

static int ca_queued_bytes(CaOutput *out) {
    if (!out) return ca_fail(CA_INVALID, "audio queue", "no playback owner");
    int bytes = ca_api.GetAudioStreamQueued(out->stream);
    if (bytes < 0) return ca_fail(CA_BACKEND, "audio queue", ca_api.GetError());
    if ((size_t)bytes % out->bytes_per_frame)
        return ca_fail(CA_BACKEND, "audio queue", "provider returned a partial PCM frame");
    return bytes;
}

int carrot_audio_queued(CaOutput *out) {
    int bytes = ca_queued_bytes(out);
    return bytes < 0 ? bytes : bytes / (int)out->bytes_per_frame;
}

int carrot_audio_push(CaOutput *out, const int16_t *samples, size_t count) {
    if (!out || (!samples && count)) return ca_fail(CA_INVALID, "audio push", "invalid PCM buffer");
    size_t channels = out->bytes_per_frame / sizeof(int16_t);
    if (count % channels || count > CA_MAX_BLOCK_FRAMES * channels ||
        count > out->capacity_bytes / sizeof(int16_t))
        return ca_fail(CA_INVALID, "audio push", "block must fit in whole PCM frames");
    if (!count) return CA_OK;
    size_t bytes = count * sizeof(int16_t);
    int queued = ca_queued_bytes(out);
    if (queued < 0) return queued;
    // Only the main-thread owner can add input. SDL's consumer can only
    // decrease this count between these two thread-safe SDL calls.
    if ((size_t)queued > out->capacity_bytes - bytes) return CA_FULL;
    if (!ca_api.PutAudioStreamData(out->stream, samples, (int)bytes))
        return ca_fail(CA_BACKEND, "audio push", ca_api.GetError());
    return CA_OK;
}

int carrot_audio_control(CaOutput *out, int action, float gain) {
    if (!out) return ca_fail(CA_INVALID, "audio control", "no playback owner");
    bool ok;
    const char *operation;
    switch (action) {
        case CA_RESUME: operation = "resume audio"; ok = ca_api.ResumeAudioStreamDevice(out->stream); break;
        case CA_PAUSE: operation = "pause audio"; ok = ca_api.PauseAudioStreamDevice(out->stream); break;
        case CA_CLEAR: operation = "clear audio"; ok = ca_api.ClearAudioStream(out->stream); break;
        case CA_FINISH: operation = "finish audio input"; ok = ca_api.FlushAudioStream(out->stream); break;
        case CA_GAIN:
            if (!(gain >= 0.0f && gain <= 1.0f)) return ca_fail(CA_INVALID, "audio volume", "expected 0 to 1");
            operation = "set audio volume";
            if (!ca_api.SetAudioStreamGain)
                return ca_fail(CA_UNAVAILABLE, operation, "SDL provider does not expose per-stream gain");
            ok = ca_api.SetAudioStreamGain(out->stream, gain);
            break;
        default: return ca_fail(CA_INVALID, "audio control", "unknown operation");
    }
    return ok ? CA_OK : ca_fail(CA_BACKEND, operation, ca_api.GetError());
}
