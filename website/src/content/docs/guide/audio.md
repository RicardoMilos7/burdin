---
title: Audio
description: Decode WAV/FLAC/Ogg Vorbis/MP3, resample, apply DSP, and stream real-time audio with the official audio package.
---

The official `audio` package provides pure-Carrot audio decoding and encoding, sample-format and sample-rate
conversion, DSP building blocks, a real-time-safe callback API, and cross-platform playback and capture backends.
It requires no native codec libraries (`ffmpeg`, `libflac`, `libvorbis`, `libmpg123`).

## Decode, process, and encode WAV

Use `detect_format` or `decode` to read WAV, FLAC, Ogg Vorbis, or MP3 bytes into an interleaved `f32` `AudioBuffer`.
Edit buffers, convert sample formats with optional TPDF dithering, resample, and write WAV output with `encode_wav` or
`encode_wav_with`.

```carrot
use audio.{
    AudioBuffer,
    BiquadFilter,
    BiquadType,
    ResampleQuality,
    SampleFormat,
    decode,
    encode_wav_with,
    remix_channels,
    resample,
}

fn main() {
    let mono = AudioBuffer.sine(440.0, 0.05, 44100, 1, 0.5)
    let mut stereo = remix_channels(&mono, 2).unwrap()
    let mut lpf = BiquadFilter.new(44100.0, 2, BiquadType.LowPass, 2000.0, 0.707, 0.0).unwrap()
    lpf.process_buffer(&mut stereo)

    let resampled = resample(&stereo, 48000, ResampleQuality.WindowedSinc).unwrap()
    let wav_bytes = encode_wav_with(&resampled, SampleFormat.I24, true).unwrap()
    let roundtrip = decode(wav_bytes.as_slice()).unwrap()
    assert_eq(roundtrip.sample_rate, 48000)
    assert_eq(roundtrip.channels, 2)
}
```

## Real-time-safe callbacks and offline rendering

Audio callbacks receive a pre-allocated `RtBuffer` and a `CallbackContext`. To pass data between your main thread and
the audio thread without locking or allocating on the audio thread, use `RingBuffer` (a lock-free SPSC queue) with
`OutputStream.open_ring` or `InputStream.open_ring`. Use `OfflineRenderer` for deterministic headless rendering.

```carrot
use audio.{
    CallbackContext,
    OfflineRenderer,
    RingBuffer,
    RtBuffer,
    StreamConfig,
}

fn main() {
    let rb = RingBuffer.new(256)
    let seed = List<f32>.from([0.25, -0.25, 0.5, -0.5])
    assert_eq(rb.push_slice(seed.as_slice()), 4)

    let mut renderer = OfflineRenderer.new(StreamConfig.new(48000, 1, 4)).unwrap()
    let out = renderer.render(1, |dst: &mut RtBuffer, _ctx: CallbackContext| {
        let _ = rb.pop_into_rt(dst)
    })
    assert_eq(out.frame_count(), 4)
    assert((out.samples[2] - 0.5).abs() < 0.0001)
}
```

## Backends and platform support

`detect_backend()` selects the host's live pure-Carrot backend:

| Backend | Platform | Status |
| --- | --- | --- |
| `BackendKind.Wasapi` | Windows | Live (default on Windows) event-driven playback, capture, and endpoint discovery via `windows.wasapi` COM vtables. |
| `BackendKind.WinMm` | Windows | Live fallback playback and capture via `windows.winmm` (`winmm.dll`, `CALLBACK_EVENT`). |
| `BackendKind.PulseAudio` | Linux | Live (default when PulseAudio/PipeWire socket is present) playback and capture over the native `AF_UNIX` socket protocol. |
| `BackendKind.Alsa` | Linux | Live playback and capture loading `libasound.so.2` dynamically via `std.dylib.Library` (zero build-time link dependency) plus `/proc/asound/pcm` discovery. |
| `BackendKind.CoreAudio` | macOS | Live (default on macOS) `AudioQueue` playback, capture, and HAL discovery loading `AudioToolbox`/`CoreAudio` dynamically via `std.dylib.Library`. |
| `BackendKind.Null` | All | Paced OS-thread virtual backend for headless apps and CI. |

For low-level platform constants, structs, and declarations, see [platform bindings](/guide/platform-bindings/).

## Bounded PCM16 helpers

The earlier in-memory PCM16 API (`PcmSpec`, `pcm16`, `PcmCursor`, `decode_wave_pcm16`, and `encode_wave_pcm16`) remains
available for bounded, zero-I/O 16-bit mixing and frame-indexed looping navigation (up to 16 MiB per buffer and 16384
frames per block).
