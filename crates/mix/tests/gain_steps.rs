#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use openpt_audio_io::AudioBuffer;
use openpt_mix::{MixEngine, PreparedInstance, create_instance, instance_specs};
use openpt_model::{ChannelFormat, Clip, Insert, Route, SendSlot, Session, SourceAudio, SourceId, TrackId, TrackKind};
use std::sync::Arc;

fn constant() -> (Session, TrackId) {
    let mut s = Session::default();
    s.edit.click = false;
    let x = vec![0.5f32; 96_000];
    s.pool.insert(SourceId(9), Arc::new(SourceAudio::new(AudioBuffer { sample_rate: 48_000, channels: vec![x.clone(), x] })));
    let t = s.add_track(TrackKind::Audio, ChannelFormat::Stereo, None);
    let id = s.new_clip_id();
    s.track_mut(t).unwrap().playlist_mut().unwrap().clips.push(Clip::audio(id, "x", SourceId(9), 0, 0, 96_000));
    (s, t)
}

fn largest_step(mut s: Session, change: impl Fn(&mut Session)) -> (f32, f32, f32) {
    let mut eng = MixEngine::new(48_000.0, 512);
    let mut out = vec![vec![0.0f32; 512]; 2];
    let mut all = Vec::new();
    for b in 0..8 {
        if b == 4 {
            change(&mut s);
        }
        eng.render(&s, b * 512, 512, &mut out);
        all.extend_from_slice(&out[0]);
    }
    let step = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    (step, all[100], all[all.len() - 1])
}

#[test]
fn mute_solo_and_fader_moves_do_not_click() {
    let (s, t) = constant();
    let mute = largest_step(s.clone(), |s| s.track_mut(t).unwrap().mixer.mute = true);
    let fader = largest_step(s.clone(), |s| s.track_mut(t).unwrap().mixer.volume_db = -20.0);
    let mut muted = s.clone();
    muted.track_mut(t).unwrap().mixer.mute = true;
    let unmute = largest_step(muted, |s| s.track_mut(t).unwrap().mixer.mute = false);
    let mut other = s.clone();
    let o = other.add_track(TrackKind::Audio, ChannelFormat::Stereo, None);
    let solo = largest_step(other, |s| s.track_mut(o).unwrap().mixer.solo = true);
    let mut mastered = s;
    let m = mastered.add_track(TrackKind::Master, ChannelFormat::Stereo, None);
    let master = largest_step(mastered, |s| s.track_mut(m).unwrap().mixer.volume_db = -20.0);
    for (name, (step, before, after)) in [("mute", mute), ("fader", fader), ("unmute", unmute), ("solo", solo), ("master", master)] {
        assert!((before - after).abs() > 0.1, "{name}: {before} -> {after}");
        assert!(step < 0.01, "{name}: jump of {step}");
    }
}

#[test]
fn a_send_fades_with_its_level_and_with_the_track_mute() {
    for pre in [false, true] {
        let (mut s, t) = constant();
        let bus = s.add_bus("Verb", ChannelFormat::Stereo);
        let aux = s.add_track(TrackKind::Aux, ChannelFormat::Stereo, None);
        s.track_mut(aux).unwrap().mixer.input = Route::Bus(bus);
        let m = &mut s.track_mut(t).unwrap().mixer;
        m.output = Route::None;
        m.sends[0] = Some(SendSlot { level_db: 0.0, pre_fader: pre, ..SendSlot::new(Route::Bus(bus)) });
        let mute = largest_step(s.clone(), |s| s.track_mut(t).unwrap().mixer.mute = true);
        let level = largest_step(s, |s| s.track_mut(t).unwrap().mixer.sends[0].as_mut().unwrap().level_db = -20.0);
        for (name, (step, before, after)) in [("mute", mute), ("level", level)] {
            assert!((before - after).abs() > 0.1, "pre {pre} {name}: {before} -> {after}");
            assert!(step < 0.01, "pre {pre} {name}: jump of {step}");
        }
    }
}

#[test]
fn built_in_plugins_are_taken_from_the_prepared_ones() {
    let (mut s, t) = constant();
    s.track_mut(t).unwrap().mixer.inserts[0] = Some(Insert::new("compressor"));
    let mut eng = MixEngine::new(48_000.0, 512);
    eng.set_external_instances(true);
    let specs = instance_specs(&s);
    assert_eq!(specs.len(), 1);
    let prepared = specs
        .into_iter()
        .map(|x| {
            let plugin = create_instance(&x.id, None, 48_000.0, 512, x.ch).unwrap().plugin;
            PreparedInstance { track: x.track, slot: x.slot, id: x.id, ch: x.ch, plugin, state_loaded: false }
        })
        .collect();
    eng.adopt(prepared);
    let mut out = vec![vec![0.0f32; 512]; 2];
    eng.render(&s, 0, 512, &mut out);
    assert!(eng.take_retired().is_empty(), "the prepared instance is the one in use");
    assert_eq!(eng.drain_plugins().len(), 1);
}

#[test]
fn a_step_drawn_in_the_automation_stays_where_it_is_drawn() {
    let (mut s, t) = constant();
    let lane = s.track_mut(t).unwrap().lane_mut(&openpt_model::AutoParam::Volume);
    for (at, db) in [(0, 0.0), (1023, 0.0), (1024, -20.0)] {
        lane.set_point(at, db);
    }
    let mut eng = MixEngine::new(48_000.0, 512);
    let mut out = vec![vec![0.0f32; 512]; 2];
    let mut all = Vec::new();
    for b in 0..4 {
        eng.render(&s, b * 512, 512, &mut out);
        all.extend_from_slice(&out[0]);
    }
    assert!((all[1023] / all[0] - 1.0).abs() < 1e-3 && (all[1024] / all[0] - 0.1).abs() < 1e-3, "{:?}", &all[1020..1028]);
}
