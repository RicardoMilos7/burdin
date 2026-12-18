# PCM audio playback (`audio` official package)

This is the desktop PCM playback and explicit default-input capture slice
of #1751, not a complete media, game audio, or recording stack. Import `audio` without a manifest dependency.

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
  Playback opens output devices only, default or explicitly enumerated. The
  shim never calls application code on an audio callback. Each owned AUDIO initialization reference is released on
  successful stream drop or subsequent open failure. There is no global
  SDL_Quit or VIDEO shutdown; a resolved provider stays loaded. Audio is
  supported through SDL for standalone Windows, macOS and Linux executables;
  other targets report unavailable. Treat DLL/plugin hosts separately.
- **AU5, scope and verification.** Playback uses no microphone or permission
  prompt. Explicit input selection, portable permission state, hardware format and
  capability queries, compressed codecs, device seeking, music and SFX buses, output clock and device-change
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

- **AU8, explicit default-input recording.** The sole input factory,
  `Recording.start_default`, is a main-thread user action, not a paused
  preflight or an import side effect. SDL opens physical input before
  logical delivery can be paused, so the recording path opens neither
  input nor its provider until that call. One live owner opens only SDL's
  default recording sentinel: the system can change that route. Install the
  native put callback while logically paused, then resume as part of Start.
  Pass through OS/provider failures without requesting other inputs or
  changing permission settings. No saving, upload, monitoring, or auto-start.
- **AU9, bounded capture.** The native producer receives converted signed
  PCM16 in the existing `PcmSpec`, once per callback in blocks of at most
  4096 frames. A lock-free, 4096-frame SPSC ring preserves old unread samples
  and drops any incoming block that cannot fit. Excess source queue
  (over 64 KiB of retained raw input) or excess converted output is cleared
  and recorded as a discontinuity, never grown by a stalled consumer.
  A backend's incoming packet or working storage is not part of this
  package's fixed app-buffer bound. `try_pull` copies only whole frames
  to a caller's initialized list, returns a valid prefix count and a sticky
  overrun flag, and does not allocate, lock a consumer mutex, or call SDL.
- **AU10, real close.** Stop consumes the owner; Drop does the same cleanup.
  Stop first pauses logical delivery to prevent new app input while closing.
  SDL's null put callback replacement synchronizes with the last old
  callback. If pause fails, the native callback drains instead of filling
  while Destroy closes. Userdata remains alive until Destroy returns; that
  operation closes the paired logical capture device. Release only the
  recording-owned AUDIO ref and wipe its PCM buffers. Never use global
  SDL_Quit. The optional recording table does not gate playback/catalogs.
  Startup rollback and teardown order are exercised by the fake provider;
  OS permission, microphone indicators, routing and live driver behavior
  are desktop checks, not established by the mock.

- **AU11, owned PCM source navigation.** A `PcmCursor` owns complete
  interleaved PCM16 frames, including any reserved sample storage, with a
  16 MiB limit. Decoded WAVE buffers can move into it without copying.
  A seek addresses the next source frame (unlooped EOF is a valid position).
  An optional loop is a nonempty half-open source range. Setting it moves
  to its start only if the current frame lies outside it; invalid seeks and
  loop edits are atomic. `peek_frames` borrows a contiguous block of up to
  16384 frames, ending at EOF or the loop boundary. The caller advances
  only after accepting the block; consuming the loop boundary wraps to
  its start. No device clock, queue changes, decoding during traversal,
  allocation, I/O, provider calls, or crossfade are involved.

The container and classic format layouts follow Microsoft's
[RIFF description](https://learn.microsoft.com/en-us/windows/win32/xaudio2/resource-interchange-file-format--riff-)
and [WAVEFORMATEX documentation](https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatex).
The stated limits and exclusions are this package's narrower contract.

Provider contracts are documented by SDL for
[stream creation](https://wiki.libsdl.org/SDL3/SDL_OpenAudioDeviceStream),
[queued input](https://wiki.libsdl.org/SDL3/SDL_GetAudioStreamQueued), and
[subsystem initialization](https://wiki.libsdl.org/SDL3/SDL_InitSubSystem),
[callback replacement](https://wiki.libsdl.org/SDL3/SDL_SetAudioStreamPutCallback), and
[owned device closure](https://wiki.libsdl.org/SDL3/SDL_DestroyAudioStream).
The pinned [SDL 3.2.28 open implementation](https://github.com/libsdl-org/SDL/blob/release-3.2.28/src/audio/SDL_audio.c#L1970-L2029)
also shows the order of physical open and logical pause.
