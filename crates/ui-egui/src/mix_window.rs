use crate::SoundApp;
use crate::theme::{Tokens, bold, mono, regular, rgb};
use crate::widgets::FitScreen;
use crate::widgets::{
    PannerEdit, PannerSpeaker, db_text, fader, fader_slot, groove, inset, meter, meter_scale, multi_meter, pan_knob, pan_text, raised_key,
    rec_toggle, selector_box, selector_box_with_tooltip, shade, strip_toggle, surround_panner, text_toggle, vgradient,
};
use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use openpt_model::{ChannelFormat, Route, SurroundPan, Track, TrackId, TrackKind};
use openpt_playback::MeterSnapshot;
use serde_json::json;

pub fn strip_width(narrow: bool) -> f32 {
    if narrow { 56.0 } else { 88.0 }
}

pub const DEFAULT_FADER_FRAC: f32 = 0.5;

pub fn show(app: &mut SoundApp, ui: &mut Ui) {
    let _prof = crate::prof::scope("mix");
    crate::docking::show(app, ui, crate::MainWindow::Mix);
}

pub fn show_separate(app: &mut SoundApp, ctx: &egui::Context) {
    let title = format!("{}  —  Mix", app.engine.session().name);
    let size = ctx.input(|i| i.viewport().monitor_size).filter(|m| m.x > 0.0 && m.y > 0.0).map_or(egui::vec2(1100.0, 720.0), |m| m * 0.9);
    let builder = egui::ViewportBuilder::default().with_title(title).with_inner_size(size).with_min_inner_size([480.0, 320.0]);
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("openpt.mix"), builder, |ui, _class| {
        ui.set_style(ui.ctx().global_style());
        if std::mem::take(&mut app.focus_mix) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        show(app, ui);
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            separate_closed(app);
        }
    });
}

pub fn separate_closed(app: &mut SoundApp) {
    app.ui.mix_separate = false;
    app.ui.window = crate::MainWindow::Mix;
}

pub(crate) fn content(app: &mut SoundApp, ui: &mut Ui) {
    let heat = app.engine.session().heat.active;
    let fmt = app.engine.session().main_format();
    let immersive = fmt.channels() > 2 && !fmt.is_ambisonic();
    if heat || immersive {
        let full = ui.available_rect_before_wrap();
        let mut col = Rect::from_min_max(pos2(full.max.x - 66.0, full.min.y), full.max);
        ui.painter().rect_filled(col, 0.0, Tokens::current().strip_bg);
        if heat {
            heat_panel(app, ui, col);
            col.min.y += 140.0;
        }
        if immersive {
            monitor_panel(app, ui, col);
        }
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(full.with_max_x(full.max.x - 68.0)));
        strips(app, &mut left);
        return;
    }
    strips(app, ui);
}

fn monitor_panel(app: &mut SoundApp, ui: &mut Ui, col: Rect) {
    let t = Tokens::current();
    let modes = openpt_model::AtmosMonitor::ALL;
    let sec = Rect::from_min_size(col.min + vec2(4.0, 4.0), vec2(col.width() - 8.0, 20.0 + modes.len() as f32 * 19.0));
    inset(ui.painter(), sec, t.strip_section);
    section_label(ui, sec, "MONITOR");
    let current = app.engine.session().atmos.monitor;
    let mut c = ui.new_child(
        egui::UiBuilder::new().max_rect(sec.shrink2(vec2(4.0, 16.0)).translate(vec2(0.0, 4.0))).layout(egui::Layout::top_down(egui::Align::Center)),
    );
    c.spacing_mut().item_spacing.y = 3.0;
    for m in modes {
        let short = match m {
            openpt_model::AtmosMonitor::Speakers => "SPEAKERS",
            openpt_model::AtmosMonitor::Binaural => "BINAURAL",
            openpt_model::AtmosMonitor::Surround51 => "5.1",
            openpt_model::AtmosMonitor::Stereo => "STEREO",
        };
        if text_toggle(&mut c, vec2(sec.width() - 8.0, 16.0), short, current == m, t.mode_on, m.label()).clicked()
            && current != m
            && let Err(e) = app.run("setup.atmos", json!({"monitor": m.id()}))
        {
            app.ui.status = e;
        }
    }
}

fn heat_glow(p: &egui::Painter, r: Rect, level: f32) {
    let amber = |a: f32| egui::Color32::from_rgba_unmultiplied(255, 160, 20, (a.clamp(0.0, 1.0) * 255.0) as u8);
    p.rect_filled(r, r.height() * 0.5, egui::Color32::BLACK);
    let inner = r.shrink2(vec2(2.0, 1.5));
    p.rect_filled(inner, inner.height() * 0.5, amber(0.08));
    let frac = ((20.0 * level.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0);
    if frac <= 0.0 {
        return;
    }
    let half = inner.width() * 0.5 * frac;
    let mut x = 0.0;
    while x < half {
        let fall = (1.0 - x / half).powf(1.5);
        for (height, alpha) in [(inner.height(), 0.45), (inner.height() * 0.45, 1.0)] {
            let y = inner.center().y;
            let column = |cx: f32| Rect::from_min_max(pos2(cx, y - height * 0.5), pos2(cx + 1.0, y + height * 0.5));
            p.rect_filled(column(inner.center().x + x), 0.0, amber(fall * alpha));
            p.rect_filled(column(inner.center().x - x - 1.0), 0.0, amber(fall * alpha));
        }
        x += 1.0;
    }
}

fn heat_panel(app: &mut SoundApp, ui: &mut Ui, col: Rect) {
    let t = Tokens::current();
    ui.painter().rect_filled(col, 0.0, t.strip_bg);
    let sec = Rect::from_min_size(col.min + vec2(4.0, 4.0), vec2(col.width() - 8.0, 132.0));
    inset(ui.painter(), sec, t.strip_section);
    section_label(ui, sec, "HEAT");
    let heat = app.engine.session().heat;
    let mut c = ui.new_child(
        egui::UiBuilder::new().max_rect(sec.shrink2(vec2(4.0, 16.0)).translate(vec2(0.0, 4.0))).layout(egui::Layout::top_down(egui::Align::Center)),
    );
    c.spacing_mut().item_spacing.y = 2.0;
    if strip_toggle(&mut c, vec2(sec.width() - 8.0, 16.0), t!("BYPASS"), heat.bypass, t.mode_on, "Bypass HEAT on every track").clicked() {
        let _ = app.run("mix.heat", json!({"bypass": !heat.bypass}));
    }
    let (bar, _) = c.allocate_exact_size(vec2(sec.width() - 6.0, 8.0), egui::Sense::hover());
    let level = app.meters.values().fold(0.0f32, |m, d| m.max(d.heat));
    heat_glow(ui.painter(), bar, level);
    for (label, v0, range, default, key) in [("Drive", heat.drive, 0.0..=1.0, 0.5, "drive"), ("Tone", heat.tone, -1.0..=1.0, 0.0, "tone")] {
        let raw_id = c.id().with(("heat_raw", key));
        let mut v = c.ctx().data(|d| d.get_temp::<f32>(raw_id)).unwrap_or(v0);
        let tip =
            if key == "tone" { "HEAT Tone: darker (left) to brighter (right)" } else { "HEAT Drive: tape (left), off (centre), triode (right)" };
        let resp = crate::widgets::knob(&mut c, 26.0, &mut v, range, default, tip);
        if resp.changed() {
            c.ctx().data_mut(|d| d.insert_temp(raw_id, v));
            let _ = app.engine.execute_merged("mix.heat", &json!({key: v}), &format!("heat_{key}"));
        }
        if !resp.dragged() {
            c.ctx().data_mut(|d| d.remove::<f32>(raw_id));
        }
        c.label(egui::RichText::new(label).font(regular(9.0)).color(t.strip_dim));
    }
}

fn strips(app: &mut SoundApp, ui: &mut Ui) {
    let s0 = app.engine.session();
    let ids: Vec<TrackId> = s0
        .tracks
        .iter()
        .filter(|x| openpt_engine::edit::shown(s0, x) && x.kind != TrackKind::Video && !(x.is_folder() && x.mixer.input == Route::None))
        .map(|x| x.id)
        .collect();
    let snap = app.player.as_ref().filter(|_| app.meters_live()).map(|p| p.meters());
    let old_bar = ui.spacing().scroll.floating_allocated_width;
    ui.spacing_mut().scroll.floating_allocated_width = ui.spacing().scroll.bar_width;
    egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            drag_edge_scroll(ui);
            for id in ids {
                strip(app, ui, id, snap.as_ref());
            }
            let rest = Rect::from_min_max(pos2(ui.cursor().min.x, ui.clip_rect().min.y), ui.clip_rect().max);
            if rest.width() > 4.0 && ui.interact(rest, ui.id().with("past_strips"), Sense::click()).double_clicked() {
                let _ = app.dialogs.open_for_command(&app.engine, "track.new");
            }
        });
    });
    ui.spacing_mut().scroll.floating_allocated_width = old_bar;
}

fn output_format(app: &SoundApp, track: &Track) -> ChannelFormat {
    let s = app.engine.session();
    match &track.mixer.output {
        Route::Main => s.main_format(),
        Route::Bus(b) => s.bus(*b).map_or(ChannelFormat::Stereo, |b| b.format),
        Route::Hardware(h) => s.outputs.iter().find(|o| &o.name == h).map_or(ChannelFormat::Stereo, |o| o.format),
        _ => ChannelFormat::Stereo,
    }
}

pub(crate) fn has_panner(app: &SoundApp, track: &Track) -> bool {
    !track.mixer.pan.is_empty() && output_format(app, track).channels() >= 2
}

fn panner_speakers(fmt: ChannelFormat) -> Vec<PannerSpeaker> {
    let sp = fmt.speakers();
    let layout: Vec<openpt_dsp::pan::SpeakerPos> =
        sp.iter().map(|s| openpt_dsp::pan::SpeakerPos { az: s.azimuth(), el: s.elevation(), lfe: s.is_lfe() }).collect();
    sp.iter()
        .filter(|s| !s.is_lfe())
        .map(|s| {
            let (x, y) = openpt_dsp::pan::azimuth_to_puck(&layout, s.azimuth());
            PannerSpeaker { label: s.label(), x, y, height: s.is_height() }
        })
        .collect()
}

fn channel_levels(ui: &Ui, key: (&str, u64), peaks: &[f32], n: usize) -> Vec<f32> {
    let id = egui::Id::new(key);
    let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.25);
    let fall = 10f32.powf(-26.0 * dt / 20.0);
    let mut lv: Vec<f32> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    lv.resize(n, 0.0);
    for (i, l) in lv.iter_mut().enumerate() {
        let p = peaks.get(i).copied().filter(|x| x.is_finite()).unwrap_or(0.0);
        *l = if p >= *l { p } else { (*l * fall).max(p) };
        if *l < 1e-5 {
            *l = 0.0;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, lv.clone()));
    lv
}

fn short_label(text: &str) -> &str {
    match text {
        "INSERTS A-E" => "I A-E",
        "INSERTS F-J" => "I F-J",
        "SENDS A-E" => "S A-E",
        "SENDS F-J" => "S F-J",
        "INSTRUMENT" => "INST",
        _ => text,
    }
}

fn section_label(ui: &Ui, r: Rect, text: &str) {
    let text = t!(text);
    let p = ui.painter();
    let color = Tokens::current().section_label;
    let mut galley = p.layout_no_wrap(text.to_owned(), bold(10.0), color);
    if galley.size().x > r.width() - 8.0 {
        galley = p.layout_no_wrap(short_label(text).to_owned(), bold(10.0), color);
    }
    p.galley(Align2::CENTER_CENTER.anchor_size(pos2(r.center().x, r.min.y + 7.0), galley.size()).min, galley, color);
}

pub(crate) fn route_name(app: &SoundApp, r: &Route) -> String {
    match r {
        Route::None => "no output".into(),
        Route::Main => app.engine.session().outputs.first().map_or_else(|| "Out 1-2".into(), |o| o.name.clone()),
        Route::Bus(b) => app.engine.session().bus(*b).map_or_else(|| "bus?".into(), |b| b.name.clone()),
        Route::Hardware(h) => h.clone(),
    }
}

pub(crate) fn input_name(app: &SoundApp, track: &Track) -> String {
    if track.kind.is_midi() {
        return midi_input_name(app, track);
    }
    if track.kind == TrackKind::Vca {
        return track.mixer.vca_group.and_then(|g| app.engine.session().group(g)).map_or_else(|| "no group".into(), |g| g.name.clone());
    }
    if track.mixer.input == Route::None && !track.kind.has_playlist() {
        return "no input".into();
    }
    if track.kind.has_playlist() && track.mixer.input == Route::None { "In 1".to_string() } else { route_name(app, &track.mixer.input) }
}

pub(crate) fn midi_input_name(app: &SoundApp, track: &Track) -> String {
    let name = |t: TrackId| app.engine.session().track(t).map_or_else(|| "?".into(), |t| t.name.clone());
    match track.midi_from {
        None => "All MIDI".into(),
        Some(openpt_model::MidiFrom::Track(t)) => name(t),
        Some(openpt_model::MidiFrom::Plugins(t)) => format!("{} (plug-ins)", name(t)),
    }
}

