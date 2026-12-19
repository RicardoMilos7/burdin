# audio

Pure-Carrot audio decoding, encoding, format conversion, resampling, DSP, and real-time-safe playback and capture for Carrot (issue #627, [spec/audio.md](https://github.com/RicardoMilos7/carrot/blob/main/spec/audio.md)).

```carrot
use audio.{AudioBuffer, ResampleQuality, decode, encode_wav, resample}

fn main() {
    let tone = AudioBuffer.sine(440.0, 0.25, 44100, 1, 0.5)
    let up = resample(&tone, 48000, ResampleQuality.WindowedSinc).unwrap()
    let wav = encode_wav(&up).unwrap()
    let decoded = decode(wav.as_slice()).unwrap()
    assert_eq(decoded.sample_rate, 48000)
}
```

## Features

- **Codecs (pure Carrot, zero native codec dependencies):**
  - **WAV**: read and write PCM (`U8`, `I16`, `I24`, `I32`), IEEE float (`F32`, `F64`), G.711 A-law/mu-law, `WAVE_FORMAT_EXTENSIBLE` (>2 channels), and `LIST`/`INFO` metadata.
  - **FLAC** (RFC 9639): native decoder supporting `STREAMINFO`, `SEEKTABLE`, `VORBIS_COMMENT`, CRC-8/CRC-16 checks, `CONSTANT`/`VERBATIM`/`FIXED`/`LPC`, Rice/Rice2, wasted bits, stereo decorrelation, and 4–32 bit depths.
  - **Ogg Vorbis** (RFC 3533 + Vorbis I): Ogg CRC-32 demuxer plus complete Vorbis I decoder (codebooks, Floor 0/1, Residue 0/1/2, square-polar coupling, slope window, FFT-based IMDCT, overlap-add, granule trimming).
  - **MP3** (MPEG-1/2/2.5 Layer III): ID3v2/ID3v1 tags, Xing/Info/LAME/`Lavf`/`Lavc` gapless trimming, bit reservoir, Huffman decoding, MS & intensity stereo, short/mixed/start/stop blocks, antialiasing, IMDCT, and 32-band polyphase synthesis filterbank.
- **Conversion & resampling:**
  - `SampleFormat` conversion (`U8`, `I16`, `I24`, `I32`, `F32`, `F64`, `ALaw`, `MuLaw`) with optional TPDF dithering (`DitherRng`).
  - Planar/interleaved helpers (`deinterleave`, `interleave`) and ITU-R BS.775 channel remixing (`remix_channels`).
  - Offline `resample()` and stateful streaming `Resampler` with `Linear`, `Cubic`, and Blackman-windowed sinc (`WindowedSinc`) quality modes.
- **DSP & synthesis:** `ToneGenerator`, `BiquadFilter` (RBJ EQ cookbook), `AdsrEnvelope`, `fft_radix2`, `dominant_frequency`, `db_to_linear`/`linear_to_db`, and `AudioBuffer` editing utilities (`normalize`, `fade_in`, `fade_out`, `mix_in`, `reverse`, `to_mono`, `to_stereo`).
- **Bounded PCM16 helpers (retained API):** `PcmSpec`, `pcm16`, `PcmCursor`, `decode_wave_pcm16`, and `encode_wave_pcm16` remain available for fixed-limit in-memory PCM16 mixing, looping cursor navigation, and classic 16-bit WAVE bytes (up to 16 MiB).
- **Real-time-safe callback API:**
  - `RtBuffer` pre-allocated sample view and lock-free SPSC `RingBuffer` (`Send + Sync`, atomic cursors, zero heap allocation in `pop_into_rt`/`push_from_rt`/`push_one`/`pop_one`).
  - `OutputStream.open` / `open_with` / `open_ring` and `InputStream.open` / `open_with` / `open_ring`.
  - `OfflineRenderer` for deterministic headless block rendering.

## High-level playback, mixing, recording, and devices

- `Player` owns one decoded `AudioBuffer` on an output stream with `play`, `pause`, `resume`, `stop`, `seek`,
  `set_looping`, `set_volume`, `state`, `position`, `finished_count`, and `device_lost`. It starts paused and uses a
  zero-allocation callback.
- `Mixer` mixes several sounds at once with independent `MixBus.Sfx` / `MixBus.Music` gains, pre-allocated voices,
  per-voice pause/seek/loop/volume controls, `mix(frames)` for offline rendering, and `mix_into_rt` for zero-allocation
  blocks. `add_sound` converts sample rate/channel layout once.
- `AudioRecorder` captures through a bounded lock-free ring and returns whole-frame `RecordedBlock`s
  (`read` / `read_block`) with overrun flags and `level` / `level_dbfs` metering.
- `DeviceMonitor` polls `list_devices` snapshots for added, removed, and changed endpoints; `list_output_devices` and
  `list_input_devices` filter by direction. Device capabilities (`min_channels`, `max_channels`,
  `default_sample_rate`, `supported_formats`) travel with each `DeviceInfo`.
- Streams expose `device_lost` and `StreamStats.device_lost` for invalidated endpoints; `simulate_device_lost` makes
  loss deterministic in tests.

Runnable examples:

```sh
carrot run packages/audio/examples/tone.ct -- --list-devices
carrot run packages/audio/examples/tone.ct -- --offline
carrot run packages/audio/examples/tone.ct -- --play
carrot run packages/audio/examples/mic_meter.ct -- --record
```

## Playback and capture backends

| Backend | Platform | Status in pure Carrot |
| --- | --- | --- |
| `BackendKind.Wasapi` | Windows | **Live** (default on Windows) event-driven playback, capture, and endpoint discovery via `windows.wasapi` COM vtables |
| `BackendKind.WinMm` | Windows | **Live** fallback playback and capture via `windows.winmm` (`winmm.dll`, `CALLBACK_EVENT`) |
| `BackendKind.PulseAudio` | Linux | **Live** (default when PulseAudio/PipeWire socket is present) playback and capture over native `AF_UNIX` socket protocol |
| `BackendKind.Alsa` | Linux | **Live** playback and capture loading `libasound.so.2` dynamically via `std.dylib.Library` (zero build-time link dependency) plus `/proc/asound/pcm` discovery |
| `BackendKind.CoreAudio` | macOS | **Live** (default on macOS) `AudioQueue` playback, capture, and HAL discovery loading `AudioToolbox`/`CoreAudio` dynamically via `std.dylib.Library` |
| `BackendKind.Null` | All | **Live** paced OS-thread virtual backend for headless rendering and CI |

## Platform linking

`packages/audio/carrot.toml` links only `winmm` and `ole32` on Windows (`[target.windows.link] libs = ["winmm", "ole32"]`). Linux and macOS require no build-time native audio link dependencies; `libasound.so.2` and Apple's `AudioToolbox`/`CoreAudio` frameworks are loaded dynamically at run time with `std.dylib.Library`.

## Verification

```sh
carrot test packages/audio
carrot test --release packages/audio
target/carrot_test_driver check_audio
```
