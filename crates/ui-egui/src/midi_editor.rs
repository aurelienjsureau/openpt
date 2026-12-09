use crate::SoundApp;
use crate::theme::{Tokens, bold, regular};
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use openpt_model::{ClipContent, ClipId, Tool};
use openpt_time::TICKS_PER_QUARTER;
use serde_json::json;

const KEY_W: f32 = 48.0;
const ROW_H: f32 = 9.0;
const VEL_H: f32 = 64.0;
const RULER_H: f32 = 18.0;

#[derive(Debug, Clone, Default)]
pub struct MidiEditorState {
    pub selected: Vec<usize>,
    pub drag: Option<NoteDrag>,
    pub scroll: f32,
    pub clip: Option<ClipId>,
    pub band: Option<egui::Pos2>,
    pub draw: Option<(u8, i64)>,
    pub zoom: f32,
    pub hstart: f32,
    pub row_h: f32,
}

#[derive(Debug, Clone)]
pub struct NoteDrag {
    pub index: usize,
    pub resize: bool,
    pub start: egui::Pos2,
    pub dx_ticks: i64,
    pub dy_semi: i64,
}

pub fn target_clip(app: &SoundApp) -> Option<ClipId> {
    let s = app.engine.session();
    for id in &s.edit.selected_clips {
        if let Some((_, c)) = s.find_clip(*id)
            && matches!(c.content, ClipContent::Midi { .. })
        {
            return Some(*id);
        }
    }
    let at = s.edit.selection.start;
    s.tracks
        .iter()
        .filter(|t| s.edit.selected_tracks.contains(&t.id) && t.kind.is_midi())
        .flat_map(|t| t.clips().iter())
        .find(|c| c.range().contains(at) || c.range().overlaps(&s.edit.selection))
        .or_else(|| s.tracks.iter().filter(|t| s.edit.selected_tracks.contains(&t.id) && t.kind.is_midi()).flat_map(|t| t.clips().iter()).next())
        .map(|c| c.id)
}

