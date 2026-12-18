# audio

Bounded playback and explicit recording for #1751, loaded with `use audio`. `PcmSpec` describes
interleaved mono or stereo signed 16-bit samples at 8–192 kHz. Use `pcm16`
for normalized floats and `PcmSpec.mix_pcm16` for a bounded offline two-input
mix. `decode_wave_pcm16` and `encode_wave_pcm16` convert between in-memory
classic little-endian PCM16 WAV bytes and interleaved samples in `PcmSpec`.
They allow up to 16 MiB total and 4096 input chunks, discard metadata and do
not support extensible, compressed, big-endian, or RF64 WAVE files. These
operations do not open devices or load a provider.
`PcmCursor` adds provider-free source seeking and half-open loops over an
owned PCM16 buffer, including a moved WAVE decode. Borrow a bounded block and
advance only after your consumer accepts it. This does not seek playback
hardware or flush queued audio.

`Playback.open_default` opens the default output on the process main thread
using an existing SDL 3.2+ runtime. It starts paused. Push complete frames,
set volume, and resume explicitly. The stream owns one queue and one logical
device, and drop discards pending data and closes the device. This does not
take ownership of Radish's SDL video subsystem.

`OutputCatalog.scan()` is an opt-in main-thread snapshot of physical outputs.
A catalog owns copied labels and snapshot-local IDs, not SDL device pointers.
Use `catalog.open_device(id, spec)` for an explicitly selected output, or
`Playback.open_default` for the system-following choice. Scanning does not
open a playback stream. Names may repeat, and IDs are not persisted across
scans. Do not infer the default from device order. The `tone.ct --choose-output`
example holds one catalog through the interactive choice and accepts Cancel.

When the user chooses to record, call `Recording.start_default(spec)` on
the main thread. The 4096-frame capture ring delivers only whole frames with
non-waiting `try_pull` and overrun reporting. Stop or drop closes the
recording input; a recording is never started by playback, enumeration, or
the WAV helper. No files, playback monitoring, or uploads are started.

An app that already holds an `OutputCatalog` may pass it to
`InputCatalog.scan(&outputs)` to copy physical recording choices. This is
a warm-scope metadata query, not a cold input scan: starting the output
catalog itself initializes SDL audio and can trigger backend device discovery.
The input scan does not load or initialize a provider, open devices, start
capture or produce PCM. On an explicit Record action,
`inputs.start_device(&outputs, id, spec)` checks the same live scope and the
current input registry. It never falls back to another microphone. The
returned recorder owns its own reference; either catalog can then be dropped.
Keep “System default” as a separate choice that calls `Recording.start_default`.

See the [audio guide](https://github.com/RicardoMilos7/carrot/blob/main/website/src/content/docs/guide/audio.md) for use
and [the desktop checklist](https://github.com/RicardoMilos7/carrot/blob/main/docs/desktop-verification-1639-1759.md#1751-audio-playback-on-a-real-desktop)
for deliberate playback. Compile with a Carrot driver built from the same
checkout; overriding the packages path alone does not add its native shim.

Hardware-free checks, from this checkout with its pinned Rust toolchain, LLVM 23 and cached Cargo dependencies:

```sh
cargo build --offline --locked --profile ci -p carrot_driver --bin carrot
bash tests/check_audio_offline.sh
```

The script tests a scratch package copy in debug and release (including doc
examples), checks help and non-interactive refusal, and runs a C mock that only uses
in-memory PCM data. It uses the checkout's bundled sources at link time and
needs neither SDL nor an audio device. On Windows, run it in Bash with the
MSVC developer environment active. You may set `SDL3_INCLUDE_DIR` to an
existing local headers directory for the optional SDL ABI check, or `CARROT`
to another driver built from this checkout.

Hardware format/capability queries, compressed media decoding and
stream seeking, cold input discovery, portable permission state, integrated
realtime mixing and device loss notifications are outside this checkpoint.
