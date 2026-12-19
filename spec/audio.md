# Audio (`audio` official package)

Issue: #627.

The `audio` official package provides pure-Carrot audio decoding and encoding, sample-format and sample-rate
conversion, DSP utilities, a real-time-safe callback API, and cross-platform playback and capture backends built on
the `windows`, `linux`, and `macos` platform binding packages.

## Rules

- **AUD1 (Core types and metadata):** `AudioSpec` validates non-zero sample rate and channel count (`1..=32`) and
  converts between frame counts, byte rates, and `Duration`. `ChannelLayout` maps standard speaker layouts and
  `WAVEFORMATEXTENSIBLE` channel masks. `AudioMetadata` normalizes standard ID3/RIFF/Vorbis keys (`title`, `artist`,
  `album`, `track`, `year`, `genre`, `comment`) case-insensitively on both `insert` and `get`. `AudioBuffer` stores
  frame-interleaved normalized `f32` samples in `[-1.0, 1.0]`.
- **AUD2 (WAV codec):** `decode_wav` and `encode_wav` / `encode_wav_with` handle PCM (`U8`, `I16`, `I24`, `I32`),
  IEEE float (`F32`, `F64`), G.711 A-law and mu-law, `WAVE_FORMAT_EXTENSIBLE` (>2 channels), `fact` chunks, and
  `LIST`/`INFO` metadata.
- **AUD3 (FLAC decoder):** `decode_flac` and `parse_flac_headers` decode RFC 9639 native FLAC streams including
  ID3v2 skipping, `STREAMINFO`, `SEEKTABLE`, `VORBIS_COMMENT`, CRC-8/CRC-16 checks, `CONSTANT`/`VERBATIM`/`FIXED`
  (0–4)/`LPC` (1–32) subframes, Rice/Rice2 partitions, wasted bits, L-S/R-S/M-S stereo decorrelation, and 4–32 bit
  depths.
- **AUD4 (Ogg Vorbis decoder):** `demux_ogg` validates RFC 3533 page CRC-32 checksums and reassembles laced packets.
  `decode_ogg_vorbis` decodes Vorbis I streams (id/comment/setup headers, canonical Huffman trie codebooks, Floor 0/1,
  Residue 0/1/2, inverse square-polar coupling, slope window, FFT-based `vorbis_imdct`, overlap-add, and granule
  trimming).
- **AUD5 (MP3 decoder):** `decode_mp3` decodes MPEG-1, MPEG-2, and MPEG-2.5 Layer III streams with ID3v2/ID3v1 tag
  extraction, Xing/Info and LAME/`Lavf`/`Lavc` gapless delay/padding trimming (accounting for the 529-sample decoder
  delay), bit reservoir assembly, Huffman `big_values` and `count1`, MS and intensity stereo, start/short/stop/mixed
  blocks with reordering, antialiasing, 36/12-point IMDCT with overlap-add, and the 32-band polyphase synthesis
  filterbank.
- **AUD6 (Conversion and resampling):** `convert.ct` converts among `U8`, `I16`, `I24`, `I32`, `F32`, `F64`, `ALaw`,
  and `MuLaw` with optional TPDF dithering (`DitherRng`), interleaving/deinterleaving, and ITU-R BS.775 channel
  remixing (`remix_channels`). `resample()` and streaming `Resampler` support `Linear`, `Cubic`, and Blackman-windowed
  sinc (`WindowedSinc`) resampling with anti-aliasing cutoff during downsampling.
- **AUD7 (DSP and analysis):** `dsp.ct` provides `db_to_linear`, `linear_to_db`, `ToneGenerator`, `BiquadFilter`
  (RBJ Audio EQ cookbook), `AdsrEnvelope`, `fft_radix2`, and `dominant_frequency`.
- **AUD8 (Real-time safety):** `RtBuffer` owns a pre-allocated aligned sample buffer freed on `Drop`. `RingBuffer` is a
  lock-free SPSC queue backed by `Shared<RingInner>` (freed on `Drop`) and `AtomicUsize` cursors. Audio callbacks
  invoked by `OutputStream`, `InputStream`, and `OfflineRenderer` perform zero heap allocation on the callback path.