fn midi_input_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId) {
    let current = app.engine.session().track(id).and_then(|t| t.midi_from);
    if ui.selectable_label(current.is_none(), t!("All MIDI devices")).clicked() {
        let _ = run_scoped(app, ui, "track.midi_input", json!({"track": id.0, "from": null}));
        ui.close();
    }
    let session = app.engine.session_arc();
    let midi: Vec<&Track> = session.tracks.iter().filter(|t| t.id != id && t.kind.is_midi()).collect();
    let with_plugins: Vec<&Track> =
        session.tracks.iter().filter(|t| t.id != id && (t.instrument.is_some() || t.mixer.inserts.iter().any(Option::is_some))).collect();
    if !midi.is_empty() {
        ui.separator();
        ui.strong(t!("Track"));
        for t in midi {
            if ui.selectable_label(current == Some(openpt_model::MidiFrom::Track(t.id)), &t.name).clicked() {
                let _ = run_scoped(app, ui, "track.midi_input", json!({"track": id.0, "from": t.id.0}));
                ui.close();
            }
        }
    }
    if !with_plugins.is_empty() {
        ui.separator();
        ui.strong(t!("Plug-in MIDI out"));
        for t in with_plugins {
            if ui.selectable_label(current == Some(openpt_model::MidiFrom::Plugins(t.id)), &t.name).clicked() {
                let _ = run_scoped(app, ui, "track.midi_input", json!({"track": id.0, "from": t.id.0, "plugins": true}));
                ui.close();
            }
        }
    }
}

pub(crate) fn route_popup(app: &mut SoundApp, resp: &egui::Response, id: TrackId, input: bool) {
    if input && app.engine.session().track(id).is_some_and(|t| t.kind == TrackKind::Vca) {
        egui::Popup::menu(resp).show(|ui| vca_group_menu(app, ui, id));
        return;
    }
    egui::Popup::menu(resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| route_menu(app, ui, id, input));
}

fn vca_group_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId) {
    let s = app.engine.session();
    let current = s.track(id).and_then(|t| t.mixer.vca_group).map(|g| g.0);
    let groups: Vec<(u64, String)> = s.groups.iter().filter(|g| g.mix).map(|g| (g.id.0, g.name.clone())).collect();
    if ui.selectable_label(current.is_none(), "none").clicked() {
        let _ = app.run("track.vca_group", json!({"vca": id.0, "group": null}));
        ui.close();
    }
    for (gid, name) in &groups {
        if ui.selectable_label(current == Some(*gid), name).clicked() {
            let _ = app.run("track.vca_group", json!({"vca": id.0, "group": gid}));
            ui.close();
        }
    }
}

