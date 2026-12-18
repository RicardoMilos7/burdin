# audio

PCM16 samples in memory, loaded with `use audio`. The package opens no audio device and has no native code.

- `PcmSpec` describes interleaved mono or stereo signed 16-bit samples at 8–192 kHz. `pcm16` converts a normalized
  float, and `PcmSpec.mix_pcm16` mixes two blocks with clipping.
- `decode_wave_pcm16` and `encode_wave_pcm16` convert between samples and classic little-endian PCM16 WAV bytes, up to
  16 MiB and 4096 input chunks. They discard metadata and do not support extensible, compressed, big-endian, or RF64
  files.
- `PcmCursor` seeks and loops over an owned PCM16 buffer, including a moved WAVE decode. Borrow a bounded block and
  advance after your consumer accepts it.

Playback, recording, and compressed formats are not available yet. They are planned in issue #627, through the
platform APIs.

See the [audio guide](https://github.com/RicardoMilos7/carrot/blob/main/website/src/content/docs/guide/audio.md) and
`spec/audio.md`.
