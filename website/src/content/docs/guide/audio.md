---
title: PCM audio
description: Mix PCM16 samples, read and write WAVE bytes, and seek or loop a clip.
---

Import `audio` to work with signed 16-bit PCM directly. A frame contains one
mono sample or two stereo samples, left then right. The sample rate describes
the samples, not any hardware rate. The package works on samples in memory:
playback and recording are not available yet
([issue #627](https://github.com/RicardoMilos7/carrot/issues/627)).

## Mix two blocks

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
NaN into silence.

## Read or write PCM16 WAVE bytes

Use the codec on bytes your app already has. It does not open a file, and
the returned samples are independent of the input bytes:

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

## Seek and loop an owned PCM source

`PcmCursor.new(spec, samples)` takes ownership of an interleaved PCM16 list
without copying it. A decoded `WavePcm16` can instead move its buffer into
`into_cursor()`. The cursor is a source reader only, with no file I/O or
clock. Positions and loop endpoints are frame indices,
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
EOF. Call `advance` with the frame count only when the downstream reader
accepts the block; otherwise leave the cursor where it is. Reaching a loop
end wraps the next peek to the loop start. There is no crossfade at the loop
point.
