#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use openpt_audio_io::AudioBuffer;
use openpt_dsp::{Plugin, PluginInfo, Transport};
use openpt_midi::{Note, Sequence};
use openpt_mix::{INSTRUMENT_SLOT, MixEngine, PreparedInstance, RangeRender, render_range};
use openpt_model::{BusId, ChannelFormat, Clip, Insert, MidiFrom, Route, SendSlot, Session, SourceAudio, SourceId, TrackId, TrackKind};
use openpt_time::Range;
use std::sync::{Arc, Mutex};

const N: usize = 16_384;
const AT: usize = 3_000;
const LATE: usize = 700;
const DRUM: &str = "vst3:test.drum";

struct Drum {
    inner: Box<dyn Plugin>,
    hits: Vec<usize>,
    out: Vec<f32>,
}

impl Plugin for Drum {
    fn info(&self) -> &'static PluginInfo {
        self.inner.info()
    }
    fn prepare(&mut self, _: f32, _: usize, _: usize) {}
    fn reset(&mut self) {
        self.hits.clear();
    }
    fn set_param(&mut self, _: &str, _: f32) -> bool {
        true
    }
    fn param(&self, _: &str) -> Option<f32> {
        None
    }
    fn note_on(&mut self, offset: usize, _: u8, _: u8) {
        self.hits.push(offset + LATE);
    }
    fn process(&mut self, io: &mut [Vec<f32>], frames: usize) {
        self.out = vec![0.0; frames];
        for h in self.hits.iter().filter(|h| **h < frames) {
            self.out[*h] = 0.25;
        }
        self.hits.retain(|h| *h >= frames);
        self.hits.iter_mut().for_each(|h| *h -= frames);
        for c in io {
            c[..frames].copy_from_slice(&self.out);
        }
    }
    fn latency(&self) -> usize {
        LATE
    }
    fn extra_outputs(&self) -> usize {
        1
    }
    fn extra_output_channels(&self, _: usize) -> usize {
        1
    }
    fn extra_output(&self, _: usize, _: usize) -> Option<&[f32]> {
        Some(&self.out)
    }
}

fn session() -> Session {
    let mut s = Session::default();
    s.edit.click = false;
    let mut imp = vec![0.0f32; N];
    imp[AT] = 0.25;
    s.pool.insert(SourceId(900), Arc::new(SourceAudio::new(AudioBuffer { sample_rate: 48_000, channels: vec![imp.clone(), imp] })));
    s
}

fn audio(s: &mut Session) -> TrackId {
    let t = s.add_track(TrackKind::Audio, ChannelFormat::Stereo, None);
    let id = s.new_clip_id();
    s.track_mut(t).unwrap().playlist_mut().unwrap().clips.push(Clip::audio(id, "i", SourceId(900), 0, 0, N as i64));
    t
}

fn aux(s: &mut Session, from: BusId, to: Route, lookahead: f32) -> TrackId {
    let t = s.add_track(TrackKind::Aux, ChannelFormat::Stereo, None);
    let m = &mut s.track_mut(t).unwrap().mixer;
    m.input = Route::Bus(from);
    m.output = to;
    m.inserts[0] = Some(latent(lookahead));
    t
}

fn latent(ms: f32) -> Insert {
    let mut c = Insert::new("compressor");
    c.params.insert("lookahead".into(), ms);
    c.params.insert("ratio".into(), 1.0);
    c
}

fn drum(s: &mut Session) -> TrackId {
    let t = s.add_track(TrackKind::Instrument, ChannelFormat::Stereo, None);
    let mut seq = Sequence::default();
    seq.notes.push(Note { pitch: 36, velocity: 100, release_velocity: 64, channel: 0, start: 0, length: 240 });
    let id = s.new_clip_id();
    let tr = s.track_mut(t).unwrap();
    tr.playlist_mut().unwrap().clips.push(Clip::midi(id, "n", AT as i64, 4_800, seq));
    tr.instrument = Some(Insert::new(DRUM));
    t
}