fn strip(app: &mut SoundApp, ui: &mut Ui, id: TrackId, snap: Option<&MeterSnapshot>) {
    let t = Tokens::current();
    let session = app.engine.session_arc();
    let Some(track) = session.track(id) else { return };
    let narrow = app.ui.narrow_mix;
    let w = strip_width(narrow);
    let h = ui.available_height().max(1.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let selected = app.engine.session().edit.selected_tracks.contains(&id);
    let bg = if selected { t.strip_selected } else { t.strip_bg };
    vgradient(ui.painter(), r, shade(bg, 0.06), bg);
    ui.painter().vline(r.min.x + 0.5, r.y_range(), Stroke::new(1.0, t.edge_light));
    let mut y = r.min.y + 4.0;
    let inner_w = w - 8.0;
    let x0 = r.min.x + 4.0;
    let views = app.ui.mix_views.clone();
    let has = |v: &str| views.iter().any(|x| x == v);
    let all = has("all");
    if app.engine.session().heat.active && (all || has("heat")) {
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 42.0));
        if track.kind == TrackKind::Audio {
            inset(ui.painter(), sec, t.strip_section);
            section_label(ui, sec, "HEAT");
            let mut row = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(pos2(x0 + 4.0, sec.min.y + 15.0), vec2(inner_w - 8.0, 18.0)))
                    .layout(egui::Layout::left_to_right(egui::Align::Min)),
            );
            row.spacing_mut().item_spacing.x = 4.0;
            let bw = (inner_w - 12.0) / 2.0;
            if strip_toggle(&mut row, vec2(bw, 16.0), t!("PRE"), track.mixer.heat_pre, t.accent, "HEAT before the inserts (else after them)")
                .clicked()
            {
                let _ = run_scoped(app, &row, "mix.heat_track", json!({"track": id.0, "pre": !track.mixer.heat_pre}));
            }
            if strip_toggle(&mut row, vec2(bw, 16.0), t!("BYP"), track.mixer.heat_bypass, t.mode_on, "Bypass HEAT on this track").clicked() {
                let _ = run_scoped(app, &row, "mix.heat_track", json!({"track": id.0, "bypass": !track.mixer.heat_bypass}));
            }
            let level = app.meters.get(&id).map_or(0.0, |d| d.heat);
            heat_glow(ui.painter(), Rect::from_min_size(pos2(x0 + 3.0, sec.max.y - 9.0), vec2(inner_w - 6.0, 7.0)), level);
        }
        y = sec.max.y + 4.0;
    }
    let has_input = matches!(track.kind, TrackKind::Audio | TrackKind::Instrument | TrackKind::Midi);
    if all || has("mic_preamps") {
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 34.0));
        inset(ui.painter(), sec, t.strip_section);
        section_label(ui, sec, "PREAMP");
        if has_input {
            let kr = Rect::from_min_size(pos2(x0 + 6.0, sec.min.y + 15.0), vec2(inner_w - 12.0, 16.0));
            let mut db = track.mixer.trim_db;
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(kr));
            let resp = c.add_sized(kr.size(), egui::DragValue::new(&mut db).range(-24.0..=24.0).speed(0.1).suffix(" dB").max_decimals(1));
            if resp.changed() {
                let _ = app.engine.execute_merged("mix.trim", &json!({"tracks": [id.0], "db": db}), &format!("trim:{}", id.0));
            }
            if resp.drag_stopped() || resp.lost_focus() {
                app.engine.end_merge();
            }
        }
        y = sec.max.y + 4.0;
    }
    if all || has("instruments") {
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 34.0));
        inset(ui.painter(), sec, t.strip_section);
        section_label(ui, sec, "INSTRUMENT");
        let sr = Rect::from_min_size(pos2(x0 + 2.0, sec.min.y + 16.0), vec2(inner_w - 4.0, 15.0));
        let slot = track.mixer.inserts.iter().position(|i| i.as_ref().is_some_and(|i| plugin_info(&i.plugin).is_some_and(|p| p.is_instrument)));
        match slot {
            _ if track.kind == TrackKind::Instrument => instrument_slot(app, ui, track, sr),
            Some(k) => insert_slot(app, ui, track, k, sr),
            None if track.kind == TrackKind::Midi => {
                ui.painter().text(sr.center(), Align2::CENTER_CENTER, format!("MIDI in: {}", midi_input_name(app, track)), regular(9.0), t.strip_dim);
            }
            None => {}
        }
        y = sec.max.y + 4.0;
    }
    if all || has("object") {
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 20.0));
        if has_input {
            let on = app.engine.session().edit.flag(&format!("object.{}", id.0));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(sec));
            let label = egui::RichText::new(if on { "OBJECT" } else { "BED" }).font(bold(9.0));
            if c.add_sized(sec.size(), egui::Button::new(label).selected(on))
                .on_hover_text(t!("Route as an immersive object or to the bed"))
                .clicked()
            {
                let _ = app.run("track.object", json!({"tracks": [id.0], "object": !on}));
            }
        }
        y = sec.max.y + 4.0;
    }
    for (key, title, off, is_send) in [
        ("inserts_ae", "INSERTS A-E", 0usize, false),
        ("inserts_fj", "INSERTS F-J", 5, false),
        ("sends_ae", "SENDS A-E", 0, true),
        ("sends_fj", "SENDS F-J", 5, true),
    ] {
        if !(all || has(key)) {
            continue;
        }
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 16.0 + 5.0 * 17.0));
        inset(ui.painter(), sec, t.strip_section);
        section_label(ui, sec, title);
        for k in 0..5 {
            let sr = Rect::from_min_size(pos2(x0 + 2.0, sec.min.y + 15.0 + k as f32 * 17.0), vec2(inner_w - 4.0, 15.0));
            if is_send {
                send_slot(app, ui, track, off + k, sr);
            } else {
                insert_slot(app, ui, track, off + k, sr);
            }
        }
        y = sec.max.y + 4.0;
    }
    if all || has("eq_curve") {
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 40.0));
        ui.painter().rect_filled(sec, 2.0, Color32::from_rgb(14, 18, 22));
        let eq = track.mixer.inserts.iter().flatten().find(|i| i.plugin == "eq_7band" || i.plugin == "eq_1band");
        if let Some(ins) = eq {
            let n = 40;
            let freqs: Vec<f32> = (0..n).map(|i| 20.0 * 1000f32.powf(i as f32 / (n - 1) as f32)).collect();
            let params: Vec<(&str, f32)> = ins.params.iter().map(|(k, v)| (k.as_str(), *v)).collect();
            let resp = if ins.plugin == "eq_7band" {
                openpt_dsp::eq7_response(&params, &freqs, 48_000.0)
            } else {
                openpt_dsp::eq1_response(&params, &freqs, 48_000.0)
            };
            let pts: Vec<egui::Pos2> = resp
                .iter()
                .enumerate()
                .map(|(i, db)| {
                    pos2(sec.min.x + sec.width() * i as f32 / (n - 1) as f32, sec.center().y - db.clamp(-18.0, 18.0) / 18.0 * sec.height() * 0.45)
                })
                .collect();
            ui.painter().add(egui::Shape::line(pts, Stroke::new(1.5, t.counter_text)));
        } else {
            ui.painter().line_segment(
                [pos2(sec.min.x + 2.0, sec.center().y), pos2(sec.max.x - 2.0, sec.center().y)],
                Stroke::new(1.0, Color32::from_rgb(60, 70, 80)),
            );
        }
        y = sec.max.y + 4.0;
    }
    if all || has("delay_comp") {
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 34.0));
        inset(ui.painter(), sec, t.strip_section);
        let m = app.meter_snapshot.tracks.get(&id);
        let (dly, cmp) = m.map_or((0, 0), |m| (m.latency, m.compensation));
        let pdc = app.engine.session().edit.delay_compensation;
        for (k, (label, v)) in [("dly", dly), ("cmp", cmp)].into_iter().enumerate() {
            let ry = sec.min.y + 9.0 + k as f32 * 16.0;
            ui.painter().text(pos2(x0 + 4.0, ry), Align2::LEFT_CENTER, label, regular(9.0), t.strip_dim);
            let col = if k == 1 && !pdc {
                t.text_dim
            } else if v > 0 {
                Color32::from_rgb(232, 168, 60)
            } else {
                t.counter_text
            };
            ui.painter().text(pos2(sec.max.x - 4.0, ry), Align2::RIGHT_CENTER, v.to_string(), mono(10.0), col);
        }
        y = sec.max.y + 4.0;
    }
    if all || has("comments") {
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 44.0));
        let mut c = track.comments.clone();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(sec));
        let hint = if narrow { "" } else { "comments" };
        if child.add(egui::TextEdit::multiline(&mut c).desired_width(inner_w).desired_rows(2).hint_text(hint).font(regular(10.0))).changed() {
            let _ = app.engine.execute_merged("track.comments", &json!({"track": id.0, "comments": c}), &format!("comments:{}", id.0));
        }
        y = sec.max.y + 4.0;
    }
    if all || has("io") {
        let sec = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 16.0 + 2.0 * 18.0 + 30.0));
        inset(ui.painter(), sec, t.strip_section);
        section_label(ui, sec, "I / O");
        let in_r = Rect::from_min_size(pos2(x0 + 2.0, sec.min.y + 15.0), vec2(inner_w - 4.0, 16.0));
        let out_r = Rect::from_min_size(pos2(x0 + 2.0, sec.min.y + 33.0), vec2(inner_w - 4.0, 16.0));
        let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("mix-input", id.0)).max_rect(in_r));
        let resp = selector_box(&mut c, in_r.width(), in_r.height(), &input_name(app, track), t.text);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Input"));
        route_popup(app, &resp, id, true);
        let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("mix-output", id.0)).max_rect(out_r));
        let resp = selector_box(&mut c, out_r.width(), out_r.height(), &route_name(app, &track.mixer.output), t.text);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Output"));
        route_popup(app, &resp, id, false);
        let am_r = Rect::from_min_size(pos2(x0 + 2.0, sec.min.y + 51.0), vec2(inner_w - 4.0, 16.0));
        ui.painter().text(pos2(am_r.center().x, am_r.min.y - 1.0), Align2::CENTER_BOTTOM, "", regular(9.0), t.text_dim);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(am_r));
        let mode = track.mixer.automation_mode;
        let col = if mode == openpt_model::AutomationMode::Read {
            t.auto_read
        } else if mode == openpt_model::AutomationMode::Off {
            t.text_dim
        } else {
            t.auto_write
        };
        let full_label = format!("auto {}", mode.label());
        let label = if mode == openpt_model::AutomationMode::TouchLatch {
            if narrow { "t/l" } else { mode.label() }
        } else if narrow {
            mode.label()
        } else {
            &full_label
        };
        let resp = selector_box_with_tooltip(&mut c, am_r.width(), am_r.height(), label, col, &full_label);
        egui::Popup::menu(&resp).show(|ui| {
            for m in openpt_model::AutomationMode::ALL {
                if ui.selectable_label(m == mode, m.label()).clicked() {
                    let _ = app.run("mix.automation_mode", json!({"track": id.0, "mode": m.label()}));
                }
            }
        });
        y = sec.max.y + 4.0;
    }
    let no_group = if narrow { "nogrp" } else { "no group" };
    let gr = Rect::from_min_size(pos2(x0 + 2.0, y), vec2(inner_w - 4.0, 16.0));
    let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("mix-group", id.0)).max_rect(gr));
    let gname = app.engine.session().groups.iter().find(|g| g.members.contains(&id)).map_or(no_group.to_string(), |g| g.name.clone());
    let _ = selector_box(&mut c, gr.width(), gr.height(), &gname, t.text);
    y += 22.0;
    let out_fmt = output_format(app, track);
    let surround_out =
        out_fmt.channels() > 2 && !out_fmt.is_ambisonic() && !matches!(track.kind, TrackKind::Master | TrackKind::Vca) && track.channels() <= 2;
    if surround_out {
        let size = (inner_w - 4.0).min(96.0);
        let sp = openpt_mix::surround_at(track, app.position()).unwrap_or_else(|| {
            SurroundPan::from_stereo(if track.mixer.pan.len() == 1 { track.mixer.pan.first().copied().unwrap_or(0.0) } else { 0.0 })
        });
        let rows = if out_fmt.has_height() { 2.0 } else { 1.0 };
        let pr = Rect::from_min_size(pos2(x0 + (inner_w - size) * 0.5, y), vec2(size, size + rows * 11.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(pr).layout(egui::Layout::top_down(egui::Align::Min)));
        c.spacing_mut().item_spacing.y = 1.0;
        let speakers = panner_speakers(out_fmt);
        let z = out_fmt.has_height().then_some(sp.z);
        if let Some(edit) = surround_panner(&mut c, size, &speakers, (sp.x, sp.y), sp.divergence, z) {
            let params = match edit {
                PannerEdit::Position(x, y) => json!({"track": id.0, "x": x, "y": y}),
                PannerEdit::Divergence(d) => json!({"track": id.0, "divergence": d}),
                PannerEdit::Height(h) => json!({"track": id.0, "z": h}),
            };
            if app.engine.execute_merged("mix.surround_pan", &params, &format!("span:{}", id.0)).is_ok()
                && let Some(sp) = app.engine.session().track(id).and_then(|t| t.mixer.surround)
            {
                let lanes: &[(&str, f32)] = match edit {
                    PannerEdit::Position(..) => &[("surround_x", sp.x), ("surround_y", sp.y)],
                    PannerEdit::Divergence(_) => &[("surround_size", sp.divergence)],
                    PannerEdit::Height(_) => &[("surround_z", sp.z)],
                };
                for (lane, v) in lanes {
                    app.touch_lane(id, (*lane).to_string(), *v);
                }
            }
        }
        y += size + rows * 11.0 + 6.0;
    } else if !track.mixer.pan.is_empty() && track.kind != TrackKind::Vca && !has_panner(app, track) {
        y += 54.0;
    } else if !track.mixer.pan.is_empty() && track.kind != TrackKind::Vca {
        let n = track.mixer.pan.len().min(2);
        let ks = if n == 2 { (inner_w / 2.0 - 6.0).min(32.0) } else { 34.0 };
        for i in 0..n {
            let cx = if n == 2 { x0 + inner_w * (0.25 + 0.5 * i as f32) } else { x0 + inner_w * 0.5 };
            let kr = Rect::from_center_size(pos2(cx, y + 17.0), vec2(ks, ks));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(kr));
            let mut v = app.shown_pan(track, i);
            let before = v;
            let resp = pan_knob(&mut c, ks, &mut v, "Pan (drag; double-click centres)");
            if (v - before).abs() > f32::EPSILON {
                ui_pan(app, &c, id, i, v);
            }
            crate::midi_learn::on_right_click(app, ui, resp.rect, openpt_model::LearnTarget::Pan { track: id, index: i });
            let pr = Rect::from_center_size(pos2(cx, y + 42.0), vec2(ks + 8.0, 13.0));
            inset(ui.painter(), pr, t.counter_bg);
            let (_, entered) =
                editable_readout(ui, pr, ui.id().with(("pan-value", id.0, i)), &pan_text(v), &format!("{:.0}", v * 100.0), parse_pan, 0.0);
            if let Some(v) = entered {
                let _ = app.engine.execute_merged("mix.pan", &json!({"track": id.0, "pan": v, "index": i}), &format!("pan:{}:{i}", id.0));
            }
        }
        y += 54.0;
    }
    let bw = (inner_w - 6.0) / 2.0;
    let mut row = ui.new_child(
        egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x0, y), vec2(inner_w, 20.0))).layout(egui::Layout::left_to_right(egui::Align::Min)),
    );
    row.spacing_mut().item_spacing.x = 6.0;
    if track.kind.has_playlist() {
        let ir = strip_toggle(&mut row, vec2(bw, 18.0), "I", track.mixer.input_monitor, t.input, "Input monitoring");
        if crate::widgets::pressed(&row, &ir) {
            track_button(app, &row, "mix.input_monitor", id);
        }
        let rr = rec_toggle(&mut row, vec2(bw, 18.0), track.mixer.record_arm, "Record enable · Ctrl-click: Record Safe");
        safe_mark(&row, rr.rect, track.mixer.record_safe);
        if crate::widgets::pressed(&row, &rr) {
            track_button(app, &row, "mix.record_arm", id);
        }
        crate::midi_learn::on_right_click(app, &row, rr.rect, openpt_model::LearnTarget::RecordArm { track: id });
    }
    y += 22.0;
    let mut row = ui.new_child(
        egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x0, y), vec2(inner_w, 20.0))).layout(egui::Layout::left_to_right(egui::Align::Min)),
    );
    row.spacing_mut().item_spacing.x = 6.0;
    if track.kind != TrackKind::Master {
        let sr = strip_toggle(&mut row, vec2(bw, 18.0), "S", track.mixer.solo, t.solo, "Solo · Ctrl-click: Solo Safe · Alt-click: all tracks");
        safe_mark(&row, sr.rect, track.mixer.solo_safe);
        solo_button(app, &row, &sr, id);
        crate::midi_learn::on_right_click(app, &row, sr.rect, openpt_model::LearnTarget::Solo { track: id });
        let mr = strip_toggle(&mut row, vec2(bw, 18.0), "M", openpt_mix::muted_at(track, app.position()), t.mute, "Mute · Alt-click: all tracks");
        if crate::widgets::pressed(&row, &mr) {
            track_button(app, &row, "mix.mute", id);
        }
        crate::midi_learn::on_right_click(app, &row, mr.rect, openpt_model::LearnTarget::Mute { track: id });
    }
    y += 26.0;
    let bottom_h = 64.0;
    let fill_h = (r.max.y - bottom_h - y).max(120.0);
    let fh = (app.ui.mix_fader_frac * fill_h).clamp(120.0, fill_h);
    let bot = y + fh + bottom_h;
    let grip = ui
        .interact(
            Rect::from_min_max(pos2(r.min.x, bot - 3.0), pos2(r.max.x, bot + 4.0)),
            ui.id().with(("fader_length", id.0)),
            Sense::click_and_drag(),
        )
        .on_hover_text(t!("Drag: fader length · Double-click: fill the window / back to default"));
    if grip.hovered() || grip.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if grip.dragged() {
        app.ui.mix_fader_frac = ((fh + grip.drag_delta().y) / fill_h).clamp(0.0, 1.0);
    }
    if grip.double_clicked() {
        app.ui.mix_fader_frac = if app.ui.mix_fader_frac >= 1.0 { DEFAULT_FADER_FRAC } else { 1.0 };
    }
    ui.painter().hline(r.x_range(), bot + 0.5, Stroke::new(1.0, t.border));
    let wide_meter = (if track.kind == TrackKind::Master { app.engine.session().main_format() } else { track.format }).channels() > 2;
    let thin_bars = if track.kind == TrackKind::Master { 2.0 } else { track.channels().clamp(1, 2) as f32 };
    let thin_w = thin_bars * 6.0;
    let fader_w = if wide_meter { inner_w * 0.45 } else { inner_w - thin_w - if narrow { 4.0 } else { 20.0 } };
    let fr = Rect::from_min_size(pos2(x0, y), vec2(fader_w, fh));
    let shown_db = app.shown_volume(track);
    if let Some(db) = crate::widgets::fader_with(ui, fr, shown_db, ui.id().with(("fader", id.0)), !narrow) {
        ui_volume(app, ui, id, db);
    }
    crate::midi_learn::on_right_click(app, ui, fr, openpt_model::LearnTarget::Volume { track: id });
    let md = app.meters.get(&id).copied().unwrap_or_default();
    let slot = fader_slot(fr);
    let meter_left = if wide_meter { fr.max.x + 4.0 } else { x0 + inner_w - 1.0 - thin_w };
    let mr = Rect::from_min_max(pos2(meter_left, slot.min.y - 5.0), pos2(x0 + inner_w - 1.0, slot.max.y + if wide_meter { 17.0 } else { 1.0 }));
    if !narrow && !wide_meter {
        meter_scale(ui.painter(), mr, mr.min.x - 1.0);
    }
    let strip_fmt = if track.kind == TrackKind::Master { app.engine.session().main_format() } else { track.format };
    let all_chans = strip_fmt.channels().min(openpt_mix::MAX_CHANNELS);
    let chans = if track.kind == TrackKind::Master { 2 } else { track.channels().min(2) };
    if all_chans > 2 {
        let peaks = snap.and_then(|s| s.tracks.get(&id)).map(|m| m.peaks.as_slice()).unwrap_or(&[]);
        let lv = channel_levels(ui, ("mc_meter", id.0), peaks, all_chans);
        let labels: Vec<String> = (0..all_chans).map(|c| strip_fmt.channel_label(c)).collect();
        multi_meter(ui, mr, &lv, &labels, md.clip);
    } else if chans >= 2 {
        let mw = mr.width() / 2.0 - 1.0;
        meter(ui, Rect::from_min_size(mr.min, vec2(mw, mr.height())), md.shown(0), md.hold[0], md.clip);
        meter(ui, Rect::from_min_size(pos2(mr.min.x + mw + 2.0, mr.min.y), vec2(mw, mr.height())), md.shown(1), md.hold[1], md.clip);
    } else {
        meter(ui, mr, md.shown(0), md.hold[0], md.clip);
    }
    clear_clips_on_click(app, ui, mr, ("strip_meter", id.0));
    if md.gr > 0.1 {
        ui.painter().text(pos2(mr.center().x, mr.min.y - 3.0), Align2::CENTER_BOTTOM, format!("-{:.0}", md.gr), regular(8.0), t.meter_yellow);
        let gr_bar =
            Rect::from_min_max(pos2(mr.max.x - 3.0, mr.min.y + 5.0), pos2(mr.max.x, mr.min.y + 5.0 + (mr.height() - 6.0) * (md.gr / 24.0).min(1.0)));
        ui.painter().rect_filled(gr_bar, 0.0, Color32::from_rgb(232, 160, 40));
    }
    let vr = Rect::from_min_size(pos2(x0 + 4.0, bot - bottom_h + 4.0), vec2(inner_w - 8.0, 15.0));
    inset(ui.painter(), vr, t.counter_bg);
    let (_, entered) = editable_readout(ui, vr, ui.id().with(("volume-value", id.0)), &db_text(shown_db), &format!("{:.1}", shown_db), parse_db, 0.0);
    if let Some(db) = entered {
        let _ = app.engine.execute_merged("mix.volume", &json!({"track": id.0, "db": db}), &format!("fader:{}", id.0));
    }
    let kind = match track.kind {
        TrackKind::Audio => "audio",
        TrackKind::Aux => "aux",
        TrackKind::Master => "master",
        TrackKind::Midi => "midi",
        TrackKind::Instrument => "inst",
        TrackKind::Vca => "vca",
        TrackKind::Folder => "folder",
        TrackKind::Video => "video",
    };
    ui.painter().text(pos2(vr.center().x, vr.max.y + 9.0), Align2::CENTER_CENTER, kind, regular(9.5), t.strip_dim);
    let nr = Rect::from_min_size(pos2(x0, bot - 26.0), vec2(inner_w, 18.0));
    let (plate, ink) = if selected { (t.name_field_sel, t.name_sel_text) } else { (t.name_field, t.name_text) };
    ui.painter().rect(nr, CornerRadius::same(2), plate, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
    let mut job = egui::text::LayoutJob::simple(track.name.clone(), bold(12.0), ink, (nr.width() - 4.0).max(1.0));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let pos = pos2(nr.center().x - galley.size().x * 0.5, nr.center().y - galley.size().y * 0.5);
    ui.painter().with_clip_rect(nr.shrink(1.0)).galley(pos, galley, ink);
    let nresp = ui.interact(nr, ui.id().with(("strip_name", id.0)), Sense::click());
    if nresp.clicked() {
        crate::edit_window::click_track(app, id, ui.input(|i| i.modifiers), |_, t| !t.hidden && t.kind != TrackKind::Video);
    }
    if nresp.double_clicked() {
        app.dialogs.open_rename_track(id, &track.name);
    }
    nresp.context_menu(|ui| crate::edit_window::track_context_menu(app, ui, id));
    if app.ui.mix_views.iter().any(|v| v == "color") {
        let cr = Rect::from_min_size(pos2(r.min.x, bot - 5.0), vec2(w, 5.0));
        ui.painter().rect_filled(cr, 0.0, rgb(track.color));
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(w, 3.0)), 0.0, rgb(track.color));
        if ui.interact(cr, ui.id().with(("strip_color", id.0)), Sense::click()).double_clicked() {
            if !selected {
                crate::edit_window::click_track(app, id, egui::Modifiers::NONE, |_, t| !t.hidden && t.kind != TrackKind::Video);
            }
            crate::windows::open_color_palette_for_tracks(app, ui.ctx());
        }
    }
    if track.inactive {
        crate::widgets::inactive_veil(ui.painter(), r);
    }
    ui.painter().line_segment([pos2(r.max.x, r.min.y), pos2(r.max.x, r.max.y)], Stroke::new(1.0, t.border));
}

