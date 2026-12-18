// SDL 3.2 audio-only ABI. Ordinary Carrot builds need no SDL headers or library.
// An offline C fixture can check these declarations with an already-installed SDL SDK.
#ifndef CARROT_SDL_AUDIO_ABI_H
#define CARROT_SDL_AUDIO_ABI_H
#include <stdbool.h>
#include <stdint.h>

#ifdef CARROT_CHECK_SDL_AUDIO_ABI
#include <SDL3/SDL_audio.h>
#include <SDL3/SDL_init.h>
#include <SDL3/SDL_stdinc.h>
#ifndef SDL_MAIN_HANDLED
#define SDL_MAIN_HANDLED
#endif
#include <SDL3/SDL_main.h>
typedef SDL_AudioStream CaStream;
typedef SDL_AudioSpec CaSpec;
typedef SDL_AudioStreamCallback CaCallback;
#else
typedef struct SDL_AudioStream CaStream;
typedef struct {
    uint32_t format;
    int channels, freq;
} CaSpec;
typedef void (*CaCallback)(void *, CaStream *, int, int);
#endif

#define CA_OUTPUT_DEFAULT UINT32_C(0xffffffff)
#define CA_RECORDING_DEFAULT UINT32_C(0xfffffffe)
enum { CA_S16LE = 0x8010, CA_S16BE = 0x9010, CA_INIT_AUDIO = 0x10 };

#define CA_AUDIO_API(F) \
    F(int, GetVersion, (void)) \
    F(const char *, GetError, (void)) \
    F(bool, IsMainThread, (void)) \
    F(void, SetMainReady, (void)) \
    F(bool, InitSubSystem, (uint32_t)) \
    F(void, QuitSubSystem, (uint32_t)) \
    F(CaStream *, OpenAudioDeviceStream, (uint32_t, const CaSpec *, CaCallback, void *)) \
    F(void, DestroyAudioStream, (CaStream *)) \
    F(int, GetAudioStreamQueued, (CaStream *)) \
    F(bool, PutAudioStreamData, (CaStream *, const void *, int)) \
    F(bool, PauseAudioStreamDevice, (CaStream *)) \
    F(bool, ResumeAudioStreamDevice, (CaStream *)) \
    F(bool, ClearAudioStream, (CaStream *)) \
    F(bool, FlushAudioStream, (CaStream *))

// A provider without stream gain can still play at unity and record.
#define CA_PLAYBACK_GAIN_API(F) \
    F(bool, SetAudioStreamGain, (CaStream *, float))

// Optional for an audio-only provider: a missing catalog symbol must not
// stop already-supported default device playback.
#define CA_CATALOG_API(F) \
    F(uint32_t *, GetAudioPlaybackDevices, (int *)) \
    F(const char *, GetAudioDeviceName, (uint32_t)) \
    F(void, free, (void *))

// Also optional: recording support cannot make playback or catalogs fail
// to load. Stop relies on the setter's documented callback quiescence.
#define CA_RECORDING_API(F) \
    F(int, GetAudioStreamAvailable, (CaStream *)) \
    F(int, GetAudioStreamData, (CaStream *, void *, int)) \
    F(bool, SetAudioStreamPutCallback, (CaStream *, CaCallback, void *))

// Optional metadata only. Neither output discovery nor default recording
// requires these entry points.
#define CA_INPUT_CATALOG_API(F) \
    F(uint32_t *, GetAudioRecordingDevices, (int *)) \
    F(bool, IsAudioDevicePhysical, (uint32_t)) \
    F(bool, IsAudioDevicePlayback, (uint32_t))

#define CA_DECL(ret, name, args) ret (*name) args;
typedef struct {
    CA_AUDIO_API(CA_DECL)
    CA_PLAYBACK_GAIN_API(CA_DECL)
    CA_CATALOG_API(CA_DECL)
    CA_RECORDING_API(CA_DECL)
    CA_INPUT_CATALOG_API(CA_DECL)
} CaApi;
#undef CA_DECL

_Static_assert(sizeof(CaSpec) == 12, "SDL audio spec size");
_Static_assert(sizeof(int16_t) == 2, "PCM16 sample size");
#ifdef CARROT_CHECK_SDL_AUDIO_ABI
#include <stddef.h>
_Static_assert(offsetof(CaSpec, format) == 0 && offsetof(CaSpec, channels) == 4 &&
    offsetof(CaSpec, freq) == 8, "SDL audio spec offsets");
_Static_assert(CA_OUTPUT_DEFAULT == SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK &&
    CA_RECORDING_DEFAULT == SDL_AUDIO_DEVICE_DEFAULT_RECORDING &&
    CA_INIT_AUDIO == SDL_INIT_AUDIO && CA_S16LE == (int)SDL_AUDIO_S16LE &&
    CA_S16BE == (int)SDL_AUDIO_S16BE, "SDL audio constants");
#define CA_CHECK(ret, name, args) \
    _Static_assert(_Generic(&SDL_##name, ret (*) args: 1, default: 0), "SDL " #name " ABI");
CA_AUDIO_API(CA_CHECK)
CA_PLAYBACK_GAIN_API(CA_CHECK)
CA_CATALOG_API(CA_CHECK)
CA_RECORDING_API(CA_CHECK)
CA_INPUT_CATALOG_API(CA_CHECK)
#undef CA_CHECK
#endif
#endif