fn engine(drum: Option<TrackId>) -> MixEngine {
    let mut eng = MixEngine::new(48_000.0, 512);
    if let Some(track) = drum {
        eng.set_external_instances(true);
        eng.adopt(vec![PreparedInstance {
            track,
            slot: INSTRUMENT_SLOT,
            id: DRUM.into(),
            ch: 2,
            plugin: Box::new(Drum { inner: openpt_dsp::create("gain").unwrap(), hits: Vec::new(), out: Vec::new() }),
            state_loaded: false,
        }]);
    }
    eng
}

fn heard(eng: &mut MixEngine, s: &Session) -> Vec<usize> {
    let mut out = vec![vec![0.0f32; 512]; 2];
    let mut all = Vec::new();
    for b in 0..N / 512 {
        eng.render(s, (b * 512) as i64, 512, &mut out);
        all.extend_from_slice(&out[0]);
    }
    hits(&all)
}

fn hits(ch: &[f32]) -> Vec<usize> {
    ch.iter().enumerate().filter(|(_, v)| v.abs() > 1e-3).map(|(i, _)| i).collect()
}

#[test]
fn a_latent_instrument_lines_up_with_audio() {
    let mut s = session();
    audio(&mut s);
    let d = drum(&mut s);
    let mut eng = engine(Some(d));
    assert_eq!(heard(&mut eng, &s), [AT + LATE]);
    assert_eq!(eng.latency, LATE);
}

#[test]
fn extra_outputs_line_up_whatever_the_inserts_on_the_instrument_track() {
    let mut s = session();
    audio(&mut s);
    let d = drum(&mut s);
    let snare = s.add_bus("Snare", ChannelFormat::Stereo);
    aux(&mut s, snare, Route::Main, 3.0);
    let tr = s.track_mut(d).unwrap();
    tr.mixer.inserts[0] = Some(latent(5.0));
    let inst = tr.instrument.as_mut().unwrap();
    inst.multi_out = true;
    inst.outputs = vec![snare];
    let mut eng = engine(Some(d));
    let got = heard(&mut eng, &s);
    assert_eq!(got, [AT + eng.latency]);
}

#[test]
fn a_four_stage_chain_lines_up_with_a_dry_track() {
    let mut s = session();
    audio(&mut s);
    let src = audio(&mut s);
    let b: Vec<BusId> = (0..4).map(|i| s.add_bus(&format!("B{i}"), ChannelFormat::Stereo)).collect();
    aux(&mut s, b[3], Route::Main, 1.0);
    aux(&mut s, b[2], Route::Bus(b[3]), 5.0);
    aux(&mut s, b[1], Route::Bus(b[2]), 2.0);
    let first = aux(&mut s, b[0], Route::Bus(b[1]), 4.0);
    let mut send = SendSlot::new(Route::Bus(b[3]));
    send.level_db = 0.0;
    s.track_mut(first).unwrap().mixer.sends[0] = Some(send);
    s.track_mut(src).unwrap().mixer.output = Route::Bus(b[0]);
    let out = render_range(&s, Range::new(0, N as i64), 512);
    assert_eq!(hits(&out[0]), [AT]);
}

#[test]
fn a_printed_track_still_fed_by_its_bus_plays_back_in_place() {
    let mut s = session();
    let src = audio(&mut s);
    let a = s.add_bus("A", ChannelFormat::Stereo);
    let b = s.add_bus("Print", ChannelFormat::Stereo);
    s.track_mut(src).unwrap().mixer.output = Route::Bus(a);
    aux(&mut s, a, Route::Bus(b), 5.0);
    audio(&mut s);
    let print = audio(&mut s);
    s.track_mut(print).unwrap().mixer.input = Route::Bus(b);
    for armed in [false, true] {
        s.track_mut(print).unwrap().mixer.record_arm = armed;
        let mut eng = engine(None);
        assert_eq!(heard(&mut eng, &s), [AT + eng.latency], "armed {armed}");
        assert_eq!(hits(&render_range(&s, Range::new(0, N as i64), 512)[0]), [AT], "armed {armed}");
    }
}