pub(crate) fn instrument_slot(app: &mut SoundApp, ui: &mut Ui, track: &Track, r: Rect) {
    let t = Tokens::current();
    let (id, slot) = (track.id, openpt_mix::INSTRUMENT_SLOT);
    let ins = track.instrument.as_ref();
    let info = ins.and_then(|i| plugin_info(&i.plugin));
    let resp = ui.interact(r, ui.id().with(("instrument", id.0)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Instrument"));
    match info {
        Some(info) => used_slot(ui.painter(), r, t.slot_face, Mark::Dot, info.short_name, t.text, None),
        None => empty_slot(ui.painter(), r, resp.hovered(), Mark::Dot),
    }
    let hosted = ins.is_some_and(|i| openpt_mix::is_third_party(&i.plugin));
    if resp.clicked() && hosted {
        open_plugin(app, id, slot);
    }
    let menu_resp = if hosted { resp.clone().on_hover_text(t!("Click: open instrument · right-click: change")) } else { resp.clone() };
    let popup = if hosted { egui::Popup::context_menu(&menu_resp) } else { egui::Popup::menu(&menu_resp) };
    let popup = popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    popup.show(|ui| instrument_menu(app, ui, id));
    crate::sampler_window::drop_target(app, ui.ctx(), r, id);
}

#[derive(Clone, Copy)]
enum Mark {
    Dot,
    Letter(char),
    Arrow,
}

const COMPACT_SLOT: f32 = 30.0;
const PLUGIN_MENU_W: f32 = 300.0;
const NAME_SIZE: f32 = 9.5;

fn draw_mark(p: &egui::Painter, r: Rect, mark: Mark, color: Color32) {
    let at = r.min + vec2(4.75, 4.75);
    match mark {
        Mark::Dot => {
            p.circle_filled(at, 3.0, color);
            p.circle_stroke(at, 3.0, Stroke::new(1.0, Color32::from_black_alpha(100)));
        }
        Mark::Letter(l) => {
            p.text(pos2(r.min.x + 2.5, r.center().y), Align2::LEFT_CENTER, l, bold(NAME_SIZE), color);
        }
        Mark::Arrow => {
            let at = at + vec2(0.0, 0.5);
            p.rect_filled(Rect::from_min_max(at + vec2(-2.5, -1.5), at + vec2(0.0, 1.5)), 0.0, color);
            p.add(egui::Shape::convex_polygon(vec![at + vec2(-0.5, -3.5), at + vec2(2.75, 0.0), at + vec2(-0.5, 3.5)], color, Stroke::NONE));
        }
    }
}

fn empty_slot(p: &egui::Painter, r: Rect, hovered: bool, mark: Mark) {
    let t = Tokens::current();
    let fill = if hovered { shade(t.slot_empty, 0.06) } else { t.slot_empty };
    p.rect_filled(r, 2.0, fill);
    let well = r.shrink(1.5);
    p.rect_filled(well, 1.0, shade(fill, -0.18));
    p.rect_stroke(well, 1.0, Stroke::new(1.0, Color32::from_black_alpha(90)), StrokeKind::Inside);
    let color = if matches!(mark, Mark::Letter(_)) { t.slot_mark.lerp_to_gamma(t.strip_text, 0.55) } else { t.slot_mark };
    draw_mark(p, r, mark, color);
}

fn used_slot(p: &egui::Painter, r: Rect, faces: [Color32; 2], mark: Mark, name: &str, color: Color32, level: Option<f32>) {
    let t = Tokens::current();
    let outer = r.expand(1.0);
    let top = raised_key(p, outer, faces, false);
    draw_mark(p, r, mark, if matches!(mark, Mark::Dot) { t.slot_mark.lerp_to_gamma(color, 0.35) } else { color });
    if r.width() < COMPACT_SLOT {
        return;
    }
    let groove_x = r.min.x + 10.5;
    groove(p, groove_x, r.y_range(), top);
    let mut text = r.with_min_x(groove_x + 1.5);
    if let Some(k) = level {
        let well = level_icon(r);
        p.rect_filled(well, 1.0, Color32::BLACK);
        let inner = well.shrink(1.0);
        p.rect_filled(inner, 0.0, Color32::from_rgb(36, 38, 8));
        p.rect_filled(inner.with_min_y(inner.max.y - inner.height() * k.clamp(0.0, 1.0)), 0.0, Color32::from_rgb(51, 49, 11));
        text.max.x = well.min.x - 1.0;
    }
    let width = text.width().max(1.0);
    let mut job = egui::text::LayoutJob::simple(name.to_string(), bold(NAME_SIZE), color, width);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    let x = text.center().x - g.size().x * 0.5;
    p.with_clip_rect(text).galley(pos2(x, text.center().y - g.size().y * 0.5), g, color);
}

fn level_icon(r: Rect) -> Rect {
    let outer = r.expand(1.0);
    Rect::from_min_max(pos2(outer.max.x - 9.0, outer.min.y + 2.0), pos2(outer.max.x - 4.0, outer.max.y - 2.0))
}

#[derive(Debug, Clone, Copy)]
struct InsertDrag {
    track: TrackId,
    slot: usize,
}

struct SendDrag {
    track: TrackId,
    slot: usize,
}

pub(crate) fn insert_drag_active(ctx: &egui::Context) -> bool {
    egui::DragAndDrop::has_payload_of_type::<InsertDrag>(ctx)
}

fn drag_edge_scroll(ui: &mut Ui) {
    if !insert_drag_active(ui.ctx()) {
        return;
    }
    let Some(p) = ui.ctx().pointer_latest_pos() else { return };
    let clip = ui.clip_rect();
    if p.y < clip.min.y || p.y > clip.max.y {
        return;
    }
    let edge = 30.0;
    let push = if p.x < clip.min.x + edge {
        clip.min.x + edge - p.x
    } else if p.x > clip.max.x - edge {
        clip.max.x - edge - p.x
    } else {
        0.0
    };
    if push != 0.0 {
        ui.scroll_with_delta(vec2((push * 0.5).clamp(-30.0, 30.0), 0.0));
        ui.ctx().request_repaint();
    }
}
pub(crate) fn insert_slot(app: &mut SoundApp, ui: &mut Ui, track: &Track, slot: usize, r: Rect) {
    let t = Tokens::current();
    let id = track.id;
    let ins = track.mixer.inserts.get(slot).cloned().flatten();
    let resp = ui.interact(r, ui.id().with(("ins", id.0, slot)), if ins.is_some() { Sense::click_and_drag() } else { Sense::click() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Insert {}", (b'A' + slot as u8) as char)));
    if ins.is_some() {
        resp.dnd_set_drag_payload(InsertDrag { track: id, slot });
    }
    if let Some(src) = resp.dnd_release_payload::<InsertDrag>() {
        let copy = click_mods(ui).alt || ui.input(|i| i.modifiers.alt);
        app.capture_plugin_state(src.track, src.slot);
        let r = app.run("mix.insert_transfer", json!({"from_track": src.track.0, "from": src.slot, "to_track": id.0, "to": slot, "copy": copy}));
        if let Err(e) = r {
            app.ui.status = e;
        }
    }
    if resp.dnd_hover_payload::<InsertDrag>().is_some() {
        ui.painter().rect_stroke(r, 2.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    }
    let info = ins.as_ref().and_then(|i| plugin_info(&i.plugin));
    let name = ins.as_ref().map(|i| info.map_or(i.plugin.as_str(), |p| p.short_name)).unwrap_or_default();
    match &ins {
        None => empty_slot(ui.painter(), r, resp.hovered(), Mark::Dot),
        Some(_) => {
            let faces = if app.shown_bypass(id, slot) { t.slot_bypassed } else { t.slot_face };
            let color = if info.is_some() { t.text } else { t.text_dim };
            used_slot(ui.painter(), r, faces, Mark::Dot, name, color, None);
        }
    }
    let dot = Rect::from_min_max(r.min, pos2(r.min.x + 13.0, r.max.y));
    if ins.is_some() && r.width() >= COMPACT_SLOT {
        let dot_resp = ui.interact(dot, ui.id().with(("ins_dot", id.0, slot)), Sense::click()).on_hover_text(t!("Insert menu"));
        egui::Popup::menu(&dot_resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            insert_context_menu(app, ui, id, slot);
            ui.separator();
            ui.menu_button(t!("plug-in"), |ui| plugin_menu(app, ui, id, slot));
        });
    }
    if resp.clicked() && ins.is_some() {
        let m = click_mods(ui);
        if m.command || m.ctrl {
            app.toggle_bypass(id, slot);
        } else {
            open_plugin(app, id, slot);
        }
    }
    let cmd = if ui.ctx().os().is_mac() { "⌘" } else { "Ctrl+" };
    let tip = format!(
        "{name}: click to open · {cmd}click to bypass · dot: bypass, key input, remove, change plug-in · right-click: bypass, key input, remove · drag to move, Alt-drag to copy"
    );
    if ins.is_none() {
        egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| plugin_menu(app, ui, id, slot));
    } else {
        egui::Popup::context_menu(&resp.clone().on_hover_text(tip)).show(|ui| insert_context_menu(app, ui, id, slot));
    }
}

fn insert_context_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId, slot: usize) {
    let Some(ins) = app.engine.session().track(id).and_then(|t| t.mixer.inserts.get(slot).cloned().flatten()) else { return };
    if ui.selectable_label(app.shown_bypass(id, slot), t!("Bypass")).clicked() {
        if scoped_tracks(app, ui, id).len() > 1 {
            run_pick(app, ui, "mix.insert_bypass", json!({"track": id.0, "slot": slot}));
        } else {
            app.toggle_bypass(id, slot);
            ui.close();
        }
    }
    if (ins.no_ara || openpt_mix::speaks_ara(&ins.plugin)) && ui.selectable_label(!ins.no_ara, t!("Use ARA")).clicked() {
        run_pick(app, ui, "mix.insert_ara", json!({"track": id.0, "slot": slot}));
    }
    if crate::plugin_ui::takes_key(&ins.plugin) {
        ui.menu_button(t!("Key Input"), |ui| {
            let busses: Vec<(u64, String)> = app.engine.session().busses.iter().map(|b| (b.id.0, b.name.clone())).collect();
            crate::plugin_ui::key_menu(app, ui, id, slot, &ins, &busses);
        });
    } else {
        ui.add_enabled(false, egui::Button::new(t!("Key Input")));
    }
    if ui.button(t!("no insert")).clicked() {
        run_pick(app, ui, "mix.insert_remove", json!({"track": id.0, "slot": slot}));
    }
    ui.separator();
    crate::midi_learn::insert_menu_items(app, ui, id, slot);
}

pub fn plugin_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId, slot: usize) {
    ui.set_min_width(PLUGIN_MENU_W);
    let instrument_track = app.engine.session().track(id).is_some_and(|t| t.kind == TrackKind::Instrument);
    let search = MenuSearch::show(ui, egui::Id::new(("plugin-search", id.0, slot)), "Search plugins…");
    let channels = app.engine.session().track(id).map_or(1, |t| t.format.channels());
    if search.typing() {
        if let Some(plugin) = plugin_search(ui, &search, if instrument_track { None } else { Some(false) }, Fit::for_channels(channels)) {
            pick_insert(app, ui, id, slot, &plugin, false);
        }
        return;
    }
    let org = app.ui.plugin_menu_org.clone();
    let mut favs = app.ui.plugin_favorites.clone();
    let mut picked = None;
    if channels > 1 {
        ui.menu_button(t!("multichannel plug-in"), |ui| {
            picked = effect_menus(ui, &org, Fit::for_channels(channels), &mut favs).map(|p| (p, false));
        });
        ui.menu_button(t!("multi-mono plug-in"), |ui| {
            if let Some(p) = effect_menus(ui, &org, Fit::MultiMono, &mut favs) {
                picked = Some((p, true));
            }
        });
    } else {
        picked = effect_menus(ui, &org, Fit::Mono, &mut favs).map(|p| (p, false));
    }
    if instrument_track {
        ui.menu_button("instrument", |ui| {
            if let Some(p) = plugin_menus(ui, true, &org, Fit::Any, &mut favs) {
                picked = Some((p, false));
            }
        });
    }
    keep_favorites(app, favs);
    if let Some((plugin, multi_mono)) = picked {
        pick_insert(app, ui, id, slot, &plugin, multi_mono);
    }
}

fn keep_favorites(app: &mut SoundApp, favs: Vec<String>) {
    if app.ui.plugin_favorites != favs {
        app.ui.plugin_favorites = favs;
        app.recent_changed = true;
    }
}

fn pick_insert(app: &mut SoundApp, ui: &Ui, id: TrackId, slot: usize, plugin: &str, multi_mono: bool) {
    if plugin_info(plugin).is_some_and(|p| p.is_instrument)
        || openpt_vst3_host::cached().is_some_and(|l| l.iter().any(|d| d.id == plugin && d.is_instrument))
    {
        run_pick(app, ui, "mix.instrument", json!({"track": id.0, "plugin": plugin}));
        if !app.ui.mix_views.iter().any(|v| v == "instruments") {
            app.ui.mix_views.push("instruments".into());
        }
        open_new_insert(app, id, openpt_mix::INSTRUMENT_SLOT);
        return;
    }
    run_pick(app, ui, "mix.insert", json!({"track": id.0, "slot": slot, "plugin": plugin, "multi_mono": multi_mono}));
    open_new_insert(app, id, slot);
}

fn effect_menus(ui: &mut Ui, org: &str, fit: Fit, favs: &mut Vec<String>) -> Option<String> {
    plugin_menus(ui, false, org, fit, favs)
}

pub fn instrument_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId) {
    let slot = openpt_mix::INSTRUMENT_SLOT;
    ui.set_min_width(PLUGIN_MENU_W);
    let search = MenuSearch::show(ui, egui::Id::new(("instrument-search", id.0)), "Search instruments…");
    if search.typing() {
        if let Some(plugin) = plugin_search(ui, &search, Some(true), Fit::Any) {
            run_pick(app, ui, "mix.instrument", json!({"track": id.0, "plugin": plugin}));
            open_new_insert(app, id, openpt_mix::INSTRUMENT_SLOT);
        }
        return;
    }
    let current = app.engine.session().track(id).and_then(|t| t.instrument.clone());
    if let Some(info) = current.as_ref().and_then(|i| plugin_info(&i.plugin)) {
        ui.label(egui::RichText::new(info.name).strong());
        if current.as_ref().is_some_and(|i| !openpt_mix::is_third_party(&i.plugin)) && ui.button(t!("Edit Parameters…")).clicked() {
            if !app.ui.plugin_windows.contains(&(id, slot)) {
                app.ui.plugin_windows.push((id, slot));
            }
            ui.close();
        }
        if let Some(p) = &app.player
            && p.has_editor(id, slot)
        {
            if p.editor_open(id, slot) {
                if ui.button(t!("Close Plugin Editor")).clicked() {
                    p.close_editor(id, slot);
                    ui.close();
                }
            } else if ui.button(t!("Open Plugin Editor")).clicked() {
                if let Err(e) = p.open_editor(id, slot) {
                    app.ui.status = format!("{}: {e}", info.name);
                }
                ui.close();
            }
        }
        let multi = current.as_ref().is_some_and(|i| i.multi_out);
        let outs: Vec<(String, u32)> =
            app.player.as_ref().map(|p| p.plugin_output_buses(id, slot)).unwrap_or_default().into_iter().skip(1).filter(|(_, c)| *c > 0).collect();
        if !outs.is_empty() || multi {
            let outputs: Vec<serde_json::Value> = outs.iter().map(|(n, c)| json!({"name": n, "channels": c})).collect();
            if ui
                .selectable_label(multi, format!("Multiple Outputs ({} extra)", outs.len()))
                .on_hover_text(t!("Turn on the plug-in's extra outputs; Aux tracks take them as inputs"))
                .clicked()
            {
                run_pick(app, ui, "mix.instrument_outputs", json!({"track": id.0, "on": !multi, "outputs": outputs}));
            }
            if ui
                .button(t!("Multiple Outputs with Aux Tracks"))
                .on_hover_text(t!("Turn the extra outputs on and add an Aux track for each"))
                .clicked()
            {
                run_pick(app, ui, "mix.instrument_outputs", json!({"track": id.0, "on": true, "outputs": outputs, "create_auxes": true}));
            }
        }
        if ui.button(t!("no instrument")).on_hover_text(t!("Alt+Shift: on every selected track · Alt: on every track")).clicked() {
            run_pick(app, ui, "mix.instrument_remove", json!({"track": id.0}));
        }
        ui.separator();
    }
    let mut picked = None;
    let org = app.ui.plugin_menu_org.clone();
    let mut favs = app.ui.plugin_favorites.clone();
    if let Some(p) = plugin_menus(ui, true, &org, Fit::Any, &mut favs) {
        picked = Some(p);
    }
    keep_favorites(app, favs);
    if let Some(plugin) = picked {
        run_pick(app, ui, "mix.instrument", json!({"track": id.0, "plugin": plugin}));
        open_new_insert(app, id, openpt_mix::INSTRUMENT_SLOT);
    }
}

