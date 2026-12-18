---
title: PCM audio
description: Mix PCM16 offline and use explicit desktop playback and recording.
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

## Read or write PCM16 WAVE bytes

Use the codec on bytes your app already has. It does not open a file or
audio device, and the returned samples are independent of the input bytes:

```carrot
use audio.{PcmSpec, decode_wave_pcm16, encode_wave_pcm16}

fn main(): Result<()> {
    let mono = PcmSpec.new(48000, 1)?
    let samples = List<i16>.from([0, 4000, 0, -4000])
    let bytes = encode_wave_pcm16(mono, samples.as_slice())?
    let clip = decode_wave_pcm16(bytes.as_slice())?
    assert_eq(clip.spec(), mono)
    assert_eq(clip.frame_count(), 4)
    assert_eq(clip.samples().to_list(), samples)
    Result.Ok(())
}
```

The codec reads classic little-endian, mono or stereo, signed 16-bit PCM
WAV at 8,000–192,000 Hz. It requires one format chunk before one data chunk,
validates the whole container, and skips other chunks and word padding.
It rejects files over 16 MiB or with more than 4096 chunks. Encoding emits
a canonical header and samples, without preserving metadata. RF64, RIFX,
WAVE_FORMAT_EXTENSIBLE, compressed, floating-point and other sample widths
are not supported.

To play a clip, pass `clip.spec()` to `Playback.open_default` and submit
slices of `clip.samples()` in whole frames. The clip itself can exceed the
playback queue. Keep the pending slice until `push_pcm16` accepts it.
Decoding never starts playback.

## Seek and loop an owned PCM source

`PcmCursor.new(spec, samples)` takes ownership of an interleaved PCM16 list
without copying it. A decoded `WavePcm16` can instead move its buffer into
`into_cursor()`. The cursor is a source reader only, with no file I/O, audio
provider, clock or device. Positions and loop endpoints are frame indices,
not sample offsets. Source storage is limited to 16 MiB.

```carrot
use audio.{PcmCursor, PcmSpec}

fn main(): Result<()> {
    let spec = PcmSpec.new(48000, 1)?
    let mut source = PcmCursor.new(spec, List<i16>.from([10, 20, 30, 40]))?
    source.set_loop(1, 3)?
    assert_eq(source.peek_frames(8).to_list(), List<i16>.from([20, 30]))
    source.advance(2)?
    assert_eq(source.position(), 1)
    source.clear_loop()
    source.seek(3)?
    assert_eq(source.peek_frames(8).to_list(), List<i16>.from([40]))
    Result.Ok(())
}
```

A loop is half-open. Setting it retains an in-range position; otherwise it
moves to the loop's first frame. A seek outside the active loop fails, so turn
the loop off before seeking elsewhere. Without a loop, seeking to the exact
end is valid and peeking returns an empty slice. Invalid seeks and loop edits
leave the current position and range intact.

A peek borrows up to 16,384 complete frames, ending before the loop edge or
EOF. Consume the block only when the downstream reader accepts it: for
example, after a successful `Playback.push_pcm16`, call `advance` with the
frame count; on backpressure, leave the cursor where it is. Reaching a loop
end wraps the next peek to the loop start. Seeking this source does not clear
samples already queued to an output, and it cannot move audio already sent
to hardware. There is no crossfade at the loop point.

## Queue existing samples

Use `Playback.open_default(spec, queue_frames: 4096)` on the process main
thread. It returns a paused stream. `push_pcm16` copies a complete block:
`Ok(false)` means no space and no block was submitted. Keep that block and
retry next time your app updates, not in a busy loop. `queued_frames()` is
an estimate of the source data left to consume, not the playback timestamp.
A single block can supply at most 16,384 frames and must fit the configured
queue (no more than two seconds of PCM). Start with a few hundred frames per
update in a low-latency app and tune on the target device.

The default gain is 1 (unchanged). Optionally call `set_volume` with a
finite number between 0 (mute) and 1 before `resume()` or while playing.
Gain affects only that stream, not the system volume, other streams, or
the stored source samples. If the provider lacks stream gain, the setter
returns `AudioError.Unavailable` without opening another device or
changing the current stream. An app that requires attenuation can leave
playback paused on that error. Resume explicitly when playback should begin.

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

## Choose a physical output (optional)

Use `Playback.open_default(spec)` for a **System default** menu item. That
choice asks SDL to follow the system output rather than selecting the first
listed device.