#[test]
fn what_reaches_a_print_track_is_late_by_the_reported_amount() {
    let mut s = session();
    audio(&mut s);
    let d = drum(&mut s);
    let a = s.add_bus("A", ChannelFormat::Stereo);
    let b = s.add_bus("Print", ChannelFormat::Stereo);
    s.track_mut(d).unwrap().mixer.output = Route::Bus(a);
    s.track_mut(d).unwrap().mixer.record_arm = true;
    aux(&mut s, a, Route::Bus(b), 5.0);
    let print = s.add_track(TrackKind::Audio, ChannelFormat::Stereo, None);
    s.track_mut(print).unwrap().mixer.input = Route::Bus(b);
    s.track_mut(print).unwrap().mixer.record_arm = true;
    let mut eng = engine(Some(d));
    eng.recording = true;
    let mut out = vec![vec![0.0f32; 512]; 2];
    let (mut got, mut buf, mut late) = (Vec::new(), Vec::new(), 0);
    for k in 0..N / 512 {
        eng.render(&s, (k * 512) as i64, 512, &mut out);
        late = eng.bus_input(s.track(print).unwrap(), 512, &mut buf);
        got.extend_from_slice(&buf[0]);
    }
    assert!(late > LATE);
    assert_eq!(hits(&got), [AT + late]);
}

#[test]
fn the_click_is_heard_with_the_mix() {
    let first = |latent_track: bool| {
        let mut s = Session::default();
        s.edit.click = true;
        let t = s.add_track(TrackKind::Audio, ChannelFormat::Stereo, None);
        if latent_track {
            s.track_mut(t).unwrap().mixer.inserts[0] = Some(latent(5.0));
        }
        let mut eng = engine(None);
        eng.metronome = true;
        let mut out = vec![vec![0.0f32; 512]; 2];
        let mut all = Vec::new();
        for b in 0..4 {
            eng.render(&s, b * 512, 512, &mut out);
            all.extend_from_slice(&out[0]);
        }
        (all.iter().position(|x| x.abs() > 1e-6).unwrap(), eng.latency)
    };
    let ((dry, zero), (late, latency)) = (first(false), first(true));
    assert_eq!(zero, 0);
    assert_eq!(late - dry, latency);
}

#[test]
fn a_drum_triggered_by_a_plugin_lands_on_the_hits() {
    let hits_at = [9_600usize, 31_000, 52_300];
    let len = 72_000;
    let mut x = vec![0.0f32; len];
    for at in hits_at {
        for k in 0..2_400 {
            x[at + k] = 0.8 * (-(k as f32) / 300.0).exp() * (std::f32::consts::TAU * 80.0 * k as f32 / 48_000.0).sin();
        }
    }
    for on_aux in [false, true] {
        for other_ms in [0.0, 20.0] {
            let mut s = session();
            s.pool.insert(SourceId(901), Arc::new(SourceAudio::new(AudioBuffer { sample_rate: 48_000, channels: vec![x.clone(), x.clone()] })));
            let kick = s.add_track(TrackKind::Audio, ChannelFormat::Stereo, None);
            let id = s.new_clip_id();
            s.track_mut(kick).unwrap().playlist_mut().unwrap().clips.push(Clip::audio(id, "kick", SourceId(901), 0, 0, len as i64));
            s.track_mut(kick).unwrap().mixer.output = Route::None;
            let other = s.add_track(TrackKind::Audio, ChannelFormat::Stereo, None);
            s.track_mut(other).unwrap().mixer.inserts[0] = Some(latent(other_ms));
            let trigger = if on_aux {
                let bus = s.add_bus("Trig", ChannelFormat::Stereo);
                s.track_mut(kick).unwrap().mixer.output = Route::Bus(bus);
                aux(&mut s, bus, Route::None, 5.0)
            } else {
                kick
            };
            s.track_mut(trigger).unwrap().mixer.inserts[1] = Some(Insert::new("open_drt"));
            let d = drum(&mut s);
            let tr = s.track_mut(d).unwrap();
            tr.playlist_mut().unwrap().clips.clear();
            tr.midi_from = Some(MidiFrom::Plugins(trigger));
            tr.mixer.input_monitor = true;
            for block in [64, 512] {
                let mut eng = engine(Some(d));
                if block != 512 {
                    let parts = eng.drain_plugins();
                    eng = MixEngine::new(48_000.0, block);
                    eng.set_external_instances(true);
                    let plugin = parts.into_iter().next().unwrap();
                    eng.adopt(vec![PreparedInstance { track: d, slot: INSTRUMENT_SLOT, id: DRUM.into(), ch: 2, plugin, state_loaded: false }]);
                }
                let mut render = RangeRender::with_engine(Box::new(eng), &s, None, Range::new(0, len as i64));
                let mut got = Vec::new();
                while let Some((chunk, n)) = render.next_block(&s) {
                    got.extend_from_slice(&chunk[0][..n]);
                }
                let got = hits(&got);
                assert_eq!(got.len(), hits_at.len(), "aux {on_aux} other {other_ms} block {block}: {got:?}");
                for (g, w) in got.iter().zip(hits_at) {
                    assert!(g.abs_diff(w) <= 48, "aux {on_aux} other {other_ms} block {block}: heard at {g}, hit at {w}");
                }
            }
        }
    }
}