- **AUD9 (Platform backends):**
  - `BackendKind.Wasapi` (Windows default) provides live event-driven shared-mode playback, capture, and endpoint
    discovery via `windows.wasapi` COM vtable dispatch on a dedicated MTA worker thread, with automatic `F32` fallback
    when `AUTOCONVERTPCM` rejects the requested format (`AUDCLNT_E_UNSUPPORTED_FORMAT`).
  - `BackendKind.WinMm` provides live Windows fallback playback and capture via `windows.winmm` (`winmm.dll`,
    `CALLBACK_EVENT`).
  - `BackendKind.PulseAudio` (Linux default when `PULSE_SERVER` or `$XDG_RUNTIME_DIR/pulse/native` exists) provides live
    playback and capture over the native PulseAudio `AF_UNIX` socket protocol (`linux.sockets`/`linux.files`),
    compatible with PulseAudio and `pipewire-pulse` with zero extra native link dependencies.
  - `BackendKind.Alsa` provides live Linux playback and capture by loading `libasound.so.2` dynamically at run time via
    `std.dylib.Library` (zero build-time `libasound` link dependency), with xrun recovery (`snd_pcm_recover`),
    pause/resume (`snd_pcm_pause`), and `/proc/asound/pcm` discovery.
  - `BackendKind.CoreAudio` (macOS default) provides live `AudioQueue` playback, capture, and HAL discovery by loading
    `AudioToolbox` (and `CoreAudio`/`CoreFoundation`) dynamically via `std.dylib.Library`, bridging zero-allocation,
    lock-free `extern "C"` callbacks to Carrot worker threads through `RingBuffer`.
  - `BackendKind.Null` provides a paced OS-thread virtual backend on all platforms; `OfflineRenderer` runs callbacks
    synchronously and deterministically.
  - Parameter negotiation helpers (`negotiate_wasapi_params`, `negotiate_alsa_params`, `negotiate_coreaudio_params`)
    and `parse_proc_asound_pcm` remain available on all hosts; requesting a backend on an unsupported OS (or when
    `libasound.so.2` / `AudioToolbox` is absent) returns `AudioError.Unsupported`.
- **AUD10 (Platform bindings):** Platform audio declarations live in `packages/windows/src/winmm.ct`,
  `packages/windows/src/wasapi.ct`, `packages/linux/src/alsa.ct`, `packages/linux/src/pulse.ct`, and
  `packages/macos/src/coreaudio.ct`. `packages/audio/carrot.toml` links only `winmm` and `ole32` on Windows
  (`[target.windows.link]`). Linux and macOS require no build-time audio library link dependencies.
- **AUD11 (Retained bounded PCM16 API):** `PcmSpec`, `pcm16`, `PcmCursor`, `PcmCursorError`, `WaveError`,
  `WavePcm16`, `decode_wave_pcm16`, and `encode_wave_pcm16` (along with the `AudioError.{InvalidFormat, PartialFrame,
  BlockTooLarge, UnequalBlocks}` variants) remain supported for bounded in-memory PCM16 mixing, frame-indexed looping
  navigation, and classic canonical 16-bit little-endian WAVE encoding/decoding (max 16 MiB, 4096 chunks, 16384 frames
  per block).

- **AUD12 (High-level playback, mixing, recording, and device monitoring):**
  - `Mixer` is a polyphonic sample mixer with pre-allocated voice slots, independent `MixBus.Sfx` and
    `MixBus.Music` gains, master gain, per-voice pause/resume/stop/seek/looping/volume, generation-safe `VoiceId`
    handles, offline `mix(frames)` and zero-allocation `mix_into_rt`. `add_sound` resamples and remixes a buffer to the
    mixer format once during loading; mixing sums voices and clips each sample to `[-1, 1]`.
  - `Player` wraps one `AudioBuffer` on an output stream: `play`, `pause`, `resume`, `stop`, `seek`, `set_looping`,
    `set_volume`, `state`, `position`, `frame_count`, `duration_secs`, `finished_count`, `device_lost` and
    `simulate_device_lost`. Its callback reads preloaded samples and atomics only, without allocating or calling
    application code. Device invalidation (`AUDCLNT_E_DEVICE_INVALIDATED`, ALSA recovery failure) sets a sticky
    `StreamStats.device_lost` flag and `OutputStream.device_lost` / `InputStream.device_lost`.
  - `AudioRecorder` wraps capture with a bounded lock-free ring: `open(config, ring_frames)`, `set_block_frames`,
    `read(max_frames)` / `read_block()` returning whole-frame `RecordedBlock`s (max 16384 frames) with a sticky
    overrun flag, `level` / `level_dbfs` for the last block, `buffered_frames`, `stats`, `device_lost`, and `stop`.
  - `DeviceMonitor` compares consecutive `list_devices` snapshots and reports `Added`, `Removed`, and `Changed`
    endpoints; `list_output_devices` and `list_input_devices` filter by direction. The Null backend rejects an unknown
    explicit `device_id` with `AudioError.DeviceError`.
  - `Player`, `AudioRecorder`, `Mixer`, `StreamConfig`, and `BackendKind.Null` provide deterministic known-signal,
    looping, seek, finish, loss, capture, and mixing tests without hardware.

## Tests

- Unit and doc tests: `packages/audio/src/tests.ct`, `packages/audio/src/engine_tests.ct`, and inline `///` doc examples (`carrot test packages/audio` in
  debug and release, including leak checking). Runnable examples: `packages/audio/examples/tone.ct` (`--list-devices`, `--play`, `--offline`, `--record`) and `mic_meter.ct --record`.
- Platform binding tests: `carrot test packages/windows`, `carrot test packages/linux`, `carrot test packages/macos`.
- Reference media fixtures: `tests/audio/expected.tsv` (14 WAV, FLAC, Ogg Vorbis, and MP3 CBR/VBR fixtures generated
  with `ffmpeg`) verified by `tests/driver/src/programs/audio.txt` via `target/carrot_test_driver check_audio`.
