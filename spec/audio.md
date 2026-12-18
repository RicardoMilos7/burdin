# PCM audio playback (`audio` official package)

This is the desktop PCM playback slice of #1751, not a complete media,
game audio, or recording stack. Import `audio` without a manifest dependency.

- **AU1, PCM input.** A `PcmSpec` has 8,000–192,000 input frames per second
  and one or two signed native-endian 16-bit samples per frame. Stereo order
  is left then right. This is a typed sample API, not raw-file input or an
  assertion about the sink's negotiated format. `pcm16` clips a normalized
  float to the signed range after scaling by 32768 with truncation toward
  zero; NaN becomes silence. Mixing equally sized, frame-aligned blocks
  sums in i32 and saturates once per sample. Both operations work offline.
- **AU2, bounded submission.** `Playback.open_default` accepts a queue of
  1 through two seconds of source frames (default 4096). Each submission fits
  the queue and contains at most 16384 frames. A nonempty successful
  `push_pcm16` copies its input during the call. A false result means no
  space and makes no SDL submission; the caller can retry later. Bad bounds
  or backend errors are distinct. Reported queued frames are a snapshot of
  source bytes and do not report audio already buffered by the OS or device.
- **AU3, controls and ownership.** The default logical output begins paused.
  The exclusive owner can resume, pause, set linear gain (finite 0–1), clear
  queued source data, or finish input to release the resampler's tail. Finishing
  input is not a drain or a seek. The borrowed sample view is never retained
  by Carrot or passed to an app callback. SDL consumes data separately; a
  queue call can still take a provider lock and allocate or copy. The API
  gives no hard real-time, latency, or device-loss guarantees.
- **AU4, provider and cleanup.** A standalone process opens and drops playback
  on the main thread. The private pointer owner is neither Send nor Sync.
  The compiler ships only its allowlisted C shim and small ABI description.
  It loads the existing matching SDL major 3 (3.2+) audio symbols only on
  explicit open or catalog scan; no app-managed network, library installation, unsafe path override,
  or automatic fallback to a fake device. SDL owns format conversion.
  The shim opens only playback outputs, default or explicitly enumerated,
  and creates no app audio callbacks. Each owned AUDIO initialization reference is released on
  successful stream drop or subsequent open failure. There is no global
  SDL_Quit or VIDEO shutdown; a resolved provider stays loaded. Audio is
  supported through SDL for standalone Windows, macOS and Linux executables;
  other targets report unavailable. Treat DLL/plugin hosts separately.
- **AU5, scope and verification.** Playback uses no microphone or permission
  prompt. Recording/permission policy, hardware format and capability queries,
  compressed codecs, seek/loop, music and SFX buses, output clock and device-change
  notifications are not implemented in this slice. Carrot unit/doc examples
  cover format validation, signal conversion, mixing, clipping and preflight
  limits. The C mock covers copied input, paused startup, bounded queue,
  rollback, scoped cleanup and backend errors without hardware. Real
  output, coexisting window/audio, latency and driver behavior are manual
  checks, never implied by a mock.

- **AU6, bounded WAVE codec.** The in-memory decoder accepts one complete
  little-endian RIFF/WAVE file at most 16 MiB, with at most 4096 top-level
  chunks. Check all chunk extents, including the alignment byte after any
  odd-length body, before allocating PCM. One `fmt ` (16 bytes or an
  18-byte form with a zero extension size) must precede one `data`.
  Only tag 1, 16 bits, the rate and channels from AU1, the matching byte
  rate and block alignment, and whole interleaved frames are accepted.
  Skip other chunks and their padding without interpretation. No duplicate
  required chunks, trailing bytes, nested `wavl` audio, extensible or
  floating-point WAVE, other bit widths, compressed audio, RIFX or RF64.
  Encode a canonical 44-byte header and little-endian PCM16 samples with
  the same byte cap; metadata is not preserved. Empty audio is valid.
  Bytes are borrowed during encode/decode and all returned values are
  owned. No file I/O, network, media provider, playback, or recording is
  invoked. `wave_tests.ct` checks exact byte vectors, mono/stereo and
  limits, odd padding, metadata, truncation and shape validation.

- **AU7, output selection.** An explicit main-thread `OutputCatalog.scan`
  copies a snapshot of at most 64 physical playback devices from
  [SDL_GetAudioPlaybackDevices](https://wiki.libsdl.org/SDL3/SDL_GetAudioPlaybackDevices), with up to 255
  bytes per UTF-8 display label. Missing, blank or invalid labels become
  `Unnamed audio output`; controls and bidi formatting are not copied into
  display text. Names/order are not identities and the list does not mark a
  current default. At most eight live catalogs own one AUDIO reference
  each. They contain no provider pointers and open no stream. Free the
  SDL-owned ID array immediately; copied IDs are tagged with the catalog
  generation and may not be reused with a different scan. A selected ID is
  checked against current physical outputs before opening its own paused
  stream. An absent output or a removal race is an error, not a fallback.
  `Playback.open_default` still uses SDL's separate system-following output
  sentinel. It does not require catalog symbols. The mock covers scoped
  teardown, copied labels, a fresh physical list, and default independence;
  hotplug and real output routing are desktop checks.

The container and classic format layouts follow Microsoft's
[RIFF description](https://learn.microsoft.com/en-us/windows/win32/xaudio2/resource-interchange-file-format--riff-)
and [WAVEFORMATEX documentation](https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatex).
The stated limits and exclusions are this package's narrower contract.

Provider contracts are documented by SDL for
[stream creation](https://wiki.libsdl.org/SDL3/SDL_OpenAudioDeviceStream),
[queued input](https://wiki.libsdl.org/SDL3/SDL_GetAudioStreamQueued), and
[subsystem initialization](https://wiki.libsdl.org/SDL3/SDL_InitSubSystem).