fn is_black(p: i32) -> bool {
    matches!(p.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

pub fn show(app: &mut SoundApp, ui: &mut Ui) {
    ui.take_available_space();
    let t = Tokens::current();
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.panel_bg);
    let header = Rect::from_min_size(full.min, vec2(full.width(), 22.0));
    ui.painter().rect_filled(header, 0.0, t.panel_bg2);
    ui.painter().text(pos2(header.min.x + 8.0, header.center().y), Align2::LEFT_CENTER, t!("MIDI EDITOR"), bold(11.5), t.header_text);
    let Some(cid) = target_clip(app) else {
        let track = {
            let s = app.engine.session();
            s.tracks.iter().find(|t| t.kind.is_midi() && s.edit.selected_tracks.contains(&t.id)).map(|t| (t.id, t.name.clone()))
        };
        let any_midi = app.engine.session().tracks.iter().any(|t| t.kind.is_midi());
        let msg = match &track {
            Some((_, name)) => format!("Click here to add a MIDI clip to {name} (over the selection, or one bar), or draw one with the Pencil."),
            None if any_midi => "Select a MIDI clip to edit its notes, or a MIDI or Instrument track to add one (or draw it with the Pencil).".into(),
            None => "No MIDI track yet: add an Instrument or MIDI track (Track › New…), then click here or draw a clip with the Pencil.".into(),
        };
        ui.painter().text(full.center(), Align2::CENTER_CENTER, msg, regular(13.0), t.text_dim);
        let body = Rect::from_min_max(pos2(full.min.x, header.max.y), full.max);
        if let Some((id, _)) = track
            && ui.interact(body, ui.id().with("new_clip"), Sense::click()).clicked()
        {
            let sel = app.engine.session().edit.selection;
            if let Ok(v) = app.run("midi.new_clip", json!({"track": id.0, "start": sel.start, "end": sel.end})) {
                let _ = app.run("edit.select", json!({"clips": [v["clip"]]}));
            }
        }
        return;
    };
    let Some((track, clip)) = app.engine.session().find_clip(cid).map(|(t, c)| (t, c.clone())) else { return };
    let ClipContent::Midi { sequence } = &clip.content else { return };
    let track_color = app.engine.session().track(track).map_or([120, 120, 200], |t| t.color);
    ui.painter().text(
        pos2(header.min.x + 110.0, header.center().y),
        Align2::LEFT_CENTER,
        format!(
            "{} · {} notes · {} selected · Ctrl+wheel: zoom · Shift+wheel: scroll · Alt+wheel: row height",
            clip.name,
            sequence.notes.len(),
            app.midi.selected.len()
        ),
        regular(11.0),
        t.text_dim,
    );
    let grid_ticks = match app.engine.session().edit.grid {
        openpt_time::GridValue::Note { value, dotted, triplet } => {
            let mut g = value.ticks();
            if dotted {
                g = g * 3 / 2;
            }
            if triplet {
                g = g * 2 / 3;
            }
            g.max(1)
        }
        _ => TICKS_PER_QUARTER / 4,
    };
    let bar = Rect::from_min_max(pos2(header.max.x - 430.0, header.min.y + 1.0), pos2(header.max.x - 6.0, header.max.y - 1.0));
    let mut tb = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)));
    tb.spacing_mut().item_spacing.x = 4.0;
    let mut op: Option<(&str, serde_json::Value)> = None;
    let mut zoom_btn = 0.0f32;
    if tb.small_button("+").on_hover_text(t!("Zoom in")).clicked() {
        zoom_btn = 2.0;
    }
    if tb.small_button("−").on_hover_text(t!("Zoom out")).clicked() {
        zoom_btn = 0.5;
    }
    if tb.small_button(t!("Fit")).on_hover_text(t!("Show the whole clip")).clicked() {
        app.midi.zoom = 0.0;
        app.midi.hstart = 0.0;
    }
    tb.separator();
    if tb.small_button(t!("Legato")).clicked() {
        op = Some(("event.change_duration", json!({"legato": 0})));
    }
    if tb.small_button(t!("Vel −10")).clicked() {
        op = Some(("event.change_velocity", json!({"add": -10})));
    }
    if tb.small_button(t!("Vel +10")).clicked() {
        op = Some(("event.change_velocity", json!({"add": 10})));
    }
    if tb.small_button(t!("Quantize")).on_hover_text(t!("Quantize to the grid")).clicked() {
        op = Some(("event.quantize", json!({"grid": grid_ticks, "strength": 100})));
    }
    if let Some((id, mut p)) = op {
        p["clips"] = json!([cid.0]);
        let _ = app.run(id, p);
    }
    let s = app.engine.session_arc();
    let sr = s.sample_rate;
    let base_tick = s.tempo.samples_to_ticks(clip.start, sr);
    let len_ticks = (s.tempo.samples_to_ticks(clip.end(), sr) - base_tick).max(1);
    let ruler = Rect::from_min_max(pos2(full.min.x + KEY_W, header.max.y), pos2(full.max.x - 4.0, header.max.y + RULER_H));
    let roll = Rect::from_min_max(pos2(full.min.x + KEY_W, ruler.max.y), pos2(full.max.x - 4.0, full.max.y - VEL_H - 4.0));
    let mut rh = if app.midi.row_h > 0.0 { app.midi.row_h } else { ROW_H };
    let keys = Rect::from_min_max(pos2(full.min.x, roll.min.y), pos2(roll.min.x, roll.max.y));
    let vel = Rect::from_min_max(pos2(roll.min.x, roll.max.y + 4.0), pos2(roll.max.x, full.max.y - 2.0));
    let ph_tick = s.tempo.samples_to_ticks(app.position(), sr) - base_tick;
    if app.midi.clip != Some(cid) {
        let tpbar = s.tempo.meter_at_tick(base_tick).ticks_per_bar().max(1);
        if len_ticks > tpbar * 32 {
            app.midi.zoom = (tpbar * 8) as f32;
            let at = ph_tick.clamp(0, len_ticks);
            app.midi.hstart = ((base_tick + at).div_euclid(tpbar) * tpbar - base_tick).max(0) as f32;
        } else {
            app.midi.zoom = 0.0;
            app.midi.hstart = 0.0;
        }
    }
    let (zd, sd, alt, hover) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.modifiers.alt, i.pointer.hover_pos()));
    let over = ui.rect_contains_pointer(roll) || ui.rect_contains_pointer(ruler);
    if over && alt && sd.y != 0.0 {
        rh = (rh * (1.0 + sd.y * 0.004)).clamp(5.0, 28.0);
        app.midi.row_h = rh;
    }
    let rows = (roll.height() / rh).floor() as i32;
    if app.midi.clip != Some(cid) {
        let hi = sequence.notes.iter().map(|n| i32::from(n.pitch)).max().unwrap_or(72);
        let lo = sequence.notes.iter().map(|n| i32::from(n.pitch)).min().unwrap_or(48);
        app.midi.scroll = (127 - (hi + lo) / 2 - rows / 2) as f32 * rh;
        app.midi.clip = Some(cid);
    }
    if over && !alt {
        app.midi.scroll -= sd.y;
    }
    let span = len_ticks as f32;
    let min_view = (TICKS_PER_QUARTER as f32).min(span);
    let mut view = if app.midi.zoom > 0.0 { app.midi.zoom.min(span) } else { span };
    let mut hstart = app.midi.hstart;
    let anchor_x = hover.filter(|_| over).map_or(roll.center().x, |p| p.x);
    let zf = if over && zd != 1.0 {
        zd
    } else if zoom_btn != 0.0 {
        zoom_btn
    } else {
        1.0
    };
    if zf != 1.0 {
        let frac = ((anchor_x - roll.min.x) / roll.width()).clamp(0.0, 1.0);
        let anchor = hstart + frac * view;
        view = (view / zf).clamp(min_view, span);
        hstart = anchor - frac * view;
    }
    if over && sd.x != 0.0 {
        hstart -= sd.x * view / roll.width();
    }
    let phf = ph_tick as f32;
    if app.engine.transport.playing && (0.0..=span).contains(&phf) && (phf < hstart || phf > hstart + view) {
        hstart = phf - view * 0.05;
    }
    hstart = hstart.clamp(0.0, (span - view).max(0.0));
    app.midi.zoom = if view >= span { 0.0 } else { view };
    app.midi.hstart = hstart;
    app.midi.scroll = app.midi.scroll.clamp(0.0, (128.0 * rh - roll.height()).max(0.0));
    let scroll = app.midi.scroll;
    let px_per_tick = roll.width() / view;
    let x_of = |tick: i64| roll.min.x + (tick as f32 - hstart) * px_per_tick;
    let tick_at = |x: f32| (x - roll.min.x) / px_per_tick + hstart;
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("openpt-midi-roll"), (roll, hstart, px_per_tick, scroll, rh)));
    let y_of = |pitch: i32| roll.min.y + (127 - pitch) as f32 * rh - scroll;
    let pitch_at = |y: f32| 127 - ((y - roll.min.y + scroll) / rh).floor() as i32;
    let painter = ui.painter().with_clip_rect(roll.union(keys));
    let top = pitch_at(roll.min.y);
    for r in 0..=rows + 1 {
        let pitch = top - r;
        let y = y_of(pitch);
        let row = Rect::from_min_size(pos2(roll.min.x, y), vec2(roll.width(), rh));
        painter.rect_filled(row, 0.0, if is_black(pitch) { Color32::from_rgb(30, 30, 32) } else { Color32::from_rgb(40, 40, 42) });
        let key = Rect::from_min_size(pos2(keys.min.x, y), vec2(KEY_W - 2.0, rh - 1.0));
        painter.rect_filled(key, 1.0, if is_black(pitch) { Color32::from_rgb(20, 20, 20) } else { Color32::from_rgb(225, 225, 225) });
        if pitch.rem_euclid(12) == 0 && (0..=127).contains(&pitch) {
            painter.text(
                pos2(key.max.x - 3.0, key.center().y),
                Align2::RIGHT_CENTER,
                openpt_midi::note_name(pitch as u8),
                regular(8.0),
                Color32::from_rgb(40, 40, 40),
            );
            painter.line_segment([pos2(roll.min.x, y + rh), pos2(roll.max.x, y + rh)], Stroke::new(1.0, Color32::from_rgb(64, 64, 68)));
        }
    }
    let kresp = ui.interact(keys, ui.id().with(("piano_keys", cid.0)), Sense::click_and_drag());
    let is_down = (kresp.clicked() || kresp.dragged()) && ui.input(|i| i.pointer.primary_down());
    let current_pitch = if is_down && let Some(p) = kresp.interact_pointer_pos() {
        let pitch = pitch_at(p.y);
        if (0..=127).contains(&pitch) { Some(pitch as u8) } else { None }
    } else {
        None
    };

    let pkid = ui.id().with(("piano_audition_pitch", cid.0));
    let prev_pitch: Option<u8> = ui.data(|d| d.get_temp(pkid));
    if prev_pitch != current_pitch {
        if let Some(old) = prev_pitch
            && let Some(pl) = &app.player
        {
            pl.midi_input.push(openpt_midi::LiveMidiEvent::note_off(0, old, 0));
        }
        if let Some(new_p) = current_pitch
            && let Some(pl) = &app.player
        {
            pl.midi_input.push(openpt_midi::LiveMidiEvent::note_on(0, new_p, 100));
        }
        ui.data_mut(|d| d.insert_temp(pkid, current_pitch));
    }
    if let Some(pp) = current_pitch {
        let key = Rect::from_min_size(pos2(keys.min.x, y_of(i32::from(pp))), vec2(KEY_W - 2.0, rh - 1.0));
        painter.rect_filled(key, 1.0, Color32::from_rgb(120, 170, 255));
    }
    let tm = &s.tempo;
    let v0 = base_tick + hstart as i64;
    let v1 = base_tick + (hstart + view) as i64 + 1;
    let tpbeat = tm.meter_at_tick(v0).ticks_per_beat();
    if grid_ticks as f32 * px_per_tick >= 6.0 {
        let mut a = v0.div_euclid(grid_ticks) * grid_ticks;
        while a <= v1 {
            let x = x_of(a - base_tick);
            painter.line_segment([pos2(x, roll.min.y), pos2(x, roll.max.y)], Stroke::new(1.0, Color32::from_rgb(48, 48, 52)));
            a += grid_ticks;
        }
    }
    if tpbeat as f32 * px_per_tick >= 6.0 {
        let mut a = v0.div_euclid(tpbeat) * tpbeat;
        while a <= v1 {
            let x = x_of(a - base_tick);
            painter.line_segment([pos2(x, roll.min.y), pos2(x, roll.max.y)], Stroke::new(1.0, Color32::from_rgb(62, 62, 68)));
            a += tpbeat;
        }
    }
    ui.painter().rect_filled(ruler, 0.0, t.panel_bg2);
    let rp = ui.painter().with_clip_rect(ruler);
    let b0 = tm.bar_beat_at_tick(v0).bar;
    let b1 = tm.bar_beat_at_tick(v1).bar + 1;
    let bar_px = tm.meter_at_tick(v0).ticks_per_bar() as f32 * px_per_tick;
    let mut every = 1i64;
    while bar_px * (every as f32) < 36.0 && every < 4096 {
        every *= 2;
    }
    for b in b0..=b1 {
        let x = x_of(tm.bar_start_tick(b) - base_tick);
        let major = (b - 1).rem_euclid(every) == 0;
        if major || bar_px >= 6.0 {
            painter.line_segment([pos2(x, roll.min.y), pos2(x, roll.max.y)], Stroke::new(1.0, Color32::from_rgb(96, 96, 104)));
        }
        if major {
            rp.line_segment([pos2(x, ruler.min.y + 3.0), pos2(x, ruler.max.y)], Stroke::new(1.0, t.text_dim));
            rp.text(pos2(x + 3.0, ruler.center().y), Align2::LEFT_CENTER, b.to_string(), regular(10.0), t.header_text);
        } else if bar_px >= 4.0 {
            rp.line_segment([pos2(x, ruler.max.y - 5.0), pos2(x, ruler.max.y)], Stroke::new(1.0, t.text_dim));
        }
    }
    {
        let mut used: Vec<u8> = sequence.notes.iter().map(|n| n.pitch).collect();
        used.sort_unstable();
        used.dedup();
        if rh >= 8.0 {
            for pch in used {
                let y = y_of(i32::from(pch));
                let label = match openpt_midi::gm_drum_name(pch) {
                    Some(d) => format!("{} {}", openpt_midi::note_name(pch), d),
                    None => openpt_midi::note_name(pch),
                };
                painter.text(
                    pos2(roll.min.x + 4.0, y + rh * 0.5),
                    Align2::LEFT_CENTER,
                    label,
                    regular((rh - 1.0).min(11.0)),
                    Color32::from_rgb(150, 150, 160),
                );
            }
        }
    }
    let base = egui::Color32::from_rgb(track_color[0], track_color[1], track_color[2]);
    let drag = app.midi.drag.clone();
    for (i, n) in sequence.notes.iter().enumerate() {
        let (mut st, mut ln, mut p) = (n.start, n.length, i32::from(n.pitch));
        if let Some(d) = &drag
            && (d.index == i || (!d.resize && app.midi.selected.contains(&i) && app.midi.selected.contains(&d.index)))
        {
            if d.resize {
                if d.index == i {
                    ln = (ln + d.dx_ticks).max(grid_ticks.min(ln).max(1));
                }
            } else {
                st = (st + d.dx_ticks).max(0);
                p = (p + d.dy_semi as i32).clamp(0, 127);
            }
        }
        let r = Rect::from_min_max(pos2(x_of(st), y_of(p) + 1.0), pos2(x_of(st + ln).max(x_of(st) + 4.0), y_of(p) + rh - 1.0));
        let sel = app.midi.selected.contains(&i);
        let k = 0.45 + 0.55 * f32::from(n.velocity) / 127.0;
        let fill = if sel {
            Color32::WHITE
        } else {
            Color32::from_rgb((f32::from(base.r()) * k) as u8, (f32::from(base.g()) * k) as u8, (f32::from(base.b()) * k) as u8)
        };
        painter.rect(r, 2.0, fill, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
    }
    if (0.0..=span).contains(&phf) {
        let x = x_of(ph_tick);
        if x >= roll.min.x && x <= roll.max.x {
            let col = Color32::from_rgb(235, 70, 60);
            painter.line_segment([pos2(x, roll.min.y), pos2(x, roll.max.y)], Stroke::new(1.5, col));
            ui.painter().with_clip_rect(ruler).line_segment([pos2(x, ruler.min.y), pos2(x, ruler.max.y)], Stroke::new(2.0, col));
        }
    }
    if app.engine.transport.playing {
        ui.ctx().request_repaint();
    }
    let resp = ui.interact(roll, ui.id().with(("roll", cid.0)), Sense::click_and_drag());
    let hit = |pos: egui::Pos2| -> Option<(usize, bool)> {
        sequence.notes.iter().enumerate().rev().find_map(|(i, n)| {
            let r = Rect::from_min_max(
                pos2(x_of(n.start), y_of(i32::from(n.pitch))),
                pos2(x_of(n.start + n.length).max(x_of(n.start) + 8.0), y_of(i32::from(n.pitch)) + rh),
            );
            r.contains(pos).then_some((i, pos.x > r.max.x - 5.0))
        })
    };
    let snap = |tk: f32| -> i64 { ((tk / grid_ticks as f32).round() as i64) * grid_ticks };
    if resp.drag_started()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let p = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
        if let Some((i, edge)) = hit(p) {
            if !app.midi.selected.contains(&i) {
                app.midi.selected = vec![i];
            }
            app.midi.drag = Some(NoteDrag { index: i, resize: edge, start: p, dx_ticks: 0, dy_semi: 0 });
        } else if s.edit.tool == Tool::Pencil {
            let start = ((tick_at(p.x)) as i64 / grid_ticks) * grid_ticks;
            app.midi.draw = Some((pitch_at(p.y).clamp(0, 127) as u8, start.max(0)));
        } else {
            app.midi.band = Some(p);
        }
    }
    if let Some((pitch, start)) = app.midi.draw
        && let Some(p) = ui.ctx().pointer_latest_pos()
    {
        let end = (snap(tick_at(p.x))).max(start + grid_ticks);
        let r = Rect::from_min_max(pos2(x_of(start), y_of(i32::from(pitch))), pos2(x_of(end), y_of(i32::from(pitch)) + rh));
        painter.rect(r, 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 120), Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
        if resp.drag_stopped() {
            app.midi.draw = None;
            if let Some(pl) = &app.player {
                pl.midi_input.push(openpt_midi::LiveMidiEvent::note_on(0, pitch, 100));
                pl.midi_input.push(openpt_midi::LiveMidiEvent::note_off(0, pitch, 0));
            }
            let _ =
                app.run("midi.note_add", json!({"clip": cid.0, "pitch": pitch, "start_ticks": start, "length_ticks": end - start, "velocity": 100}));
        }
    }
    if let (Some(a), Some(b)) = (app.midi.band, ui.ctx().pointer_latest_pos()) {
        let band = Rect::from_two_pos(a, b);
        ui.painter().rect(
            band,
            0.0,
            Color32::from_rgba_unmultiplied(120, 170, 255, 40),
            Stroke::new(1.0, Color32::from_rgb(120, 170, 255)),
            StrokeKind::Inside,
        );
        if resp.drag_stopped() {
            app.midi.selected = sequence
                .notes
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    let r = Rect::from_min_max(
                        pos2(x_of(n.start), y_of(i32::from(n.pitch))),
                        pos2(x_of(n.start + n.length), y_of(i32::from(n.pitch)) + rh),
                    );
                    r.intersects(band)
                })
                .map(|(i, _)| i)
                .collect();
            app.midi.band = None;
        }
    }
    if resp.dragged()
        && let (Some(d), Some(p)) = (&mut app.midi.drag, resp.interact_pointer_pos())
    {
        d.dx_ticks = snap((p.x - d.start.x) / px_per_tick);
        d.dy_semi = -((p.y - d.start.y) / rh).round() as i64;
    }
    if resp.drag_stopped()
        && let Some(d) = app.midi.drag.take()
    {
        if d.resize {
            if let Some(n) = sequence.notes.get(d.index) {
                let _ = app.run("midi.note_edit", json!({"clip": cid.0, "index": d.index, "length_ticks": (n.length + d.dx_ticks).max(1)}));
            }
        } else if d.dx_ticks != 0 || d.dy_semi != 0 {
            let _ = app.run("midi.notes_move", json!({"clip": cid.0, "indices": app.midi.selected, "ticks": d.dx_ticks, "semitones": d.dy_semi}));
            app.midi.selected.clear();
        }
    }
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        match hit(p) {
            Some((i, _)) => {
                if ui.input(|x| x.modifiers.shift) {
                    if !app.midi.selected.contains(&i) {
                        app.midi.selected.push(i);
                    }
                } else {
                    app.midi.selected = vec![i];
                }
                if let Some(n) = sequence.notes.get(i)
                    && let Some(pl) = &app.player
                {
                    pl.midi_input.push(openpt_midi::LiveMidiEvent::note_on(0, n.pitch, n.velocity));
                    pl.midi_input.push(openpt_midi::LiveMidiEvent::note_off(0, n.pitch, 0));
                }
            }
            None if s.edit.tool == Tool::Pencil => {
                let pitch = pitch_at(p.y).clamp(0, 127);
                let start = ((tick_at(p.x)) as i64 / grid_ticks) * grid_ticks;
                if let Some(pl) = &app.player {
                    pl.midi_input.push(openpt_midi::LiveMidiEvent::note_on(0, pitch as u8, 100));
                    pl.midi_input.push(openpt_midi::LiveMidiEvent::note_off(0, pitch as u8, 0));
                }
                let _ = app.run(
                    "midi.note_add",
                    json!({"clip": cid.0, "pitch": pitch, "start_ticks": start.max(0), "length_ticks": grid_ticks, "velocity": 100}),
                );
                app.midi.selected.clear();
            }
            None => app.midi.selected.clear(),
        }
    }
    if ui.rect_contains_pointer(roll) && !ui.ctx().egui_wants_keyboard_input() {
        let (all, up, down, left, right, shift) = ui.input(|i| {
            let arrows = !i.modifiers.alt && !i.modifiers.command && !i.modifiers.ctrl;
            (
                i.modifiers.command && i.key_pressed(egui::Key::A),
                arrows && i.key_pressed(egui::Key::ArrowUp),
                arrows && i.key_pressed(egui::Key::ArrowDown),
                arrows && !i.modifiers.shift && i.key_pressed(egui::Key::ArrowLeft),
                arrows && !i.modifiers.shift && i.key_pressed(egui::Key::ArrowRight),
                i.modifiers.shift,
            )
        });
        if all {
            app.midi.selected = (0..sequence.notes.len()).collect();
        }
        let semi = if up {
            1
        } else if down {
            -1
        } else {
            0
        } * if shift { 12 } else { 1 };
        let ticks = if right {
            grid_ticks
        } else if left {
            -grid_ticks
        } else {
            0
        };
        if (semi != 0 || ticks != 0) && !app.midi.selected.is_empty() {
            let _ = app.run("midi.notes_move", json!({"clip": cid.0, "indices": app.midi.selected, "ticks": ticks, "semitones": semi}));
        }
    }
    if !app.midi.selected.is_empty()
        && !ui.ctx().egui_wants_keyboard_input()
        && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
    {
        let _ = app.run("midi.note_delete", json!({"clip": cid.0, "indices": app.midi.selected}));
        app.midi.selected.clear();
    }
    ui.painter().rect_filled(vel, 0.0, Color32::from_rgb(28, 28, 30));
    ui.painter().text(pos2(full.min.x + 6.0, vel.center().y), Align2::LEFT_CENTER, t!("Velocity"), regular(10.0), t.text_dim);
    let vresp = ui.interact(vel, ui.id().with(("vel", cid.0)), Sense::click_and_drag());
    for (i, n) in sequence.notes.iter().enumerate() {
        let x = x_of(n.start);
        let h = (vel.height() - 4.0) * f32::from(n.velocity) / 127.0;
        let col = if app.midi.selected.contains(&i) { Color32::WHITE } else { base };
        ui.painter().line_segment([pos2(x + 1.0, vel.max.y - 2.0), pos2(x + 1.0, vel.max.y - 2.0 - h)], Stroke::new(3.0, col));
        ui.painter().circle_filled(pos2(x + 1.0, vel.max.y - 2.0 - h), 2.5, col);
    }
    if (vresp.clicked() || vresp.dragged())
        && let Some(p) = vresp.interact_pointer_pos()
        && let Some((i, n)) = sequence.notes.iter().enumerate().min_by_key(|(_, n)| ((x_of(n.start) - p.x).abs() * 10.0) as i64)
        && (x_of(n.start) - p.x).abs() < 8.0
    {
        let v = (((vel.max.y - 2.0 - p.y) / (vel.height() - 4.0)) * 127.0).round().clamp(1.0, 127.0) as i64;
        let _ = app.engine.execute_merged("midi.note_edit", &json!({"clip": cid.0, "index": i, "velocity": v}), &format!("vel:{}", cid.0));
    }
}