fn open_new_insert(app: &mut SoundApp, id: TrackId, slot: usize) {
    let placed = app.engine.session().track(id).is_some_and(|t| {
        if slot == openpt_mix::INSTRUMENT_SLOT { t.instrument.is_some() } else { t.mixer.inserts.get(slot).is_some_and(Option::is_some) }
    });
    if placed && !app.ui.plugin_windows.contains(&(id, slot)) {
        open_plugin(app, id, slot);
    }
}

pub(crate) fn open_plugin(app: &mut SoundApp, id: TrackId, slot: usize) {
    let hosted = app
        .engine
        .session()
        .track(id)
        .and_then(|t| if slot == openpt_mix::INSTRUMENT_SLOT { t.instrument.as_ref() } else { t.mixer.inserts.get(slot).and_then(Option::as_ref) })
        .is_some_and(|i| openpt_mix::is_third_party(&i.plugin));
    if !hosted || !app.ui.plugin_native_editor || app.player.is_none() {
        show_controls(app, id, slot);
        return;
    }
    if let Some(p) = &app.player
        && p.editor_open(id, slot)
    {
        p.close_editor(id, slot);
        return;
    }
    app.pending_editor = Some((id, slot, 120));
}

fn show_controls(app: &mut SoundApp, id: TrackId, slot: usize) {
    if !app.ui.plugin_windows.contains(&(id, slot)) {
        app.ui.plugin_windows.push((id, slot));
    }
}

