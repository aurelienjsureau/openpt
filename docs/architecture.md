# Architecture

OpenPT is a Cargo workspace of small crates with enforced layering (`cargo xtask layers`).
Nothing below the UI knows about egui, so the interface can be replaced.

```
L0  time   audio-io   midi   mapped   ptx   video
L1  dsp   vst3-host   au-host        (plugins; the two hosts confine `unsafe` to their FFI modules)
L2  model   transcribe               (the session document · audio to MIDI)
L3  mix                              (the mix engine)
L4  engine   playback                (commands, undo, I/O · audio devices)
L5  automation                       (MCP server, control-channel client)
L6  ui-kit   ui-egui                 (the user interface)
    apps: openpt (desktop) · openpt-cli · openpt-web (wasm)
```

## The document

`openpt_model::Session` is plain data (serde): tracks with playlists of clips, mixer state
(inserts, sends, routing, automation lanes), tempo and meter maps, memory locations, groups,
busses, and `EditState` (selection, tools, modes, view flags). Decoded audio lives in a
`SourcePool` of `Arc`s that is not serialised; cloning a session is cheap. Sessions save as
`.openpt` JSON plus an `Audio Files/` folder.

## Commands and undo

Every user action is a `CommandSpec` (id, label, menu path, shortcut, params doc, enabled, run)
registered in `crates/engine/src/cmd/`. `Engine::execute(id, params)` runs it, catches any escaped
panic, and pushes an undo snapshot (the previous `Arc<Session>`) when the document changed.
Continuous gestures use `execute_merged` so a fader drag is one undo step. Menus are built from
the incumbent's menu catalog (`crates/engine/catalog/menus.txt`); a menu item lights up when a
command has the same menu path and label (or an alias maps it), which also drives the parity
report.

## Audio

`openpt_mix::MixEngine::render(session, pos, frames, out)` renders one block: clips (gain,
fades, clip effects) → trim → inserts → pre-fader sends → fader/mute (automation, VCA, trim
automation) → post-fader sends → pan → busses → aux inputs → master faders. Independent strips
process in parallel; plugin delay compensation aligns every path, the master faders' inserts included. The same engine renders
bounces offline (`RangeRender`, streamed to the file block by block) and realtime playback
(`openpt_playback::Player`, which owns it on the audio thread and receives new session
snapshots through a channel).

Output and input devices are chosen in Playback Engine and opened as separate cpal streams (ASIO
on Windows with the `asio` feature). The mix renders blocks of up to 512 samples; when the device
rate or the playback speed differs from the session, a windowed-sinc resampler that keeps its
history across blocks converts the output. Hardware MIDI is recorded at the position that was
audible when the note arrived.

Gains (fader, mute, solo, sends) start each block from the value the previous one ended on.

`openpt-video` holds our own H.264, ProRes and Motion JPEG decoders and the ISO-BMFF demuxer
for the video track. Plugins, built-in or hosted (`vst3-host`, `au-host`), are
created and destroyed off the audio thread; `process` and `reset` run on it.

The cpal callbacks mark their thread (`openpt_playback::mark_audio_thread`). Code that may run
there can ask `on_audio_thread()` before doing anything that blocks; the desktop app's logger does,
so a `log::` record from the audio thread (a stream error, a full synth event queue, a hosted
plugin's failed `process`) is kept without waiting and written later
by the UI thread (see README › Logs).

## Remote control

The desktop app's control channel (JSON lines over TCP) exposes engine commands, inspection,
synthetic input and screenshots; `openpt-cli mcp` wraps either a headless engine or a running
app as an MCP server. See `control-protocol.md` and `mcp.md`.
