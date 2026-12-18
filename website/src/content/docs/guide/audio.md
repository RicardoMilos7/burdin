---
title: PCM audio
description: Mix PCM16 offline and stream it to a desktop's default output, without opening a microphone.
---

Import `audio` to work with signed 16-bit PCM directly. A frame contains one
mono sample or two stereo samples, left then right. The sample rate describes
the samples you send, not the hardware's native rate.

## Mix without opening a device

```carrot
use audio.{PcmSpec, pcm16}

fn main(): Result<()> {
    let stereo = PcmSpec.new(48000, 2)?
    let music = List<i16>.from([pcm16(0.2), pcm16(-0.2), 0, 0])
    let effects = List<i16>.from([pcm16(0.3), pcm16(0.3), 0, 0])
    let mixed = stereo.mix_pcm16(music.as_slice(), effects.as_slice())?
    assert_eq(mixed.len(), 4)
    assert(mixed[0] > mixed[1])
    Result.Ok(())
}
```

The blocks must be equally long and contain whole frames. Each sum is clipped
to the signed PCM16 range. `pcm16` clamps normalized float input and turns a
NaN into silence. There is no SDL requirement for either operation.

## Queue existing samples

Use `Playback.open_default(spec, queue_frames: 4096)` on the process main
thread. It returns a paused stream. `push_pcm16` copies a complete block:
`Ok(false)` means no space and no block was submitted. Keep that block and
retry next time your app updates, not in a busy loop. `queued_frames()` is
an estimate of the source data left to consume, not the playback timestamp.
A single block can supply at most 16,384 frames and must fit the configured
queue (no more than two seconds of PCM). Start with a few hundred frames per
update in a low-latency app and tune on the target device.

Once data is queued, call `set_volume` (0 to 1) and `resume()` explicitly.
Pause preserves queued samples; `clear()` drops them but cannot undo sound
already sent to the OS or device. After the last block, `finish_input()`
makes the resampler's tail available. It does not wait for sound to finish.
Dropping the stream closes it and does not wait to play queued source data.

A Radish app can use a worker task to decode or generate bounded PCM blocks
and pass owned samples back to the main thread through a bounded queue or
channel. The application keeps its `Playback` owner on the main thread
and refills it through its event or timer path. The provider plays audio
independently of the UI loop and Carrot never runs on its audio callback.
Opening or closing a device can take time; submission can use native
locks or allocate/copy a block. This is not a hard-real-time mixer.

## Try the default output

Build the driver from the same checkout; old drivers do not have the embedded
audio shim. The desktop executable expects an already installed, trusted SDL
3.2 or later (major 3) provider named `libSDL3.so.0` on Linux,
`libSDL3.dylib` on macOS, or `SDL3.dll` on Windows. On Windows, build an
executable and use an approved DLL directory or put the trusted DLL beside it.
No provider is downloaded or installed by Carrot.

The example prints help without touching audio. Use `--play` only when you
want to hear a quiet, brief 440 Hz tone:

```sh
carrot run packages/audio/examples/tone.ct -- --help
carrot run packages/audio/examples/tone.ct -- --play
```

On Windows, the explicit executable path also makes the DLL placement clear:

```powershell
carrot build packages/audio/examples/tone.ct -o target/audio-tone.exe
.\target\audio-tone.exe --help
.\target\audio-tone.exe --play
```

For a hardware-free check, build this checkout's compiler and run
`bash tests/check_audio_offline.sh`. It does not load SDL or open audio.

An absent or incompatible provider, failing device, and wrong-thread open
return errors rather than a silent fallback. SDL's video and Radish's window
stay independent. The current scope is default PCM playback in standalone
desktop executables. Device lists and selection, recording, seeking, looping,
compressed formats, built-in mixer buses and device-change notifications are
not provided yet. Offline tests do not measure sound or latency.