struct Probe {
    inner: Box<dyn Plugin>,
    now: i64,
    late: usize,
    seen: Arc<Mutex<Vec<i64>>>,
}

impl Plugin for Probe {
    fn info(&self) -> &'static PluginInfo {
        self.inner.info()
    }
    fn prepare(&mut self, _: f32, _: usize, _: usize) {}
    fn reset(&mut self) {}
    fn set_param(&mut self, _: &str, _: f32) -> bool {
        true
    }
    fn param(&self, _: &str) -> Option<f32> {
        None
    }
    fn set_transport(&mut self, t: &Transport) {
        self.now = t.samples;
    }
    fn latency(&self) -> usize {
        self.late
    }
    fn process(&mut self, io: &mut [Vec<f32>], frames: usize) {
        let at = io[0][..frames].iter().position(|x| x.abs() > 1e-3);
        self.seen.lock().unwrap().extend(at.map(|i| self.now + i as i64));
    }
}

#[test]
fn every_plugin_is_told_where_its_audio_sits_on_the_timeline() {
    let mut s = session();
    let other = audio(&mut s);
    s.track_mut(other).unwrap().mixer.inserts[0] = Some(latent(8.0));
    s.track_mut(other).unwrap().mixer.output = Route::None;
    let src = audio(&mut s);
    let b = s.add_bus("B", ChannelFormat::Stereo);
    s.track_mut(src).unwrap().mixer.output = Route::Bus(b);
    s.track_mut(src).unwrap().mixer.inserts[0] = Some(latent(5.0));
    let ret = aux(&mut s, b, Route::Main, 3.0);
    let master = s.add_track(TrackKind::Master, ChannelFormat::Stereo, None);
    s.track_mut(master).unwrap().mixer.inserts[0] = Some(latent(2.0));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut eng = MixEngine::new(48_000.0, 512);
    eng.set_external_instances(true);
    let probes = [src, ret, master].map(|track| {
        s.track_mut(track).unwrap().mixer.inserts[1] = Some(Insert::new("vst3:test.probe"));
        let plugin = Box::new(Probe { inner: openpt_dsp::create("gain").unwrap(), now: 0, late: 0, seen: Arc::clone(&seen) });
        PreparedInstance { track, slot: 1, id: "vst3:test.probe".into(), ch: 2, plugin, state_loaded: false }
    });
    eng.adopt(probes.into());
    heard(&mut eng, &s);
    assert_eq!(*seen.lock().unwrap(), [AT as i64; 3]);
}