When the user opens or refreshes an output picker, call `OutputCatalog.scan()`
on the main thread. It copies up to 64 physical outputs, each with a display
`name()` and an opaque `id()`; it does not open a stream. Use the ID, not
the name or the row number, to select a device. Keep the catalog alive
while displaying its choices and pass the selected ID to
`catalog.open_device(id, spec)`. The resulting `Playback` is paused and
independent of that catalog. A disconnected output or an old catalog's ID
returns an error. Refresh the list or let the user explicitly choose System
default; don't silently send sound elsewhere.

An empty snapshot means no physical outputs were listed. If the provider
does not expose discovery, default playback is still available where
supported. Device IDs are local to a catalog and should not be saved to
disk or reused after refresh.

## Record the default input only on explicit Start

Call `Recording.start_default(spec)` on the main thread only after the user
chooses Record. Do not pre-open the input while preparing a form: a
logically paused device can still activate the microphone at the OS level.
The provider may request microphone permission, and System default may
follow changes to the OS input choice. Keep a visible Stop control. Call
`stop()` or drop the owner when the user is done; this closes that recording
device rather than merely pausing it. Only one recording is supported.
The package does not save samples or play them back automatically.

For each poll, pass an initialized `List<i16>` to `try_pull(&mut samples)`.
The list may hold up to 4096 whole mono or stereo frames. Read only
`read.frames * spec.channels()` samples at the start of that list; its
length does not change. The pull doesn't call SDL or wait for microphone
input. `read.overrun` signals at least one discontinuity after falling
behind, not where the gap occurred. Stop and report a stream failure instead
of automatically trying another device.

For a voluntary desktop check, the peak meter prints aggregate frames and
peak level only. No mic opens on `--help`. `--record-default` intentionally
uses the OS default input for about two seconds, then closes it.

```sh
carrot run packages/audio/examples/mic_meter.ct -- --help
# This intentionally opens your default recording input:
carrot run packages/audio/examples/mic_meter.ct -- --record-default
```

## Choose a physical recording input (optional, already-live audio)

If your app already has a live `OutputCatalog`, pass it to
`InputCatalog.scan(&outputs)` while showing input settings. This reads the
existing provider registry and copies up to 64 physical choices. It does
not load a provider, initialize audio, open a device or read samples.
Initializing the `OutputCatalog` itself can trigger backend device discovery;
there is no cold microphone picker in this API. Use System default if there
is no existing output catalog or compatible input discovery support.

Keep both catalogs alive while the user chooses. After they explicitly
press Record, call `inputs.start_device(&outputs, selected_id, spec)` on the
main thread. The ID belongs to this snapshot and the same open output
catalog. It is not a persisted hardware identity. A vanished or stale
device fails without opening a different input. A permission prompt can
still occur on Start. After a successful start, the recorder owns its
audio reference independently of both catalogs and stops on explicit
Stop or drop. The packages do not save, monitor, or upload the samples.

## Try desktop playback

Build the driver from the same checkout; old drivers do not have the embedded
audio shim. The desktop executable expects an already installed, trusted SDL
3.2 or later (major 3) provider named `libSDL3.so.0` on Linux,
`libSDL3.dylib` on macOS, or `SDL3.dll` on Windows. On Windows, build an
executable and use an approved DLL directory or put the trusted DLL beside it.
No provider is downloaded or installed by Carrot.

The example prints help without touching audio. Use `--list-outputs` to
list playback devices without starting sound, or `--play` to hear a quiet,
brief 440 Hz tone on the default output. In a terminal, `--choose-output`
lists the live choices and plays nothing until you choose an output. Select
**Cancel** to leave without sound:

```sh
carrot run packages/audio/examples/tone.ct -- --help
carrot run packages/audio/examples/tone.ct -- --list-outputs
carrot run packages/audio/examples/tone.ct -- --play
carrot run packages/audio/examples/tone.ct -- --choose-output
```

On Windows, the explicit executable path also makes the DLL placement clear:

```powershell
carrot build packages/audio/examples/tone.ct -o target/audio-tone.exe
.\target\audio-tone.exe --help
.\target\audio-tone.exe --list-outputs
.\target\audio-tone.exe --play
.\target\audio-tone.exe --choose-output
```

For a hardware-free check, build this checkout's compiler and run
`bash tests/check_audio_offline.sh`. It does not load SDL or open audio.

An absent or incompatible provider, failing device, and wrong-thread open
return errors rather than a silent fallback. SDL's video and Radish's window
stay independent. PCM playback and explicit default-input recording are
for standalone desktop executables. Hardware format/capability queries,
cold input discovery, portable permission state, device/stream seeking,
compressed formats, built-in mixer buses and live device-change notifications are
not provided yet. Offline tests do not measure sound or latency.