pub(crate) fn pending_editor(app: &mut SoundApp, ctx: &egui::Context) {
    let Some((id, slot, left)) = app.pending_editor.take() else { return };
    let Some(p) = &app.player else { return };
    if p.has_editor(id, slot) {
        if let Err(e) = p.open_editor(id, slot) {
            app.ui.status = format!("Plugin editor: {e}");
            show_controls(app, id, slot);
        }
        app.ara_selection = None;
    } else if left == 0 {
        show_controls(app, id, slot);
    } else {
        app.pending_editor = Some((id, slot, left - 1));
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

fn run_pick(app: &mut SoundApp, ui: &Ui, cmd: &str, params: serde_json::Value) {
    if let Err(e) = run_scoped(app, ui, cmd, params) {
        app.ui.status = e;
    }
    ui.close();
}

pub(crate) fn safe_mark(ui: &Ui, r: Rect, on: bool) {
    if on {
        ui.painter().rect_filled(r.shrink(1.0), 2.0, egui::Color32::from_black_alpha(120));
        ui.painter().line_segment(
            [r.left_bottom() + vec2(2.0, -2.0), r.right_top() + vec2(-2.0, 2.0)],
            Stroke::new(1.5, egui::Color32::from_white_alpha(170)),
        );
    }
}

pub(crate) fn click_mods(ui: &Ui) -> egui::Modifiers {
    ui.input(|i| {
        let mut m = i.modifiers;
        for e in &i.events {
            if let egui::Event::PointerButton { modifiers, .. } = e {
                m |= *modifiers;
            }
        }
        m
    })
}

pub(crate) fn solo_button(app: &mut SoundApp, ui: &Ui, resp: &egui::Response, id: TrackId) {
    let held_id = egui::Id::new(("momentary_solo", id.0));
    let held = ui.ctx().data(|d| d.get_temp::<bool>(held_id)).unwrap_or(false);
    if app.engine.session().edit.solo_latch() != "momentary" || (!held && click_mods(ui).command) {
        if crate::widgets::pressed(ui, resp) {
            track_button(app, ui, "mix.solo", id);
        }
        return;
    }
    let down = resp.is_pointer_button_down_on();
    if down != held {
        ui.ctx().data_mut(|d| d.insert_temp(held_id, down));
        let _ = app.run("mix.solo", json!({"track": id.0, "value": down}));
    }
}

pub(crate) fn track_button(app: &mut SoundApp, ui: &Ui, cmd: &str, id: TrackId) {
    let m = click_mods(ui);
    let pos = app.position();
    let Some((mx, muted)) = app.engine.session().track(id).map(|t| (t.mixer.clone(), openpt_mix::muted_at(t, pos))) else { return };
    let (cmd, on) = match cmd {
        "mix.solo" if m.command => ("mix.solo_safe", mx.solo_safe),
        "mix.record_arm" if m.command => ("mix.record_safe", mx.record_safe),
        "mix.solo" => (cmd, mx.solo),
        "mix.mute" => (cmd, muted),
        "mix.record_arm" => (cmd, mx.record_arm),
        "mix.input_monitor" => (cmd, mx.input_monitor),
        _ => (cmd, false),
    };
    let tracks = scoped_tracks(app, ui, id);
    let r = if tracks.len() > 1 {
        app.run(cmd, json!({"tracks": tracks.iter().map(|t| t.0).collect::<Vec<_>>(), "value": !on, "isolate": group_override(ui)}))
    } else if cmd == "mix.mute" {
        app.touch_lane(id, "mute".into(), f32::from(u8::from(!on)));
        app.run(cmd, json!({"track": id.0, "value": !on, "isolate": group_override(ui)}))
    } else {
        app.run(cmd, json!({"track": id.0, "isolate": group_override(ui)}))
    };
    if let Err(e) = r {
        app.ui.status = e;
    }
}

fn selection_drive(app: &SoundApp, ui: &Ui, id: TrackId) -> Option<Vec<u64>> {
    let m = click_mods(ui);
    let sel = &app.engine.session().edit.selected_tracks;
    let now = m.alt && m.shift;
    let at_press = ui.ctx().data(|d| d.get_temp::<egui::Modifiers>(egui::Id::new("press_modifiers"))).unwrap_or_default();
    let held = ui.input(|i| i.pointer.any_down()) && at_press.alt && at_press.shift;
    ((now || held) && sel.len() > 1 && sel.contains(&id)).then(|| sel.iter().map(|t| t.0).collect())
}

pub(crate) fn ui_volume(app: &mut SoundApp, ui: &Ui, id: TrackId, db: f32) {
    let start_db = app.engine.session().track(id).map_or(db, |t| t.mixer.volume_db);
    app.gesture = Some(crate::Gesture::Fader { track: id, start_db });
    let isolate = group_override(ui);
    let p = match selection_drive(app, ui, id) {
        Some(tracks) if ui.input(|i| i.pointer.is_decidedly_dragging()) => {
            let cur = app.engine.session().track(id).map_or(db, |t| t.mixer.volume_db);
            json!({"tracks": tracks, "delta_db": db - cur, "isolate": isolate})
        }
        Some(tracks) => json!({"tracks": tracks, "db": db, "isolate": isolate}),
        None => json!({"track": id.0, "db": db, "isolate": isolate}),
    };
    let _ = app.engine.execute_merged("mix.volume", &p, &format!("fader:{}", id.0));
    app.touch_lane(id, "volume".into(), db);
}

pub(crate) fn ui_pan(app: &mut SoundApp, ui: &Ui, id: TrackId, index: usize, v: f32) {
    let p = match selection_drive(app, ui, id) {
        Some(tracks) if ui.input(|i| i.pointer.is_decidedly_dragging()) => {
            let cur = app.engine.session().track(id).and_then(|t| t.mixer.pan.get(index).copied()).unwrap_or(v);
            json!({"tracks": tracks, "delta": v - cur, "index": index})
        }
        Some(tracks) => json!({"tracks": tracks, "pan": v, "index": index}),
        None => json!({"track": id.0, "pan": v, "index": index}),
    };
    let _ = app.engine.execute_merged("mix.pan", &p, &format!("pan:{}:{index}", id.0));
    app.touch_lane(id, if index == 0 { "pan" } else { "pan2" }.into(), v);
}

pub(crate) fn group_override(ui: &Ui) -> bool {
    if ui.ctx().os().is_mac() { click_mods(ui).ctrl } else { openpt_vst3_host::start_key_down() }
}

pub(crate) fn scoped_tracks(app: &SoundApp, ui: &Ui, id: TrackId) -> Vec<TrackId> {
    let m = click_mods(ui);
    let s = app.engine.session();
    if m.alt && m.shift && s.edit.selected_tracks.contains(&id) {
        return s.edit.selected_tracks.clone();
    }
    if m.alt && !m.shift {
        return s.tracks.iter().filter(|t| t.kind != TrackKind::Video).map(|t| t.id).collect();
    }
    vec![id]
}

pub(crate) fn run_scoped(app: &mut SoundApp, ui: &Ui, cmd: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    let Some(id) = params.get("track").and_then(serde_json::Value::as_u64) else { return app.run(cmd, params) };
    let tracks = scoped_tracks(app, ui, TrackId(id));
    if tracks.len() <= 1 {
        return app.run(cmd, params);
    }
    let list: Vec<serde_json::Value> = tracks
        .iter()
        .map(|t| {
            let mut p = params.clone();
            p["track"] = json!(t.0);
            p
        })
        .collect();
    let results = app.engine.execute_each(cmd, &list);
    let ok = results.iter().filter(|r| r.is_ok()).count();
    match results.into_iter().find_map(Result::err) {
        Some(e) if ok == 0 => Err(e.to_string()),
        _ => Ok(json!({"tracks": ok})),
    }
}

fn plugin_search(ui: &mut Ui, search: &MenuSearch, instruments: Option<bool>, fit: Fit) -> Option<String> {
    let kind = |is: bool| instruments.is_none_or(|want| want == is);
    let mut built_in: Vec<&openpt_dsp::PluginInfo> =
        openpt_dsp::plugins().iter().copied().filter(|p| kind(p.is_instrument) && search.matches(p.name)).collect();
    built_in.sort_by_cached_key(|p| p.name.to_lowercase());
    let vst3 = openpt_vst3_host::cached();
    let mut hosted: Vec<(MenuPlugin, &str)> = Vec::new();
    for d in vst3.iter().flatten().filter(|d| kind(d.is_instrument)) {
        hosted.push((
            MenuPlugin { id: d.id.clone(), name: d.name.clone(), vendor: d.vendor.clone(), category: category_label(d.category).into() },
            "VST3",
        ));
    }
    for d in openpt_au_host::scan().into_iter().filter(|d| kind(d.is_instrument)) {
        hosted.push((MenuPlugin { category: category_label(d.category).into(), id: d.id, name: d.name, vendor: d.vendor }, "AU"));
    }
    fit.keep(&mut hosted, |(p, _)| (&p.name, &p.vendor));
    hosted.retain(|(p, _)| search.matches(&p.name) || search.matches(&p.vendor));
    hosted.sort_by_cached_key(|(p, format)| (p.name.to_lowercase(), *format));
    let n = built_in.len() + hosted.len();
    let tall = (ui.ctx().content_rect().height() - 120.0).max(320.0);
    let picked = search.rows(ui, n, tall, |ui, i, highlighted| match built_in.get(i) {
        Some(p) => menu_row(ui, highlighted, p.name),
        None => {
            let (p, format) = &hosted[i - built_in.len()];
            let label = if p.vendor.is_empty() { format!("{} ({format})", p.name) } else { format!("{} — {} ({format})", p.name, p.vendor) };
            menu_row(ui, highlighted, &label)
        }
    });
    if n == 0 {
        ui.weak(t!("No matches"));
    }
    if vst3.is_none() {
        ui.separator();
        if openpt_vst3_host::scan_in_background() {
            scanning_label(ui);
        } else if ui.small_button(t!("Scan VST3")).clicked() {
            openpt_vst3_host::scan();
        }
    }
    picked.map(|i| built_in.get(i).map_or_else(|| hosted[i - built_in.len()].0.id.clone(), |p| p.id.to_string()))
}

struct MenuSearch {
    id: egui::Id,
    query: String,
    highlight: usize,
    keys: [bool; 3],
}

impl MenuSearch {
    fn show(ui: &mut Ui, id: egui::Id, hint: &str) -> Self {
        let pass = ui.ctx().cumulative_pass_nr();
        let kept = ui.data(|d| d.get_temp::<(String, usize, u64)>(id)).filter(|s| s.2 + 1 >= pass);
        let opened = kept.is_none();
        let (mut text, mut highlight, _) = kept.unwrap_or_default();
        let field = ui.add(egui::TextEdit::singleline(&mut text).id(id.with("field")).hint_text(hint).return_key(None));
        if opened {
            field.request_focus();
        }
        if field.changed() {
            highlight = 0;
        }
        let focused = ui.memory(|m| m.has_focus(field.id));
        let keys = [egui::Key::ArrowUp, egui::Key::ArrowDown, egui::Key::Enter].map(|k| focused && ui.input(|i| i.key_pressed(k)));
        ui.data_mut(|d| d.insert_temp(id, (text.clone(), highlight, pass)));
        Self { id, query: text.trim().to_lowercase(), highlight, keys }
    }

    fn typing(&self) -> bool {
        !self.query.is_empty()
    }

    fn matches(&self, text: &str) -> bool {
        text.to_lowercase().contains(&self.query)
    }

    fn rows(&self, ui: &mut Ui, n: usize, max_height: f32, mut row: impl FnMut(&mut Ui, usize, bool) -> bool) -> Option<usize> {
        let [up, down, enter] = self.keys;
        let typing = self.typing();
        let highlight = match (up, down) {
            (_, true) => self.highlight + 1,
            (true, _) => self.highlight.saturating_sub(1),
            _ => self.highlight,
        }
        .min(n.saturating_sub(1));
        ui.data_mut(|d| d.get_temp_mut_or_default::<(String, usize, u64)>(self.id).1 = highlight);
        let mut picked = (typing && enter && n > 0).then_some(highlight);
        let row_h = ui.spacing().interact_size.y;
        let step = row_h + ui.spacing().item_spacing.y;
        egui::ScrollArea::vertical().id_salt(self.id.with("rows")).max_height(max_height).show_rows(ui, row_h, n, |ui, range| {
            if typing && (up || down) {
                let top = ui.max_rect().top() + (highlight as f32 - range.start as f32) * step;
                ui.scroll_to_rect(Rect::from_min_size(pos2(ui.max_rect().left(), top), vec2(1.0, row_h)), None);
            }
            for i in range {
                if row(ui, i, typing && i == highlight) {
                    picked = Some(i);
                }
            }
        });
        picked
    }
}

fn menu_row(ui: &mut Ui, selected: bool, text: &str) -> bool {
    let text = t!(text);
    let text = if selected { egui::RichText::new(text).color(Color32::WHITE) } else { egui::RichText::new(text) };
    ui.add(egui::Button::selectable(selected, text).min_size(vec2(0.0, ui.spacing().interact_size.y))).clicked()
}

struct MenuPlugin {
    id: String,
    name: String,
    vendor: String,
    category: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fit {
    Any,
    Mono,
    Stereo,
    MultiMono,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Mono,
    Stereo,
    MonoStereo,
}

fn variant(name: &str) -> Option<(&str, Variant)> {
    let lower = name.to_ascii_lowercase();
    [(" mono/stereo", Variant::MonoStereo), (" mono", Variant::Mono), (" stereo", Variant::Stereo)]
        .into_iter()
        .find(|(suffix, _)| lower.ends_with(suffix))
        .and_then(|(suffix, v)| name.get(..name.len() - suffix.len()).map(|base| (base, v)))
}

impl Fit {
    pub(crate) fn for_channels(channels: usize) -> Fit {
        match channels {
            1 => Fit::Mono,
            2 => Fit::Stereo,
            _ => Fit::Any,
        }
    }

    fn takes(self, v: Variant) -> bool {
        match self {
            Fit::Any => true,
            Fit::Mono | Fit::MultiMono => v == Variant::Mono,
            Fit::Stereo => v == Variant::Stereo,
        }
    }

    fn keep<T>(self, items: &mut Vec<T>, key: impl Fn(&T) -> (&str, &str)) {
        if self == Fit::Any {
            return;
        }
        use std::collections::HashSet;
        let id = |vendor: &str, base: &str| (vendor.to_string(), base.to_ascii_lowercase());
        let monos: HashSet<(String, String)> = items
            .iter()
            .filter_map(|i| {
                let (name, vendor) = key(i);
                variant(name).filter(|(_, v)| *v == Variant::Mono).map(|(base, _)| id(vendor, base))
            })
            .collect();
        let of = |name: &str, vendor: &str| -> Option<(String, Variant)> {
            match variant(name) {
                Some((base, v)) => Some((base.to_string(), v)),
                None => monos.contains(&id(vendor, name)).then(|| (name.to_string(), Variant::Stereo)),
            }
        };
        let fitting: HashSet<(String, String)> = items
            .iter()
            .filter_map(|i| {
                let (name, vendor) = key(i);
                of(name, vendor).filter(|(_, v)| self.takes(*v)).map(|(base, _)| id(vendor, &base))
            })
            .collect();
        items.retain(|i| {
            let (name, vendor) = key(i);
            of(name, vendor).is_none_or(|(base, v)| self.takes(v) || !fitting.contains(&id(vendor, &base)))
        });
    }
}

fn category_label(c: openpt_dsp::Category) -> &'static str {
    use openpt_dsp::Category as C;
    match c {
        C::Eq => "EQ",
        C::Dynamics => "Dynamics",
        C::PitchShift => "Pitch Shift",
        C::Reverb => "Reverb",
        C::Delay => "Delay",
        C::Modulation => "Modulation",
        C::Harmonic => "Harmonic",
        C::Dither => "Dither",
        C::Instrument => "Instrument",
        C::Other => "Other",
    }
}

fn plugin_menus(ui: &mut Ui, instruments: bool, org: &str, fit: Fit, favs: &mut Vec<String>) -> Option<String> {
    let mut list: Vec<MenuPlugin> = openpt_dsp::plugins()
        .iter()
        .filter(|p| p.is_instrument == instruments)
        .map(|p| MenuPlugin { id: p.id.to_string(), name: p.name.to_string(), vendor: "OpenPT".into(), category: category_label(p.category).into() })
        .collect();
    if let Some(all) = vst3_list(ui) {
        list.extend(all.into_iter().filter(|d| d.is_instrument == instruments).map(|d| MenuPlugin {
            category: category_label(d.category).into(),
            id: d.id,
            name: d.name,
            vendor: d.vendor,
        }));
    }
    if cfg!(target_os = "macos") {
        list.extend(openpt_au_host::scan().into_iter().filter(|d| d.is_instrument == instruments).map(|d| MenuPlugin {
            category: category_label(d.category).into(),
            id: d.id,
            name: d.name,
            vendor: d.vendor,
        }));
    }
    fit.keep(&mut list, |p| (&p.name, &p.vendor));
    list.sort_by_cached_key(|p| p.name.to_lowercase());
    let items: Vec<&MenuPlugin> = list.iter().collect();
    let vendor = |p: &MenuPlugin| if p.vendor.is_empty() { "Unknown".to_string() } else { p.vendor.clone() };
    let category = |p: &MenuPlugin| p.category.clone();
    let favorites: Vec<&MenuPlugin> = favs.iter().filter_map(|f| list.iter().find(|p| p.id == *f)).collect();
    let mut picked = None;
    if !favorites.is_empty() {
        picked = plugin_rows(ui, &favorites, favs);
        ui.separator();
    }
    let chosen = match org {
        "flat" => plugin_rows(ui, &items, favs),
        "category" => plugin_groups(ui, &items, &category, &mut |ui, g| plugin_rows(ui, g, favs)),
        "category_manufacturer" => {
            plugin_groups(ui, &items, &category, &mut |ui, g| plugin_groups(ui, g, &vendor, &mut |ui, g| plugin_rows(ui, g, favs)))
        }
        _ => plugin_groups(ui, &items, &vendor, &mut |ui, g| plugin_rows(ui, g, favs)),
    };
    picked.or(chosen)
}

fn plugin_groups(
    ui: &mut Ui,
    items: &[&MenuPlugin],
    key: &dyn Fn(&MenuPlugin) -> String,
    inner: &mut dyn FnMut(&mut Ui, &[&MenuPlugin]) -> Option<String>,
) -> Option<String> {
    let mut keys: Vec<String> = items.iter().map(|p| key(p)).collect();
    keys.sort_by_key(|k| k.to_lowercase());
    keys.dedup();
    let max_h = (ui.ctx().content_rect().height() - 80.0).max(160.0);
    let mut picked = None;
    egui::ScrollArea::vertical().id_salt(("plugin-groups", items.len())).max_height(max_h).show(ui, |ui| {
        for k in &keys {
            ui.menu_button(k.as_str(), |ui| {
                let group: Vec<&MenuPlugin> = items.iter().copied().filter(|p| key(p) == *k).collect();
                if let Some(p) = inner(ui, &group) {
                    picked = Some(p);
                }
            });
        }
    });
    picked
}

fn plugin_rows(ui: &mut Ui, items: &[&MenuPlugin], favs: &mut Vec<String>) -> Option<String> {
    if items.is_empty() {
        ui.weak(t!("No plug-ins"));
        return None;
    }
    let max_h = (ui.ctx().content_rect().height() - 80.0).max(160.0);
    let mut picked = None;
    ui.set_min_width(220.0);
    egui::ScrollArea::vertical().id_salt(("plugin-rows", items.len())).max_height(max_h).show(ui, |ui| {
        for p in items {
            if ui.button(&p.name).clicked() {
                if ui.input(|i| i.modifiers.command) {
                    match favs.iter().position(|f| *f == p.id) {
                        Some(i) => {
                            favs.remove(i);
                        }
                        None => favs.push(p.id.clone()),
                    }
                } else {
                    picked = Some(p.id.clone());
                }
            }
        }
    });
    picked
}

fn vst3_list(ui: &mut Ui) -> Option<Vec<openpt_vst3_host::Vst3Descriptor>> {
    if let Some(list) = openpt_vst3_host::cached() {
        return Some(list);
    }
    if !openpt_vst3_host::scan_in_background() {
        return Some(openpt_vst3_host::scan());
    }
    scanning_label(ui);
    None
}

fn scanning_label(ui: &mut Ui) {
    let (done, total) = openpt_vst3_host::scan_progress();
    ui.weak(if total > 0 { format!("Scanning VST3 plug-ins… {done}/{total}") } else { "Scanning VST3 plug-ins…".to_string() });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
}

pub fn plugin_info(id: &str) -> Option<&'static openpt_dsp::PluginInfo> {
    openpt_dsp::plugin_info(id).or_else(|| openpt_vst3_host::plugin_info(id)).or_else(|| openpt_au_host::plugin_info(id))
}

pub(crate) fn send_slot(app: &mut SoundApp, ui: &mut Ui, track: &Track, slot: usize, r: Rect) {
    let t = Tokens::current();
    let id = track.id;
    let snd = track.mixer.sends.get(slot).and_then(Option::as_ref).map(|s| app.shown_send(track, slot, s));
    let compact = r.width() < COMPACT_SLOT;
    let level_r = if compact { r } else { Rect::from_min_max(pos2((r.min.x + 13.0).min(r.max.x), r.min.y), r.max) };
    let route_r = Rect::from_min_max(r.min, pos2((r.min.x + 13.0).min(r.max.x), r.max.y));
    let route_resp = ui.interact(
        match (&snd, compact) {
            (None, _) => r,
            (Some(_), false) => route_r,
            (Some(_), true) => Rect::from_min_size(r.min, vec2(0.0, 0.0)),
        },
        ui.id().with(("snd-route", id.0, slot)),
        if snd.is_some() { Sense::click_and_drag() } else { Sense::click() },
    );
    if snd.is_some() {
        route_resp.dnd_set_drag_payload(SendDrag { track: id, slot });
    }
    let send_mods = click_mods(ui);
    let bypass_click = snd.is_some() && (send_mods.command || send_mods.ctrl);
    if bypass_click && route_resp.clicked() {
        toggle_send_mute(app, id, slot);
    }
    route_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Send {}", (b'A' + slot as u8) as char)));
    let mark = if compact { Mark::Arrow } else { Mark::Letter((b'a' + slot as u8) as char) };
    match &snd {
        Some(s) => {
            let name = route_name(app, &s.target);
            let level = openpt_model::fader_db_to_pos(s.level_db);
            let color = if s.mute { t.mute } else { t.text };
            let faces = if s.mute { t.slot_bypassed } else { t.slot_face };
            used_slot(ui.painter(), r, faces, mark, &name, color, Some(level));
            let which = (b'A' + slot as u8) as char;
            let shown = app.ui.send_window == Some((id, slot));
            let level_resp = ui.interact(level_r, ui.id().with(("send-value", id.0, slot)), Sense::click_and_drag());
            level_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Send {which} level")));
            if shown {
                ui.painter().rect_stroke(r.shrink(0.5), 1.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
            }
            if level_resp.drag_started() && ui.input(|i| i.modifiers.alt) {
                level_resp.dnd_set_drag_payload(SendDrag { track: id, slot });
            }
            let carrying = egui::DragAndDrop::has_payload_of_type::<SendDrag>(ui.ctx());
            if level_resp.clicked() && bypass_click {
                toggle_send_mute(app, id, slot);
            } else if level_resp.clicked() {
                if ui.input(|i| i.modifiers.alt) {
                    let _ = app.run("mix.send_level", json!({"track": id.0, "slot": slot, "db": 0.0}));
                    app.touch_lane(id, send_lane(slot, "level"), 0.0);
                } else {
                    app.ui.send_window = (!shown).then_some((id, slot));
                }
            }
            if level_resp.dragged() && !carrying {
                let (dy, fine) = ui.input(|i| (i.pointer.delta().y, i.modifiers.shift));
                let db = dragged_send_db(s.level_db, dy, fine);
                let _ =
                    app.engine.execute_merged("mix.send_level", &json!({"track": id.0, "slot": slot, "db": db}), &format!("send:{}:{slot}", id.0));
            }
            let _ = level_resp.clone().on_hover_text(format!(
                "Send {which} to {name}: {} dB\nClick for the send window · drag vertically to adjust · Shift-drag for fine control · Alt-click for 0 dB · Ctrl-click to mute · drag the letter to move, Alt-drag to copy · right-click for options",
                db_text(s.level_db)
            ));
            if level_resp.secondary_clicked() {
                app.ui.send_window = Some((id, slot));
            }
        }
        None => empty_slot(ui.painter(), r, ui.rect_contains_pointer(r), mark),
    }
    if egui::DragAndDrop::has_payload_of_type::<SendDrag>(ui.ctx()) {
        let drop = ui.interact(r, ui.id().with(("snd-drop", id.0, slot)), Sense::hover());
        if let Some(src) = drop.dnd_release_payload::<SendDrag>() {
            let copy = click_mods(ui).alt || ui.input(|i| i.modifiers.alt);
            let r = app.run("mix.send_transfer", json!({"from_track": src.track.0, "from": src.slot, "to_track": id.0, "to": slot, "copy": copy}));
            if let Err(e) = r {
                app.ui.status = e;
            }
        }
        if drop.dnd_hover_payload::<SendDrag>().is_some() {
            ui.painter().rect_stroke(r, 2.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
        }
    }
    let skip_menu = bypass_click && route_resp.clicked();
    if let Some(send) = snd.as_ref().filter(|_| !skip_menu) {
        egui::Popup::menu(&route_resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_min_width(250.0);
            ui.horizontal(|ui| {
                ui.strong(format!("Send {}", (b'A' + slot as u8) as char));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(route_name(app, &send.target)).color(Tokens::current().counter_text));
                });
            });
            ui.label(egui::RichText::new(t!("DESTINATION")).size(8.0).color(Tokens::current().text_dim));
            send_route_menu(app, ui, id, slot, Some(&send.target));
            ui.separator();
            let resp = ui.button(t!("Remove send")).on_hover_text(t!("Alt+Shift: on every selected track · Alt: on every track"));
            if resp.clicked() {
                let tracks: Vec<u64> = scoped_tracks(app, ui, id).into_iter().map(|t| t.0).collect();
                if let Err(e) = app.run("mix.send_remove", json!({"tracks": tracks, "slot": slot})) {
                    app.ui.status = e;
                }
                ui.close();
            }
        });
    } else if snd.is_none() {
        egui::Popup::menu(&route_resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_min_width(250.0);
            ui.strong(format!("Send {} · Choose destination", (b'A' + slot as u8) as char));
            send_route_menu(app, ui, id, slot, None);
        });
    }
}

