use crate::SoundApp;
use crate::widgets::FitScreen;
use openpt_model::{TrackId, TrackKind};
use serde_json::json;

pub const CONTROLLER_ROWS: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Controller {
    pub kind: String,
    pub input: String,
    pub output: String,
    pub channels: u8,
}

impl Default for Controller {
    fn default() -> Self {
        Controller { kind: "none".into(), input: String::new(), output: String::new(), channels: 8 }
    }
}

impl Controller {
    fn protocol(&self) -> Option<openpt_playback::surface::Protocol> {
        openpt_playback::surface::Protocol::from_kind(&self.kind)
    }

    fn active(&self) -> bool {
        self.protocol().is_some() && !self.input.is_empty() && !self.output.is_empty()
    }

    fn width(&self) -> usize {
        match self.protocol() {
            Some(openpt_playback::surface::Protocol::Hui) => usize::from(self.channels.max(8) / 8 * 8),
            _ if self.input.to_ascii_lowercase().contains("x-touch one") => 1,
            _ => usize::from(self.channels.clamp(1, 8)),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Live {
    cfg: Controller,
    port: openpt_playback::surface::SurfacePort,
    last_ping: f64,
    last_meter: f64,
    touched: [bool; 8],
    moved_at: [f64; 8],
    sent: std::collections::HashMap<(u8, &'static str), String>,
}

#[derive(Default)]
pub struct Surfaces {
    #[cfg(not(target_arch = "wasm32"))]
    live: Vec<Option<Live>>,
    failed: Vec<Option<(Controller, f64, String)>>,
    bank: usize,
    anchor: Option<TrackId>,
    seen_selection: Vec<TrackId>,
}

fn follow(bank: usize, width: usize, tracks: &[TrackId], anchor: Option<TrackId>, seen: &[TrackId], selection: &[TrackId]) -> usize {
    let mut bank = anchor.and_then(|a| tracks.iter().position(|t| *t == a)).unwrap_or(bank);
    if selection != seen
        && let Some(first) = tracks.iter().position(|t| selection.contains(t))
    {
        if first < bank {
            bank = first;
        } else if first >= bank + width {
            bank = first + 1 - width;
        }
    }
    bank.min(tracks.len().saturating_sub(1))
}

#[cfg(not(target_arch = "wasm32"))]
const FADER_GRACE: f64 = 0.15;

#[cfg(not(target_arch = "wasm32"))]
fn held(live: &Live, n: u8, now: f64) -> bool {
    let n = usize::from(n);
    live.touched.get(n).copied().unwrap_or(false) || live.moved_at.get(n).is_some_and(|t| now - t < FADER_GRACE)
}

fn strips(app: &SoundApp) -> Vec<TrackId> {
    app.engine.session().tracks.iter().filter(|t| t.kind != TrackKind::Video && !t.hidden).map(|t| t.id).collect()
}

fn db_text(db: f32) -> String {
    if db <= -144.0 { "-inf".into() } else { format!("{db:.1}") }
}

fn counter_digits(app: &SoundApp) -> String {
    let s = app.engine.session();
    let tc = openpt_time::Timecode::from_samples(app.position().saturating_add(s.timecode_start), s.frame_rate, s.sample_rate);
    format!("{:>3}{:02}{:02}{:>3}", tc.hours, tc.minutes, tc.seconds, tc.frames)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run(app: &mut SoundApp, ctx: &egui::Context) {
    use openpt_playback::surface::{BankButton, StripButton, SurfaceEvent, SurfacePort, TransportButton};
    let now = ctx.input(|i| i.time);
    let cfgs = app.ui.peripherals.clone();
    if app.surfaces.live.len() < CONTROLLER_ROWS {
        app.surfaces.live.resize_with(CONTROLLER_ROWS, || None);
        app.surfaces.failed.resize(CONTROLLER_ROWS, None);
    }
    for row in 0..CONTROLLER_ROWS {
        let cfg = cfgs.get(row).cloned().unwrap_or_default();
        let live = app.surfaces.live.get_mut(row).and_then(Option::as_mut);
        if (live.is_some_and(|l| l.cfg != cfg) || !cfg.active())
            && let Some(slot) = app.surfaces.live.get_mut(row)
        {
            *slot = None;
        }
        let connected = app.surfaces.live.get(row).is_some_and(Option::is_some);
        let retry = app.surfaces.failed.get(row).cloned().flatten().is_none_or(|(c, at, _)| c != cfg || now - at > 5.0);
        if cfg.active()
            && !connected
            && retry
            && let Some(protocol) = cfg.protocol()
        {
            app.sync_midi_devices();
            match SurfacePort::open(protocol, &cfg.input, &cfg.output) {
                Ok(port) => {
                    if let Some(slot) = app.surfaces.live.get_mut(row) {
                        *slot = Some(Live {
                            cfg: cfg.clone(),
                            port,
                            last_ping: f64::MIN,
                            last_meter: f64::MIN,
                            touched: [false; 8],
                            moved_at: [f64::MIN; 8],
                            sent: Default::default(),
                        });
                    }
                    if let Some(f) = app.surfaces.failed.get_mut(row) {
                        *f = None;
                    }
                }
                Err(e) => {
                    if let Some(f) = app.surfaces.failed.get_mut(row) {
                        *f = Some((cfg.clone(), now, e));
                    }
                }
            }
        }
    }
    let tracks = strips(app);
    let total_width: usize = cfgs.iter().take(CONTROLLER_ROWS).filter(|c| c.active()).map(Controller::width).sum::<usize>().max(8);
    let selection = app.engine.session().edit.selected_tracks.clone();
    app.surfaces.bank = follow(app.surfaces.bank, total_width, &tracks, app.surfaces.anchor, &app.surfaces.seen_selection, &selection);
    app.surfaces.seen_selection = selection;
    app.surfaces.anchor = tracks.get(app.surfaces.bank).copied();
    let mut any = false;
    for row in 0..CONTROLLER_ROWS {
        let Some(mut live) = app.surfaces.live.get_mut(row).and_then(Option::take) else { continue };
        any = true;
        let protocol = live.port.protocol;
        let offset: usize = cfgs.iter().take(row).filter(|c| c.active()).map(Controller::width).sum();
        let mut echo: [Option<f32>; 8] = [None; 8];
        for ev in live.port.poll() {
            let bank = app.surfaces.bank;
            let track_at = |n: u8| tracks.get(bank + offset + usize::from(n)).copied();
            match ev {
                SurfaceEvent::Fader(n, pos) => {
                    if let Some(at) = live.moved_at.get_mut(usize::from(n)) {
                        *at = now;
                    }
                    if let Some(e) = echo.get_mut(usize::from(n)) {
                        *e = Some(pos);
                    }
                    if let Some(t) = track_at(n) {
                        let db = openpt_model::fader_pos_to_db(pos).clamp(-144.0, 12.0);
                        let _ = app.engine.execute_merged("mix.volume", &json!({"track": t.0, "db": db}), &format!("surface_fader:{}", t.0));
                        app.touch_lane(t, "volume".into(), db);
                    }
                }
                SurfaceEvent::Touch(n, down) => {
                    if let Some(x) = live.touched.get_mut(usize::from(n)) {
                        *x = down;
                    }
                    if let Some(t) = track_at(n).filter(|_| down) {
                        let db = app.engine.session().track(t).map_or(0.0, |tr| tr.mixer.volume_db);
                        app.touch_lane(t, "volume".into(), db);
                    }
                    if !down {
                        if let Some(at) = live.moved_at.get_mut(usize::from(n)) {
                            *at = f64::MIN;
                        }
                        live.sent.remove(&(n, "fader"));
                        app.engine.end_merge();
                    }
                }
                SurfaceEvent::Strip(n, b) => {
                    let Some(t) = track_at(n) else { continue };
                    let _ = match b {
                        StripButton::Select => app.run("edit.select", json!({"tracks": [t.0]})),
                        StripButton::Mute => {
                            let on = !app.engine.session().track(t).is_some_and(|tr| openpt_mix::muted_at(tr, app.position()));
                            app.touch_lane(t, "mute".into(), f32::from(u8::from(on)));
                            app.run("mix.mute", json!({"tracks": [t.0], "value": on}))
                        }
                        StripButton::Solo => app.run("mix.solo", json!({"tracks": [t.0]})),
                        StripButton::RecReady => app.run("mix.record_arm", json!({"tracks": [t.0]})),
                        StripButton::VSelect if protocol != openpt_playback::surface::Protocol::Hui => {
                            app.touch_lane(t, "pan".into(), 0.0);
                            app.run("mix.pan", json!({"tracks": [t.0], "pan": 0.0, "index": 0}))
                        }
                        _ => Ok(json!({})),
                    };
                }
                SurfaceEvent::Pot(n, steps) => {
                    if let Some(t) = track_at(n)
                        && let Some(p) = app.engine.session().track(t).filter(|tr| !tr.mixer.pan.is_empty()).map(|tr| app.shown_pan(tr, 0))
                    {
                        let pan = (p + f32::from(steps) * 0.02).clamp(-1.0, 1.0);
                        app.touch_lane(t, "pan".into(), pan);
                        let _ =
                            app.engine.execute_merged("mix.pan", &json!({"tracks": [t.0], "pan": pan, "index": 0}), &format!("surface_pan:{}", t.0));
                    }
                }
                SurfaceEvent::Transport(b) => {
                    let cmd = match b {
                        TransportButton::Play => "transport.play",
                        TransportButton::Stop => "transport.stop",
                        TransportButton::Record => "transport.record",
                        TransportButton::Rewind => "transport.rewind",
                        TransportButton::FastForward => "transport.fast_forward",
                        TransportButton::ReturnToZero => "transport.rtz",
                        TransportButton::End => "transport.go_to_end",
                        TransportButton::Loop => "options.loop_playback",
                    };
                    let _ = app.run(cmd, json!({}));
                }
                SurfaceEvent::Bank(b) => {
                    let last = tracks.len().saturating_sub(1);
                    let bank = app.surfaces.bank;
                    app.surfaces.bank = match b {
                        BankButton::ChannelLeft => bank.saturating_sub(1),
                        BankButton::BankLeft => bank.saturating_sub(total_width),
                        BankButton::ChannelRight => (bank + 1).min(last),
                        BankButton::BankRight => (bank + total_width).min(last),
                    };
                    app.surfaces.anchor = tracks.get(app.surfaces.bank).copied();
                }
                SurfaceEvent::Alive => {}
            }
        }
        for n in 0..live.touched.len() {
            if live.touched[n]
                && let Some(t) = tracks.get(app.surfaces.bank + offset + n).copied()
            {
                app.hold_lane(t, "volume");
            }
        }
        for n in 0..8 {
            let t = live.moved_at[n];
            if t > f64::MIN && !live.touched[n] && now - t >= FADER_GRACE {
                live.moved_at[n] = f64::MIN;
                app.engine.end_merge();
            }
        }
        if protocol != openpt_playback::surface::Protocol::Hui {
            for (n, pos) in (0u8..).zip(echo) {
                if let Some(pos) = pos.filter(|_| live.touched[usize::from(n)]) {
                    for m in protocol.fader(n, pos) {
                        live.port.send(&m);
                    }
                }
            }
        }
        if now - live.last_ping >= 1.0 {
            if let Some(p) = protocol.ping() {
                live.port.send(&p);
            }
            live.last_ping = now;
        }
        let bank = app.surfaces.bank;
        let track_at = |n: u8| tracks.get(bank + offset + usize::from(n)).copied();
        let meters = (protocol != openpt_playback::surface::Protocol::Hui && now - live.last_meter >= 0.1)
            .then(|| app.player.as_ref().filter(|_| app.meters_live()).map(|p| p.meters()))
            .flatten();
        let at = app.position();
        let s = app.engine.session();
        let sel = s.edit.selected_tracks.clone();
        let mut out: Vec<Vec<u8>> = Vec::new();
        let strip_count = live.cfg.width().min(8) as u8;
        for n in 0..strip_count {
            let tr = track_at(n).and_then(|t| s.track(t));
            let hold = held(&live, n, now);
            let mut set = |key: &'static str, value: String, msgs: Vec<Vec<u8>>| {
                if live.sent.get(&(n, key)) != Some(&value) {
                    live.sent.insert((n, key), value);
                    out.extend(msgs);
                }
            };
            let name = tr.map_or(String::new(), |t| t.name.clone());
            set("name", name.clone(), protocol.strip_name(n, &name));
            let volume = tr.map_or(String::new(), |t| db_text(openpt_mix::volume_db_at(t, at)));
            set("value", volume.clone(), protocol.strip_value(n, &volume));
            let pan = tr.filter(|t| !t.mixer.pan.is_empty()).map(|t| openpt_mix::pan_at(t, 0, at));
            set("pan", pan.map_or(String::new(), |p| format!("{p:.2}")), pan.map(|p| protocol.pan(n, p)).unwrap_or_default());
            if !hold {
                let pos = tr.map_or(0.0, |t| openpt_model::fader_db_to_pos(openpt_mix::volume_db_at(t, at)));
                set("fader", format!("{pos:.4}"), protocol.fader(n, pos));
            }
            for (key, b, on) in [
                ("mute", StripButton::Mute, tr.is_some_and(|t| openpt_mix::muted_at(t, at))),
                ("solo", StripButton::Solo, tr.is_some_and(|t| t.mixer.solo)),
                ("rec", StripButton::RecReady, tr.is_some_and(|t| t.mixer.record_arm)),
                ("select", StripButton::Select, tr.is_some_and(|t| sel.contains(&t.id))),
            ] {
                set(key, on.to_string(), protocol.strip_led(n, b, on));
            }
            if let Some(m) = &meters {
                let peak = tr.and_then(|t| m.tracks.get(&t.id)).map_or(0.0, |v| v.peak[0].max(v.peak[1]));
                out.extend(protocol.meter(n, peak));
            }
        }
        if meters.is_some() {
            live.last_meter = now;
        }
        if protocol.has_transport() {
            let (playing, recording) = (app.engine.transport.playing, app.engine.transport.recording);
            let looping = s.edit.loop_playback;
            for (key, b, on) in [
                ("play", TransportButton::Play, playing),
                ("stop", TransportButton::Stop, !playing),
                ("record", TransportButton::Record, recording),
                ("loop", TransportButton::Loop, looping),
            ] {
                if live.sent.get(&(0xFF, key)) != Some(&on.to_string()) {
                    live.sent.insert((0xFF, key), on.to_string());
                    out.extend(protocol.transport_led(b, on));
                }
            }
            if protocol == openpt_playback::surface::Protocol::Mcu {
                let digits = counter_digits(app);
                if live.sent.get(&(0xFF, "counter")) != Some(&digits) {
                    out.extend(protocol.timecode(&digits));
                    if !live.sent.contains_key(&(0xFF, "counter")) {
                        out.push(vec![0x90, 0x71, 0x7F]);
                        out.push(vec![0x90, 0x72, 0x00]);
                    }
                    live.sent.insert((0xFF, "counter"), digits);
                }
            }
        }
        for m in out {
            live.port.send(&m);
        }
        if let Some(slot) = app.surfaces.live.get_mut(row) {
            *slot = Some(live);
        }
    }
    if any {
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
}

#[cfg(target_arch = "wasm32")]
pub fn run(_: &mut SoundApp, _: &egui::Context) {}

pub fn window(app: &mut SoundApp, ctx: &egui::Context) {
    if !app.ui.show_peripherals {
        return;
    }
    if app.ui.peripherals.len() < CONTROLLER_ROWS {
        app.ui.peripherals.resize(CONTROLLER_ROWS, Controller::default());
    }
    let tab_key = egui::Id::new("peripherals_tab");
    let mut tab: usize = ctx.data(|d| d.get_temp(tab_key)).unwrap_or(2);
    let inputs: Vec<String> = openpt_playback::midi::list_input_devices().into_iter().map(|d| d.name).collect();
    let outputs = openpt_playback::surface::list_output_devices();
    let mut open = true;
    let mut close = false;
    egui::Window::new(t!("Peripherals")).id(egui::Id::new("Peripherals")).open(&mut open).collapsible(false).resizable(false).fit_screen(ctx).show(
        ctx,
        |ui| {
            ui.horizontal(|ui| {
                for (i, name) in ["Synchronization", "Machine Control", "MIDI Controllers", "Ethernet Controllers", "Mic Preamps"].iter().enumerate()
                {
                    if ui.selectable_label(tab == i, t!(*name)).clicked() {
                        tab = i;
                    }
                }
            });
            ui.separator();
            if tab == 0 {
                crate::sync::tab(app, ui);
            } else if tab != 2 {
                ui.label(t!("Nothing to set up here yet."));
            } else {
                egui::Grid::new("midi_controllers").num_columns(5).spacing(egui::vec2(12.0, 8.0)).show(ui, |ui| {
                    for h in ["#", "Type", "Receive From", "Send To", "# Ch's"] {
                        ui.strong(t!(h));
                    }
                    ui.end_row();
                    for (row, c) in app.ui.peripherals.iter_mut().enumerate().take(CONTROLLER_ROWS) {
                        ui.label(format!("#{}", row + 1));
                        egui::ComboBox::from_id_salt(("pc_type", row)).width(90.0).selected_text(c.kind.as_str()).show_ui(ui, |ui| {
                            for k in std::iter::once("none").chain(openpt_playback::surface::Protocol::KINDS).chain([crate::midi_learn::KIND]) {
                                ui.selectable_value(&mut c.kind, k.to_string(), k);
                            }
                        });
                        let port = |ui: &mut egui::Ui, salt: &str, value: &mut String, list: &[String]| {
                            let shown = if value.is_empty() { "none".to_string() } else { value.clone() };
                            egui::ComboBox::from_id_salt((salt, row)).width(200.0).selected_text(shown).show_ui(ui, |ui| {
                                ui.selectable_value(value, String::new(), "none");
                                for n in list {
                                    ui.selectable_value(value, n.clone(), n);
                                }
                            });
                        };
                        port(ui, "pc_in", &mut c.input, &inputs);
                        port(ui, "pc_out", &mut c.output, &outputs);
                        egui::ComboBox::from_id_salt(("pc_ch", row)).width(50.0).selected_text(c.channels.to_string()).show_ui(ui, |ui| {
                            let choices: &[u8] = if c.kind == "HUI" { &[8, 16, 24, 32] } else { &[1, 8] };
                            for &n in choices {
                                ui.selectable_value(&mut c.channels, n, n.to_string());
                            }
                        });
                        ui.end_row();
                    }
                });
                for (row, f) in app.surfaces.failed.iter().enumerate() {
                    if let Some((_, _, e)) = f {
                        ui.colored_label(egui::Color32::from_rgb(230, 120, 100), format!("#{}: {e}", row + 1));
                    }
                }
                ui.label(egui::RichText::new(t!("A port used by a controller is not also a MIDI input for recording.")).small());
                ui.separator();
                crate::midi_learn::window_rows(app, ui);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t!("OK")).clicked() {
                    close = true;
                }
            });
        },
    );
    ctx.data_mut(|d| d.insert_temp(tab_key, tab));
    if !open || close {
        app.ui.show_peripherals = false;
    }
}

#[cfg(test)]
mod tests {
    use super::follow;
    use openpt_model::TrackId;

    fn ids(n: u64) -> Vec<TrackId> {
        (1..=n).map(TrackId).collect()
    }

    #[test]
    fn the_bank_follows_the_selection_and_its_tracks() {
        let t = ids(20);
        assert_eq!(follow(0, 8, &t, Some(t[0]), &[], &[t[11]]), 4);
        assert_eq!(follow(8, 8, &t, Some(t[8]), &[], &[t[2]]), 2);
        assert_eq!(follow(0, 8, &t, Some(t[0]), &[], &[t[5]]), 0);
        assert_eq!(follow(8, 8, &t, Some(t[8]), &[t[15]], &[t[15]]), 8);
        let mut moved = t.clone();
        moved.insert(0, TrackId(99));
        assert_eq!(follow(8, 8, &moved, Some(t[8]), &[], &[]), 9);
    }

    #[test]
    fn a_one_fader_surface_lands_on_the_clicked_track() {
        let t = ids(20);
        assert_eq!(follow(0, 1, &t, Some(t[0]), &[], &[t[11]]), 11);
        assert_eq!(follow(11, 1, &t, Some(t[11]), &[t[11]], &[t[3]]), 3);
    }

    #[test]
    fn an_x_touch_one_drives_a_single_strip() {
        let c = super::Controller { kind: "Mackie Control".into(), input: "X-Touch One".into(), output: "X-Touch One".into(), channels: 8 };
        assert_eq!(c.width(), 1);
        let c = super::Controller { input: "MCU Pro".into(), ..c };
        assert_eq!(c.width(), 8);
    }
}
