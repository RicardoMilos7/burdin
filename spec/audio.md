# PCM audio samples (`audio` official package)

The sample-handling part of audio: PCM16 blocks, WAVE bytes, and source
navigation. Import `audio` without a manifest dependency. The package is pure
Carrot and opens no device.

- **AU1, PCM input.** A `PcmSpec` has 8,000–192,000 input frames per second
  and one or two signed native-endian 16-bit samples per frame. Stereo order
  is left then right. This is a typed sample API, not raw-file input.
  `pcm16` clips a normalized float to the signed range after scaling by 32768
  with truncation toward zero; NaN becomes silence. Mixing equally sized,
  frame-aligned blocks of at most 16384 frames sums in i32 and saturates once
  per sample.
- **AU2, bounded WAVE codec.** The in-memory decoder accepts one complete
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
  owned. No file I/O, network, or device access is involved.
  `wave_tests.ct` checks exact byte vectors, mono/stereo and limits, odd
  padding, metadata, truncation and shape validation.

- **AU3, owned PCM source navigation.** A `PcmCursor` owns complete
  interleaved PCM16 frames, including any reserved sample storage, with a
  16 MiB limit. Decoded WAVE buffers can move into it without copying.
  A seek addresses the next source frame (unlooped EOF is a valid position).
  An optional loop is a nonempty half-open source range. Setting it moves
  to its start only if the current frame lies outside it; invalid seeks and
  loop edits are atomic. `peek_frames` borrows a contiguous block of up to
  16384 frames, ending at EOF or the loop boundary. The caller advances
  only after accepting the block; consuming the loop boundary wraps to
  its start. No decoding during traversal, allocation, I/O, or crossfade is
  involved.

- **AU4, scope.** Playback, recording, device enumeration, resampling, and
  compressed formats are not implemented. Issue #627 plans them through the
  platform APIs.

The container and classic format layouts follow Microsoft's
[RIFF description](https://learn.microsoft.com/en-us/windows/win32/xaudio2/resource-interchange-file-format--riff-)
and [WAVEFORMATEX documentation](https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatex).
The stated limits and exclusions are this package's narrower contract.
