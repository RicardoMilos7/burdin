---
title: Play and record audio
description: Add music, sound effects, and explicit microphone capture to a Radish app with AudioService.
---

`AudioService` is owned by the model and exposes audio as effects and messages. Loading/decoding and device calls
run on its background thread, while playback callbacks only read preloaded samples and atomics. Keep one service per
app and subscribe once to its events.

```carrot
use radish.{App, AudioBus, AudioConfig, AudioEvent, AudioService, Effect, Element, button, column, text}

enum Msg : Clone {
    Audio(AudioEvent),
    Play,
}

struct Model {
    audio: AudioService,
}

Model : App<Msg> {
    fn view(&self): Element<Msg> {
        column([
            button("Play").on_press(Msg.Play),
            text<Msg>("Music player"),
        ])
    }

    fn init_effect(&mut self): Effect<Msg> {
        self.audio.events("audio", |event: AudioEvent| Msg.Audio(event))
    }

    fn update_effect(&mut self, message: Msg): Effect<Msg> {
        match message {
            Msg.Audio(_) => Effect<Msg>.none(),
            Msg.Play => self.audio.play_on("music", AudioBus.Music),
        }
    }
}

fn main() {
    let _audio = AudioService.new(AudioConfig.headless())
}
```

## Playback

Use `load(key, path)` or `load_bytes(key, bytes)` to decode WAV, FLAC, Ogg Vorbis, or MP3 off the UI thread. The
app-owned key names the sound for `play`, `play_on(key, bus)`, `pause`, `resume`, `stop`, `seek(key, frame)`,
`seek_seconds`, `set_looping`, `set_volume`, and `set_bus_volume`. Several sounds can play at once, and the `Sfx` and
`Music` buses have separate gains. `Position` events are rate-limited; use `set_position_interval` to change the period.

`AudioEvent` reports `Loaded`, `Position`, `Finished`, `Stopped`, `Failed`, and `DeviceLost`. The app keeps running
and can show a message when no device is available.

## Recording

`start_recording(key)` and `start_recording_with(key, sample_rate, channels, block_frames)` are explicit effects; no
other call opens an input device. `RecordingBlock` delivers bounded whole-frame blocks with `overrun`, and
`RecordingLevel` reports peak level/dBFS. Stop with `stop_recording(key)`, on input device loss, by cancelling or
dropping a `recording`/`recording_with` effect stream, or by dropping/closing the service.

## Devices

`list_devices` returns outputs and inputs with capabilities. `select_output` / `select_input` choose a device for new
streams; a missing device produces a `Failed` event instead of an implicit fallback. `watch_devices(true)` sends the
initial `Devices` snapshot and later `DevicesChanged` events.

## Testing and cleanup

`AudioConfig.headless()` selects the deterministic Null backend for tests. Dropping the model/service (including when
the window closes) stops all players and recordings and joins the worker. Run the example with
`carrot run packages/radish/examples/audio_player.ct` — it includes play/pause, seek and volume sliders, looping, and
a microphone meter that starts only on a button click.