pub(crate) fn clear_clips_on_click(app: &mut SoundApp, ui: &Ui, r: Rect, key: (&str, u64)) {
    if ui.interact(r, ui.id().with(key), Sense::click()).on_hover_text(t!("Click to clear all clip indicators (Alt+C)")).clicked() {
        let _ = app.run("track.clear_clip_indicators", json!({}));
    }
}

fn send_lane(slot: usize, what: &str) -> String {
    format!("send_{}_{what}", char::from(b'a' + slot as u8))
}

fn toggle_send_mute(app: &mut SoundApp, id: TrackId, slot: usize) {
    let shown = app.engine.session().track(id).and_then(|t| Some(app.shown_send(t, slot, t.mixer.sends.get(slot)?.as_ref()?)));
    let mute = !shown.is_some_and(|s| s.mute);
    let _ = app.run("mix.send_level", json!({"track": id.0, "slot": slot, "mute": mute}));
    app.touch_lane(id, send_lane(slot, "mute"), f32::from(u8::from(mute)));
}

pub(crate) fn send_window(app: &mut SoundApp, ctx: &egui::Context) {
    let busy_id = egui::Id::new("send_window_escape");
    let busy = ctx.data(|d| d.get_temp(busy_id)).unwrap_or(false) || app.modal_open() || app.ui.show_search;
    if !busy && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.ui.send_window = None;
    }
    send_window_contents(app, ctx);
    let busy = egui::Popup::is_any_open(ctx) || ctx.text_edit_focused();
    ctx.data_mut(|d| d.insert_temp(busy_id, busy));
}

fn send_window_contents(app: &mut SoundApp, ctx: &egui::Context) {
    let Some((id, slot)) = app.ui.send_window else { return };
    let Some((name, send)) =
        app.engine.session().track(id).and_then(|t| Some((t.name.clone(), app.shown_send(t, slot, t.mixer.sends.get(slot)?.as_ref()?))))
    else {
        app.ui.send_window = None;
        return;
    };
    let t = Tokens::current();
    let mut open = true;
    egui::Window::new(format!("{name} · Send {}", (b'A' + slot as u8) as char))
        .id(egui::Id::new("send_window"))
        .open(&mut open)
        .auto_sized()
        .collapsible(false)
        .default_pos(ctx.pointer_latest_pos().map_or(pos2(200.0, 200.0), |p| p + vec2(24.0, -160.0)))
        .fit_screen(ctx)
        .show(ctx, |ui| {
            ui.set_width(150.0);
            ui.vertical_centered(|ui| {
                let (dr, dresp) = ui.allocate_exact_size(vec2(140.0, 18.0), Sense::click());
                dresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Send destination"));
                ui.painter().rect_filled(dr, 2.0, t.counter_bg);
                ui.painter().with_clip_rect(dr.shrink(2.0)).text(
                    dr.center(),
                    Align2::CENTER_CENTER,
                    route_name(app, &send.target),
                    regular(10.0),
                    t.counter_text,
                );
                egui::Popup::menu(&dresp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    ui.set_min_width(250.0);
                    send_route_menu(app, ui, id, slot, Some(&send.target));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(((ui.available_width() - 104.0) / 2.0).max(0.0));
                    if text_toggle(ui, vec2(36.0, 18.0), t!("PRE"), send.pre_fader, t.accent, "Pre-fader").clicked() {
                        let _ = run_scoped(app, ui, "mix.send_level", json!({"track": id.0, "slot": slot, "pre_fader": !send.pre_fader}));
                    }
                    if text_toggle(ui, vec2(22.0, 18.0), "M", send.mute, t.mute, "Mute send").clicked() {
                        let _ = run_scoped(app, ui, "mix.send_level", json!({"track": id.0, "slot": slot, "mute": !send.mute}));
                        app.touch_lane(id, send_lane(slot, "mute"), f32::from(u8::from(!send.mute)));
                    }
                    if text_toggle(ui, vec2(36.0, 18.0), t!("FMP"), send.follow_main_pan, t.accent, "Follow Main Pan").clicked() {
                        let _ = run_scoped(app, ui, "mix.send_level", json!({"track": id.0, "slot": slot, "follow_main_pan": !send.follow_main_pan}));
                    }
                });
                let mut pan = send.pan;
                ui.add_enabled_ui(!send.follow_main_pan, |ui| pan_knob(ui, 32.0, &mut pan, "Send pan (drag; double-click centres)"));
                if (pan - send.pan).abs() > f32::EPSILON {
                    let _ = app.engine.execute_merged(
                        "mix.send_level",
                        &json!({"track": id.0, "slot": slot, "pan": pan}),
                        &format!("send-pan:{}:{slot}", id.0),
                    );
                }
                ui.label(egui::RichText::new(pan_text(send.pan)).color(t.counter_text).small());
                let (fr, fresp) = ui.allocate_exact_size(vec2(56.0, 220.0), Sense::hover());
                fresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, "Send level"));
                if let Some(db) = fader(ui, fr, send.level_db, ui.id().with("send_fader")) {
                    let _ = app.engine.execute_merged(
                        "mix.send_level",
                        &json!({"track": id.0, "slot": slot, "db": db}),
                        &format!("send:{}:{slot}", id.0),
                    );
                    app.touch_lane(id, send_lane(slot, "level"), db);
                }
                ui.interact(fr, ui.id().with("send_fader"), Sense::click_and_drag()).context_menu(|ui| send_options_menu(app, ui, id, slot, &send));
                let (rr, _) = ui.allocate_exact_size(vec2(64.0, 15.0), Sense::hover());
                ui.painter().rect_filled(rr, 1.0, t.counter_bg);
                let shown = db_text(send.level_db);
                let (_, typed) = editable_readout(ui, rr, ui.id().with("send_level_value"), &shown, &format!("{:.1}", send.level_db), parse_db, 0.0);
                if let Some(db) = typed {
                    let _ = app.run("mix.send_level", json!({"track": id.0, "slot": slot, "db": db}));
                    app.touch_lane(id, send_lane(slot, "level"), db);
                }
            });
        });
    if !open {
        app.ui.send_window = None;
    }
}

fn send_options_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId, slot: usize, send: &openpt_model::SendSlot) {
    ui.set_min_width(230.0);
    ui.strong(format!("Send {} · {}", (b'A' + slot as u8) as char, route_name(app, &send.target)));
    crate::midi_learn::menu_items(app, ui, &openpt_model::LearnTarget::SendLevel { track: id, slot });
    if let Route::Bus(bus) = send.target
        && let Some(aux) =
            app.engine.session().tracks.iter().find(|t| t.kind == TrackKind::Aux && t.mixer.input == Route::Bus(bus)).map(|t| (t.id, t.name.clone()))
        && ui.button(t!("Rename bus…")).clicked()
    {
        app.dialogs.open_rename_track(aux.0, &aux.1);
        ui.close();
    }
}

pub(crate) fn dragged_send_db(db: f32, dy: f32, fine: bool) -> f32 {
    let per_point = if fine { 0.0004 } else { 0.003 };
    openpt_model::fader_pos_to_db(openpt_model::fader_db_to_pos(db) - dy * per_point)
}

fn editable_readout(
    ui: &mut Ui,
    r: Rect,
    id: egui::Id,
    display: &str,
    edit_initial: &str,
    parse: fn(&str) -> Option<f32>,
    reset: f32,
) -> (Option<egui::Response>, Option<f32>) {
    let t = Tokens::current();
    let active_id = id.with("active");
    let text_id = id.with("text");
    let mut active: bool = ui.data(|d| d.get_temp(active_id)).unwrap_or(false);
    let mut started = false;
    let mut response = None;
    let mut value = None;
    if !active {
        let resp = ui.interact(r, id, Sense::click_and_drag());
        let alt = ui.input(|i| i.modifiers.alt);
        if resp.clicked() && alt {
            value = Some(reset);
        }
        if resp.clicked() && !alt && !resp.double_clicked() {
            active = true;
            started = true;
            ui.data_mut(|d| d.insert_temp(text_id, edit_initial.to_string()));
        } else {
            ui.painter().with_clip_rect(r).text(r.center(), Align2::CENTER_CENTER, display, regular(9.0), t.counter_text);
        }
        response = Some(resp);
    }
    if active {
        let mut text: String = ui.data(|d| d.get_temp(text_id)).unwrap_or_else(|| edit_initial.to_string());
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r));
        child.visuals_mut().override_text_color = Some(t.counter_text);
        let edit = egui::TextEdit::singleline(&mut text)
            .id(id.with("editor"))
            .frame(egui::Frame::NONE)
            .horizontal_align(egui::Align::Center)
            .font(regular(9.0))
            .desired_width(r.width());
        let edit_resp = child.add_sized(r.size(), edit);
        if started {
            edit_resp.request_focus();
        }
        let (enter, escape) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if escape {
            active = false;
        } else if (enter && edit_resp.has_focus()) || edit_resp.lost_focus() {
            if let Some(parsed) = parse(&text) {
                value = Some(parsed);
                active = false;
            } else if edit_resp.lost_focus() {
                active = false;
            }
        } else if !started && !edit_resp.has_focus() {
            active = false;
        }
        ui.data_mut(|d| d.insert_temp(text_id, text));
    }
    ui.data_mut(|d| d.insert_temp(active_id, active));
    (response, value)
}

fn parse_db(text: &str) -> Option<f32> {
    let cleaned = text.trim().to_ascii_lowercase().replace("db", "").replace(',', ".");
    if matches!(cleaned.trim(), "-inf" | "-infinity" | "off") {
        return Some(-144.0);
    }
    cleaned.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(-144.0, 12.0))
}

fn parse_pan(text: &str) -> Option<f32> {
    let cleaned = text.trim().to_ascii_lowercase().replace(',', ".");
    let (sign, number) = if let Some(v) = cleaned.strip_prefix('<').or_else(|| cleaned.strip_prefix('l')) {
        (-1.0, v)
    } else if let Some(v) = cleaned.strip_suffix('>').or_else(|| cleaned.strip_prefix('r')) {
        (1.0, v)
    } else {
        (1.0, cleaned.as_str())
    };
    let raw = number.trim().parse::<f32>().ok()? * sign;
    let value = if number.contains('.') && raw.abs() <= 1.0 { raw } else { raw / 100.0 };
    value.is_finite().then_some(value.clamp(-1.0, 1.0))
}

fn send_route_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId, slot: usize, current: Option<&Route>) {
    let busses: Vec<_> = app.engine.session().busses_in_track_order().into_iter().cloned().collect();
    let search = MenuSearch::show(ui, egui::Id::new(("send-bus-search", id.0, slot)), "Search buses…");
    let visible: Vec<_> = busses.iter().filter(|bus| search.matches(&bus.name)).collect();
    let picked = search.rows(ui, visible.len(), 260.0, |ui, i, highlighted| {
        let current = matches!(current, Some(Route::Bus(bus_id)) if *bus_id == visible[i].id);
        menu_row(ui, highlighted || (current && !search.typing()), &visible[i].name)
    });
    if let Some(i) = picked {
        let _ = run_scoped(app, ui, "mix.send", json!({"track": id.0, "slot": slot, "bus": visible[i].name}));
        ui.close();
    }
    ui.separator();
    if ui.button(t!("new bus...")).clicked() {
        let mut n = busses.len() + 1;
        while busses.iter().any(|bus| bus.name == format!("Bus {n}")) || app.engine.session().track_by_name(&format!("Bus {n}")).is_some() {
            n += 1;
        }
        let _ = run_scoped(app, ui, "mix.send", json!({"track": id.0, "slot": slot, "bus": format!("Bus {n}")}));
        ui.close();
    }
    if ui.button(t!("new track...")).clicked() {
        new_aux(app, ui, id, Some(slot));
    }
    track_menu(app, ui, id, Some(slot));
}

fn track_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId, send_slot: Option<usize>) {
    let targets: Vec<(u64, String)> = app
        .engine
        .session()
        .tracks
        .iter()
        .filter(|t| t.id != id && !matches!(t.kind, TrackKind::Master | TrackKind::Vca | TrackKind::Video))
        .map(|t| (t.id.0, t.name.clone()))
        .collect();
    ui.add_enabled_ui(!targets.is_empty(), |ui| {
        ui.menu_button("track", |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let max_h = (ui.ctx().content_rect().height() - 80.0).max(160.0);
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                for (dest, name) in &targets {
                    if ui.button(name).clicked() {
                        let tracks: Vec<u64> = scoped_tracks(app, ui, id).into_iter().map(|t| t.0).filter(|t| t != dest).collect();
                        let mut p = json!({"tracks": tracks, "dest": dest});
                        if let Some(k) = send_slot {
                            p["send_slot"] = json!(k);
                        }
                        if let Err(e) = app.run("mix.route_to_track", p) {
                            app.ui.status = e;
                        }
                        ui.close();
                    }
                }
            });
        });
    });
}
fn new_aux(app: &mut SoundApp, ui: &Ui, id: TrackId, send_slot: Option<usize>) {
    let s = app.engine.session();
    let mut tracks = scoped_tracks(app, ui, id);
    if tracks.len() == 1 && s.edit.selected_tracks.contains(&id) {
        tracks = s.edit.selected_tracks.clone();
    }
    let mut p = json!({"tracks": tracks.iter().map(|t| t.0).collect::<Vec<_>>()});
    if let Some(k) = send_slot {
        p["send_slot"] = json!(k);
    }
    if let Err(e) = app.run("mix.route_to_new_aux", p) {
        app.ui.status = e;
    }
    ui.close();
}

fn route_pick(app: &mut SoundApp, ui: &Ui, cmd: &str, key: &str, id: TrackId, value: &str) {
    let m = click_mods(ui);
    if m.alt && m.command {
        let s = app.engine.session();
        let from = s.track_index(id).unwrap_or(0);
        let tracks: Vec<u64> = scoped_tracks(app, ui, id)
            .into_iter()
            .filter(|t| {
                s.track_index(*t).is_some_and(|i| i >= from) && s.track(*t).is_some_and(|x| x.kind.has_playlist() || x.kind == TrackKind::Aux)
            })
            .map(|t| t.0)
            .collect();
        if let Err(e) = app.run(cmd, json!({"tracks": tracks, key: value, "cascade": true})) {
            app.ui.status = e;
        }
        return;
    }
    if let Err(e) = run_scoped(app, ui, cmd, json!({"track": id.0, key: value})) {
        app.ui.status = e;
    }
}

pub(crate) fn route_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId, input: bool) {
    if input && app.engine.session().track(id).is_some_and(|t| t.kind.is_midi()) {
        midi_input_menu(app, ui, id);
        return;
    }
    let key = if input { "input" } else { "output" };
    let cmd = if input { "track.input" } else { "track.output" };
    if ui.button(if input { "no input" } else { "no output" }).clicked() {
        let _ = run_scoped(app, ui, cmd, json!({"track": id.0, key: "none"}));
        ui.close();
    }
    let main_name = app.engine.session().outputs.first().map_or_else(|| "Out 1-2".to_string(), |o| o.name.clone());
    if !input && ui.button(main_name).clicked() {
        let _ = run_scoped(app, ui, cmd, json!({"track": id.0, key: "main"}));
        ui.close();
    }
    if input {
        let paths: Vec<String> = app.engine.session().inputs.iter().map(|p| p.name.clone()).collect();
        for name in paths {
            if ui.button(&name).clicked() {
                route_pick(app, ui, cmd, key, id, &name);
                ui.close();
            }
        }
    } else {
        let outs: Vec<String> = app.engine.session().outputs.iter().skip(1).map(|p| p.name.clone()).collect();
        for name in outs {
            if ui.button(&name).clicked() {
                route_pick(app, ui, cmd, key, id, &name);
                ui.close();
            }
        }
    }
    ui.separator();
    let busses: Vec<String> = app.engine.session().busses_in_track_order().into_iter().map(|b| b.name.clone()).collect();
    ui.strong(t!("Bus"));
    let search = MenuSearch::show(ui, egui::Id::new(("route-bus-search", id.0, input)), "Search buses…");
    let visible: Vec<&String> = busses.iter().filter(|b| search.matches(b)).collect();
    if let Some(i) = search.rows(ui, visible.len(), 420.0, |ui, i, highlighted| menu_row(ui, highlighted, visible[i])) {
        route_pick(app, ui, cmd, key, id, visible[i]);
        ui.close();
    }
    if ui.button(t!("new bus...")).clicked() {
        let mut n = busses.len() + 1;
        while busses.contains(&format!("Bus {n}")) || app.engine.session().track_by_name(&format!("Bus {n}")).is_some() {
            n += 1;
        }
        let _ = run_scoped(app, ui, cmd, json!({"track": id.0, key: format!("Bus {n}")}));
        ui.close();
    }
    if !input && ui.button(t!("new track...")).clicked() {
        new_aux(app, ui, id, None);
    }
    if !input {
        track_menu(app, ui, id, None);
    }
    ui.separator();
    let ctrl = if ui.ctx().os().is_mac() { "Cmd" } else { "Ctrl" };
    ui.label(egui::RichText::new(format!("Alt: all tracks · Alt+Shift: selected · Alt+{ctrl}: cascade")).small().color(Tokens::current().text_dim));
}

#[cfg(test)]
mod tests {
    use super::{dragged_send_db, editable_readout, parse_db, parse_pan};

    #[test]
    fn insert_menus_list_the_channel_variant_that_fits() {
        use super::Fit;
        let all = [
            ("C1 comp Mono", "Waves"),
            ("C1 comp Stereo", "Waves"),
            ("C1 comp Mono/Stereo", "Waves"),
            ("bx_dynEQ V2 Mono", "Plugin Alliance"),
            ("bx_dynEQ V2", "Plugin Alliance"),
            ("Magma StressBox Mono", "Waves"),
            ("Lonely Stereo", "Someone"),
            ("Pro-Q 3", "FabFilter"),
        ];
        let shown = |fit: Fit| {
            let mut v = all.to_vec();
            fit.keep(&mut v, |(n, ven)| (n, ven));
            v.into_iter().map(|(n, _)| n).collect::<Vec<_>>()
        };
        assert_eq!(shown(Fit::MultiMono), ["C1 comp Mono", "bx_dynEQ V2 Mono", "Magma StressBox Mono", "Lonely Stereo", "Pro-Q 3"]);
        assert_eq!(shown(Fit::Stereo), ["C1 comp Stereo", "bx_dynEQ V2", "Magma StressBox Mono", "Lonely Stereo", "Pro-Q 3"]);
        assert_eq!(shown(Fit::Mono), ["C1 comp Mono", "bx_dynEQ V2 Mono", "Magma StressBox Mono", "Lonely Stereo", "Pro-Q 3"]);
        assert_eq!(shown(Fit::Any).len(), all.len());
    }
    use egui::{Event, Modifiers, PointerButton, Rect, pos2, vec2};

    #[test]
    fn typed_db_accepts_console_notation_and_clamps() {
        assert_eq!(parse_db("-6 dB"), Some(-6.0));
        assert_eq!(parse_db("+3,5"), Some(3.5));
        assert_eq!(parse_db("off"), Some(-144.0));
        assert_eq!(parse_db("99"), Some(12.0));
        assert_eq!(parse_db("loud"), None);
    }

    #[test]
    fn typed_pan_accepts_percent_console_and_fractional_values() {
        assert_eq!(parse_pan("-50"), Some(-0.5));
        assert_eq!(parse_pan("<35"), Some(-0.35));
        assert_eq!(parse_pan("35>"), Some(0.35));
        assert_eq!(parse_pan("R25"), Some(0.25));
        assert_eq!(parse_pan("0.5"), Some(0.5));
        assert_eq!(parse_pan("center"), None);
    }

    #[test]
    fn send_drags_follow_the_fader_taper_down_to_minus_infinity() {
        assert!((dragged_send_db(0.0, -10.0, false) - 1.417).abs() < 0.01);
        assert!((dragged_send_db(0.0, -10.0, true) - 0.189).abs() < 0.01);
        assert_eq!(dragged_send_db(0.0, 400.0, false), -144.0);
        let up = dragged_send_db(-144.0, -1.0, false);
        assert!(up > -144.0 && up < -100.0, "one point up leaves −∞ gently, got {up}");
        assert_eq!(dragged_send_db(12.0, -50.0, false), 12.0);
    }

    #[test]
    fn readouts_reset_on_alt_click_and_drop_a_field_that_lost_focus() {
        let ctx = egui::Context::default();
        let r = Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 14.0));
        let click = |mods: Modifiers| {
            let press = |pressed| Event::PointerButton { pos: r.center(), button: PointerButton::Primary, pressed, modifiers: mods };
            vec![Event::ModifiersChanged(mods), Event::PointerMoved(r.center()), press(true), press(false)]
        };
        let mut time = 0.0;
        let mut frame = |events: Vec<Event>, shown: bool| {
            time += 0.5;
            let mut out = (false, None);
            let mut full = ctx.run_ui(egui::RawInput { events, time: Some(time), ..Default::default() }, |ui| {
                if shown {
                    let (resp, value) = editable_readout(ui, r, egui::Id::new("readout"), "-3.0", "-3.0", parse_db, 0.0);
                    out = (resp.is_some(), value);
                }
            });
            full.textures_delta.clear();
            out
        };
        assert_eq!(frame(vec![], true), (true, None));
        assert_eq!(frame(click(Modifiers::ALT), true), (true, Some(0.0)), "Alt-click resets");
        frame(vec![Event::ModifiersChanged(Modifiers::NONE)], true);
        frame(click(Modifiers::NONE), true);
        assert_eq!(frame(vec![], true), (false, None), "a click opens the text field");
        for _ in 0..3 {
            frame(vec![], false);
        }
        frame(vec![], true);
        assert_eq!(frame(vec![], true), (true, None), "hidden, the field lost focus, so the readout is back");
    }
}
