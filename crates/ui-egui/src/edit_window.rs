use crate::dialogs::Dialog;
use crate::spot::Spot;
use crate::theme::{Tokens, bold, clip_colors, regular, rgb};
use crate::widgets::{groove, raised_key, shade};
use crate::{Gesture, SoundApp, toolbar};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use openpt_engine::edit as ops;
use openpt_model::{AutoParam, Clip, ClipContent, ClipId, EditMode, Session, Tool, Track, TrackHeight, TrackId, TrackKind};
use openpt_time::{GridValue, NoteValue, Range, Samples, TimeFormat, format_position};
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;

pub const HEADER_W: f32 = 136.0;
pub const COLUMN_W: f32 = 112.0;
const PLUGIN_COLUMN_W: f32 = 92.0;
const STRIP_W: f32 = 14.0;
const COLUMN_TITLES_H: f32 = 16.0;

type Column = (&'static str, &'static str, &'static str, f32);

const COLUMNS: [Column; 7] = [
    ("instruments", "Instruments", "INSTRUMENT", PLUGIN_COLUMN_W),
    ("inserts_ae", "Inserts A-E", "INSERTS A-E", PLUGIN_COLUMN_W),
    ("inserts_fj", "Inserts F-J", "INSERTS F-J", PLUGIN_COLUMN_W),
    ("sends_ae", "Sends A-E", "SENDS A-E", PLUGIN_COLUMN_W),
    ("sends_fj", "Sends F-J", "SENDS F-J", PLUGIN_COLUMN_W),
    ("io", "I/O", "I/O", 94.0),
    ("comments", "Comments", "COMMENTS", COLUMN_W),
];

pub(crate) fn move_tracks_to(app: &mut SoundApp, id: TrackId, gap: usize) {
    let s = app.engine.session();
    let tracks: Vec<u64> = if s.edit.selected_tracks.contains(&id) && s.edit.selected_tracks.len() > 1 {
        s.edit.selected_tracks.iter().map(|t| t.0).collect()
    } else {
        vec![id.0]
    };
    if let Err(e) = app.run("track.move", json!({"tracks": tracks, "gap": gap})) {
        app.ui.status = e;
    }
}

pub fn edit_columns(s: &Session) -> Vec<Column> {
    let all = s.edit.flag("edit_view.all");
    COLUMNS.into_iter().filter(|c| all || s.edit.flag(&format!("edit_view.{}", c.0))).collect()
}

pub fn header_width(cols: &[Column]) -> f32 {
    HEADER_W + cols.iter().map(|c| c.3).sum::<f32>()
}
pub const RULER_H: f32 = 17.0;

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct EditLayout {
    pub timeline: [f32; 4],
    pub rows: Vec<(u64, [f32; 4])>,
    pub scroll_y: f32,
    pub content_h: f32,
    zoom_back: Option<f32>,
    pub follow_hold: bool,
    pub last_scroll: Samples,
    pub last_follow_to: Option<Samples>,
    #[serde(skip)]
    pub scroll_carry: f64,
    #[serde(skip)]
    swipe: egui::Vec2,
}

impl EditLayout {
    pub fn scroll_by(&mut self, dy: f32, view_h: f32) {
        self.scroll_y = (self.scroll_y + dy).clamp(0.0, (self.content_h - view_h + 40.0).max(0.0));
    }

    pub fn reveal(&mut self, track: TrackId) {
        let [_, top, _, bottom] = self.timeline;
        if let Some((_, r)) = self.rows.iter().find(|(id, _)| *id == track.0)
            && (r[1] < top || r[3] > bottom)
        {
            self.scroll_by(r[1] - top, bottom - top);
        }
    }
}

pub fn rect([x0, y0, x1, y1]: [f32; 4]) -> Rect {
    Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
}

fn lane_rect(track: &Track, row: Rect, tl: Rect) -> Rect {
    Rect::from_min_max(pos2(tl.min.x, row.min.y), pos2(tl.max.x, row.min.y + track.height.points()))
}

pub fn x_of(s: &Session, tl: Rect, at: Samples) -> f32 {
    tl.min.x + ((at - s.edit.zoom.scroll) as f64 / s.edit.zoom.samples_per_px.max(0.01)) as f32
}

pub fn sample_at(s: &Session, tl: Rect, x: f32) -> Samples {
    s.edit.zoom.scroll + openpt_time::to_samples(f64::from(x - tl.min.x) * s.edit.zoom.samples_per_px)
}

pub const LANE_H: f32 = 46.0;

pub fn track_height(t: &Track) -> f32 {
    let alt = if t.view == "playlists" { t.playlists.len().saturating_sub(1) as f32 * LANE_H } else { 0.0 };
    t.height.points() + alt
}

pub fn show(app: &mut SoundApp, ui: &mut Ui) {
    let t = Tokens::current();
    drive_drag(app, ui.ctx());
    egui::Panel::top("edit_toolbar").exact_size(toolbar::HEIGHT).frame(egui::Frame::NONE.fill(t.toolbar_bg)).show(ui, |ui| toolbar::show(app, ui));
    egui::Panel::bottom("edit_status").exact_size(22.0).frame(egui::Frame::NONE.fill(t.toolbar_bg)).show(ui, |ui| status_bar(app, ui));
    egui::Panel::bottom("lower_dock_tabs").exact_size(22.0).frame(egui::Frame::NONE.fill(t.tab_bg)).show(ui, |ui| dock_tabs(app, ui));
    if app.ui.show_universe {
        egui::Panel::top("universe").exact_size(64.0).frame(egui::Frame::NONE.fill(Tokens::current().universe_bg)).show(ui, |ui| universe(app, ui));
    }
    crate::docking::show(app, ui, crate::MainWindow::Edit);
}

fn universe(app: &mut SoundApp, ui: &mut Ui) {
    let _prof = crate::prof::scope("universe");
    let r = ui.max_rect().shrink2(vec2(8.0, 4.0));
    let s = app.engine.session();
    let total = (s.content_end() + s.sample_rate.samples(10.0)).max(1) as f32;
    let tracks: Vec<&Track> = s.tracks.iter().filter(|t| !t.hidden).collect();
    let n = tracks.len().max(1) as f32;
    let rh = (r.height() / n).max(1.0);
    for (i, t) in tracks.iter().enumerate() {
        let y = r.min.y + i as f32 * rh;
        for c in t.clips() {
            let x0 = r.min.x + c.start as f32 / total * r.width();
            let x1 = r.min.x + c.end() as f32 / total * r.width();
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(x0, y + 0.5), pos2(x1.max(x0 + 1.0), y + rh - 0.5)),
                0.0,
                rgb(c.color.unwrap_or(t.color)),
            );
        }
    }
    let vis0 = s.edit.zoom.scroll as f32 / total;
    let tlw = app.edit_layout.timeline[2] - app.edit_layout.timeline[0];
    let vis1 = vis0 + (f64::from(tlw.max(100.0)) * s.edit.zoom.samples_per_px) as f32 / total;
    let vr = Rect::from_min_max(pos2(r.min.x + vis0 * r.width(), r.min.y - 2.0), pos2(r.min.x + vis1.min(1.0) * r.width(), r.max.y + 2.0));
    ui.painter().rect_stroke(vr, 2.0, Stroke::new(1.5, Tokens::current().universe_view), StrokeKind::Outside);
    if app.is_playing() {
        let x = r.min.x + app.position() as f32 / total * r.width();
        ui.painter().line_segment([pos2(x, r.min.y), pos2(x, r.max.y)], Stroke::new(1.0, Tokens::current().playhead));
    }
    let resp = ui.interact(r, ui.id().with("universe"), Sense::click_and_drag());
    if let Some(p) = resp.interact_pointer_pos()
        && (resp.clicked() || resp.dragged())
    {
        let half = (vis1 - vis0) * 0.5;
        let k = ((p.x - r.min.x) / r.width() - half).clamp(0.0, 1.0);
        let _ = app.engine.execute("view.scroll", &json!({"to": (k * total) as i64}));
    }
}

fn dock_tabs(app: &mut SoundApp, ui: &mut Ui) {
    let t = Tokens::current();
    let r = ui.max_rect();
    let mut x = r.min.x + 10.0;
    for (label, on, id) in [
        ("MIDI EDITOR", app.ui.show_midi_editor, "window.midi_editor"),
        ("MEMORY LOCATIONS", app.ui.show_memory_locations, "window.memory_locations"),
        ("UNDO HISTORY", app.ui.show_undo_history, "window.undo_history"),
    ] {
        let g = ui.painter().layout_no_wrap(label.to_string(), bold(10.5), if on { Color32::WHITE } else { t.text_dim });
        let tr = Rect::from_min_size(pos2(x, r.min.y + 2.0), vec2(g.size().x + 16.0, r.height() - 4.0));
        if on {
            ui.painter().rect_filled(tr, 3.0, t.accent_dark);
        }
        ui.painter().galley(pos2(tr.min.x + 8.0, tr.center().y - g.size().y * 0.5), g, Color32::WHITE);
        if ui.interact(tr, ui.id().with(("dock", label)), Sense::click()).clicked() {
            let _ = app.run(id, json!({}));
        }
        x = tr.max.x + 6.0;
    }
    let bound = openpt_mix::ara_bindings();
    let mut names: Vec<String> = bound.iter().map(|(_, n)| n.clone()).collect();
    names.sort();
    names.dedup();
    for name in names {
        let label = name.to_uppercase();
        let g = ui.painter().layout_no_wrap(label.clone(), bold(10.5), t.text_dim);
        let tr = Rect::from_min_size(pos2(x, r.min.y + 2.0), vec2(g.size().x + 16.0, r.height() - 4.0));
        ui.painter().galley(pos2(tr.min.x + 8.0, tr.center().y - g.size().y * 0.5), g, Color32::WHITE);
        let resp = ui.interact(tr, ui.id().with(("dock_ara", &name)), Sense::click()).on_hover_text(format!("Open {name}"));
        if resp.clicked() {
            let s = app.engine.session();
            let on: Vec<TrackId> = bound.iter().filter(|(_, n)| *n == name).map(|(t, _)| *t).collect();
            let track = s.edit.selected_tracks.iter().find(|t| on.contains(t)).or_else(|| on.first()).copied();
            let slot = track.and_then(|t| s.track(t)).and_then(|tr| {
                tr.mixer.inserts.iter().position(|i| {
                    i.as_ref()
                        .and_then(|i| crate::mix_window::plugin_info(&i.plugin))
                        .is_some_and(|info| info.name.eq_ignore_ascii_case(&name) || name.to_lowercase().contains(&info.name.to_lowercase()))
                })
            });
            if let (Some(t), Some(slot)) = (track, slot) {
                crate::mix_window::open_plugin(app, t, slot);
            }
        }
        x = tr.max.x + 6.0;
    }
}

fn status_bar(app: &mut SoundApp, ui: &mut Ui) {
    let t = Tokens::current();
    let r = ui.max_rect();
    let s = app.engine.session();
    let mut left = format!(
        "{} · {} Hz · {} · {} tracks · {}",
        s.name,
        s.sample_rate.hz(),
        match s.bit_depth {
            openpt_model::BitDepthSetting::Int16 => "16-bit",
            openpt_model::BitDepthSetting::Int24 => "24-bit",
            openpt_model::BitDepthSetting::Float32 => "32-bit float",
        },
        s.tracks.len(),
        app.ui.status
    );
    openpt_model::truncate_chars(&mut left, 4 * openpt_model::MAX_NAME_CHARS);
    ui.painter().text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, left, regular(11.0), t.text_dim);
    let undo = app.engine.undo_label().map_or(String::new(), |l| format!("Undo {l}"));
    ui.painter().text(
        pos2(r.max.x - 10.0, r.center().y),
        Align2::RIGHT_CENTER,
        if app.frame_ms < 50.0 { format!("{undo}   {:.1} ms/frame", app.frame_ms) } else { undo },
        regular(11.0),
        t.text_dim,
    );
}

pub(crate) fn main_area(app: &mut SoundApp, ui: &mut Ui) {
    let session = app.engine.session();
    let mut ruler_height_total = session.edit.rulers.iter().map(|ruler| ruler_height(ruler)).sum::<f32>();
    if session.edit.flag("view.ruler.tempo_editor") && session.edit.rulers.iter().any(|ruler| ruler == "tempo") {
        ruler_height_total += ruler_height("tempo_editor");
    }
    let minimum = vec2(header_width(&edit_columns(session)) + 64.0, ruler_height_total + 100.0);
    crate::docking::minimum_body(ui, minimum, |ui| main_area_content(app, ui));
}

fn main_area_content(app: &mut SoundApp, ui: &mut Ui) {
    let t = Tokens::current();
    let full = ui.max_rect();
    let rulers: Vec<String> = app.engine.session().edit.rulers.clone();
    let mut rulers = rulers;
    if app.engine.session().edit.flag("view.ruler.tempo_editor")
        && let Some(i) = rulers.iter().position(|r| r == "tempo")
    {
        rulers.insert(i + 1, "tempo_editor".into());
    }
    let cols = edit_columns(app.engine.session());
    let titles_h = if cols.is_empty() { 0.0 } else { COLUMN_TITLES_H };
    let rulers_h = rulers.iter().map(|r| ruler_height(r)).sum::<f32>() + 6.0 + titles_h;
    let hscroll_h = 14.0;
    let hw = header_width(&cols);
    let header = Rect::from_min_max(full.min, pos2(full.min.x + hw, full.max.y - hscroll_h));
    let tl = Rect::from_min_max(pos2(full.min.x + hw, full.min.y + rulers_h), pos2(full.max.x - 12.0, full.max.y - hscroll_h));
    let rulers_rect = Rect::from_min_max(pos2(full.min.x, full.min.y), pos2(full.max.x, full.min.y + rulers_h));
    app.edit_layout.timeline = [tl.min.x, tl.min.y, tl.max.x, tl.max.y];
    if crate::mix_window::insert_drag_active(ui.ctx())
        && let Some(p) = ui.ctx().pointer_latest_pos()
    {
        let edge = 20.0;
        let push = if p.y < tl.min.y + edge {
            p.y - (tl.min.y + edge)
        } else if p.y > tl.max.y - edge {
            p.y - (tl.max.y - edge)
        } else {
            0.0
        };
        if push != 0.0 {
            app.edit_layout.scroll_by((push * 0.5).clamp(-40.0, 40.0), tl.height());
            ui.ctx().request_repaint();
        }
    }
    follow_zoom_toggle(app);
    ui.painter().rect_filled(full, 0.0, t.window_bg);
    scroll_and_zoom(app, ui, full, tl);
    draw_rulers(app, ui, rulers_rect, tl, &rulers);
    views_button(app, ui, rulers_rect);
    column_titles(ui, rulers_rect, &cols);
    let mut y = tl.min.y - app.edit_layout.scroll_y;
    app.edit_layout.rows.clear();
    let mut content_h = 0.0;
    for t in app.engine.session().tracks.iter().filter(|x| in_edit_window(app.engine.session(), x)) {
        let h = track_height(t);
        app.edit_layout.rows.push((t.id.0, [full.min.x, y, tl.max.x, y + h]));
        y += h + 1.0;
        content_h += h + 1.0;
    }
    app.edit_layout.content_h = content_h;
    let max_scroll = (content_h - tl.height() + 40.0).max(0.0);
    if app.edit_layout.scroll_y > max_scroll {
        app.edit_layout.scroll_y = max_scroll;
    }
    let clip_rect = Rect::from_min_max(pos2(full.min.x, tl.min.y), pos2(full.max.x, tl.max.y));
    for (id, r) in app.edit_layout.rows.clone() {
        let row = rect(r);
        if row.max.y >= clip_rect.min.y && row.min.y <= clip_rect.max.y {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row));
            child.set_clip_rect(clip_rect);
            track_row(app, &mut child, TrackId(id), row, tl, &cols);
        }
    }
    track_drag(app, ui, full, tl);
    let empty = Rect::from_min_max(pos2(full.min.x, y.max(tl.min.y)), tl.max);
    if empty.height() > 4.0 {
        let resp = ui.interact(empty, ui.id().with("empty"), Sense::click());
        if resp.double_clicked() {
            let _ = app.dialogs.open_for_command(&app.engine, "track.new");
        } else if resp.clicked() {
            let _ = app.run("edit.select_none", json!({}));
        }
    }
    overlay(app, ui, tl, Rect::from_min_max(pos2(tl.min.x, rulers_rect.min.y), tl.max));
    let _ = header;
    let sb = Rect::from_min_max(pos2(tl.min.x, full.max.y - hscroll_h), pos2(tl.max.x, full.max.y));
    hscrollbar(app, ui, sb, tl);
    let vs = Rect::from_min_max(pos2(tl.max.x, tl.min.y), pos2(full.max.x, tl.max.y));
    ui.painter().rect_filled(vs, 0.0, t.panel_bg);
    if content_h > tl.height() {
        let frac = tl.height() / content_h;
        let off = app.edit_layout.scroll_y / content_h;
        let thumb = Rect::from_min_size(pos2(vs.min.x + 2.0, vs.min.y + vs.height() * off), vec2(vs.width() - 4.0, (vs.height() * frac).max(20.0)));
        ui.painter().rect_filled(thumb, 3.0, t.button_hi);
        let resp = ui.interact(vs, ui.id().with("vscroll"), Sense::drag());
        if resp.dragged() {
            app.edit_layout.scroll_by(resp.drag_delta().y / frac, tl.height());
        }
    }
}

fn in_edit_window(s: &Session, t: &Track) -> bool {
    ops::shown(s, t)
}

pub(crate) fn height_targets(s: &Session, m: egui::Modifiers, own: &[TrackId]) -> Vec<u64> {
    let extra = |t: &Track| if m.shift { s.edit.selected_tracks.contains(&t.id) } else { in_edit_window(s, t) };
    s.tracks.iter().filter(|t| own.contains(&t.id) || (m.alt && extra(t))).map(|t| t.id.0).collect()
}

fn folder_depth(s: &Session, track: &Track) -> usize {
    let mut current = track.folder;
    let mut depth = 0;
    while let Some(folder) = current.and_then(|folder| s.track(folder))
        && depth < 6
    {
        depth += 1;
        current = folder.folder;
    }
    depth
}

pub(crate) fn click_track(app: &mut SoundApp, id: TrackId, mods: egui::Modifiers, shown: impl Fn(&Session, &Track) -> bool) {
    let s = app.engine.session();
    let order: Vec<TrackId> = s.tracks.iter().filter(|t| shown(s, t)).map(|t| t.id).collect();
    let row = |t: &TrackId| order.iter().position(|o| o == t);
    let mut tracks = s.edit.selected_tracks.clone();
    if mods.command {
        if tracks.contains(&id) {
            tracks.retain(|t| *t != id);
        } else {
            tracks.push(id);
        }
    } else if mods.shift
        && let Some(a) = row(&id)
        && let Some(b) = tracks.iter().filter_map(row).min_by_key(|b| b.abs_diff(a))
    {
        let span = order.get(a.min(b)..=a.max(b)).unwrap_or_default();
        tracks.extend(span.iter().filter(|t| !tracks.contains(t)).copied().collect::<Vec<_>>());
    } else {
        tracks = vec![id];
    }
    let ids: Vec<u64> = tracks.iter().map(|t| t.0).collect();
    let _ = app.run("edit.select", json!({"tracks": ids}));
}

fn scroll_and_zoom(app: &mut SoundApp, ui: &Ui, area: Rect, tl: Rect) {
    let (delta, zoom, pointer, scrolling) = ui.input(|i| {
        let pinch = i.events.iter().any(|e| matches!(e, egui::Event::Zoom(_)));
        (i.smooth_scroll_delta, if pinch { i.zoom_delta() } else { 1.0 }, i.pointer.hover_pos(), i.is_scrolling())
    });
    let mut swipe = if scrolling { app.edit_layout.swipe } else { egui::Vec2::ZERO };
    if swipe.max_elem() < 6.0 {
        swipe += delta.abs();
    }
    app.edit_layout.swipe = swipe;
    let Some(p) = pointer.filter(|_| tl.is_positive() && ui.rect_contains_pointer(area)) else { return };
    let (mods, wheel) = ui.input(|i| {
        let (mut mods, mut wheel) = (i.modifiers, 0.0f32);
        for e in &i.events {
            if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e {
                mods |= *modifiers;
                wheel += match unit {
                    egui::MouseWheelUnit::Point => delta.y / 40.0,
                    egui::MouseWheelUnit::Line => delta.y,
                    egui::MouseWheelUnit::Page => delta.y * 10.0,
                };
            }
        }
        (mods, wheel)
    });
    if mods.alt && (mods.ctrl || mods.command) {
        if wheel != 0.0 {
            let _ = app.engine.execute("view.waveform_zoom", &json!({"factor": 1.25f32.powf(wheel)}));
        }
        return;
    }
    if (mods.alt || mods.ctrl || mods.command) && !mods.shift {
        if wheel != 0.0 {
            let _ = app.engine.execute("view.zoom_by", &json!({"factor": 1.2f32.powf(wheel), "x": p.x.clamp(tl.min.x, tl.max.x) - tl.min.x}));
        }
        return;
    }
    if zoom != 1.0 {
        let _ = app.engine.execute("view.zoom_by", &json!({"factor": zoom, "x": p.x.clamp(tl.min.x, tl.max.x) - tl.min.x}));
    }
    let horizontal = swipe.x > swipe.y;
    if horizontal && delta.x != 0.0 {
        pan(app, -f64::from(delta.x));
    }
    if !horizontal && delta.y != 0.0 {
        app.edit_layout.scroll_by(-delta.y, tl.height());
    }
}

fn pan(app: &mut SoundApp, px: f64) {
    let z = app.engine.session().edit.zoom;
    let want = (z.scroll as f64 + app.edit_layout.scroll_carry + px * z.samples_per_px).clamp(0.0, openpt_engine::cmd::MAX_POSITION as f64);
    if want.is_nan() {
        return;
    }
    let to = openpt_time::to_samples(want);
    app.edit_layout.scroll_carry = want - to as f64;
    if to != z.scroll {
        let _ = app.engine.execute("view.scroll", &json!({"to": to}));
    }
}

fn hscrollbar(app: &mut SoundApp, ui: &mut Ui, sb: Rect, tl: Rect) {
    let t = Tokens::current();
    ui.painter().rect_filled(sb, 0.0, t.panel_bg);
    let s = app.engine.session();
    let vis = f64::from(tl.width()) * s.edit.zoom.samples_per_px;
    let total = (s.content_end().saturating_add(s.sample_rate.samples(30.0)).max(1) as f64).max(s.edit.zoom.scroll as f64 + vis);
    let frac = (vis / total).clamp(0.02, 1.0) as f32;
    let off = (s.edit.zoom.scroll as f64 / total).clamp(0.0, 1.0) as f32;
    let thumb = Rect::from_min_size(pos2(sb.min.x + sb.width() * off, sb.min.y + 3.0), vec2((sb.width() * frac).max(24.0), sb.height() - 6.0));
    ui.painter().rect_filled(thumb, 3.0, t.button_hi);
    let resp = ui.interact(sb, ui.id().with("hscroll"), Sense::drag());
    if resp.dragged() {
        let dx = resp.drag_delta().x / sb.width();
        let by_px = f64::from(dx) * total / s.edit.zoom.samples_per_px;
        pan(app, by_px);
    }
}

pub fn zoom_toggle(app: &mut SoundApp) {
    let [x0, y0, x1, y1] = app.edit_layout.timeline;
    let _ = app.run("view.zoom_toggle", json!({"width_px": x1 - x0, "height_px": y1 - y0}));
}

fn follow_zoom_toggle(app: &mut SoundApp) {
    let l = &mut app.edit_layout;
    match (&app.engine.session().edit.zoom_toggle, l.zoom_back) {
        (Some(z), None) => {
            l.zoom_back = Some(l.scroll_y);
            let content_top = l.rows.first().map_or(0.0, |(_, r)| r[1]);
            if let Some((_, r)) = l.rows.iter().find(|(id, _)| z.heights.iter().any(|(t, _)| t.0 == *id)) {
                l.scroll_y = r[1] - content_top;
            }
        }
        (None, Some(y)) => (l.scroll_y, l.zoom_back) = (y, None),
        _ => {}
    }
}

fn ruler_label(id: &str) -> &'static str {
    match id {
        "bars_beats" => "Bars|Beats",
        "min_secs" => "Min:Secs",
        "timecode" => "Timecode",
        "feet_frames" => "Feet+Frames",
        "samples" => "Samples",
        "tempo" => "Tempo",
        "meter" => "Meter",
        "markers" => "Markers",
        "key" => "Key",
        "chords" => "Chords",
        "timecode2" => "Timecode 2",
        "markers2" => "Markers 2",
        "markers3" => "Markers 3",
        "markers4" => "Markers 4",
        "markers5" => "Markers 5",
        "tempo_editor" => "",
        _ => "",
    }
}

pub fn ruler_height(id: &str) -> f32 {
    if id == "tempo_editor" { 56.0 } else { RULER_H }
}

fn tempo_editor(app: &mut SoundApp, ui: &mut Ui, painter: &egui::Painter, s: &Session, tl: Rect, row: Rect) {
    let sr = s.sample_rate;
    painter.rect_filled(row, 0.0, Color32::from_rgb(24, 40, 32));
    let (lo, hi) = s.tempo.tempos().iter().fold((f64::MAX, f64::MIN), |(a, b), e| (a.min(e.bpm), b.max(e.bpm)));
    let (lo, hi) = ((lo - 20.0).max(20.0), (hi + 20.0).min(400.0));
    let y_of = |bpm: f64| row.max.y - 4.0 - ((bpm - lo) / (hi - lo).max(1.0)) as f32 * (row.height() - 8.0);
    let mut pts = Vec::new();
    let evs = s.tempo.tempos();
    for (k, e) in evs.iter().enumerate() {
        let x = x_of(s, tl, s.tempo.tick_to_samples(e.tick, sr)).max(tl.min.x);
        let x_next = evs.get(k + 1).map_or(tl.max.x, |n| x_of(s, tl, s.tempo.tick_to_samples(n.tick, sr)));
        pts.push(pos2(x, y_of(e.bpm)));
        pts.push(pos2(x_next.min(tl.max.x), y_of(e.bpm)));
        painter.circle_filled(pos2(x, y_of(e.bpm)), 3.0, Color32::from_rgb(140, 230, 160));
    }
    painter.add(Shape::line(pts, Stroke::new(1.5, Color32::from_rgb(140, 230, 160))));
    painter.text(pos2(tl.min.x + 4.0, row.min.y + 8.0), Align2::LEFT_CENTER, format!("{hi:.0}"), regular(9.0), Color32::from_rgb(120, 160, 130));
    painter.text(pos2(tl.min.x + 4.0, row.max.y - 8.0), Align2::LEFT_CENTER, format!("{lo:.0}"), regular(9.0), Color32::from_rgb(120, 160, 130));
    let resp = ui.interact(row, ui.id().with("tempo_editor"), Sense::click());
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let at = snap(s, sample_at(s, tl, p.x).max(0));
        if ui.input(|i| i.modifiers.alt) {
            let near = evs
                .iter()
                .filter(|e| e.tick > 0)
                .min_by_key(|e| ((x_of(s, tl, s.tempo.tick_to_samples(e.tick, sr)) - p.x).abs() * 10.0) as i64)
                .map(|e| s.tempo.tick_to_samples(e.tick, sr));
            if let Some(n) = near {
                let _ = app.run("event.tempo_remove", json!({"at": n}));
            }
        } else {
            let bpm = lo + f64::from((row.max.y - 4.0 - p.y) / (row.height() - 8.0)) * (hi - lo);
            let _ = app.run("event.tempo", json!({"bpm": (bpm * 10.0).round() / 10.0, "at": at}));
        }
    }
}

fn nice_step(spp: f64, sr: f64, min_px: f64) -> i64 {
    let min = spp * min_px;
    let steps_s = [0.001, 0.005, 0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0];
    for st in steps_s {
        if st * sr >= min {
            return (st * sr) as i64;
        }
    }
    (3600.0 * sr) as i64
}

fn draw_rulers(app: &mut SoundApp, ui: &mut Ui, area: Rect, tl: Rect, rulers: &[String]) {
    let _prof = crate::prof::scope("rulers");
    let t = Tokens::current();
    let s = app.engine.session_arc();
    ui.painter().rect_filled(area, 0.0, t.ruler_bg);
    let view = Range::new(sample_at(&s, tl, tl.min.x), sample_at(&s, tl, tl.max.x));
    let sr = s.sample_rate;
    let pressed = ui.input(|i| if i.pointer.any_pressed() { i.pointer.press_origin() } else { None });
    let mut on_ruler = false;
    let mut y0 = area.min.y + 3.0;
    for (i, id) in rulers.iter().enumerate() {
        let h = ruler_height(id);
        let row = Rect::from_min_max(pos2(tl.min.x, y0), pos2(tl.max.x, y0 + h));
        let lab = Rect::from_min_max(pos2(area.min.x, y0), pos2(area.min.x + HEADER_W, y0 + h));
        y0 += h;
        let painter = ui.painter().with_clip_rect(row);
        ui.painter().text(pos2(lab.max.x - 12.0, lab.center().y), Align2::RIGHT_CENTER, ruler_label(id), bold(11.0), t.ruler_text);
        let fmt = TimeFormat::from_id(id);
        match id.as_str() {
            "tempo" => {
                painter.rect_filled(row.shrink2(vec2(0.0, 1.0)), 0.0, t.tempo_ruler);
                on_ruler |= pressed.is_some_and(|p| row.contains(p));
                let tresp = ui.interact(row, ui.id().with("tempo_ruler"), Sense::click_and_drag());
                let hit = |x: f32| s.tempo.tempos().iter().find(|e| (x_of(&s, tl, s.tempo.tick_to_samples(e.tick, sr)) - x).abs() < 7.0).copied();
                let drag_key = egui::Id::new("tempo_drag");
                if let Some(p) = tresp.interact_pointer_pos() {
                    if tresp.clicked() && crate::mix_window::click_mods(ui).alt {
                        if let Some(ev) = hit(p.x).filter(|e| e.tick > 0) {
                            let _ = app.run("event.tempo_remove", json!({"at": s.tempo.tick_to_samples(ev.tick, sr)}));
                        }
                    } else if tresp.double_clicked() {
                        let (tick, bpm, from_tick) = match hit(p.x) {
                            Some(ev) => (ev.tick, ev.bpm, Some(ev.tick)),
                            None => {
                                let tick = s.tempo.samples_to_ticks(snap(&s, sample_at(&s, tl, p.x).max(0)), sr);
                                (tick, s.tempo.tempo_at_tick(tick), None)
                            }
                        };
                        let loc = crate::dialogs::bar_beat_text(&s, tick);
                        app.dialogs.open = Some(crate::dialogs::Dialog::TempoChange { loc, bpm, from_tick, snap_bar: false });
                    }
                    if tresp.drag_started()
                        && let Some(ev) = ui.input(|i| i.pointer.press_origin()).and_then(|o| hit(o.x)).filter(|e| e.tick > 0)
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(drag_key, (ev.tick, ev.bpm)));
                    } else if ui.ctx().data(|d| d.get_temp::<(i64, f64)>(drag_key)).is_none() {
                        ruler_range(app, ui, &tresp, &s, tl, "tempo");
                    }
                    if let Some((_, _)) = ui.ctx().data(|d| d.get_temp::<(i64, f64)>(drag_key)) {
                        ui.painter().vline(p.x, row.min.y..=tl.max.y, Stroke::new(1.0, Color32::from_rgb(220, 60, 50)));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    if tresp.drag_stopped()
                        && let Some((tick, bpm)) = ui.ctx().data_mut(|d| d.remove_temp::<(i64, f64)>(drag_key))
                    {
                        let to = s.tempo.samples_to_ticks(snap(&s, sample_at(&s, tl, p.x).max(0)), sr).max(1);
                        if to != tick {
                            let _ = app.run("event.tempo", json!({"bpm": bpm, "tick": to, "from_tick": tick}));
                        }
                    }
                }
                let tri = Rect::from_center_size(pos2(lab.min.x + 12.0, lab.center().y), vec2(12.0, 12.0));
                let open = s.edit.flag("view.ruler.tempo_editor");
                let tri_resp = ui.interact(tri, ui.id().with("tempo_triangle"), Sense::click()).on_hover_text(t!("Tempo Editor"));
                let c = tri.center();
                let pts = if open {
                    vec![pos2(c.x - 4.0, c.y - 2.5), pos2(c.x + 4.0, c.y - 2.5), pos2(c.x, c.y + 3.0)]
                } else {
                    vec![pos2(c.x - 2.5, c.y - 4.0), pos2(c.x + 3.0, c.y), pos2(c.x - 2.5, c.y + 4.0)]
                };
                ui.painter().add(Shape::convex_polygon(pts, t.ruler_text, Stroke::NONE));
                if tri_resp.clicked() {
                    let _ = app.run("view.ruler_tempo_editor", json!({}));
                }
                let mut last_label = f32::MIN;
                for ev in s.tempo.tempos() {
                    let x = x_of(&s, tl, s.tempo.tick_to_samples(ev.tick, sr));
                    painter.add(Shape::convex_polygon(
                        vec![pos2(x, row.min.y + 3.0), pos2(x + 7.0, row.center().y), pos2(x, row.max.y - 3.0)],
                        Color32::from_rgb(220, 60, 50),
                        Stroke::NONE,
                    ));
                    if x - last_label > 46.0 {
                        last_label = x;
                        painter.text(
                            pos2(x + 10.0, row.center().y),
                            Align2::LEFT_CENTER,
                            format!("{}", (ev.bpm * 100.0).round() / 100.0),
                            bold(11.0),
                            t.ruler_ink,
                        );
                    }
                }
            }
            "meter" => {
                painter.rect_filled(row.shrink2(vec2(0.0, 1.0)), 0.0, t.meter_ruler);
                on_ruler |= pressed.is_some_and(|p| row.contains(p));
                let mresp = ui.interact(row, ui.id().with("meter_ruler"), Sense::click_and_drag());
                if mresp.clicked()
                    && crate::mix_window::click_mods(ui).alt
                    && let Some(p) = mresp.interact_pointer_pos()
                    && let Some(ev) =
                        s.tempo.meters().iter().find(|e| e.tick > 0 && (x_of(&s, tl, s.tempo.tick_to_samples(e.tick, sr)) - p.x).abs() < 12.0)
                {
                    let _ = app.run("event.meter_remove", json!({"at": s.tempo.tick_to_samples(ev.tick, sr)}));
                } else {
                    ruler_range(app, ui, &mresp, &s, tl, "meter");
                }
                for ev in s.tempo.meters() {
                    let x = x_of(&s, tl, s.tempo.tick_to_samples(ev.tick, sr));
                    painter.text(
                        pos2(x + 6.0, row.center().y),
                        Align2::LEFT_CENTER,
                        format!("{}/{}", ev.numerator, ev.denominator),
                        bold(11.0),
                        if crate::theme::is_light() { t.ruler_ink } else { Color32::from_rgb(120, 186, 201) },
                    );
                }
            }
            "tempo_editor" => {
                tempo_editor(app, ui, &painter, &s, tl, row);
            }
            "key" => {
                painter.rect_filled(row, 0.0, Color32::from_rgb(112, 77, 17));
                if s.key_signatures.is_empty() {
                    painter.text(
                        pos2(tl.min.x + 6.0, row.center().y),
                        Align2::LEFT_CENTER,
                        t!("C major"),
                        bold(11.0),
                        Color32::from_rgb(194, 162, 107),
                    );
                }
                for (at, k) in &s.key_signatures {
                    let x = x_of(&s, tl, *at);
                    painter.line_segment([pos2(x, row.min.y + 2.0), pos2(x, row.max.y - 2.0)], Stroke::new(2.0, Color32::from_rgb(200, 180, 240)));
                    painter.text(pos2(x + 5.0, row.center().y), Align2::LEFT_CENTER, k, bold(11.0), Color32::from_rgb(194, 162, 107));
                }
                let resp = ui.interact(row, ui.id().with("key_ruler"), Sense::click());
                if resp.double_clicked()
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    let at = snap(&s, sample_at(&s, tl, p.x).max(0));
                    let _ = app.run("event.add_key_change", json!({"at": at, "key": "G major"}));
                } else {
                    ruler_locate(app, &resp, &s, tl);
                }
            }
            "timecode2" => {
                let alt = if s.frame_rate == openpt_time::FrameRate::Fps25 { openpt_time::FrameRate::Fps30 } else { openpt_time::FrameRate::Fps25 };
                timebase_ruler(ui, &painter, &s, tl, row, view, TimeFormat::Timecode, alt, i + 1 == rulers.len());
            }
            "markers" | "markers2" | "markers3" | "markers4" | "markers5" | "chords" => {
                let lane: u8 = match id.as_str() {
                    "markers2" | "chords" => 2,
                    "markers3" => 3,
                    "markers4" => 4,
                    "markers5" => 5,
                    _ => 1,
                };
                painter.rect_filled(row, 0.0, if id == "chords" { Color32::from_rgb(70, 98, 22) } else { t.marker_ruler });
                let mut spans: Vec<(i64, Color32)> = s
                    .markers
                    .iter()
                    .filter(|m| id != "chords" && m.kind != openpt_model::MarkerKind::Selection && (m.ruler == lane || (lane == 1 && m.ruler == 0)))
                    .map(|m| (m.start, m.color.map_or(Color32::from_rgb(232, 200, 64), rgb)))
                    .collect();
                spans.sort_by_key(|m| m.0);
                for (i, (start, col)) in spans.iter().enumerate() {
                    let end = spans.get(i + 1).map_or(row.max.x, |n| x_of(&s, tl, n.0));
                    let span = Rect::from_x_y_ranges(x_of(&s, tl, *start)..=end, row.y_range()).intersect(row);
                    if span.is_positive() {
                        painter.rect_filled(span.shrink2(vec2(0.0, 1.0)), 0.0, crate::theme::marker_span(*col));
                    }
                }
                for m in s.markers.iter().filter(|m| m.ruler == lane || (lane == 1 && m.ruler == 0)) {
                    let x = x_of(&s, tl, m.start);
                    let col = m.color.map_or(Color32::from_rgb(232, 200, 64), rgb);
                    if m.kind == openpt_model::MarkerKind::Selection {
                        let x1 = x_of(&s, tl, m.end);
                        painter.rect_filled(Rect::from_min_max(pos2(x, row.min.y + 3.0), pos2(x1, row.max.y - 3.0)), 2.0, col.gamma_multiply(0.5));
                    }
                    painter.add(Shape::convex_polygon(
                        vec![
                            pos2(x - 5.0, row.min.y + 2.0),
                            pos2(x + 5.0, row.min.y + 2.0),
                            pos2(x + 5.0, row.max.y - 6.0),
                            pos2(x, row.max.y - 2.0),
                            pos2(x - 5.0, row.max.y - 6.0),
                        ],
                        col,
                        Stroke::NONE,
                    ));
                    painter.text(pos2(x + 8.0, row.center().y), Align2::LEFT_CENTER, &m.name, bold(11.0), t.marker_text);
                }
                let resp = ui.interact(row, ui.id().with(("marker_ruler", lane)), Sense::click_and_drag());
                let hit_at = |x: f32| {
                    let on_lane = || s.markers.iter().filter(|m| m.ruler == lane || (lane == 1 && m.ruler == 0)).map(|m| (x_of(&s, tl, m.start), m));
                    let flag = on_lane().filter(|(at, _)| (at - x).abs() < 8.0).min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()));
                    flag.or_else(|| {
                        on_lane()
                            .filter(|(at, _)| *at <= x)
                            .max_by(|a, b| a.0.total_cmp(&b.0))
                            .filter(|(at, m)| x <= at + 8.0 + painter.layout_no_wrap(m.name.clone(), bold(11.0), t.marker_text).size().x)
                    })
                    .map(|(_, m)| m)
                };
                let menu_key = ui.id().with(("marker_menu", lane));
                if resp.secondary_clicked() {
                    let n = resp.interact_pointer_pos().and_then(|p| hit_at(p.x)).map(|m| m.number);
                    ui.ctx().data_mut(|d| d.insert_temp(menu_key, n));
                }
                if let Some(n) = ui.ctx().data(|d| d.get_temp::<Option<u32>>(menu_key)).flatten()
                    && let Some(m) = s.markers.iter().find(|m| m.number == n)
                {
                    resp.context_menu(|ui| {
                        if ui.button(t!("Rename...")).clicked() {
                            app.dialogs.open_rename_marker(m.id, &m.name);
                            ui.close();
                        }
                        if ui.button(t!("Delete")).clicked() {
                            let _ = app.run("markers.delete", json!({"number": n}));
                            ui.close();
                        }
                    });
                }
                let drag_key = egui::Id::new(("marker_drag", lane));
                if resp.drag_started()
                    && let Some(m) = ui.input(|i| i.pointer.press_origin()).and_then(|o| hit_at(o.x))
                {
                    ui.ctx().data_mut(|d| d.insert_temp(drag_key, m.number));
                }
                if let Some(p) = resp.interact_pointer_pos()
                    && ui.ctx().data(|d| d.get_temp::<u32>(drag_key)).is_some()
                {
                    let away = p.y < row.min.y - 12.0 || p.y > row.max.y + 12.0;
                    ui.painter().vline(
                        p.x,
                        row.min.y..=tl.max.y,
                        Stroke::new(1.0, if away { Color32::from_rgb(200, 60, 50) } else { Color32::from_rgb(232, 200, 64) }),
                    );
                    ui.ctx().set_cursor_icon(if away { egui::CursorIcon::NotAllowed } else { egui::CursorIcon::ResizeHorizontal });
                    if resp.drag_stopped()
                        && let Some(n) = ui.ctx().data_mut(|d| d.remove_temp::<u32>(drag_key))
                    {
                        if away {
                            let _ = app.run("markers.delete", json!({"number": n}));
                        } else {
                            let _ = app.run("markers.edit", json!({"number": n, "at": snap(&s, sample_at(&s, tl, p.x).max(0))}));
                        }
                    }
                }
                if let Some(p) = resp.interact_pointer_pos() {
                    let hit = hit_at(p.x);
                    if resp.clicked() && crate::mix_window::click_mods(ui).alt {
                        if let Some(m) = hit {
                            let _ = app.run("markers.delete", json!({"number": m.number}));
                        }
                    } else if resp.double_clicked() {
                        match hit {
                            Some(m) => app.dialogs.open_rename_marker(m.id, &m.name),
                            None => {
                                let _ = app.run("markers.add", json!({"at": sample_at(&s, tl, p.x).max(0), "ruler": lane}));
                            }
                        }
                    } else if resp.clicked()
                        && let Some(m) = hit
                    {
                        let _ = app.run("markers.recall", json!({"number": m.number}));
                    } else if ui.ctx().data(|d| d.get_temp::<u32>(drag_key)).is_none() && !resp.drag_stopped() {
                        ruler_locate(app, &resp, &s, tl);
                    }
                }
            }
            _ => {
                if let Some(f) = fmt {
                    timebase_ruler(ui, &painter, &s, tl, row, view, f, s.frame_rate, i + 1 == rulers.len());
                    let resp = ui.interact(row, ui.id().with(("ruler", id.as_str())), Sense::click_and_drag());
                    ruler_locate(app, &resp, &s, tl);
                }
            }
        }
        if (id == "min_secs" || id == "bars_beats" || id == "timecode" || id == "samples" || id == "feet_frames") && Some(s.edit.main_counter) == fmt
        {
            ui.painter().rect_filled(Rect::from_min_size(pos2(lab.min.x + 6.0, lab.center().y - 3.0), vec2(6.0, 6.0)), 1.0, t.accent);
        }
    }
    if pressed.is_some() && !on_ruler {
        app.ruler_focus = None;
    }
    ui.painter().line_segment([pos2(area.min.x, area.max.y - 1.0), pos2(area.max.x, area.max.y - 1.0)], Stroke::new(1.0, t.border));
}

fn ruler_locate(app: &mut SoundApp, resp: &egui::Response, s: &Session, tl: Rect) {
    if (resp.clicked() || resp.dragged())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let _ = app.run("transport.locate", json!({"at": snap(s, sample_at(s, tl, p.x).max(0))}));
    }
}

fn ruler_range(app: &mut SoundApp, ui: &Ui, resp: &egui::Response, s: &Session, tl: Rect, ruler: &'static str) {
    if resp.clicked() || resp.drag_started() {
        app.ruler_focus = Some(ruler);
    }
    if resp.clicked() && !crate::mix_window::click_mods(ui).alt {
        ruler_locate(app, resp, s, tl);
    }
    if !resp.dragged() {
        return;
    }
    let (Some(o), Some(p)) = (ui.input(|i| i.pointer.press_origin()), resp.interact_pointer_pos()) else { return };
    let (a, b) = (snap(s, sample_at(s, tl, o.x).max(0)), snap(s, sample_at(s, tl, p.x).max(0)));
    let _ = app.run("edit.select", json!({"start": a.min(b), "end": a.max(b)}));
}

fn timebase_ruler(
    _ui: &Ui,
    painter: &egui::Painter,
    s: &Session,
    tl: Rect,
    row: Rect,
    view: Range,
    f: TimeFormat,
    rate: openpt_time::FrameRate,
    bottom: bool,
) {
    let t = Tokens::current();
    let sr = s.sample_rate;
    let spp = s.edit.zoom.samples_per_px;
    let mut marks: Vec<(Samples, bool)> = Vec::new();
    match f {
        TimeFormat::BarsBeats => {
            let bar_px = {
                let b = GridValue::Note { value: NoteValue::Bar, dotted: false, triplet: false };
                b.step_samples(view.start.max(0), sr, &s.tempo, rate) as f64 / spp
            };
            let every = [1i64, 2, 4, 8, 16, 32, 64, 128].into_iter().find(|n| bar_px * *n as f64 >= 60.0).unwrap_or(256);
            let first = s.tempo.bar_beat_at(view.start.max(0), sr).bar;
            let mut bar = first - (first - 1).rem_euclid(every);
            let mut guard = 0;
            loop {
                let at = s.tempo.samples_at_bar_beat(openpt_time::BarBeat { bar, beat: 1, tick: 0 }, sr);
                if at > view.end || guard > 400 {
                    break;
                }
                marks.push((at, true));
                if bar_px * every as f64 >= 240.0 {
                    let m = s.tempo.meter_at_tick(s.tempo.samples_to_ticks(at, sr));
                    for beat in 2..=i64::from(m.numerator) {
                        marks.push((s.tempo.samples_at_bar_beat(openpt_time::BarBeat { bar, beat, tick: 0 }, sr), false));
                    }
                }
                bar += every;
                guard += 1;
            }
        }
        TimeFormat::Samples => {
            let step = {
                let min = spp * 90.0;
                let mut st = 1i64;
                while (st as f64) < min {
                    st *= if st.to_string().starts_with('1') {
                        2
                    } else if st.to_string().starts_with('2') {
                        5
                    } else {
                        2
                    };
                    if st > 10_000_000_000 {
                        break;
                    }
                }
                st
            };
            let mut at = view.start.max(0).div_euclid(step) * step;
            while at <= view.end && marks.len() < 400 {
                marks.push((at, true));
                at += step;
            }
        }
        _ => {
            let step = nice_step(spp, sr.as_f64(), 70.0).max(1);
            let mut at = view.start.max(0).div_euclid(step) * step;
            while at <= view.end && marks.len() < 400 {
                marks.push((at, true));
                let sub = step / 4;
                if sub > 0 && (sub as f64 / spp) > 8.0 {
                    for k in 1..4 {
                        marks.push((at + sub * k, false));
                    }
                }
                at += step;
            }
        }
    }
    for (at, major) in marks {
        let x = x_of(s, tl, at);
        if major {
            painter.line_segment([pos2(x, row.min.y + 2.0), pos2(x, row.max.y)], Stroke::new(1.0, t.ruler_tick));
            let label = match f {
                TimeFormat::BarsBeats => s.tempo.bar_beat_at(at, sr).bar.to_string(),
                TimeFormat::MinSecs => {
                    let secs = sr.seconds(at);
                    if secs.fract().abs() < 1e-9 {
                        format!("{}:{:02}", (secs / 60.0) as i64, (secs as i64) % 60)
                    } else {
                        format_position(at, f, sr, &s.tempo, rate, s.timecode_start, s.feet_frames_start())
                    }
                }
                _ => format_position(at, f, sr, &s.tempo, rate, s.timecode_start, s.feet_frames_start()),
            };
            painter.text(pos2(x + 3.0, row.center().y), Align2::LEFT_CENTER, label, regular(11.0), t.ruler_text);
        } else {
            painter.line_segment([pos2(x, row.max.y - 4.0), pos2(x, row.max.y)], Stroke::new(1.0, t.ruler_tick));
        }
    }
    if bottom {
        painter.line_segment([pos2(tl.min.x, row.max.y), pos2(tl.max.x, row.max.y)], Stroke::new(1.0, t.border));
    }
}

fn column_titles(ui: &Ui, rulers: Rect, cols: &[Column]) {
    if cols.is_empty() {
        return;
    }
    let t = Tokens::current();
    let line = Stroke::new(1.0, t.border);
    let mut x = rulers.min.x + HEADER_W;
    let end = rulers.min.x + header_width(cols);
    let row = Rect::from_min_max(pos2(x, rulers.max.y - COLUMN_TITLES_H - 3.0), pos2(end, rulers.max.y));
    ui.painter().rect_filled(row, 0.0, t.col_header);
    ui.painter().hline(rulers.min.x..=end, row.min.y + 0.5, line);
    ui.painter().hline(rulers.min.x..=end, row.max.y - 0.5, line);
    ui.painter().vline(end - 0.5, row.y_range(), line);
    for &(_, _, title, w) in cols {
        ui.painter().vline(x + 0.5, row.y_range(), line);
        ui.painter().text(pos2(x + w / 2.0, row.center().y), Align2::CENTER_CENTER, title, bold(10.0), t.section_label);
        x += w;
    }
}

fn views_button(app: &mut SoundApp, ui: &mut Ui, rulers: Rect) {
    let r = Rect::from_min_size(rulers.min + vec2(6.0, 5.0), vec2(50.0, 18.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
    let resp = crate::widgets::selector_box(&mut child, r.width(), r.height(), "Views", Tokens::current().text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, child.is_enabled(), "Views"));
    let resp = resp.on_hover_text(t!("Columns beside the track headers: inserts, sends, I/O…"));
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let shown = edit_columns(app.engine.session());
        for (id, label, _, _) in COLUMNS {
            if ui.add(egui::Button::new(label).selected(shown.iter().any(|c| c.0 == id))).clicked() {
                let _ = app.run(&format!("view.edit_{id}"), json!({}));
            }
        }
        ui.separator();
        if ui.button(t!("All")).clicked() {
            let _ = app.run("view.edit_all", json!({}));
        }
        if ui.button(t!("Minimal")).clicked() {
            let _ = app.run("view.edit_minimal", json!({}));
        }
    });
}

fn track_drag(app: &mut SoundApp, ui: &mut Ui, full: Rect, tl: Rect) {
    let Some(id) = app.track_drag else { return };
    let (down, released, escape) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_released(), i.key_pressed(egui::Key::Escape)));
    let Some(p) = ui.ctx().pointer_latest_pos() else { return };
    if escape {
        app.track_drag = None;
        return;
    }
    if down {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let edge = 10.0;
        let push = if p.y < tl.min.y + edge {
            p.y - (tl.min.y + edge)
        } else if p.y > tl.max.y - edge {
            p.y - (tl.max.y - edge)
        } else {
            0.0
        };
        if push != 0.0 {
            app.edit_layout.scroll_by((push * 0.5).clamp(-40.0, 40.0), tl.height());
            ui.ctx().request_repaint();
        }
        let line_y = app
            .edit_layout
            .rows
            .iter()
            .map(|(_, r)| r[1])
            .chain(app.edit_layout.rows.last().map(|(_, r)| r[3]))
            .min_by_key(|y| ((y - p.y.clamp(tl.min.y, tl.max.y)).abs() * 10.0) as i64)
            .unwrap_or(p.y)
            .clamp(tl.min.y, tl.max.y);
        ui.ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("reorder")))
            .line_segment([pos2(full.min.x, line_y), pos2(tl.max.x, line_y)], Stroke::new(3.0, Tokens::current().accent));
        return;
    }
    app.track_drag = None;
    if !released {
        return;
    }
    let y = p.y.clamp(tl.min.y, tl.max.y);
    let rows = app.edit_layout.rows.clone();
    let target_row = rows.iter().position(|(_, r)| y < (r[1] + r[3]) * 0.5).unwrap_or(rows.len());
    let s = app.engine.session();
    let gap = rows.get(target_row).and_then(|(tid, _)| s.track_index(TrackId(*tid))).unwrap_or(s.tracks.len());
    move_tracks_to(app, id, gap);
}

fn track_row(app: &mut SoundApp, ui: &mut Ui, id: TrackId, row: Rect, tl: Rect, cols: &[Column]) {
    let _prof = crate::prof::scope("track_row");
    let t = Tokens::current();
    let s = app.engine.session_arc();
    let Some(track) = s.track(id) else { return };
    let selected = s.edit.selected_tracks.contains(&id);
    let head = Rect::from_min_max(row.min, pos2(row.min.x + HEADER_W, row.max.y));
    let (head_bg, lane_bg) = crate::theme::track_backgrounds(track.color, selected, app.ui.track_tint);
    let mut x = head.max.x;
    for &(col, _, _, w) in cols {
        header_column(app, ui, track, col, Rect::from_min_size(pos2(x, row.min.y), vec2(w, row.height())), head_bg);
        x += w;
    }
    let main_h = track.height.points();
    let lane = lane_rect(track, row, tl);
    ui.painter().rect_filled(head, 0.0, head_bg);
    ui.painter().rect_filled(Rect::from_min_size(head.min, vec2(STRIP_W, head.height())), 0.0, rgb(track.color));
    ui.painter().line_segment([pos2(head.min.x, row.max.y + 0.5), pos2(tl.max.x, row.max.y + 0.5)], Stroke::new(1.0, t.border));
    ui.painter().hline(head.min.x + STRIP_W..=head.max.x, head.min.y + 0.5, Stroke::new(1.0, t.edge_light));
    track_header(app, ui, track, head, selected, head_bg);
    ui.painter().vline(tl.min.x - 0.5, row.y_range(), Stroke::new(1.0, t.border));
    let painter = ui.painter().with_clip_rect(lane.intersect(ui.clip_rect()));
    painter.rect_filled(lane, 0.0, lane_bg);
    let s = app.engine.session_arc();
    let view = Range::new(sample_at(&s, tl, tl.min.x), sample_at(&s, tl, tl.max.x));
    let auto_view = AutoParam::parse(&track.view);
    for clip in track.clips() {
        if !clip.range().overlaps(&view) {
            continue;
        }
        draw_clip(app, &painter, &s, track, clip, tl, lane, auto_view.is_some());
    }
    draw_live_take(app, &painter, &s, track, tl, lane);
    if track.is_folder() {
        folder_overview(&painter, &s, track, tl, lane, view);
    }
    crate::video_track::draw_lane(app, &painter, &s, track, tl, lane);
    if crate::warp_view::is_warp_view(track) {
        crate::warp_view::draw(app, ui.ctx(), &painter, &s, track, tl, lane);
    }
    if s.edit.grid_lines {
        grid_lines(&painter, &s, tl, lane);
    }
    if app.ui.show_beat_detective && s.edit.selected_tracks.contains(&track.id) {
        beat_triggers(app, &painter, &s, tl, lane);
    }
    if let Some(p) = &auto_view {
        draw_automation(app, &painter, &s, track, p, tl, lane);
    }
    if track.kind == TrackKind::Master || track.kind == TrackKind::Aux || track.kind == TrackKind::Vca {
        let p = auto_view.clone().unwrap_or(AutoParam::Volume);
        draw_automation(app, &painter, &s, track, &p, tl, lane);
    }
    let sel = s.edit.selection;
    if selected && !sel.is_empty() {
        let x0 = x_of(&s, tl, sel.start).max(lane.min.x);
        let x1 = x_of(&s, tl, sel.end).min(lane.max.x);
        if x1 > x0 {
            painter.rect_filled(Rect::from_min_max(pos2(x0, lane.min.y), pos2(x1, lane.max.y)), 0.0, t.selection);
        }
    }
    lane_interaction(app, ui, track, lane, tl);
    if track.view == "playlists" {
        playlist_lanes(app, ui, track, row, main_h, tl);
    }
    if track.inactive {
        crate::widgets::inactive_veil(ui.painter(), Rect::from_min_max(row.min, pos2(tl.max.x, row.max.y)));
    }
}

fn folder_overview(painter: &egui::Painter, s: &Session, folder: &Track, tl: Rect, lane: Rect, view: Range) {
    let inside = |t: &Track| {
        let mut cur = t.folder;
        for _ in 0..64 {
            match cur {
                Some(f) if f == folder.id => return true,
                Some(f) => cur = s.track(f).and_then(|x| x.folder),
                None => return false,
            }
        }
        false
    };
    let members: Vec<&Track> = s.tracks.iter().filter(|t| !t.is_folder() && inside(t)).collect();
    if members.is_empty() {
        return;
    }
    let body = lane.shrink2(vec2(0.0, 3.0));
    let h = (body.height() / members.len() as f32).max(2.0);
    for (i, m) in members.iter().enumerate() {
        let y0 = body.min.y + i as f32 * h;
        if y0 >= body.max.y {
            break;
        }
        let col = rgb(m.color);
        for c in m.clips().iter().filter(|c| c.range().overlaps(&view)) {
            let x0 = x_of(s, tl, c.start).max(lane.min.x);
            let x1 = x_of(s, tl, c.end()).min(lane.max.x);
            if x1 > x0 {
                let r = Rect::from_min_max(pos2(x0, y0 + 0.5), pos2(x1.max(x0 + 1.0), (y0 + h - 0.5).min(body.max.y)));
                painter.rect_filled(r, 1.0, col.gamma_multiply(if c.muted { 0.3 } else { 0.85 }));
            }
        }
    }
}

fn playlist_lanes(app: &mut SoundApp, ui: &mut Ui, track: &Track, row: Rect, main_h: f32, tl: Rect) {
    let t = Tokens::current();
    let s = app.engine.session_arc();
    let mut y = row.min.y + main_h;
    for (i, pl) in track.playlists.iter().enumerate() {
        if i == track.active_playlist {
            continue;
        }
        let lane = Rect::from_min_max(pos2(tl.min.x, y), pos2(tl.max.x, y + LANE_H));
        let head = Rect::from_min_max(pos2(row.min.x + 12.0, y), pos2(tl.min.x, y + LANE_H));
        ui.painter().rect_filled(lane, 0.0, t.playlist_lane);
        ui.painter().text(pos2(head.min.x + 4.0, head.center().y), Align2::LEFT_CENTER, &pl.name, regular(10.5), t.text_dim);
        let painter = ui.painter().with_clip_rect(lane.intersect(ui.clip_rect()));
        for c in &pl.clips {
            draw_clip(app, &painter, &s, track, c, tl, lane, false);
        }
        let resp = ui.interact(lane, ui.id().with(("pl_lane", track.id.0, i)), Sense::click());
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let at = sample_at(&s, tl, p.x);
            let sel = s.edit.selection;
            let range = if !sel.is_empty() && sel.contains(at) {
                Some((sel.start, sel.end))
            } else {
                pl.clips.iter().find(|c| c.range().contains(at)).map(|c| (c.start, c.end()))
            };
            if let Some((a, b)) = range {
                let _ = app.run("track.playlist_promote", json!({"track": track.id.0, "playlist": i, "start": a, "end": b}));
            }
        }
        resp.on_hover_text(t!("Click a take (or the selection) to promote it to the main playlist"));
        y += LANE_H;
    }
}

fn track_header(app: &mut SoundApp, ui: &mut Ui, track: &Track, head: Rect, selected: bool, head_bg: Color32) {
    let _prof = crate::prof::scope("header");
    let t = Tokens::current();
    let id = track.id;
    let edge = Rect::from_min_max(pos2(head.min.x, head.max.y - 4.0), pos2(head.max.x, head.max.y + 2.0));
    let eresp = ui.interact(edge, ui.id().with(("hedge", id.0)), Sense::drag());
    if eresp.hovered() || eresp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if eresp.drag_started() {
        ui.data_mut(|d| d.insert_temp(eresp.id, track.height));
    }
    if eresp.dragged()
        && let Some(p) = ui.ctx().pointer_latest_pos()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin()).filter(|o| o.y != p.y)
    {
        let start = ui.data(|d| d.get_temp::<TrackHeight>(eresp.id)).unwrap_or(track.height);
        let want = start.points() + p.y - origin.y;
        let m = ui.input(|i| i.modifiers);
        let best = if m.command {
            TrackHeight::from_points(want)
        } else {
            TrackHeight::ALL.into_iter().min_by_key(|h| ((h.points() - want).abs() * 10.0) as i64).unwrap_or(start)
        };
        let s = app.engine.session();
        let tracks = height_targets(s, m, &[id]);
        if tracks.iter().any(|t| s.track(TrackId(*t)).is_some_and(|tr| tr.height != best)) {
            let _ = app.engine.execute_merged("track.height", &json!({"tracks": tracks, "height": best.points()}), &format!("track_height:{}", id.0));
            ui.ctx().request_repaint();
        }
    }
    let h = head.height();
    let bg = ui.interact(head, ui.id().with(("hdr", id.0)), Sense::click());
    if bg.clicked() {
        click_track(app, id, ui.input(|i| i.modifiers), in_edit_window);
    }
    if bg.double_clicked() && bg.interact_pointer_pos().is_some_and(|p| p.x < head.min.x + STRIP_W) {
        crate::windows::open_color_palette_for_tracks(app, ui.ctx());
    }
    bg.context_menu(|ui| track_context_menu(app, ui, id));
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(head.min.x + x, head.min.y + y), vec2(w, h));
    let strip = rgb(track.color);
    let ink = shade(strip, -0.8);
    let round = at(2.0, 2.0, 10.0, 10.0);
    let rresp = ui.interact(round, ui.id().with(("options", id.0)), Sense::click());
    ui.painter().circle_filled(round.center(), 5.0, shade(strip, if rresp.hovered() { 0.6 } else { 0.45 }));
    arrow(ui.painter(), round.center(), !track.is_folder() || track.folder_open, ink);
    if track.is_folder() {
        if rresp.on_hover_text(if track.folder_open { "Close folder" } else { "Open folder" }).clicked() {
            let _ = app.run("track.folder_toggle", json!({"track": id.0}));
        }
    } else {
        egui::Popup::menu(&rresp.on_hover_text(t!("Track options"))).show(|ui| track_context_menu(app, ui, id));
    }
    if h >= 40.0 && track.kind.has_playlist() {
        let ar = at(3.0, h - 12.0, 9.0, 9.0);
        let aresp = ui.interact(ar, ui.id().with(("auto_lane", id.0)), Sense::click());
        let showing = AutoParam::parse(&track.view).is_some();
        ui.painter().rect_filled(ar, 1.5, shade(strip, if aresp.hovered() || showing { 0.6 } else { 0.45 }));
        let (a, b) = (ar.min + vec2(2.5, 2.5), ar.max - vec2(2.5, 2.5));
        ui.painter().line_segment([a, b], Stroke::new(1.0, ink));
        ui.painter().circle_filled(a, 1.3, ink);
        ui.painter().circle_filled(b, 1.3, ink);
        if aresp.on_hover_text(if showing { "Hide automation" } else { "Show volume automation" }).clicked() {
            let view = if !showing {
                "volume"
            } else if track.kind.is_midi() {
                "notes"
            } else {
                "waveform"
            };
            let _ = app.run("track.view", json!({"track": id.0, "view": view}));
        }
    }
    let indent = folder_depth(app.engine.session(), track) as f32 * 10.0;
    let name_r = at(16.0 + indent, 1.5, 97.0 - indent, 15.0);
    ui.painter().rect_filled(name_r, 2.0, if selected { t.name_field_sel } else { t.name_field });
    let shown_name = if app.engine.session().edit.flag("edit_view.track_number") {
        let n = app.engine.session().track_index(id).map_or(0, |i| i + 1);
        format!("{n}  {}", track.name)
    } else {
        track.name.clone()
    };
    let name_color = if selected { t.name_sel_text } else { t.name_text };
    ui.painter().with_clip_rect(name_r).text(pos2(name_r.min.x + 1.5, name_r.center().y), Align2::LEFT_CENTER, &shown_name, bold(12.5), name_color);
    let nresp = ui.interact(name_r, ui.id().with(("name", id.0)), Sense::click_and_drag());
    if nresp.double_clicked() {
        app.dialogs.open_rename_track(id, &track.name);
    } else if nresp.clicked() {
        click_track(app, id, ui.input(|i| i.modifiers), in_edit_window);
    }
    nresp.context_menu(|ui| track_context_menu(app, ui, id));
    if nresp.drag_started() {
        app.track_drag = Some(id);
    }
    let pl_r = at(114.0, 1.0, 11.0, 14.5);
    let presp = ui.interact(pl_r, ui.id().with(("pl", id.0)), Sense::click());
    ui.painter().rect_filled(pl_r, 1.5, shade(head_bg, if presp.hovered() { -0.2 } else { -0.35 }));
    arrow(ui.painter(), pos2(pl_r.center().x, pl_r.min.y + 5.75), true, t.strip_text);
    egui::Popup::menu(&presp.on_hover_text(t!("Playlists"))).show(|ui| {
        if ui.button(t!("New...")).clicked() {
            let _ = app.run("track.playlist_new", json!({"track": id.0}));
        }
        if ui.button(t!("Duplicate...")).clicked() {
            let _ = app.run("track.playlist_duplicate", json!({"track": id.0}));
        }
        if ui.button(t!("Delete Unused...")).clicked() {
            let _ = app.run("track.playlist_delete_unused", json!({"track": id.0}));
        }
        ui.separator();
        for (i, p) in track.playlists.iter().enumerate() {
            if ui.selectable_label(i == track.active_playlist, &p.name).clicked() {
                let _ = app.run("track.playlist_select", json!({"track": id.0, "index": i}));
            }
        }
    });
    let m = &track.mixer;
    if h >= 37.0 {
        let (records, mixes) = (track.kind.has_playlist(), track.kind != TrackKind::Master);
        let s = app.engine.session();
        let implied = track.kind != TrackKind::Vca && !m.solo_safe && openpt_mix::any_solo(s) && {
            let mut kept = Vec::new();
            openpt_mix::solo_kept(s, &mut kept);
            kept.binary_search(&track.id).is_err()
        };
        let vca_solo = !m.solo && openpt_mix::soloed(s, track);
        let now = app.position();
        let muted = openpt_mix::muted_at(track, now);
        let vca_mute = !muted && openpt_mix::vca_chain(s, track).any(|v| openpt_mix::muted_at(v, now));
        let keys = [
            (HeaderKey::Rec, m.record_arm, false, "mix.record_arm", records),
            (HeaderKey::Input, m.input_monitor, false, "mix.input_monitor", records),
            (HeaderKey::Solo, m.solo, vca_solo, "mix.solo", mixes),
            (HeaderKey::Mute, muted, implied || vca_mute, "mix.mute", mixes),
        ];
        for (i, (key, lit, implied, cmd, shown)) in keys.into_iter().enumerate() {
            if !shown {
                continue;
            }
            let r = at(23.0 + i as f32 * 26.0, 20.0, 16.0, 16.0);
            let resp = header_toggle(ui, r, id, key, lit, implied);
            let safe = match cmd {
                "mix.solo" => m.solo_safe,
                "mix.record_arm" => m.record_safe,
                _ => false,
            };
            crate::mix_window::safe_mark(ui, r, safe);
            if cmd == "mix.solo" {
                crate::mix_window::solo_button(app, ui, &resp, id);
            } else if crate::widgets::pressed(ui, &resp) {
                crate::mix_window::track_button(app, ui, cmd, id);
            }
        }
    }
    if h >= 55.0 {
        let vresp =
            header_selector(ui, at(17.0, 37.0, 105.0, 16.0), ui.id().with(("view", id.0)), &track_view_label(track, &track.view), t.text, true);
        egui::Popup::menu(&vresp).show(|ui| view_menu(app, ui, track));
    }
    if h >= 72.0 {
        if matches!(track.kind, TrackKind::Audio | TrackKind::Instrument | TrackKind::Aux) {
            let r = at(17.0, 54.0, 13.0, 16.0);
            let resp = ui.interact(r, ui.id().with(("freeze", id.0)), Sense::click());
            raised_key(ui.painter(), r, if track.frozen { t.slot_bypassed } else { t.slot_face }, resp.hovered());
            for a in [0.0f32, 60.0, 120.0] {
                let d = vec2(a.to_radians().sin(), a.to_radians().cos()) * 3.5;
                ui.painter().line_segment([r.center() - d, r.center() + d], Stroke::new(1.5, t.text));
            }
            if resp.on_hover_text(if track.frozen { "Unfreeze" } else { "Freeze" }).clicked() {
                let _ = app.run("track.freeze", json!({"tracks": [id.0]}));
            }
        }
        if !matches!(track.kind, TrackKind::Master | TrackKind::Vca | TrackKind::Folder) {
            let (voice, color) = if track.inactive { ("off", t.text_dim) } else { ("dyn", t.text) };
            let resp = header_selector(ui, at(31.0, 54.0, 31.0, 16.0), ui.id().with(("voice", id.0)), voice, color, false);
            egui::Popup::menu(&resp.on_hover_text(t!("Voice: dyn plays the track, off makes it inactive"))).show(|ui| {
                for (label, inactive) in [("dyn", false), ("off", true)] {
                    if ui.selectable_label(track.inactive == inactive, label).clicked() {
                        let _ = app.run("track.make_inactive", json!({"tracks": [id.0], "inactive": inactive}));
                    }
                }
            });
        }
        let mode = m.automation_mode;
        let col = match mode {
            openpt_model::AutomationMode::Read => t.auto_read,
            openpt_model::AutomationMode::Write => t.auto_write,
            openpt_model::AutomationMode::Touch | openpt_model::AutomationMode::TouchLatch => t.auto_touch,
            openpt_model::AutomationMode::Latch => t.auto_latch,
            _ => t.text_dim,
        };
        let aresp = header_selector(ui, at(63.0, 54.0, 59.0, 16.0), ui.id().with(("auto_mode", id.0)), mode.label(), col, true);
        egui::Popup::menu(&aresp).show(|ui| {
            for m in openpt_model::AutomationMode::ALL {
                if ui.selectable_label(m == mode, m.label()).clicked() {
                    let _ = app.run("mix.automation_mode", json!({"track": id.0, "mode": m.label()}));
                }
            }
        });
    }
    if h >= 88.0 {
        if track.kind.has_playlist() {
            let r = at(17.0, 71.0, 13.0, 16.0);
            let resp = ui.interact(r, ui.id().with(("timebase", id.0)), Sense::click());
            raised_key(ui.painter(), r, t.slot_face, resp.hovered());
            let c = r.center();
            if track.ticks_timebase {
                let green = Color32::from_rgb(86, 172, 103);
                ui.painter().add(Shape::convex_polygon(
                    vec![c + vec2(-3.0, 3.25), c + vec2(3.0, 3.25), c + vec2(1.0, -3.25), c + vec2(-1.0, -3.25)],
                    green,
                    Stroke::NONE,
                ));
                ui.painter().line_segment([c + vec2(0.0, 2.0), c + vec2(2.0, -3.0)], Stroke::new(1.0, t.text));
            } else {
                ui.painter().circle_filled(c, 3.25, Color32::from_rgb(100, 184, 249));
                ui.painter().line_segment([c, c + vec2(0.0, -3.25)], Stroke::new(1.0, t.slot_face[1]));
                ui.painter().line_segment([c, c + vec2(3.25, 0.0)], Stroke::new(1.0, t.slot_face[1]));
            }
            let tip = if track.ticks_timebase { "Timebase: ticks" } else { "Timebase: samples" };
            egui::Popup::menu(&resp.on_hover_text(tip)).show(|ui| {
                for (label, ticks) in [("Samples", false), ("Ticks", true)] {
                    if ui.selectable_label(track.ticks_timebase == ticks, label).clicked() {
                        let _ = app.run("track.timebase", json!({"tracks": [id.0], "ticks": ticks}));
                    }
                }
            });
        }
        let field = at(30.0, 71.0, 92.0, 16.0);
        if matches!(track.kind, TrackKind::Audio | TrackKind::Instrument) {
            let resp = ui.interact(field, ui.id().with(("field", id.0)), Sense::click());
            ui.painter().rect_filled(field, 2.0, shade(head_bg, if resp.hovered() { -0.02 } else { -0.1 }));
            if track.kind == TrackKind::Instrument {
                let name =
                    track.instrument.as_ref().and_then(|i| crate::mix_window::plugin_info(&i.plugin)).map_or("no instrument", |p| p.short_name);
                ui.painter().with_clip_rect(field).text(pos2(field.min.x + 5.0, field.center().y), Align2::LEFT_CENTER, name, bold(10.0), t.text);
                egui::Popup::menu(&resp.on_hover_text(t!("Instrument")))
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| crate::mix_window::instrument_menu(app, ui, id));
            } else {
                let c = pos2(field.min.x + 7.0, field.center().y);
                ui.painter().line_segment([c + vec2(0.0, -3.5), c + vec2(0.0, 1.0)], Stroke::new(1.0, t.text));
                ui.painter().add(Shape::convex_polygon(vec![c + vec2(0.0, 0.5), c + vec2(3.0, 3.5), c + vec2(-3.0, 3.5)], t.text, Stroke::NONE));
                if let Some(alg) = &track.elastic {
                    ui.painter().with_clip_rect(field).text(
                        pos2(field.min.x + 14.0, field.center().y),
                        Align2::LEFT_CENTER,
                        elastic_label(alg),
                        bold(10.0),
                        t.text,
                    );
                }
                egui::Popup::menu(&resp.on_hover_text(t!("Elastic Audio"))).show(|ui| {
                    for alg in ["none", "polyphonic", "rhythmic", "monophonic", "varispeed", "x-form"] {
                        let current = track.elastic.as_deref().unwrap_or("none") == alg;
                        if ui.selectable_label(current, t!(elastic_label(alg))).clicked() {
                            let _ = app.run("track.elastic", json!({"tracks": [id.0], "algorithm": alg}));
                        }
                    }
                });
            }
        }
    }
    let md = app.meters.get(&id).copied().unwrap_or_default();
    let meter_r = Rect::from_min_max(pos2(head.max.x - 8.0, head.min.y + 1.0), pos2(head.max.x, head.max.y - 1.5));
    header_meter(ui, meter_r, &md, track.channels() >= 2);
    crate::mix_window::clear_clips_on_click(app, ui, meter_r, ("header_meter", track.id.0));
}

fn elastic_label(alg: &str) -> &'static str {
    match alg {
        "polyphonic" => "Polyphonic",
        "rhythmic" => "Rhythmic",
        "monophonic" => "Monophonic",
        "varispeed" => "Varispeed",
        "x-form" => "X-Form",
        _ => "None",
    }
}

fn arrow(p: &egui::Painter, c: Pos2, down: bool, color: Color32) {
    let pts = if down {
        vec![c + vec2(-2.5, -1.75), c + vec2(2.5, -1.75), c + vec2(0.0, 1.75)]
    } else {
        vec![c + vec2(-1.75, -2.5), c + vec2(1.75, 0.0), c + vec2(-1.75, 2.5)]
    };
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn header_selector(ui: &Ui, r: Rect, id: egui::Id, text: &str, color: Color32, menu: bool) -> egui::Response {
    let resp = ui.interact(r, id, Sense::click());
    raised_key(ui.painter(), r, Tokens::current().slot_face, resp.hovered());
    let tr = if menu { r.with_max_x(r.max.x - 7.0) } else { r };
    ui.painter().with_clip_rect(tr.shrink(1.0)).text(tr.center(), Align2::CENTER_CENTER, text, bold(10.0), color);
    if menu {
        arrow(ui.painter(), pos2(r.max.x - 5.5, r.min.y + 5.75), true, Tokens::current().text);
    }
    resp
}

#[derive(Clone, Copy, PartialEq)]
enum HeaderKey {
    Rec,
    Input,
    Solo,
    Mute,
}

fn header_toggle(ui: &Ui, r: Rect, track: TrackId, key: HeaderKey, lit: bool, implied: bool) -> egui::Response {
    let t = Tokens::current();
    let (label, color) = match key {
        HeaderKey::Rec => ("Record enable", t.rec),
        HeaderKey::Input => ("Input monitoring", t.input),
        HeaderKey::Solo => ("Solo", t.solo),
        HeaderKey::Mute => ("Mute", t.mute),
    };
    let resp = ui.interact(r, ui.id().with((label, track.0)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), lit, label));
    let rec = key == HeaderKey::Rec;
    let (tint, k) = if lit {
        (color, 0.85)
    } else if implied {
        (shade(color, -0.35), 0.55)
    } else if rec {
        (shade(color, -0.5), 0.35)
    } else {
        (color, 0.0)
    };
    let [top, bottom] = [shade(t.strip_key, 0.06), t.strip_key].map(|f| f.lerp_to_gamma(tint, k));
    raised_key(ui.painter(), r, [shade(top, 0.08), shade(bottom, -0.12)], resp.hovered());
    let ink = if lit {
        t.text_dark
    } else if implied {
        t.strip_text.lerp_to_gamma(color, 0.3)
    } else {
        t.strip_text
    };
    if rec {
        ui.painter().circle_filled(r.center(), 4.0, if lit { Color32::WHITE } else { t.strip_text.lerp_to_gamma(color, 0.3) });
    } else {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, label.get(..1).unwrap_or_default(), bold(11.0), ink);
    }
    resp.on_hover_text(label)
}

fn header_meter(ui: &Ui, r: Rect, md: &crate::MeterDisplay, stereo: bool) {
    let t = Tokens::current();
    let p = ui.painter();
    p.rect_filled(r, 0.0, Color32::BLACK);
    let inner = r.shrink(1.0);
    let clip = inner.with_max_y(inner.min.y + 4.0);
    p.rect_filled(clip, 0.0, if md.clip { t.meter_red } else { t.meter_red.gamma_multiply(0.18) });
    let body = inner.with_min_y(clip.max.y + 1.0);
    let n = if stereo { 2 } else { 1 };
    let w = (body.width() - (n - 1) as f32) / n as f32;
    let (amber, red) = crate::widgets::meter_zones();
    for ch in 0..n {
        let bar = Rect::from_min_size(pos2(body.min.x + ch as f32 * (w + 1.0), body.min.y), vec2(w, body.height()));
        let y = |f: f32| bar.max.y - bar.height() * f;
        let lv = crate::widgets::shown_pos(md.shown(ch));
        for (lo, hi, col) in [(0.0, amber, t.meter_green), (amber, red, t.meter_yellow), (red, 1.0, t.meter_red)] {
            p.rect_filled(Rect::from_x_y_ranges(bar.x_range(), y(hi)..=y(lo)), 0.0, col.gamma_multiply(0.18));
            if lv > lo {
                p.rect_filled(Rect::from_x_y_ranges(bar.x_range(), y(lv.min(hi))..=y(lo)), 0.0, col);
            }
        }
        let hv = crate::widgets::shown_pos(md.hold[ch]);
        if hv > 0.01 {
            p.hline(bar.x_range(), y(hv), Stroke::new(1.0, if hv > red { t.meter_red } else { t.meter_yellow }));
        }
    }
}

fn column_ui(ui: &mut Ui, col: &str, r: Rect) -> Ui {
    ui.new_child(egui::UiBuilder::new().id_salt(("edit_column", col)).max_rect(r))
}

fn header_column(app: &mut SoundApp, ui: &mut Ui, track: &Track, col: &str, r: Rect, head_bg: Color32) {
    let _prof = crate::prof::scope("header_cols");
    match col {
        "io" => io_column(app, ui, track, r),
        "comments" => {
            ui.painter().rect_filled(r, 0.0, head_bg);
            ui.painter().vline(r.min.x, r.y_range(), Stroke::new(1.0, Tokens::current().border));
            let mut c = track.comments.clone();
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(3.0)));
            if child.add(egui::TextEdit::multiline(&mut c).desired_width(r.width() - 6.0).font(regular(10.0))).changed() {
                let _ =
                    app.engine.execute_merged("track.comments", &json!({"track": track.id.0, "comments": c}), &format!("comments:{}", track.id.0));
            }
        }
        _ => plugin_column(app, ui, track, col, r),
    }
}

fn io_column(app: &mut SoundApp, ui: &mut Ui, track: &Track, r: Rect) {
    let t = Tokens::current();
    let id = track.id;
    ui.painter().rect_filled(r, 0.0, t.slot_well);
    let ui = column_ui(ui, "io", r);
    let row = |y: f32, h: f32| (r.height() >= y + h + 1.0).then_some(Rect::from_min_size(r.min + vec2(7.0, y), vec2(r.width() - 14.0, h)));
    if let Some(input) = row(4.0, 15.0) {
        let resp = header_selector(&ui, input, ui.id().with(("in", id.0)), &crate::mix_window::input_name(app, track), t.text, true);
        crate::mix_window::route_popup(app, &resp.on_hover_text(t!("Input")), id, true);
    }
    if let Some(out) = row(21.0, 17.0) {
        let (sel, fader) = (out.with_max_x(out.max.x - 11.0), out.with_min_x(out.max.x - 11.0));
        let resp = ui.interact(sel, ui.id().with(("out", id.0)), Sense::click());
        let fresp = ui.interact(fader, ui.id().with(("out_fader", id.0)), Sense::click());
        raised_key(ui.painter(), out, t.slot_face, resp.hovered() || fresp.hovered());
        groove(ui.painter(), fader.min.x - 0.5, out.min.y + 1.0..=out.max.y - 1.0, t.slot_face[0]);
        let name = crate::mix_window::route_name(app, &track.mixer.output);
        ui.painter().with_clip_rect(sel.shrink(1.0)).text(sel.center(), Align2::CENTER_CENTER, name, bold(10.0), t.text);
        let c = fader.center() + vec2(0.5, 0.0);
        ui.painter().vline(c.x, c.y - 5.0..=c.y + 5.0, Stroke::new(1.0, t.text));
        ui.painter().rect_filled(Rect::from_center_size(c + vec2(0.0, -1.5), vec2(5.0, 2.5)), 0.5, t.text);
        crate::mix_window::route_popup(app, &resp.on_hover_text(t!("Output")), id, false);
        if fresp.on_hover_text(t!("Show in the Mix window")).clicked() {
            let _ = app.run("edit.select", json!({"tracks": [id.0]}));
            let _ = app.run("window.mix", json!({}));
        }
    }
    if let Some(vr) = row(45.0, 30.0).map(|vr| vr.shrink2(vec2(1.0, 0.0))) {
        ui.painter().rect_filled(vr, 2.0, Color32::from_gray(15));
        ui.painter().rect_filled(vr.shrink(1.5), 1.5, t.counter_bg);
        let m = &track.mixer;
        let panner = crate::mix_window::has_panner(app, track);
        let pan = if !panner {
            "-".into()
        } else {
            (0..m.pan.len().min(2)).map(|i| crate::widgets::pan_text(app.shown_pan(track, i))).collect::<Vec<_>>().join(" ")
        };
        let ink = t.counter_text;
        let stereo = panner && m.pan.len() >= 2;
        if stereo {
            let y = vr.min.y + 22.0;
            for (k, align, x) in [(0, Align2::LEFT_CENTER, vr.min.x + 7.0), (1, Align2::RIGHT_CENTER, vr.max.x - 6.5)] {
                let v = crate::widgets::pan_text(app.shown_pan(track, k));
                ui.painter().text(pos2(x, y), align, v, bold(10.0), ink);
            }
            ui.painter().vline(vr.center().x, vr.min.y + 17.0..=vr.max.y - 2.0, Stroke::new(1.0, Color32::from_gray(45)));
        }
        let rows: &[(f32, &str, String)] =
            &[(7.5, "vol", crate::widgets::db_text(app.shown_volume(track))), (22.0, "pan", pan)][..if stereo { 1 } else { 2 }];
        for (y, label, value) in rows.iter().cloned() {
            let lr = ui.painter().text(pos2(vr.min.x + 7.0, vr.min.y + y), Align2::LEFT_CENTER, label, bold(10.0), ink);
            let room = vr.max.x - 6.5 - (lr.max.x + 6.0);
            let size =
                [10.0f32, 9.0, 8.0].into_iter().find(|s| ui.painter().layout_no_wrap(value.clone(), bold(*s), ink).size().x <= room).unwrap_or(7.5);
            ui.painter().text(pos2(vr.max.x - 6.5, vr.min.y + y), Align2::RIGHT_CENTER, value, bold(size), ink);
        }
        ui.painter().hline(vr.min.x + 7.0..=vr.max.x - 6.0, vr.min.y + 14.5, Stroke::new(1.0, Color32::from_gray(35)));
        let vol = app.shown_volume(track);
        let pan: Vec<f32> = (0..m.pan.len()).map(|i| app.shown_pan(track, i)).collect();
        let mid = vr.min.y + 14.5;
        let lines = [Rect::from_min_max(vr.min, pos2(vr.max.x, mid)), Rect::from_min_max(pos2(vr.min.x, mid), vr.max)];
        for (i, hr) in lines.into_iter().enumerate().take(if panner { 2 } else { 1 }) {
            let tip = if i == 0 { "Volume · Alt-click: 0 dB" } else { "Pan · Alt-click: centre" };
            let resp = ui.interact(hr, ui.id().with(("io_readout", id.0, i)), Sense::click_and_drag()).on_hover_text(tip);
            let alt_click = resp.clicked() && crate::mix_window::click_mods(&ui).alt;
            if alt_click {
                if i == 0 {
                    crate::mix_window::ui_volume(app, &ui, id, 0.0);
                } else {
                    for k in 0..pan.len().min(2) {
                        let v = if pan.len() == 2 { [-1.0, 1.0][k] } else { 0.0 };
                        crate::mix_window::ui_pan(app, &ui, id, k, v);
                    }
                }
                continue;
            }
            let press = if resp.drag_started() {
                ui.input(|x| x.pointer.press_origin())
            } else if resp.clicked() {
                resp.interact_pointer_pos()
            } else {
                None
            };
            if let Some(p) = press {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("io_mini_fader"), (id.0, i, p)));
                let pass = ui.ctx().cumulative_pass_nr();
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("io_mini_fader_opened"), pass));
            }
            let dx = if i == 0 { -resp.drag_delta().y } else { resp.drag_delta().x };
            if resp.dragged() && dx != 0.0 {
                let k = dx / MINI_FADER_TRAVEL * if ui.input(|x| x.modifiers.command || x.modifiers.ctrl) { 0.1 } else { 1.0 };
                if i == 0 {
                    let db = openpt_model::fader_pos_to_db((openpt_model::fader_db_to_pos(vol) + k).clamp(0.0, 1.0)).clamp(-144.0, 12.0);
                    crate::mix_window::ui_volume(app, &ui, id, db);
                } else {
                    let side = ui.input(|x| x.pointer.press_origin()).map_or(0, |o| usize::from(stereo && o.x >= vr.center().x));
                    if let Some(p0) = pan.get(side) {
                        crate::mix_window::ui_pan(app, &ui, id, side, (p0 + 2.0 * k).clamp(-1.0, 1.0));
                    }
                }
            }
            if resp.drag_stopped() {
                ui.ctx().data_mut(|d| d.remove::<(u64, usize, Pos2)>(egui::Id::new("io_mini_fader")));
            }
        }
    }
}

const MINI_FADER_TRAVEL: f32 = 160.0;

pub(crate) fn io_mini_fader(app: &mut SoundApp, ctx: &egui::Context) {
    let key = egui::Id::new("io_mini_fader");
    let Some((tid, which, press)) = ctx.data(|d| d.get_temp::<(u64, usize, Pos2)>(key)) else { return };
    let Some(track) = app.engine.session().track(TrackId(tid)).cloned() else {
        ctx.data_mut(|d| d.remove::<(u64, usize, Pos2)>(key));
        return;
    };
    let t = Tokens::current();
    let vol = app.shown_volume(&track);
    let shown_pans: Vec<f32> = (0..track.mixer.pan.len().min(2)).map(|i| app.shown_pan(&track, i)).collect();
    let pos0 = if which == 0 { openpt_model::fader_db_to_pos(vol) } else { shown_pans.first().map_or(0.5, |p| (p + 1.0) * 0.5) };
    let at_key = key.with(("at", tid, which, press.x.to_bits(), press.y.to_bits()));
    let at = ctx.data(|d| d.get_temp::<Pos2>(at_key)).unwrap_or_else(|| {
        let at = if which == 0 {
            press - vec2(6.0 + 11.0, 6.0 + 5.0 + MINI_FADER_TRAVEL * (1.0 - pos0))
        } else {
            press - vec2(6.0 + 5.0 + MINI_FADER_TRAVEL * pos0, 6.0 + 9.0)
        };
        ctx.data_mut(|d| d.insert_temp(at_key, at));
        at
    });
    let area = egui::Area::new(key.with("area")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
        egui::Frame::new().fill(t.dialog_bg).stroke(Stroke::new(1.0, t.border)).corner_radius(2).inner_margin(6).show(ui, |ui| {
            ui.set_max_width(if which == 0 { 70.0 } else { MINI_FADER_TRAVEL + 10.0 + 8.0 + 62.0 });
            let pans: Vec<f32> = if which == 1 { shown_pans.clone() } else { vec![] };
            let rows = if which == 0 { 1 } else { pans.len().max(1) };
            for k in 0..rows {
                let layout = if which == 0 { egui::Layout::top_down(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
                ui.with_layout(layout, |ui| {
                    let (pos, label) = if which == 0 {
                        (openpt_model::fader_db_to_pos(vol), format!("{} dB", crate::widgets::db_text(vol)))
                    } else {
                        let p = pans.get(k).copied().unwrap_or(0.0);
                        ((p + 1.0) * 0.5, crate::widgets::pan_text(p))
                    };
                    let vertical = which == 0;
                    let size = if vertical { vec2(22.0, MINI_FADER_TRAVEL + 10.0) } else { vec2(MINI_FADER_TRAVEL + 10.0, 18.0) };
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
                    let along = |r: Rect, k: f32| {
                        if vertical {
                            pos2(r.center().x, r.max.y - 5.0 - MINI_FADER_TRAVEL * k)
                        } else {
                            pos2(r.min.x + 5.0 + MINI_FADER_TRAVEL * k, r.center().y)
                        }
                    };
                    let slot = if vertical { vec2(4.0, MINI_FADER_TRAVEL) } else { vec2(MINI_FADER_TRAVEL, 4.0) };
                    ui.painter().rect_filled(Rect::from_center_size(r.center(), slot), 2.0, t.fader_track);
                    let c = along(r, pos);
                    let cap = if vertical { vec2(16.0, 9.0) } else { vec2(9.0, 16.0) };
                    ui.painter().rect(
                        Rect::from_center_size(c, cap),
                        2.0,
                        Color32::from_gray(200),
                        Stroke::new(1.0, Color32::from_gray(40)),
                        StrokeKind::Inside,
                    );
                    if vertical {
                        ui.painter().hline(c.x - 5.0..=c.x + 5.0, c.y, Stroke::new(1.0, Color32::from_gray(40)));
                    } else {
                        ui.painter().vline(c.x, c.y - 5.0..=c.y + 5.0, Stroke::new(1.0, Color32::from_gray(40)));
                    }
                    let alt = resp.clicked() && crate::mix_window::click_mods(ui).alt;
                    let fine = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
                    let new_pos = if alt {
                        Some(if which == 0 {
                            openpt_model::fader_db_to_pos(0.0)
                        } else if rows == 2 {
                            k as f32
                        } else {
                            0.5
                        })
                    } else if resp.dragged() {
                        let d = if vertical { -resp.drag_delta().y } else { resp.drag_delta().x };
                        Some((pos + d / MINI_FADER_TRAVEL * if fine { 0.1 } else { 1.0 }).clamp(0.0, 1.0))
                    } else if resp.clicked() {
                        resp.interact_pointer_pos().map(|p| {
                            if vertical { (r.max.y - 5.0 - p.y) / MINI_FADER_TRAVEL } else { (p.x - r.min.x - 5.0) / MINI_FADER_TRAVEL }
                                .clamp(0.0, 1.0)
                        })
                    } else {
                        None
                    };
                    if let Some(np) = new_pos {
                        if which == 0 {
                            let db = openpt_model::fader_pos_to_db(np).clamp(-144.0, 12.0);
                            crate::mix_window::ui_volume(app, ui, TrackId(tid), db);
                        } else {
                            crate::mix_window::ui_pan(app, ui, TrackId(tid), k, np * 2.0 - 1.0);
                        }
                    }
                    crate::widgets::value_box(ui, |ui| {
                        ui.add_sized([58.0, 18.0], egui::Label::new(egui::RichText::new(label).color(t.field_text).font(bold(10.5))))
                    });
                });
            }
        });
    });
    let opened: u64 = ctx.data(|d| d.get_temp(egui::Id::new("io_mini_fader_opened"))).unwrap_or(0);
    let fresh = ctx.cumulative_pass_nr() <= opened + 1;
    if (!fresh && area.response.clicked_elsewhere()) || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<(u64, usize, Pos2)>(key));
    }
}

fn plugin_column(app: &mut SoundApp, ui: &mut Ui, track: &Track, col: &str, r: Rect) {
    let t = Tokens::current();
    ui.painter().rect_filled(r, 0.0, t.slot_well);
    let rows = if r.height() < 16.0 { 0 } else { ((r.height() - 16.0) / 18.0) as usize + 1 };
    let cell = |row: usize| Rect::from_min_size(pos2(r.min.x + 4.0, r.min.y + 1.0 + row as f32 * 18.0), vec2(r.width() - 8.0, 15.0));
    let square = |i: usize, row: usize| Rect::from_min_size(cell(row).min + vec2(i as f32 * 14.0, 0.0), vec2(10.0, 15.0));
    let mut ui = column_ui(ui, col, r);
    if col == "instruments" {
        if rows > 0 && track.kind == TrackKind::Instrument {
            crate::mix_window::instrument_slot(app, &mut ui, track, cell(0));
        }
        return;
    }
    let off = if col.ends_with("ae") { 0 } else { 5 };
    let slot = if col.starts_with("inserts") { crate::mix_window::insert_slot } else { crate::mix_window::send_slot };
    let n = match rows {
        0 => 0,
        1 | 2 => 5,
        _ => rows.min(5),
    };
    for i in 0..n {
        slot(app, &mut ui, track, off + i, if rows < 3 { square(i, 0) } else { cell(i) });
    }
    if rows == 2 {
        for i in 0..5 {
            ui.painter().rect_filled(square(i, 1), 1.5, t.slot_empty);
        }
    }
}

fn view_label(v: &str) -> String {
    match AutoParam::parse(v) {
        Some(p) => p.label(),
        None => v.to_string(),
    }
}

fn track_view_label(track: &Track, v: &str) -> String {
    if let Some(AutoParam::Plugin { slot, param }) = AutoParam::parse(v)
        && let Some(Some(ins)) = track.mixer.inserts.get(usize::from(slot))
        && let Some(pi) = crate::mix_window::plugin_info(&ins.plugin).and_then(|i| i.param(&param))
    {
        return format!("{} {}", (b'a' + slot) as char, pi.name);
    }
    if let Some(AutoParam::Plugin { slot, param }) = AutoParam::parse(v)
        && param == openpt_model::BYPASS_PARAM
    {
        return format!("{} Master Bypass", (b'a' + slot) as char);
    }
    if track.mixer.pan.len() == 2 {
        match v {
            "pan" => return "pan left".into(),
            "pan2" => return "pan right".into(),
            _ => {}
        }
    }
    view_label(v)
}

fn view_menu(app: &mut SoundApp, ui: &mut Ui, track: &Track) {
    let id = track.id.0;
    let mut opts: Vec<&str> = Vec::new();
    if track.kind.is_midi() {
        opts.extend(["notes", "regions", "blocks"]);
    } else if track.kind.has_playlist() {
        opts.extend(["waveform", "blocks", "playlists"]);
        if track.elastic.as_deref().is_some_and(|a| a != "none") {
            opts.extend(["warp", "analysis"]);
        }
    }
    opts.push("volume");
    if crate::mix_window::has_panner(app, track) {
        opts.extend(if track.mixer.pan.len() == 2 { &["pan", "pan2"][..] } else { &["pan"][..] });
    }
    if app.engine.session().edit.flag(&format!("object.{}", id)) || app.engine.session().main_format().channels() > 2 {
        opts.extend(["surround_x", "surround_y", "surround_z", "surround_size"]);
    }
    opts.push("mute");
    for o in opts {
        if ui.selectable_label(track.view == o, track_view_label(track, o)).clicked() {
            let _ = app.run("track.view", json!({"track": id, "view": o}));
        }
    }
    for (slot, snd) in track.mixer.sends.iter().enumerate() {
        let Some(snd) = snd else { continue };
        let which = (b'a' + slot as u8) as char;
        let title = format!("Send {} · {}", which.to_ascii_uppercase(), crate::mix_window::route_name(app, &snd.target));
        ui.menu_button(title, |ui| {
            for (kind, label) in [("level", "Level"), ("pan", "Pan"), ("mute", "Mute")] {
                let v = format!("send_{which}_{kind}");
                if ui.selectable_label(track.view == v, label).clicked() {
                    let _ = app.run("track.view", json!({"track": id, "view": v}));
                    ui.close();
                }
            }
        });
    }
    for (slot, ins) in track.mixer.inserts.iter().enumerate() {
        let Some(ins) = ins else { continue };
        let Some(info) = crate::mix_window::plugin_info(&ins.plugin) else { continue };
        let shown: Vec<(&str, &str)> = std::iter::once((openpt_model::BYPASS_PARAM, "Master Bypass"))
            .chain(info.params.iter().map(|p| (p.id, p.name)))
            .filter(|(pid, _)| app.automation_enabled(track.id, slot, pid))
            .collect();
        let title = format!("{} · {}", (b'A' + slot as u8) as char, info.name);
        let last = app.learn.last_param.clone().filter(|(t, n, _)| (*t, *n) == (track.id, slot)).and_then(|(_, _, p)| info.param(&p));
        ui.menu_button(title, |ui| {
            if let Some(p) = last
                && ui.button(format!("{}: {}", t!("Automate Last Touched"), p.name)).clicked()
            {
                app.automate_param(track.id, slot, p.id);
                ui.close();
            }
            if ui.button(t!("Choose Parameters...")).clicked() {
                crate::plugin_ui::open_automation_dialog(ui.ctx(), track.id, slot);
                ui.close();
            }
            if shown.is_empty() {
                return;
            }
            ui.separator();
            let max_h = (ui.ctx().content_rect().height() - 80.0).max(160.0);
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                for (pid, name) in shown {
                    let v = format!("plugin:{}:{pid}", (b'a' + slot as u8) as char);
                    if ui.selectable_label(track.view == v, name).clicked() {
                        let _ = app.run("track.view", json!({"track": id, "view": v}));
                        ui.close();
                    }
                }
            });
        });
    }
}

pub(crate) fn track_context_menu(app: &mut SoundApp, ui: &mut Ui, id: TrackId) {
    let tid = id.0;
    let items: [(&str, &str); 11] = [
        ("Rename...", "ui.rename_track"),
        ("Duplicate...", "track.duplicate"),
        ("Make Inactive", "track.make_inactive"),
        ("Hide", "track.hide"),
        ("Delete", "track.delete"),
        ("Split into Mono", "track.split_into_mono"),
        ("Commit...", "track.commit"),
        ("Freeze", "track.freeze"),
        ("Remove All Sends", "mix.sends_remove_all"),
        ("Move to New Folder...", "track.move_to_new_folder"),
        ("Group...", "track.group"),
    ];
    let selection: Vec<u64> = {
        let selected = &app.engine.session().edit.selected_tracks;
        if selected.contains(&id) { selected.iter().map(|track| track.0).collect() } else { vec![tid] }
    };
    let all_inactive = {
        let s = app.engine.session();
        selection.iter().all(|t| s.track(TrackId(*t)).is_some_and(|t| t.inactive))
    };
    for (label, cmd) in items {
        let label = if cmd == "track.make_inactive" && all_inactive { "Make Active" } else { label };
        if ui.button(label).clicked() {
            if cmd == "ui.rename_track" {
                let name = app.engine.session().track(id).map(|t| t.name.clone()).unwrap_or_default();
                app.dialogs.open_rename_track(id, &name);
            } else if cmd == "track.move_to_new_folder" {
                app.dialogs.open_new_folder(selection.clone());
            } else {
                let _ = app.run(cmd, json!({"tracks": selection}));
            }
        }
    }
    ui.separator();
    if ui.button(t!("Save Track Preset...")).clicked() {
        let name = app.engine.session().track(id).map(|t| t.name.clone()).unwrap_or_default();
        app.dialogs.open =
            Some(crate::dialogs::Dialog::SaveTrackPreset { track: tid, name, category: crate::track_presets::DEFAULT_CATEGORY.into() });
        ui.close();
    }
    #[cfg(not(target_arch = "wasm32"))]
    if app.engine.session().track(id).is_some_and(|t| t.kind == openpt_model::TrackKind::Audio) && ui.button(t!("Audio to MIDI...")).clicked() {
        crate::audio_to_midi::open(app, Some(id));
        ui.close();
    }
    ui.menu_button(t!("Recall Track Preset"), |ui| {
        crate::track_presets::recall_menu(ui, &mut |p| {
            let r = app.run("track.load_preset", json!({"path": p.path.display().to_string(), "tracks": selection}));
            if let Err(e) = r {
                app.ui.status = e;
            }
        });
    });
    if let Some(t) = app.engine.session().track(id)
        && t.kind.is_midi()
    {
        let current_ch = t.midi_channel;
        ui.menu_button(t!("MIDI Channel"), |ui| {
            if ui.selectable_label(current_ch.is_none(), t!("Omni (All)")).clicked() {
                let _ = app.run("track.midi_channel", json!({"tracks": selection, "channel": "omni"}));
                ui.close();
            }
            ui.separator();
            for ch in 1..=16 {
                let is_current = current_ch == Some(ch - 1);
                if ui.selectable_label(is_current, format!("Channel {ch}")).clicked() {
                    let _ = app.run("track.midi_channel", json!({"tracks": selection, "channel": ch}));
                    ui.close();
                }
            }
        });
    }
    let folders: Vec<(u64, String)> = app
        .engine
        .session()
        .tracks
        .iter()
        .filter(|track| track.is_folder() && !selection.contains(&track.id.0))
        .map(|track| (track.id.0, track.name.clone()))
        .collect();
    if !folders.is_empty() {
        ui.menu_button(t!("Move to Folder"), |ui| {
            for (folder, name) in &folders {
                if ui.button(name).clicked() {
                    let _ = app.run("track.move_to_folder", json!({"tracks": selection, "folder": folder}));
                }
            }
        });
    }
    if app.engine.session().track(id).is_some_and(|track| track.folder.is_some()) && ui.button(t!("Remove from Folder")).clicked() {
        let _ = app.run("track.remove_from_folder", json!({"tracks": selection}));
    }
    ui.separator();
    let (kind, playlists, active, elastic) = match app.engine.session().track(id) {
        Some(t) => (t.kind, t.playlists.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), t.active_playlist, t.elastic.clone()),
        None => return,
    };
    if kind.has_playlist() || kind == openpt_model::TrackKind::Aux {
        ui.menu_button(t!("Input"), |ui| crate::mix_window::route_menu(app, ui, id, true));
    }
    if kind != openpt_model::TrackKind::Master {
        ui.menu_button(t!("Output"), |ui| crate::mix_window::route_menu(app, ui, id, false));
    }
    if kind.has_playlist() {
        ui.menu_button(t!("Playlists"), |ui| {
            for (label, cmd) in
                [("New...", "track.playlist_new"), ("Duplicate...", "track.playlist_duplicate"), ("Delete Unused...", "track.playlist_delete_unused")]
            {
                if ui.button(label).clicked() {
                    let _ = app.run(cmd, json!({"track": tid}));
                    ui.close();
                }
            }
            ui.separator();
            for (i, name) in playlists.iter().enumerate() {
                if ui.selectable_label(i == active, name).clicked() {
                    let _ = app.run("track.playlist_select", json!({"track": tid, "index": i}));
                    ui.close();
                }
            }
        });
    }
    if kind.has_playlist() && !kind.is_midi() {
        ui.menu_button(t!("Elastic Audio"), |ui| {
            for alg in ["none", "polyphonic", "rhythmic", "monophonic", "varispeed", "x-form"] {
                if ui.selectable_label(elastic.as_deref().unwrap_or("none") == alg, elastic_label(alg)).clicked() {
                    let _ = app.run("track.elastic", json!({"tracks": selection, "algorithm": alg}));
                    ui.close();
                }
            }
        });
    }
    if ui.button(t!("Scroll into View")).clicked() {
        let _ = app.run("track.scroll_to", json!({"track": tid}));
        ui.close();
    }
    if kind.has_playlist() && ui.button(t!("Bounce...")).clicked() {
        let _ = app.run("edit.select", json!({"tracks": selection, "exact": true}));
        crate::menus::invoke_menu(app, "track.bounce", "");
        ui.close();
    }
    ui.separator();
    ui.menu_button(t!("Track Height"), |ui| {
        for h in TrackHeight::ALL {
            if ui.button(h.label()).clicked() {
                let own: Vec<TrackId> = selection.iter().map(|&t| TrackId(t)).collect();
                let tracks = height_targets(app.engine.session(), ui.input(|i| i.modifiers), &own);
                let _ = app.run("track.height", json!({"tracks": tracks, "height": h.label()}));
            }
        }
    });
    ui.menu_button(t!("Track Color"), |ui| {
        for (i, c) in openpt_model::TRACK_COLORS.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(120.0, 14.0), Sense::click());
            ui.painter().rect_filled(r, 2.0, rgb(*c));
            if resp.clicked() {
                let _ = app.run("track.color", json!({"tracks": selection, "color": i}));
            }
        }
    });
}

fn beat_triggers(app: &SoundApp, painter: &egui::Painter, s: &Session, tl: Rect, lane: Rect) {
    let col = Color32::from_rgb(232, 160, 40);
    let mut last_label = f32::NEG_INFINITY;
    for (at, label) in &app.ops.bd.triggers {
        let x = x_of(s, tl, *at);
        if x < lane.min.x || x > lane.max.x {
            continue;
        }
        painter.line_segment([pos2(x, lane.min.y), pos2(x, lane.max.y)], Stroke::new(1.0, col));
        if x - last_label > 46.0 {
            painter.text(pos2(x + 2.0, lane.min.y + 2.0), Align2::LEFT_TOP, label.trim_end_matches("|000"), regular(9.0), col);
            last_label = x;
        }
    }
}
fn grid_lines(painter: &egui::Painter, s: &Session, tl: Rect, lane: Rect) {
    let _prof = crate::prof::scope("grid");
    let t = Tokens::current();
    let view = Range::new(sample_at(s, tl, tl.min.x).max(0), sample_at(s, tl, tl.max.x));
    let sr = s.sample_rate;
    let px = |g: &GridValue| g.step_samples(view.start, sr, &s.tempo, s.frame_rate) as f64 / s.edit.zoom.samples_per_px;
    if s.edit.grid == GridValue::ClipsMarkers {
        let col = grid_veil(t.grid_line, t.playlist_bg);
        for at in s.grid_lines(view.start, view.end, 2000) {
            let x = x_of(s, tl, at);
            painter.line_segment([pos2(x, lane.min.y), pos2(x, lane.max.y)], Stroke::new(1.0, col));
        }
        return;
    }
    let bar = GridValue::Note { value: NoteValue::Bar, dotted: false, triplet: false };
    let (grid, col) = if px(&s.edit.grid) > 7.0 {
        (s.edit.grid, grid_veil(t.grid_line, t.playlist_bg))
    } else if px(&bar) > 6.0 {
        (bar, grid_veil(t.bar_line, t.playlist_bg))
    } else {
        return;
    };
    for at in grid.lines(view.start, view.end, sr, &s.tempo, s.frame_rate, 2000) {
        let x = x_of(s, tl, at);
        painter.line_segment([pos2(x, lane.min.y), pos2(x, lane.max.y)], Stroke::new(1.0, col));
    }
}

fn clip_name_height(s: &Session, lane: Rect) -> f32 {
    if lane.height() >= 40.0 && s.edit.flag("view.clip.name") { 12.0 } else { 0.0 }
}

fn fade_curve_points(fade: openpt_model::Fade, fade_in: bool, a: f32, b: f32, body: Rect, pixels_per_point: f32) -> Vec<Pos2> {
    let scale = if pixels_per_point.is_finite() { pixels_per_point.clamp(0.5, 4.0) } else { 1.0 };
    let extent = (b - a).abs().max(body.height().abs()) * scale;
    let extent = if extent.is_finite() { extent.clamp(64.0, 4096.0) } else { 64.0 };
    let segments = (extent.ceil() as usize).div_ceil(2) * 2;
    (0..=segments)
        .map(|i| {
            let k = i as f32 / segments as f32;
            pos2(a + (b - a) * k, body.max.y - body.height() * fade.gain(if fade_in { k } else { 1.0 - k }))
        })
        .collect()
}

fn fade_control_position(fade: openpt_model::Fade, a: f32, b: f32, body: Rect) -> Pos2 {
    let padding = body.height().clamp(0.0, 8.0) * 0.5;
    let y = body.max.y - body.height() * fade.gain(0.5);
    pos2((a + b) * 0.5, y.max(body.min.y + padding).min(body.max.y - padding))
}

fn clip_preview_fades(clip: &Clip, gesture: Option<&Gesture>) -> (openpt_model::Fade, openpt_model::Fade) {
    let (mut fade_in, mut fade_out) = (clip.fade_in, clip.fade_out);
    match gesture {
        Some(Gesture::Fade { clip: id, fade_in: side, to, .. }) if *id == clip.id => {
            if let Some(fade) = fade_drag_preview(clip, *side, *to) {
                if *side {
                    fade_in = fade;
                } else {
                    fade_out = fade;
                }
            }
        }
        Some(Gesture::FadeCurve { clip: id, fade_in: side, curvature, .. }) if *id == clip.id => {
            if *side {
                fade_in.curvature = *curvature;
            } else {
                fade_out.curvature = *curvature;
            }
        }
        _ => {}
    }
    (fade_in, fade_out)
}

fn draw_live_take(app: &SoundApp, painter: &egui::Painter, s: &Session, track: &Track, tl: Rect, lane: Rect) {
    if track.kind.is_midi() {
        let Some(rec) = &app.midi_recorder else { return };
        let pos = app.position();
        let len = pos.saturating_sub(app.record_start).max(0);
        let sel = s.edit.selection;
        let (start, pass) = if s.edit.loop_record && !sel.is_empty() { (sel.start, Some(sel.len())) } else { (app.record_start, None) };
        let Some((_origin, span)) = openpt_engine::io::live_span(start, pass, app.punch, len) else { return };
        let r = Rect::from_min_max(pos2(x_of(s, tl, span.start), lane.min.y + 1.0), pos2(x_of(s, tl, span.end), lane.max.y - 1.0));
        let t = Tokens::current();
        let (body, _, _) = clip_colors([t.rec.r(), t.rec.g(), t.rec.b()], false);
        painter.rect(r, CornerRadius::same(2), body, Stroke::new(1.0, Color32::from_rgb(10, 10, 10)), StrokeKind::Inside);
        let notes = rec.live_notes(track.id, pos);
        for (n_start, n_len, pitch) in notes {
            let nx0 = x_of(s, tl, n_start).max(r.min.x);
            let nx1 = x_of(s, tl, n_start.saturating_add(n_len)).min(r.max.x).max(nx0 + 2.0);
            let ny = lane.max.y - (pitch as f32 / 127.0) * (lane.height() - 4.0) - 2.0;
            let note_rect = Rect::from_min_max(pos2(nx0, ny - 1.5), pos2(nx1, ny + 1.5));
            painter.rect_filled(note_rect, CornerRadius::same(1), Color32::WHITE);
        }
        return;
    }
    let print = app.printer.as_ref().and_then(|p| Some((p.live_take(track.id)?, p.sample_rate)));
    let live = print.or_else(|| app.recorder.as_ref().and_then(|r| Some((r.live_take(track.id)?, r.sample_rate))));
    let Some((take, rate)) = live else { return };
    let block_len = openpt_playback::record::LIVE_BLOCK as f64 * s.sample_rate.as_f64() / f64::from(rate.max(1));
    let len = openpt_time::to_samples(take.first().map_or(0, Vec::len) as f64 * block_len);
    let sel = s.edit.selection;
    let (start, pass) = if s.edit.loop_record && !sel.is_empty() { (sel.start, Some(sel.len())) } else { (app.record_start, None) };
    let Some((origin, span)) = openpt_engine::io::live_span(start, pass, app.punch, len) else { return };
    let r = Rect::from_min_max(pos2(x_of(s, tl, span.start), lane.min.y + 1.0), pos2(x_of(s, tl, span.end), lane.max.y - 1.0));
    let t = Tokens::current();
    let (body, _, wave) = clip_colors([t.rec.r(), t.rec.g(), t.rec.b()], false);
    painter.rect(r, CornerRadius::same(2), body, Stroke::new(1.0, Color32::from_rgb(10, 10, 10)), StrokeKind::Inside);
    if track.view != "blocks" {
        crate::waveform::draw_live(&painter.with_clip_rect(r.intersect(lane)), s, tl, origin as f64, block_len, &take, r, wave);
    }
}

fn grid_veil(line: Color32, bg: Color32) -> Color32 {
    let ch = |c: Color32| [f32::from(c.r()), f32::from(c.g()), f32::from(c.b())];
    let (l, b) = (ch(line), ch(bg));
    let level = |c: [f32; 3]| (c[0] + c[1] + c[2]) / 3.0;
    if level(l) <= level(b) {
        return Color32::from_black_alpha(((level(b) - level(l)) / level(b).max(1.0) * 255.0).round() as u8);
    }
    let a = (0..3).map(|i| (l[i] - b[i]).max(0.0) / (255.0 - b[i]).max(1.0)).fold(0.0f32, f32::max).max(1e-3);
    let top = |i: usize| (b[i] + (l[i] - b[i]) / a).clamp(0.0, 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(top(0), top(1), top(2), (a * 255.0).round() as u8)
}

fn in_selected_range(s: &Session, track: TrackId, clip: &Clip) -> bool {
    let sel = s.edit.selection;
    s.edit.selected_tracks.contains(&track) && !sel.is_empty() && sel.start <= clip.start && sel.end >= clip.end()
}

fn clips_to_drag(s: &Session, track: TrackId, grabbed: &Clip) -> Vec<ClipId> {
    if s.edit.selected_clips.contains(&grabbed.id) {
        s.edit.selected_clips.clone()
    } else if in_selected_range(s, track, grabbed) {
        s.tracks.iter().flat_map(|t| t.clips().iter().filter(|c| in_selected_range(s, t.id, c)).map(|c| c.id)).collect()
    } else {
        vec![grabbed.id]
    }
}

fn draw_clip(app: &SoundApp, painter: &egui::Painter, s: &Session, track: &Track, clip: &Clip, tl: Rect, lane: Rect, dim: bool) {
    let _prof = crate::prof::scope("clip");
    let x0 = x_of(s, tl, clip.start);
    let x1 = x_of(s, tl, clip.end()).max(x0 + 1.0);
    let r = Rect::from_min_max(pos2(x0, lane.min.y + 1.0), pos2(x1, lane.max.y - 1.0));
    let selected = s.edit.selected_clips.contains(&clip.id) || in_selected_range(s, track.id, clip);
    let color = clip.color.unwrap_or(track.color);
    let (mut body, _, mut wave) = clip_colors(color, selected);
    if clip.muted || dim {
        body = body.gamma_multiply(0.45);
        wave = Color32::from_rgb(70, 70, 70);
    }
    let body = if s.edit.flag("view.clip.transparency") { body.gamma_multiply(0.55) } else { body };
    painter.rect(r, CornerRadius::same(2), body, Stroke::new(1.0, Color32::from_rgb(10, 10, 10)), StrokeKind::Inside);
    let name_h = clip_name_height(s, lane);
    if name_h > 0.0 {
        let nb = Rect::from_min_max(pos2(r.min.x + 1.0, r.max.y - name_h), pos2(r.max.x - 1.0, r.max.y - 1.0));
        let strip = shade(body, if selected { -0.12 } else { -0.3 });
        painter.rect_filled(nb, CornerRadius { nw: 0, ne: 0, sw: 2, se: 2 }, strip);
        painter.hline(nb.x_range(), nb.min.y + 0.5, Stroke::new(1.0, Color32::from_black_alpha(90)));
        let ink = if crate::widgets::luma(strip) > 0.5 { Color32::from_rgb(14, 14, 14) } else { Color32::from_rgb(214, 214, 214) };
        painter.with_clip_rect(nb.intersect(lane)).text(
            pos2(nb.min.x.max(lane.min.x) + 3.0, nb.center().y),
            Align2::LEFT_CENTER,
            &clip.name,
            regular(10.0),
            ink,
        );
    }
    let body_r = Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - name_h));
    let vis = body_r.intersect(lane);
    let (fade_in, fade_out) = clip_preview_fades(clip, app.gesture.as_ref().filter(|_| !dim));
    match &clip.content {
        _ if track.view == "blocks" => {}
        ClipContent::Audio { source, .. } => {
            if let Some(audio) = s.pool.get(*source) {
                if vis.width() > 0.0 && vis.height() > 2.0 {
                    let preview;
                    let shown = if (fade_in, fade_out) == (clip.fade_in, clip.fade_out) {
                        clip
                    } else {
                        preview = Clip { fade_in, fade_out, ..clip.clone() };
                        &preview
                    };
                    crate::waveform::draw(&painter.with_clip_rect(vis), s, tl, shown, audio, track.channels(), body_r, wave);
                    let n = track.channels().min(audio.peaks.len()).max(1);
                    for k in 1..n {
                        let y = body_r.min.y + body_r.height() / n as f32 * k as f32;
                        painter.line_segment([pos2(vis.min.x, y), pos2(vis.max.x, y)], Stroke::new(1.0, body.gamma_multiply(0.7)));
                    }
                }
            } else {
                painter.text(body_r.center(), Align2::CENTER_CENTER, t!("media offline"), regular(10.0), Color32::from_rgb(220, 120, 120));
            }
        }
        ClipContent::Video { .. } => {}
        ClipContent::Midi { sequence } => {
            let (lo, hi) = sequence.notes.iter().fold((127u8, 0u8), |(lo, hi), n| (lo.min(n.pitch), hi.max(n.pitch)));
            let (lo, hi) = if lo > hi { (48, 72) } else { (lo.saturating_sub(2), hi.saturating_add(2)) };
            let span = f32::from(hi.saturating_sub(lo).max(1));
            let base = s.tempo.samples_to_ticks(clip.start, s.sample_rate);
            let p = painter.with_clip_rect(vis);
            for n in &sequence.notes {
                let a = s.tempo.tick_to_samples(base + n.start, s.sample_rate);
                let b = s.tempo.tick_to_samples(base + n.start + n.length, s.sample_rate).min(clip.end());
                let nx0 = x_of(s, tl, a);
                let nx1 = x_of(s, tl, b).max(nx0 + 2.0);
                if nx1 < vis.min.x || nx0 > vis.max.x {
                    continue;
                }
                let y = body_r.max.y - 3.0 - (f32::from(n.pitch.saturating_sub(lo)) / span) * (body_r.height() - 6.0);
                let nh = ((body_r.height() - 6.0) / span).clamp(1.5, 6.0);
                let vcol = wave.gamma_multiply(0.5 + f32::from(n.velocity) / 254.0);
                p.rect_filled(Rect::from_min_max(pos2(nx0, y - nh * 0.5), pos2(nx1, y + nh * 0.5)), 1.0, if selected { wave } else { vcol });
            }
        }
    }
    let prev = crossfade_partner(track, clip);
    if s.edit.flag("waveform.overlapped_crossfades")
        && track.view != "blocks"
        && let Some(prev) = prev
        && let ClipContent::Audio { source, .. } = &prev.content
        && let Some(audio) = s.pool.get(*source)
    {
        let xf = Rect::from_min_max(pos2(x0, body_r.min.y), pos2(x_of(s, tl, prev.end()).min(x1), body_r.max.y)).intersect(vis);
        let tail = if prev.muted || dim {
            Color32::from_rgb(70, 70, 70)
        } else {
            clip_colors(prev.color.unwrap_or(track.color), false).2.gamma_multiply(0.6)
        };
        crate::waveform::draw(&painter.with_clip_rect(xf), s, tl, prev, audio, track.channels(), body_r, tail);
    }
    let show_gain = !dim && gain_line_view(s, track);
    if show_gain && body_r.height() > 12.0 {
        let gy = |db: f32| body_r.max.y - 3.0 - ((db.clamp(-36.0, 36.0) + 36.0) / 72.0) * (body_r.height() - 6.0);
        let col = crate::theme::over_clip(170);
        if clip.gain_env.is_empty() {
            painter.line_segment([pos2(x0, gy(clip.gain_db)), pos2(x1, gy(clip.gain_db))], Stroke::new(1.0, col));
        } else {
            let mut pts = vec![pos2(x0, gy(clip.gain_db + clip.gain_env.first().map_or(0.0, |p| p.1)))];
            for (o, db) in &clip.gain_env {
                let p = pos2(x_of(s, tl, clip.start + o), gy(clip.gain_db + db));
                pts.push(p);
                painter.circle_filled(p, 2.5, col);
            }
            pts.push(pos2(x1, gy(clip.gain_db + clip.gain_env.last().map_or(0.0, |p| p.1))));
            painter.add(Shape::line(pts, Stroke::new(1.0, col)));
        }
    }
    if !dim && let Some(icon) = clip_gain_icon(s, tl, lane, clip) {
        let col = crate::theme::over_clip(200);
        painter.line_segment([pos2(icon.center().x, icon.min.y), pos2(icon.center().x, icon.max.y)], Stroke::new(1.0, col));
        painter.rect_filled(Rect::from_center_size(pos2(icon.center().x, icon.center().y + 2.0), vec2(icon.width(), 3.0)), 1.0, col);
        painter.text(pos2(icon.max.x + 3.0, icon.center().y), Align2::LEFT_CENTER, format!("{:+.1} dB", clip.gain_db), regular(9.5), col);
    }
    let fade_col = crate::theme::over_clip(90);
    for (side, fade) in [(true, fade_in), (false, fade_out)] {
        if fade.len <= 0 {
            continue;
        }
        let (a, b) =
            if side { (x0, x_of(s, tl, clip.start.saturating_add(fade.len))) } else { (x_of(s, tl, clip.end().saturating_sub(fade.len)), x1) };
        let pts = fade_curve_points(fade, side, a, b, body_r, painter.ctx().pixels_per_point());
        painter.with_clip_rect(vis).add(Shape::line(pts, Stroke::new(1.2, fade_col)));
        let midpoint = fade_control_position(fade, a, b, body_r);
        let active = matches!(app.gesture, Some(Gesture::FadeCurve { clip: id, fade_in, .. }) if id == clip.id && fade_in == side);
        let hovered = painter.ctx().input(|i| i.pointer.hover_pos()).is_some_and(|p| near_fade_midpoint(p, midpoint));
        if !dim && s.edit.tool == Tool::Smart && AutoParam::parse(&track.view).is_none() && b - a >= 32.0 && vis.contains(midpoint) {
            let col = crate::theme::over_clip(if active || hovered { 230 } else { 200 });
            painter.with_clip_rect(vis).circle(midpoint, 3.5, body, Stroke::new(1.0, col));
        }
    }
    if let Some(c) = prev.filter(|c| c.fade_out.len > 0) {
        let (a, b) = (x_of(s, tl, c.end().saturating_sub(c.fade_out.len)), x_of(s, tl, c.end()));
        let pts = fade_curve_points(c.fade_out, false, a, b, body_r, painter.ctx().pixels_per_point());
        painter.with_clip_rect(vis).add(Shape::line(pts, Stroke::new(1.2, fade_col)));
    }
    let ov = Color32::from_rgb(16, 16, 16);
    if s.edit.flag("view.clip.rating") && clip.rating > 0 && name_h > 0.0 {
        painter.text(
            pos2(r.max.x - 4.0, r.max.y - name_h * 0.5),
            Align2::RIGHT_CENTER,
            "★".repeat(usize::from(clip.rating.min(5))),
            regular(9.0),
            ov,
        );
    }
    if s.edit.flag("view.clip.sync_point") && clip.sync_point > 0 {
        let x = x_of(s, tl, clip.start + clip.sync_point);
        painter.add(Shape::convex_polygon(
            vec![pos2(x - 4.0, r.max.y - 1.0), pos2(x + 4.0, r.max.y - 1.0), pos2(x, r.max.y - 7.0)],
            Color32::WHITE,
            Stroke::NONE,
        ));
        painter.line_segment([pos2(x, r.min.y), pos2(x, r.max.y - name_h)], Stroke::new(1.0, crate::theme::over_clip(90)));
    }
    let time_text = if s.edit.flag("view.clip.time.current") {
        Some(s.format_position(clip.start, s.edit.main_counter))
    } else if s.edit.flag("view.clip.time.original") || s.edit.flag("view.clip.time.user") {
        clip.source().and_then(|src| s.source(src)).map(|src| {
            format_position(
                i64::try_from(src.time_reference).unwrap_or(0).saturating_add(clip.source_offset()).saturating_sub(s.timecode_start),
                TimeFormat::Timecode,
                s.sample_rate,
                &s.tempo,
                s.frame_rate,
                0,
                0,
            )
        })
    } else {
        None
    };
    if let Some(tt) = time_text
        && r.height() > 30.0
    {
        painter.with_clip_rect(r.intersect(lane)).text(
            pos2(r.min.x.max(lane.min.x) + 4.0, r.max.y - name_h - 7.0),
            Align2::LEFT_CENTER,
            tt,
            regular(9.0),
            ov,
        );
    }
    if s.edit.flag("view.clip.effects_status") && s.edit.values.keys().any(|k| k.starts_with(&format!("clip_fx.{}.", clip.id.0))) {
        painter.text(pos2(r.max.x - 6.0, r.max.y - name_h - 7.0), Align2::RIGHT_CENTER, t!("FX"), bold(9.0), Color32::from_rgb(250, 230, 120));
    }
    if s.edit.flag("view.clip.overlap_shadows") {
        for o in track.clips() {
            if o.id != clip.id && o.start > clip.start && o.start < clip.end() {
                let x0 = x_of(s, tl, o.start);
                let x1 = x_of(s, tl, clip.end().min(o.end()));
                painter.rect_filled(Rect::from_min_max(pos2(x0, r.min.y), pos2(x1, r.max.y)), 0.0, Color32::from_black_alpha(70));
            }
        }
    }
    if clip.edit_locked || clip.time_locked {
        painter.text(pos2(r.max.x - 10.0, r.min.y + 7.0), Align2::CENTER_CENTER, "🔒", regular(9.0), Color32::WHITE);
    }
    let _ = app;
}

fn crossfade_partner<'a>(track: &'a Track, clip: &Clip) -> Option<&'a Clip> {
    let (p, i) = track.playlists.iter().find_map(|p| {
        let i = p.clips.partition_point(|c| c.start < clip.start);
        p.clips.get(i).is_some_and(|c| c.id == clip.id).then_some((p, i))
    })?;
    p.clips.get(i.checked_sub(1)?).filter(|c| c.end() > clip.start)
}

fn draw_automation(app: &SoundApp, painter: &egui::Painter, s: &Session, track: &Track, p: &AutoParam, tl: Rect, lane: Rect) {
    let t = Tokens::current();
    let scale = auto_range(track, p);
    let def = auto_default(track, p);
    let yv = |v: f32| auto_y(lane, scale, v);
    let lanes = track.lane(p);
    let pts: Vec<(f32, f32)> = match lanes {
        Some(l) if !l.points.is_empty() => {
            let mut v: Vec<(f32, f32)> = Vec::new();
            v.push((lane.min.x, yv(scale.value_at(l, sample_at(s, tl, lane.min.x), def))));
            for pt in &l.points {
                let x = x_of(s, tl, pt.at);
                if x > lane.min.x && x < lane.max.x {
                    if scale.step {
                        let last = v.last().map_or(yv(def), |p| p.1);
                        v.push((x, last));
                    }
                    v.push((x, yv(pt.value)));
                }
            }
            v.push((lane.max.x, yv(scale.value_at(l, sample_at(s, tl, lane.max.x), def))));
            v
        }
        _ => vec![(lane.min.x, yv(def)), (lane.max.x, yv(def))],
    };
    let line: Vec<Pos2> = pts.iter().map(|(x, y)| pos2(*x, *y)).collect();
    painter.add(Shape::line(line, Stroke::new(1.5, t.automation_line)));
    if let Some(l) = lanes {
        for pt in &l.points {
            let x = x_of(s, tl, pt.at);
            if x > lane.min.x - 4.0 && x < lane.max.x + 4.0 {
                painter.circle(pos2(x, yv(pt.value)), 3.0, Color32::from_rgb(40, 40, 40), Stroke::new(1.5, t.automation_line));
            }
        }
    }
    let mut label = track_view_label(track, &automation_id(p));
    if let Some((_, info)) = plugin_param(track, p)
        && let AutoParam::Plugin { slot, param } = p
    {
        let hover = painter.ctx().pointer_hover_pos().filter(|q| lane.contains(*q));
        let at = hover.map_or(app.engine.transport.position, |q| sample_at(s, tl, q.x));
        let v = lanes.map_or(def, |l| scale.value_at(l, at, def));
        let text = app.player.as_ref().and_then(|pl| pl.editor_value_text(track.id, usize::from(*slot), param, v)).unwrap_or_else(|| info.format(v));
        label = format!("{label}: {text}");
    }
    painter.text(pos2(lane.min.x + 6.0, lane.min.y + 9.0), Align2::LEFT_CENTER, label, regular(10.0), t.text_dim);
}

#[derive(Clone, Copy)]
struct LaneScale {
    lo: f32,
    hi: f32,
    info: Option<&'static openpt_dsp::ParamInfo>,
    step: bool,
}

impl LaneScale {
    fn k(&self, v: f32) -> f32 {
        match self.info {
            Some(i) => i.to_normalized(v),
            None => ((v.clamp(self.lo, self.hi) - self.lo) / (self.hi - self.lo).max(1e-6)).clamp(0.0, 1.0),
        }
    }

    fn v(&self, k: f32) -> f32 {
        match self.info {
            Some(i) => i.from_normalized(k),
            None => self.lo + (self.hi - self.lo) * k.clamp(0.0, 1.0),
        }
    }

    fn value_at(&self, l: &openpt_model::AutomationLane, at: Samples, def: f32) -> f32 {
        openpt_mix::param_value_at(l, self.info, at, def)
    }

    fn travel(&self) -> f32 {
        if self.info.is_some() { 1.0 } else { self.hi - self.lo }
    }
}

fn plugin_param<'a>(track: &'a Track, p: &AutoParam) -> Option<(&'a openpt_model::Insert, &'static openpt_dsp::ParamInfo)> {
    let AutoParam::Plugin { slot, param } = p else { return None };
    let ins = track.mixer.inserts.get(usize::from(*slot))?.as_ref()?;
    Some((ins, crate::mix_window::plugin_info(&ins.plugin)?.param(param)?))
}

fn auto_range(track: &Track, p: &AutoParam) -> LaneScale {
    let (lo, hi, _) = p.range();
    match p {
        AutoParam::Volume | AutoParam::SendLevel(_) => LaneScale { lo: -60.0, hi: 12.0, info: None, step: false },
        AutoParam::Plugin { .. } => match plugin_param(track, p) {
            Some((_, i)) => LaneScale { lo: i.min, hi: i.max, info: Some(i), step: i.is_stepped() },
            None => LaneScale { lo: 0.0, hi: 1.0, info: None, step: true },
        },
        _ => LaneScale { lo, hi, info: None, step: matches!(p, AutoParam::Mute | AutoParam::SendMute(_)) },
    }
}

thread_local! {
    static PARAM_NOW: std::cell::RefCell<std::collections::HashMap<(u64, usize, String), f32>> = std::cell::RefCell::default();
}

pub(crate) fn set_params_now(values: std::collections::HashMap<(u64, usize, String), f32>) {
    PARAM_NOW.with(|m| *m.borrow_mut() = values);
}

fn auto_default(track: &Track, p: &AutoParam) -> f32 {
    match p {
        AutoParam::Volume => track.mixer.volume_db,
        AutoParam::Pan(i) => track.mixer.pan.get(usize::from(*i)).copied().unwrap_or(0.0),
        AutoParam::Mute => f32::from(u8::from(track.mixer.mute)),
        AutoParam::SendLevel(i) | AutoParam::SendPan(i) | AutoParam::SendMute(i) => {
            let Some(Some(snd)) = track.mixer.sends.get(usize::from(*i)) else { return 0.0 };
            match p {
                AutoParam::SendLevel(_) => snd.level_db,
                AutoParam::SendPan(_) => snd.pan,
                _ => f32::from(u8::from(snd.mute)),
            }
        }
        AutoParam::Surround(a) => {
            let sp = track.mixer.surround.unwrap_or_else(|| openpt_model::SurroundPan::from_stereo(track.mixer.pan.first().copied().unwrap_or(0.0)));
            [sp.x, sp.y, sp.z, sp.divergence].get(usize::from(*a)).copied().unwrap_or(0.0)
        }
        AutoParam::Plugin { slot, param } => {
            let slot = usize::from(*slot);
            let Some(Some(ins)) = track.mixer.inserts.get(slot) else { return 0.0 };
            if param == openpt_model::BYPASS_PARAM {
                return f32::from(u8::from(ins.bypass));
            }
            let now = PARAM_NOW.with(|m| m.borrow().get(&(track.id.0, slot, param.clone())).copied());
            now.or_else(|| ins.params.get(param).copied()).or_else(|| plugin_param(track, p).map(|(_, i)| i.default)).unwrap_or(0.0)
        }
    }
}

fn auto_y(lane: Rect, scale: LaneScale, v: f32) -> f32 {
    lane.max.y - 4.0 - scale.k(v) * (lane.height() - 8.0)
}

fn auto_value(lane: Rect, scale: LaneScale, y: f32) -> f32 {
    scale.v(((lane.max.y - 4.0 - y) / (lane.height() - 8.0).max(1.0)).clamp(0.0, 1.0))
}

fn gain_span(s: &Session, lane: Rect) -> (f32, f32) {
    (lane.min.y + 1.0, lane.max.y - 1.0 - clip_name_height(s, lane))
}

fn gain_y((top, bot): (f32, f32), db: f32) -> f32 {
    bot - 3.0 - ((db.clamp(-36.0, 36.0) + 36.0) / 72.0) * (bot - top - 6.0)
}

fn gain_db_of_y((top, bot): (f32, f32), y: f32) -> f32 {
    (((bot - 3.0 - y) / (bot - top - 6.0).max(1.0)).clamp(0.0, 1.0) * 72.0 - 36.0).clamp(-36.0, 36.0)
}

enum LineHit {
    Auto { param: AutoParam, point: Option<Samples>, at: Samples, value: f32, per_px: f32, grab: egui::Vec2, segment: Option<(Samples, Samples)> },
    Gain { clip: ClipId, point: Option<Samples>, at: Samples, db: f32, per_px: f32, grab: egui::Vec2 },
}

fn nearest_point(q: Pos2, pts: impl Iterator<Item = (Samples, Pos2)>) -> Option<(Samples, Pos2)> {
    pts.filter(|(_, c)| c.distance(q) < 7.0).min_by(|a, b| a.1.distance(q).total_cmp(&b.1.distance(q)))
}

impl LineHit {
    fn point(&self) -> bool {
        matches!(self, Self::Auto { point: Some(_), .. } | Self::Gain { point: Some(_), .. })
    }

    fn segment(&self) -> bool {
        matches!(self, Self::Auto { point: None, segment: Some(_), .. })
    }
}

fn in_trim_zone(s: &Session, track: &Track, lane: Rect, tl: Rect, q: Pos2) -> bool {
    let sel = s.edit.selection;
    let at = sample_at(s, tl, q.x);
    sel.end > sel.start && s.edit.selected_tracks.contains(&track.id) && at >= sel.start && at <= sel.end && q.y < lane.min.y + lane.height() * 0.35
}

fn line_hit(s: &Session, track: &Track, lane: Rect, tl: Rect, q: Pos2, tool: Tool, add: bool) -> Option<LineHit> {
    if !matches!(tool, Tool::Grabber | Tool::Smart) || !lane.contains(q) {
        return None;
    }
    let grabber = tool == Tool::Grabber;
    let at = sample_at(s, tl, q.x).max(0);
    let trim = in_trim_zone(s, track, lane, tl, q);
    if let Some(param) = AutoParam::parse(&track.view) {
        let range = auto_range(track, &param);
        let def = auto_default(track, &param);
        let lane_pts = track.lane(&param);
        let per_px = range.travel() / (lane.height() - 8.0).max(1.0);
        let point =
            lane_pts.and_then(|l| nearest_point(q, l.points.iter().map(|pt| (pt.at, pos2(x_of(s, tl, pt.at), auto_y(lane, range, pt.value))))));
        let line = lane_pts.map_or(def, |l| range.value_at(l, at, def));
        if let Some((pt, c)) = point {
            return Some(LineHit::Auto { param, point: Some(pt), at, value: line, per_px, grab: c - q, segment: None });
        }
        if trim {
            return Some(LineHit::Auto { param, point: None, at, value: line, per_px, grab: egui::Vec2::ZERO, segment: None });
        }
        let line_y = auto_y(lane, range, line);
        let on_line = (line_y - q.y).abs() < 5.0;
        if !on_line && !grabber {
            return None;
        }
        let segment = lane_pts.filter(|_| on_line && !grabber && !add).and_then(|l| {
            let before = l.points.iter().rev().find(|p| p.at <= at)?.at;
            let after = l.points.iter().find(|p| p.at >= at)?.at;
            (before < after).then_some((before, after))
        });
        let (value, grab) = if on_line { (line, vec2(0.0, line_y - q.y)) } else { (auto_value(lane, range, q.y), egui::Vec2::ZERO) };
        return Some(LineHit::Auto { param, point: None, at, value, per_px, grab, segment });
    }
    if !gain_line_view(s, track) {
        return None;
    }
    let gain_view = track.view == "clip_gain";
    let c = clip_at(track, at).filter(|c| c.is_audio())?;
    let span = gain_span(s, lane);
    let per_px = 72.0 / (span.1 - span.0 - 6.0).max(1.0);
    let rel = at - c.start;
    let line = c.gain_db_at(rel);
    if let Some((o, p)) = nearest_point(q, c.gain_env.iter().map(|(o, db)| (*o, pos2(x_of(s, tl, c.start + o), gain_y(span, c.gain_db + db))))) {
        return Some(LineHit::Gain { clip: c.id, point: Some(o), at: rel, db: line, per_px, grab: p - q });
    }
    let line_y = gain_y(span, line);
    let on_line = (line_y - q.y).abs() < 5.0;
    if !on_line && !(trim && gain_view) {
        return None;
    }
    let (db, grab) = if on_line || trim { (line, vec2(0.0, line_y - q.y)) } else { (gain_db_of_y(span, q.y), egui::Vec2::ZERO) };
    Some(LineHit::Gain { clip: c.id, point: None, at: rel, db, per_px, grab })
}

fn press_line(app: &mut SoundApp, track: TrackId, hit: LineHit, alt: bool, press: Pos2) {
    app.engine.end_merge();
    let s = app.engine.session_arc();
    let sel = s.edit.selection;
    let y = press.y;
    let in_sel = |at: Samples| !alt && sel.end > sel.start && s.edit.selected_tracks.contains(&track) && at >= sel.start && at <= sel.end;
    match &hit {
        LineHit::Auto { param, point: None, at, per_px, .. } if in_sel(*at) => {
            app.gesture = Some(Gesture::LineTrim {
                track,
                param: Some(automation_id(param)),
                clip: None,
                start: sel.start,
                end: sel.end,
                points_only: false,
                anchor_y: y,
                per_px: *per_px,
                applied: 0.0,
            });
            return;
        }
        LineHit::Gain { clip, point: None, at, per_px, .. } if s.find_clip(*clip).is_some_and(|(_, c)| in_sel(c.start + at)) => {
            let c0 = s.find_clip(*clip).map_or(0, |(_, c)| c.start);
            app.gesture = Some(Gesture::LineTrim {
                track,
                param: None,
                clip: Some(*clip),
                start: sel.start - c0,
                end: sel.end - c0,
                points_only: false,
                anchor_y: y,
                per_px: *per_px,
                applied: 0.0,
            });
            return;
        }
        _ => {}
    }
    if let LineHit::Auto { param, point: None, segment: Some((start, end)), per_px, .. } = &hit
        && !alt
    {
        app.gesture = Some(Gesture::LineTrim {
            track,
            param: Some(automation_id(param)),
            clip: None,
            start: *start,
            end: *end,
            points_only: true,
            anchor_y: y,
            per_px: *per_px,
            applied: 0.0,
        });
        return;
    }
    match hit {
        LineHit::Auto { param, point: Some(at), .. } if alt => {
            let _ = app.run("automation.delete_point", json!({"track": track.0, "param": automation_id(&param), "at": at}));
        }
        LineHit::Gain { clip, point: Some(at), .. } if alt => {
            let _ = app.run("clip.gain_point_remove", json!({"clip": clip.0, "at": at}));
        }
        LineHit::Auto { point: None, .. } | LineHit::Gain { point: None, .. } if alt => {}
        LineHit::Auto { param, point, at, value, grab, .. } => {
            let pid = automation_id(&param);
            let at = match point {
                Some(p) => p,
                None => {
                    let at = snap(&s, at);
                    let key = format!("auto_point:{}", track.0);
                    let _ =
                        app.engine.execute_merged("automation.set_point", &json!({"track": track.0, "param": pid, "at": at, "value": value}), &key);
                    at
                }
            };
            app.gesture = Some(Gesture::AutoPoint { track, param: pid, at, grab, press, moved: false });
        }
        LineHit::Gain { clip, point, at, db, grab, .. } => {
            let at = match point {
                Some(p) => p,
                None => {
                    let c0 = s.find_clip(clip).map_or(0, |(_, c)| c.start);
                    let at = snap(&s, c0 + at) - c0;
                    let key = format!("gain_point:{}", clip.0);
                    let r = app.engine.execute_merged("clip.gain_point", &json!({"clip": clip.0, "at": at, "db": db}), &key);
                    r.ok().and_then(|v| v.get("at").and_then(serde_json::Value::as_i64)).unwrap_or(at)
                }
            };
            app.gesture = Some(Gesture::GainPoint { clip, track, at, grab, press, moved: false });
        }
    }
}

fn gain_line_view(s: &Session, track: &Track) -> bool {
    matches!(track.view.as_str(), "waveform" | "clip_gain") && s.edit.flag("view.clip.gain_line")
}

fn snap(s: &Session, at: Samples) -> Samples {
    let on = s.edit.edit_mode.is_grid() || s.edit.flag(ops::SNAP_TO_GRID);
    if on { s.snap_to_grid(at) } else { at }
}

fn clip_at(track: &Track, at: Samples) -> Option<&Clip> {
    track.clips().iter().rev().find(|c| c.range().contains(at))
}

fn fade_handle_at(s: &Session, tl: Rect, lane: Rect, clip: &Clip, p: Pos2) -> Option<bool> {
    if clip.length <= 0 || clip.end() <= clip.start {
        return None;
    }
    let y = lane.min.y + 1.0;
    [(true, clip.fade_in), (false, clip.fade_out)]
        .into_iter()
        .filter(|(_, fade)| fade.len > 0)
        .filter_map(|(fade_in, fade)| {
            let len = fade.len.min(clip.length);
            let at = if fade_in { clip.start.saturating_add(len).min(clip.end()) } else { clip.end().saturating_sub(len).max(clip.start) };
            let head = pos2(x_of(s, tl, at), y);
            let delta = p - head;
            (lane.contains(head) && delta.x.abs() <= 8.0 && delta.y.abs() <= 8.0).then_some((fade_in, delta.length_sq()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(fade_in, _)| fade_in)
}

fn near_fade_midpoint(p: Pos2, midpoint: Pos2) -> bool {
    let delta = p - midpoint;
    delta.x.abs() <= 8.0 && delta.y.abs() <= 8.0
}

fn fade_midpoint(s: &Session, tl: Rect, lane: Rect, clip: &Clip, fade_in: bool) -> Option<Pos2> {
    let fade = if fade_in { clip.fade_in } else { clip.fade_out };
    if fade.len <= 0 || clip.length <= 0 {
        return None;
    }
    let len = fade.len.min(clip.length);
    let (a, b) = if fade_in { (clip.start, clip.start.saturating_add(len)) } else { (clip.end().saturating_sub(len), clip.end()) };
    let (a, b) = (x_of(s, tl, a), x_of(s, tl, b));
    if b - a < 32.0 {
        return None;
    }
    let body = Rect::from_min_max(pos2(a, lane.min.y + 1.0), pos2(b, lane.max.y - 1.0 - clip_name_height(s, lane)));
    let p = fade_control_position(fade, a, b, body);
    lane.contains(p).then_some(p)
}

fn fade_curve_handle_at(s: &Session, tl: Rect, lane: Rect, clip: &Clip, p: Pos2) -> Option<bool> {
    [true, false].into_iter().find(|side| fade_midpoint(s, tl, lane, clip, *side).is_some_and(|midpoint| near_fade_midpoint(p, midpoint)))
}

pub const CLIP_FADER_TRAVEL: f32 = 200.0;

pub fn clip_gain_icon(s: &Session, tl: Rect, lane: Rect, clip: &Clip) -> Option<Rect> {
    let x0 = x_of(s, tl, clip.start).max(lane.min.x);
    let x1 = x_of(s, tl, clip.end()).min(lane.max.x);
    let shown = matches!(clip.content, ClipContent::Audio { .. }) && (s.edit.flag("view.clip.gain_info") || clip.gain_db.abs() > 0.01);
    let name_h = clip_name_height(s, lane);
    (shown && x1 - x0 >= 48.0 && lane.height() - name_h >= 20.0)
        .then(|| Rect::from_min_size(pos2(x0 + 4.0, lane.max.y - name_h - 16.0), vec2(9.0, 13.0)))
}

fn clip_gain_popup(ctx: &egui::Context, fader_bottom: Pos2, pos: f32) {
    let t = Tokens::current();
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("clip_gain_fader")));
    let track = Rect::from_min_max(pos2(fader_bottom.x - 2.0, fader_bottom.y - CLIP_FADER_TRAVEL), pos2(fader_bottom.x + 2.0, fader_bottom.y));
    let panel = Rect::from_min_max(pos2(track.min.x - 22.0, track.min.y - 26.0), pos2(track.max.x + 22.0, track.max.y + 8.0));
    p.rect(panel, 3.0, Color32::from_rgb(38, 38, 40), Stroke::new(1.0, Color32::from_rgb(10, 10, 10)), StrokeKind::Inside);
    p.rect_filled(track, 2.0, t.fader_track);
    let zero = track.max.y - CLIP_FADER_TRAVEL * crate::widgets::clip_gain_to_pos(0.0);
    p.line_segment([pos2(track.min.x - 8.0, zero), pos2(track.min.x - 2.0, zero)], Stroke::new(1.0, Color32::from_rgb(150, 150, 150)));
    let cap = Rect::from_center_size(pos2(track.center().x, track.max.y - CLIP_FADER_TRAVEL * pos), vec2(22.0, 9.0));
    p.rect(cap, 2.0, Color32::from_rgb(210, 210, 210), Stroke::new(1.0, Color32::from_rgb(20, 20, 20)), StrokeKind::Inside);
    let db = crate::widgets::clip_gain_from_pos(pos);
    p.text(pos2(panel.center().x, panel.min.y + 12.0), Align2::CENTER_CENTER, format!("{db:+.1}"), regular(10.5), t.counter_text);
}

fn lane_interaction(app: &mut SoundApp, ui: &mut Ui, track: &Track, lane: Rect, tl: Rect) {
    let _prof = crate::prof::scope("lane_ui");
    let id = ui.id().with(("lane", track.id.0));
    let resp = ui.interact(lane, id, Sense::click_and_drag());
    let menu_clip_id = id.with("menu_clip");
    if resp.secondary_clicked() {
        let clip = resp.interact_pointer_pos().and_then(|p| {
            let s = app.engine.session();
            clip_at(track, sample_at(s, tl, p.x).max(0)).map(|c| c.id)
        });
        ui.ctx().data_mut(|d| d.insert_temp(menu_clip_id, clip));
    }
    let menu_clip = ui.ctx().data(|d| d.get_temp::<Option<ClipId>>(menu_clip_id)).flatten().filter(|c| track.clips().iter().any(|x| x.id == *c));
    resp.context_menu(|ui| clip_context_menu(app, ui, menu_clip));
    if let Some(src) = resp.dnd_release_payload::<crate::DragSource>()
        && let Some(p) = ui.ctx().pointer_latest_pos()
    {
        let s = app.engine.session();
        let at = drag_snap(s, sample_at(s, tl, p.x).max(0), ui.input(|i| i.modifiers.command));
        let width = |id: u64| s.source(openpt_model::SourceId(id)).map_or(0, |x| usize::from(x.channels));
        match src.0.as_slice() {
            [one] if width(*one) == track.format.channels() => {
                let spot = Spot::source(s, openpt_model::SourceId(*one), track.id, at);
                spot_or_run(app, spot);
            }
            ids => {
                if let Err(e) = app.run("clip.place_sources", json!({"sources": ids, "track": track.id.0, "at": at})) {
                    app.ui.status = e;
                }
            }
        }
    }
    if resp.dnd_hover_payload::<crate::DragSource>().is_some() {
        ui.painter().rect_stroke(lane, 0.0, Stroke::new(2.0, Tokens::current().accent), StrokeKind::Inside);
    }
    if track.kind == openpt_model::TrackKind::Instrument {
        crate::sampler_window::drop_target(app, ui.ctx(), lane, track.id);
    }
    if crate::warp_view::is_warp_view(track) && crate::warp_view::lane(app, ui, &resp, track, tl) {
        return;
    }
    let s = app.engine.session_arc();
    let tool = s.edit.tool;
    let mods = ui.input(|i| i.modifiers);
    let Some(p) = resp.interact_pointer_pos().or_else(|| resp.hover_pos()) else { return };
    let at = sample_at(&s, tl, p.x).max(0);
    let origin = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()).unwrap_or(p) } else { p };
    let at_origin = sample_at(&s, tl, origin.x).max(0);
    let auto_view = AutoParam::parse(&track.view);
    let body_hit = clip_at(track, at_origin);
    let fade_handle = if tool == Tool::Smart && auto_view.is_none() {
        track
            .clips()
            .iter()
            .rev()
            .filter(|c| body_hit.is_none_or(|front| front.id == c.id || front.start == c.end()))
            .find_map(|c| fade_handle_at(&s, tl, lane, c, origin).map(|side| (c, side)))
    } else {
        None
    };
    let curve_handle = if tool == Tool::Smart && auto_view.is_none() && fade_handle.is_none() {
        body_hit.and_then(|c| fade_curve_handle_at(&s, tl, lane, c, origin).map(|side| (c, side)))
    } else {
        None
    };
    let hit = fade_handle.or(curve_handle).map(|(c, _)| c).or(body_hit).cloned();
    let upper = origin.y < lane.center().y;
    let near_edge = |c: &Clip| -> Option<bool> {
        let xs = x_of(&s, tl, c.start);
        let xe = x_of(&s, tl, c.end());
        if (origin.x - xs).abs() < 6.0 {
            Some(true)
        } else if (origin.x - xe).abs() < 6.0 {
            Some(false)
        } else {
            None
        }
    };
    let eff = match tool {
        Tool::Smart => {
            if let Some(c) = &hit {
                if near_edge(c).is_some() {
                    Tool::Trim
                } else if upper {
                    Tool::Selector
                } else {
                    Tool::Grabber
                }
            } else {
                Tool::Selector
            }
        }
        other => other,
    };
    let line_drag = matches!(app.gesture, Some(Gesture::AutoPoint { .. } | Gesture::GainPoint { .. } | Gesture::LineTrim { .. }));
    let on_line = line_drag || line_hit(&s, track, lane, tl, origin, tool, mods.command || mods.ctrl).is_some();
    let drag_start = resp.drag_started() && !line_drag;
    let eff = if auto_view.is_some() && tool == Tool::Smart { Tool::Selector } else { eff };
    if resp.hovered() {
        let icon = match eff {
            Tool::Trim => egui::CursorIcon::ResizeHorizontal,
            Tool::Grabber => egui::CursorIcon::Grab,
            Tool::Selector => egui::CursorIcon::Text,
            Tool::Zoom => egui::CursorIcon::ZoomIn,
            Tool::Pencil => egui::CursorIcon::Crosshair,
            _ => egui::CursorIcon::Default,
        };
        ui.ctx().set_cursor_icon(icon);
    }
    let fade_corner = if tool == Tool::Smart {
        fade_handle.map(|(_, side)| side).or_else(|| {
            hit.as_ref().and_then(|c| {
                let xs = x_of(&s, tl, c.start);
                let xe = x_of(&s, tl, c.end());
                let top = origin.y < lane.min.y + lane.height() * 0.28;
                if !top {
                    None
                } else if (origin.x - xs) > 0.0 && (origin.x - xs) < 14.0 {
                    Some(true)
                } else if (xe - origin.x) > 0.0 && (xe - origin.x) < 14.0 {
                    Some(false)
                } else {
                    None
                }
            })
        })
    } else {
        None
    };
    if fade_corner.is_some() && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    }
    if curve_handle.is_some() && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    let gain_icon_at = |q: Pos2| {
        let c = clip_at(track, sample_at(&s, tl, q.x).max(0)).filter(|_| auto_view.is_none())?;
        clip_gain_icon(&s, tl, lane, c).filter(|r| r.contains(q)).map(|_| c.clone())
    };
    if resp.hovered() && gain_icon_at(p).is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    let selector_press = eff == Tool::Selector && !on_line && fade_corner.is_none() && curve_handle.is_none() && gain_icon_at(origin).is_none();
    if selector_press && resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
        place_insertion(app, ui, &s, track.id, at, mods.shift);
    }
    if resp.hovered()
        && gain_icon_at(p).is_none()
        && let Some(h) = line_hit(&s, track, lane, tl, p, tool, mods.command || mods.ctrl)
    {
        let icon = if in_trim_zone(&s, track, lane, tl, p) || h.segment() {
            egui::CursorIcon::ResizeVertical
        } else if h.point() {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::PointingHand
        };
        ui.ctx().set_cursor_icon(icon);
    }
    if resp.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.primary_pressed())
        && gain_icon_at(p).is_none()
        && let Some(h) = line_hit(&s, track, lane, tl, p, tool, mods.command || mods.ctrl)
    {
        press_line(app, track.id, h, crate::mix_window::click_mods(ui).alt, p);
    }
    let gain_drag = if drag_start { gain_icon_at(origin) } else { None };
    if let Some(c) = gain_drag {
        if s.edit.selected_tracks.is_empty() && s.edit.selected_clips.is_empty() {
            let _ = app.engine.execute("edit.select", &json!({"clips": [c.id.0]}));
        }
        let pos = crate::widgets::clip_gain_to_pos(c.gain_db);
        let screen = ui.ctx().content_rect();
        let y = (origin.y + CLIP_FADER_TRAVEL * pos).max(screen.min.y + CLIP_FADER_TRAVEL + 30.0).min(screen.max.y - 10.0);
        let fader_bottom = pos2(origin.x.max(screen.min.x + 26.0), y);
        let fine = mods.command || mods.ctrl;
        app.gesture = Some(Gesture::ClipGain { clip: c.id, track: track.id, pos, anchor: (origin.y, pos), fine, fader_bottom });
    } else if drag_start && let Some((c, fade_in)) = curve_handle {
        let fade = if fade_in { c.fade_in } else { c.fade_out };
        let anchor = (origin.y, fade.gain(0.5));
        let height = (lane.height() - 2.0 - clip_name_height(&s, lane)).max(1.0);
        app.gesture = Some(Gesture::FadeCurve { clip: c.id, fade_in, curvature: fade_curve_drag_value(fade, anchor, height, p.y), anchor, height });
        ui.ctx().request_repaint();
    } else if drag_start && let (Some(fade_in), Some(c)) = (fade_corner, hit.as_ref()) {
        app.gesture = fade_drag_range(c, fade_in, at).map(|range| Gesture::Fade {
            clip: c.id,
            track: track.id,
            fade_in,
            to: if fade_in { range.end } else { range.start },
        });
        ui.ctx().request_repaint();
    } else if drag_start && !on_line {
        app.gesture = match eff {
            Tool::Selector | Tool::Smart => Some(Gesture::Select { track: track.id, anchor: snap(&s, at_origin), tracks: vec![track.id] }),
            Tool::Grabber if openpt_engine::cmd::tool_variant(&s.edit, Tool::Grabber) == "separation" && !s.edit.selection.is_empty() => {
                let sel = s.edit.selection;
                let tracks: Vec<TrackId> = if s.edit.selected_tracks.contains(&track.id) { s.edit.selected_tracks.clone() } else { vec![track.id] };
                let _ =
                    app.run("edit.separate", json!({"tracks": tracks.iter().map(|t| t.0).collect::<Vec<_>>(), "start": sel.start, "end": sel.end}));
                let now = app.engine.session();
                let clips: Vec<ClipId> = tracks
                    .iter()
                    .filter_map(|t| now.track(*t))
                    .flat_map(|t| t.clips().iter().filter(|c| c.start >= sel.start && c.end() <= sel.end).map(|c| c.id))
                    .collect();
                (!clips.is_empty()).then_some(Gesture::MoveClips { clips, grab_at: at_origin, delta: 0, from_track: track.id, to_track: track.id })
            }
            Tool::Grabber => hit.as_ref().map(|c| {
                let clips = clips_to_drag(&s, track.id, c);
                Gesture::MoveClips { clips, grab_at: at_origin, delta: 0, from_track: track.id, to_track: track.id }
            }),
            Tool::Trim => hit.as_ref().map(|c| match near_edge(c) {
                Some(false) => Gesture::TrimEnd { clip: c.id, track: track.id, to: c.end() },
                _ if at_origin - c.start < c.end() - at_origin => Gesture::TrimStart { clip: c.id, track: track.id, to: c.start },
                _ => Gesture::TrimEnd { clip: c.id, track: track.id, to: c.end() },
            }),
            Tool::Scrubber => Some(Gesture::Scrub { last: at }),
            Tool::Pencil if auto_view.is_none() && track.kind.is_midi() => {
                hit.is_none().then_some(Gesture::MidiClip { track: track.id, from: at_origin, to: at_origin })
            }
            Tool::Pencil => Some(Gesture::Pencil { track: track.id, points: Vec::new() }),
            Tool::Zoom => Some(Gesture::ZoomBox { start: origin.x }),
        };
    }
    if let Some(Gesture::ClipGain { clip, track: t, pos, anchor, fine, fader_bottom }) = &mut app.gesture
        && *t == track.id
        && resp.dragged()
    {
        if *fine != (mods.command || mods.ctrl) {
            *fine = !*fine;
            *anchor = (p.y, *pos);
        }
        let scale = if *fine { 0.1 } else { 1.0 };
        *pos = (anchor.1 + (anchor.0 - p.y) / CLIP_FADER_TRAVEL * scale).clamp(0.0, 1.0);
        let db = crate::widgets::clip_gain_from_pos(*pos);
        if s.find_clip(*clip).is_some_and(|(_, c)| (c.gain_db - db).abs() > 0.001) {
            let _ = app.engine.execute_merged("clip.gain", &json!({"clips": [clip.0], "db": db}), &format!("clip_gain:{}", clip.0));
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        clip_gain_popup(ui.ctx(), *fader_bottom, *pos);
    }
    if resp.clicked() && curve_handle.is_none() && !on_line {
        match eff {
            Tool::Grabber => {
                if let Some(c) = &hit {
                    let mut ids = if mods.shift { s.edit.selected_clips.iter().map(|x| x.0).collect::<Vec<_>>() } else { Vec::new() };
                    if openpt_engine::cmd::tool_variant(&s.edit, Tool::Grabber) == "object" && ids.contains(&c.id.0) {
                        ids.retain(|x| *x != c.id.0);
                    } else {
                        ids.push(c.id.0);
                    }
                    let before = app.grab_anchor.filter(|(clip_sel, _)| *clip_sel == s.edit.selection).map_or(s.edit.selection, |(_, b)| b);
                    let _ = app.run("edit.select", json!({"clips": ids}));
                    app.grab_anchor = Some((app.engine.session().edit.selection, before));
                    if s.edit.edit_mode == EditMode::Spot {
                        app.dialogs.open = Spot::clips(&s, vec![c.id], None, 0).map(Dialog::Spot);
                    }
                }
            }
            Tool::Trim if s.edit.edit_mode == EditMode::Spot && hit.is_some() => {
                if let Some(c) = &hit {
                    let start = at - c.start < c.end() - at;
                    app.dialogs.open = Spot::trim(&s, c.id, start, if start { c.start } else { c.end() }).map(Dialog::Spot);
                }
            }
            Tool::Zoom => {
                let _ = app.run(if mods.alt { "view.zoom_out" } else { "view.zoom_in" }, json!({}));
            }
            Tool::Pencil => {
                if let Some(param) = &auto_view {
                    let value = auto_value(lane, auto_range(track, param), p.y);
                    let _ = app.run("automation.set_point", json!({"track": track.id.0, "param": automation_id(param), "at": at, "value": value}));
                } else if track.kind.is_midi() && hit.is_none() {
                    new_midi_clip(app, &s, track.id, at, at);
                } else if let Some(c) = hit.as_ref().filter(|c| matches!(c.content, ClipContent::Midi { .. })) {
                    let _ = app.run("edit.select", json!({"clips": [c.id.0]}));
                }
            }
            _ if !selector_press => place_insertion(app, ui, &s, track.id, at, mods.shift),
            _ => {}
        }
    }
    if resp.double_clicked()
        && curve_handle.is_none()
        && !on_line
        && eff != Tool::Pencil
        && let Some(c) = &hit
    {
        let _ = app.run("edit.select", json!({"clips": [c.id.0]}));
        if eff == Tool::Grabber && matches!(c.content, ClipContent::Midi { .. }) {
            app.ui.show_midi_editor = true;
        }
    }
}

fn place_insertion(app: &mut SoundApp, ui: &Ui, s: &Session, track: TrackId, at: Samples, extend: bool) {
    let at = snap(s, at);
    let sel = s.edit.selection;
    let params = if extend && s.edit.selected_tracks.contains(&track) {
        let r = if at < sel.start { Range::new(at, sel.end) } else { Range::new(sel.start, at) };
        json!({"start": r.start, "end": r.end})
    } else if extend && !s.edit.selected_tracks.is_empty() {
        let tracks: Vec<u64> = s.edit.selected_tracks.iter().chain([&track]).map(|t| t.0).collect();
        json!({"tracks": tracks, "start": sel.start.min(at), "end": sel.end.max(at)})
    } else {
        json!({"tracks": [track.0], "start": at})
    };
    let rev = app.engine.revision;
    let _ = app.run("edit.select", params);
    if app.engine.revision != rev {
        ui.ctx().request_discard("insertion point moved");
    }
}

fn fade_drag_range(clip: &Clip, fade_in: bool, to: Samples) -> Option<Range> {
    let end = clip.end();
    if clip.length <= 0 || end <= clip.start {
        return None;
    }
    Some(if fade_in {
        Range::new(clip.start, to.clamp(clip.start.saturating_add(1), end))
    } else {
        Range::new(to.clamp(clip.start, end.saturating_sub(1)), end)
    })
}

fn fade_drag_preview(clip: &Clip, fade_in: bool, to: Samples) -> Option<openpt_model::Fade> {
    let range = fade_drag_range(clip, fade_in, to)?;
    let original = if fade_in { clip.fade_in } else { clip.fade_out };
    Some(openpt_model::Fade {
        len: range.end.saturating_sub(range.start),
        shape: if original.len > 0 { original.shape } else { openpt_model::FadeShape::SCurve },
        curvature: if original.len > 0 { original.curvature } else { 0.0 },
    })
}

fn fade_curve_drag_value(fade: openpt_model::Fade, anchor: (f32, f32), height: f32, y: f32) -> f32 {
    fade.curvature_for_midpoint_gain(anchor.1 + (anchor.0 - y) / height.max(1.0))
}

fn drive_drag(app: &mut SoundApp, ctx: &egui::Context) {
    if app.gesture.is_none() || matches!(app.gesture, Some(Gesture::Fader { .. })) {
        return;
    }
    let (s, tl) = (app.engine.session_arc(), rect(app.edit_layout.timeline));
    let p = ctx.pointer_latest_pos();
    if !ctx.input(|i| i.pointer.any_down()) {
        finish_drag(app, &s, tl, p);
        return;
    }
    let Some(p) = p else { return };
    let at = sample_at(&s, tl, p.x).max(0);
    let inside = pos2(p.x.max(tl.min.x).min(tl.max.x), p.y.max(tl.min.y).min(tl.max.y));
    let rows = &app.edit_layout.rows;
    let gap = |r: &[f32; 4]| (r[1] - inside.y).max(inside.y - r[3]).max(0.0);
    let to_track = rows.iter().min_by(|a, b| gap(&a.1).total_cmp(&gap(&b.1))).map(|(i, _)| TrackId(*i));
    let mut invalid_fade = false;
    match &mut app.gesture {
        Some(Gesture::Select { track, tracks, .. }) => {
            let row_of = |t: TrackId| rows.iter().position(|(i, _)| *i == t.0);
            if let (Some(a), Some(b)) = (row_of(*track), to_track.and_then(row_of)) {
                *tracks = rows.get(a.min(b)..=a.max(b)).unwrap_or_default().iter().map(|(i, _)| TrackId(*i)).collect();
            }
        }
        Some(Gesture::MoveClips { clips, grab_at, delta, from_track, to_track: tt }) => {
            if let Some(t2) = to_track {
                *tt = t2;
            }
            let plan = drag_plan(ctx, &s, app.engine.revision, clips, (*from_track, *tt), *grab_at);
            *delta = move_delta(&plan, &s, *from_track, at - *grab_at, ctx.input(|i| i.modifiers.command));
        }
        Some(Gesture::TrimStart { to, .. } | Gesture::TrimEnd { to, .. }) => {
            *to = drag_snap(&s, at, ctx.input(|i| i.modifiers.command));
            if openpt_engine::cmd::tool_variant(&s.edit, Tool::Trim) == "scrub" {
                app.engine.transport.position = *to;
            }
        }
        Some(Gesture::MidiClip { to, .. }) => *to = at,
        Some(Gesture::Fade { clip, fade_in, to, .. }) => {
            if let Some(range) = s.find_clip(*clip).and_then(|(_, c)| fade_drag_range(c, *fade_in, at)) {
                *to = if *fade_in { range.end } else { range.start };
            } else {
                invalid_fade = true;
            }
        }
        Some(Gesture::FadeCurve { clip, fade_in, curvature, anchor, height }) => {
            if let Some((_, c)) = s.find_clip(*clip).filter(|(_, c)| c.length > 0) {
                let fade = if *fade_in { c.fade_in } else { c.fade_out };
                if fade.len > 0 {
                    *curvature = fade_curve_drag_value(fade, *anchor, *height, p.y);
                } else {
                    invalid_fade = true;
                }
            } else {
                invalid_fade = true;
            }
        }
        Some(Gesture::Scrub { last }) => {
            *last = at;
            let _ = app.engine.execute("transport.locate", &json!({"at": at}));
        }
        Some(Gesture::AutoPoint { track, param, at: cur, grab, press, moved }) => {
            *moved |= p.distance(*press) > 3.0;
            if *moved
                && let Some(t) = s.track(*track)
                && let Some(ap) = AutoParam::parse(param)
                && let Some((_, row)) = rows.iter().find(|(i, _)| *i == t.id.0)
            {
                let lane = lane_rect(t, rect(*row), tl);
                let q = p + *grab;
                let value = auto_value(lane, auto_range(t, &ap), q.y);
                let (shift, flip) = ctx.input(|i| (i.modifiers.shift, i.modifiers.command));
                let to = if shift { *cur } else { drag_snap(&s, sample_at(&s, tl, q.x).max(0), flip) };
                let key = format!("auto_point:{}", track.0);
                if let Ok(v) = app.engine.execute_merged(
                    "automation.move_point",
                    &json!({"track": track.0, "param": param, "from": *cur, "at": to, "value": value}),
                    &key,
                ) && let Some(a) = v.get("at").and_then(serde_json::Value::as_i64)
                {
                    *cur = a;
                }
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        Some(Gesture::LineTrim { track, param, clip, start, end, points_only, anchor_y, per_px, applied }) => {
            let scale = param
                .as_deref()
                .and_then(AutoParam::parse)
                .filter(|ap| matches!(ap, AutoParam::Plugin { .. }))
                .and_then(|ap| Some(auto_range(s.track(*track)?, &ap)));
            let mut total = (*anchor_y - p.y) * *per_px;
            if let Some(sc) = scale.filter(|sc| sc.step) {
                let steps = (sc.hi - sc.lo).max(1.0);
                total = (total * steps).round() / steps;
            }
            let inc = total - *applied;
            if inc.abs() > 1e-4 {
                let r = match (param.as_deref(), clip) {
                    (Some(pid), _) => app.engine.execute_merged(
                        "automation.trim_range",
                        &json!({"track": track.0, "param": pid, "start": *start, "end": *end, "delta": inc, "points_only": *points_only, "normalized": scale.is_some()}),
                        &format!("line_trim:{}", track.0),
                    ),
                    (None, Some(c)) => app.engine.execute_merged(
                        "clip.gain_trim_range",
                        &json!({"clip": c.0, "start": *start, "end": *end, "delta": inc}),
                        &format!("line_trim:{}", track.0),
                    ),
                    _ => Ok(json!({})),
                };
                if r.is_ok() {
                    *applied = total;
                }
            }
            ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        Some(Gesture::GainPoint { clip, track, at: cur, grab, press, moved }) => {
            *moved |= p.distance(*press) > 3.0;
            if *moved
                && let Some((_, c)) = s.find_clip(*clip)
                && let Some(t) = s.track(*track)
                && let Some((_, row)) = rows.iter().find(|(i, _)| *i == t.id.0)
            {
                let lane = lane_rect(t, rect(*row), tl);
                let q = p + *grab;
                let db = gain_db_of_y(gain_span(&s, lane), q.y);
                let (shift, flip) = ctx.input(|i| (i.modifiers.shift, i.modifiers.command));
                let to = if shift { *cur } else { drag_snap(&s, sample_at(&s, tl, q.x).max(0), flip) - c.start };
                let key = format!("gain_point:{}", clip.0);
                if let Ok(v) = app.engine.execute_merged("clip.gain_point", &json!({"clip": clip.0, "from": *cur, "at": to, "db": db}), &key)
                    && let Some(a) = v.get("at").and_then(serde_json::Value::as_i64)
                {
                    *cur = a;
                }
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        Some(Gesture::Pencil { track, points }) => {
            if let Some(t) = s.track(*track)
                && let Some(param) = AutoParam::parse(&t.view)
                && let Some((_, row)) = rows.iter().find(|(i, _)| *i == t.id.0)
            {
                let lane = lane_rect(t, rect(*row), tl);
                let value = auto_value(lane, auto_range(t, &param), p.y);
                if points.last().is_none_or(|(a, _)| (at - a).abs() as f64 > s.edit.zoom.samples_per_px * 3.0) {
                    points.push((at, value));
                }
            }
        }
        _ => {}
    }
    if invalid_fade {
        app.gesture = None;
    }
    if let Some(Gesture::Select { anchor, tracks, .. }) = &app.gesture {
        let r = Range::new(*anchor, snap(&s, at));
        if *tracks != s.edit.selected_tracks || r != s.edit.selection {
            let ids: Vec<u64> = tracks.iter().map(|x| x.0).collect();
            let _ = app.run("edit.select", json!({"tracks": ids, "start": r.start, "end": r.end}));
        }
    }
    let out = p - inside;
    if out != egui::Vec2::ZERO && matches!(app.gesture, Some(Gesture::Select { .. } | Gesture::MoveClips { .. })) {
        let k = 12.0 * ctx.input(|i| i.stable_dt).min(0.1);
        if out.x != 0.0 {
            let _ = app.engine.execute("view.scroll", &json!({"by_px": out.x * k}));
        }
        app.edit_layout.scroll_by(out.y * k, tl.height());
        ctx.request_repaint();
    }
}

fn finish_drag(app: &mut SoundApp, s: &Session, tl: Rect, p: Option<Pos2>) {
    match app.gesture.take() {
        Some(Gesture::AutoPoint { .. } | Gesture::GainPoint { .. } | Gesture::LineTrim { .. }) => app.engine.end_merge(),
        Some(Gesture::MoveClips { clips, delta, from_track, to_track, .. }) => drop_clips(app, clips, delta, from_track, to_track),
        Some(Gesture::Fade { clip, fade_in, to, .. }) => {
            let to = p.map_or(to, |p| sample_at(s, tl, p.x).max(0));
            if let Some(fade) = s.find_clip(clip).and_then(|(_, c)| fade_drag_preview(c, fade_in, to)) {
                let _ = app.run(
                    "edit.fades_create",
                    json!({"clip": clip.0, "side": if fade_in { "in" } else { "out" }, "length": fade.len, "shape": fade.shape.label(), "curvature": fade.curvature}),
                );
            }
        }
        Some(Gesture::FadeCurve { clip, fade_in, curvature, anchor, height }) => {
            if let Some((_, c)) = s.find_clip(clip).filter(|(_, c)| c.length > 0) {
                let fade = if fade_in { c.fade_in } else { c.fade_out };
                let curvature = p.map_or(curvature, |p| fade_curve_drag_value(fade, anchor, height, p.y));
                if fade.len > 0 && (fade.curvature - curvature).abs() > 1e-6 {
                    let _ = app.run(
                        "edit.fades_create",
                        json!({"clip": clip.0, "side": if fade_in { "in" } else { "out" }, "length": fade.len, "shape": fade.shape.label(), "curvature": curvature}),
                    );
                }
            }
        }
        Some(Gesture::TrimStart { clip, to, .. }) => trim_clip(app, clip, to, true),
        Some(Gesture::TrimEnd { clip, to, .. }) => trim_clip(app, clip, to, false),
        Some(Gesture::MidiClip { track, from, to }) => new_midi_clip(app, s, track, from, to),
        Some(Gesture::Pencil { track, points }) => {
            if let Some(param) = s.track(track).and_then(|t| AutoParam::parse(&t.view)) {
                let pid = automation_id(&param);
                for (a, v) in points {
                    let _ = app.run("automation.set_point", json!({"track": track.0, "param": pid, "at": a, "value": v}));
                }
            }
        }
        Some(Gesture::ZoomBox { start }) => {
            let Some(p) = p else { return };
            let a = sample_at(s, tl, start.min(p.x));
            let b = sample_at(s, tl, start.max(p.x));
            if b > a {
                let spp = ((b - a) as f64 / f64::from(tl.width())).max(0.25);
                let _ = app.run("view.zoom_set", json!({"samples_per_px": spp}));
                let _ = app.run("view.scroll", json!({"to": a}));
            }
        }
        _ => {}
    }
}

fn automation_id(p: &AutoParam) -> String {
    match p {
        AutoParam::Volume => "volume".into(),
        AutoParam::Pan(0) => "pan".into(),
        AutoParam::Pan(_) => "pan2".into(),
        AutoParam::Mute => "mute".into(),
        AutoParam::SendLevel(i) => format!("send_{}_level", (b'a' + i) as char),
        AutoParam::SendPan(i) => format!("send_{}_pan", (b'a' + i) as char),
        AutoParam::SendMute(i) => format!("send_{}_mute", (b'a' + i) as char),
        AutoParam::Surround(a) => format!("surround_{}", openpt_model::SURROUND_AXES.get(usize::from(*a)).copied().unwrap_or("x")),
        AutoParam::Plugin { slot, param } => format!("plugin:{}:{param}", (b'a' + slot) as char),
    }
}

fn drag_snap(s: &Session, at: Samples, flip: bool) -> Samples {
    if s.edit.edit_mode.is_grid() != flip { s.snap_to_grid(at) } else { at }
}

struct DragPlan {
    dest: Option<Vec<(TrackId, TrackId)>>,
    groups: Vec<(TrackId, Samples, Vec<Samples>)>,
    moving: Vec<(TrackId, Samples, Samples)>,
    grabbed: Option<Clip>,
}

fn drag_plan(ctx: &egui::Context, s: &Session, revision: u64, clips: &[ClipId], (from, to): (TrackId, TrackId), grab_at: Samples) -> Arc<DragPlan> {
    type Key = (u64, EditMode, Vec<ClipId>, TrackId, TrackId, Samples);
    let id = egui::Id::new("clip_drag_plan");
    let key: Key = (revision, s.edit.edit_mode, clips.to_vec(), from, to, grab_at);
    if let Some((k, plan)) = ctx.data(|d| d.get_temp::<(Key, Arc<DragPlan>)>(id))
        && k == key
    {
        return plan;
    }
    let dest = if to == from { Some(Vec::new()) } else { ops::destinations(s, clips, from, to) };
    let groups = match &dest {
        Some(d) if s.edit.edit_mode == EditMode::Shuffle => {
            ops::shuffle_groups(s, clips, d).into_iter().map(|(t, first)| (t, first, ops::shuffle_slots(s, t, clips))).collect()
        }
        _ => Vec::new(),
    };
    let ids: HashSet<ClipId> = clips.iter().copied().collect();
    let movable = |c: &&Clip| ids.contains(&c.id) && !ops::locked(c);
    let moving = s.tracks.iter().flat_map(|t| t.clips().iter().filter(movable).map(|c| (t.id, c.start, c.length))).collect();
    let mine: Vec<&Clip> = s.track(from).map(|t| t.clips().iter().filter(movable).collect()).unwrap_or_default();
    let grabbed = mine.iter().rev().find(|c| c.range().contains(grab_at)).or_else(|| mine.iter().min_by_key(|c| c.start)).map(|c| (*c).clone());
    let plan = Arc::new(DragPlan { dest, groups, moving, grabbed });
    ctx.data_mut(|d| d.insert_temp(id, (key, Arc::clone(&plan))));
    plan
}

fn move_delta(plan: &DragPlan, s: &Session, from: TrackId, raw: Samples, flip: bool) -> Samples {
    let mode = s.edit.edit_mode;
    if mode == EditMode::Shuffle {
        let to = plan.dest.as_ref().map_or(from, |d| ops::lands(d, from));
        plan.groups
            .iter()
            .find(|g| g.0 == to)
            .map_or(raw, |(_, first, slots)| ops::nearest_slot(slots, first.saturating_add(raw)).saturating_sub(*first))
    } else if mode.is_grid() != flip
        && let Some(c) = &plan.grabbed
    {
        ops::grid_delta(s, c, raw, mode == EditMode::GridRelative)
    } else {
        raw
    }
}

fn grabbed_first(s: &Session, clips: &[ClipId], from: TrackId) -> Vec<ClipId> {
    let mut v = clips.to_vec();
    v.sort_by_key(|c| s.find_clip(*c).is_none_or(|(t, _)| t != from));
    v
}

fn drop_clips(app: &mut SoundApp, clips: Vec<ClipId>, delta: Samples, from: TrackId, to: TrackId) {
    let s = app.engine.session();
    let spot = Spot::clips(s, grabbed_first(s, &clips, from), (to != from).then_some(to), delta);
    spot_or_run(app, spot);
}

fn trim_clip(app: &mut SoundApp, clip: ClipId, to: Samples, start: bool) {
    let s = app.engine.session();
    let variant = openpt_engine::cmd::tool_variant(&s.edit, Tool::Trim);
    let Some(c) = s.find_clip(clip).map(|(_, c)| c.clone()) else { return };
    match variant {
        "tce" if s.edit.edit_mode != EditMode::Spot => {
            let (a, b) = if start { (to, c.end()) } else { (c.start, to) };
            if b > a
                && let Err(e) = app.run("edit.tce_to_timeline", json!({"clips": [clip.0], "start": a, "end": b}))
            {
                app.ui.status = e;
            }
            return;
        }
        "loop" if !start && to > c.end() => {
            let _ = app.run("clip.loop", json!({"clips": [clip.0], "length": to - c.start}));
            return;
        }
        _ => {}
    }
    let spot = Spot::trim(s, clip, start, to);
    spot_or_run(app, spot);
}

fn spot_or_run(app: &mut SoundApp, spot: Option<Spot>) {
    let Some(spot) = spot else { return };
    if app.engine.session().edit.edit_mode == EditMode::Spot {
        app.dialogs.open = Some(Dialog::Spot(spot));
    } else if let Some((id, params)) = spot.command(app.engine.session()) {
        let _ = app.run(&id, params);
    }
}

fn midi_clip_span(s: &Session, track: TrackId, from: Samples, to: Samples) -> Option<Range> {
    let clips = s.track(track)?.clips();
    let bar = GridValue::Note { value: NoteValue::Bar, dotted: false, triplet: false };
    let start = bar.line_at_or_before(from.min(to), s.sample_rate, &s.tempo, s.frame_rate);
    let last = from.max(to);
    let mut end = bar.line_at_or_before(last, s.sample_rate, &s.tempo, s.frame_rate);
    if end < last || end <= start {
        end = bar.next_line(end, s.sample_rate, &s.tempo, s.frame_rate);
    }
    let prev = clips.iter().map(Clip::end).filter(|&e| e <= from).max().unwrap_or(start);
    let next = clips.iter().map(|c| c.start).filter(|&b| b > from).min().unwrap_or(end);
    let r = Range::new(start.max(prev), end.min(next));
    (!r.is_empty()).then_some(r)
}

fn new_midi_clip(app: &mut SoundApp, s: &Session, track: TrackId, from: Samples, to: Samples) {
    if let Some(r) = midi_clip_span(s, track, from, to)
        && let Ok(v) = app.run("midi.new_clip", json!({"track": track.0, "start": r.start, "end": r.end}))
    {
        let _ = app.run("edit.select", json!({"clips": [v["clip"]]}));
    }
}

fn clip_context_menu(app: &mut SoundApp, ui: &mut Ui, clip: Option<ClipId>) {
    let Some(c) = clip else {
        if ui.button(t!("Paste")).clicked() {
            let _ = app.run("edit.paste", json!({}));
        }
        return;
    };
    let s = app.engine.session();
    let elastic = s.find_clip(c).and_then(|(t, _)| s.track(t)).and_then(|t| t.elastic.as_deref()).is_some_and(|a| a != "none");
    let grid = match s.edit.grid {
        openpt_time::GridValue::Note { value, dotted, triplet } => {
            let t = value.ticks();
            if triplet {
                t * 2 / 3
            } else if dotted {
                t * 3 / 2
            } else {
                t
            }
        }
        _ => openpt_time::NoteValue::Sixteenth.ticks(),
    };
    let ids = json!([c.0]);
    if !app.engine.session().edit.selected_clips.contains(&c) {
        let _ = app.run("edit.select", json!({"clips": ids}));
    }
    let item = |app: &mut SoundApp, ui: &mut Ui, label: &str, id: &str| {
        let mut b = egui::Button::new(label);
        if let Some(k) = crate::menus::shortcut_for(id) {
            b = b.shortcut_text(crate::shortcuts::shortcut_label(k, ui.ctx().os().is_mac()));
        }
        if ui.add(b).clicked() {
            crate::menus::invoke_menu(app, id, "");
            ui.close();
        }
    };
    for (label, id) in [("Cut", "edit.cut"), ("Copy", "edit.copy"), ("Paste", "edit.paste"), ("Clear", "edit.clear")] {
        item(app, ui, label, id);
    }
    ui.separator();
    ui.menu_button(t!("Fades"), |ui| {
        for (label, id) in [
            ("Create...", "edit.fades_create"),
            ("Delete", "edit.fades_delete"),
            ("Fade to Start", "edit.fade_to_start"),
            ("Fade to End", "edit.fade_to_end"),
        ] {
            item(app, ui, label, id);
        }
    });
    ui.menu_button(t!("Separate Clip"), |ui| {
        for (label, id) in [("At Selection", "edit.separate"), ("On Grid", "edit.separate_on_grid"), ("At Transients", "edit.separate_at_transients")]
        {
            item(app, ui, label, id);
        }
    });
    item(app, ui, "Heal Separation", "edit.heal");
    item(app, ui, "Consolidate Clip", "edit.consolidate");
    let multichannel = {
        let s = app.engine.session();
        s.find_clip(c)
            .is_some_and(|(_, x)| matches!(x.content, ClipContent::Audio { source, .. } if s.source(source).is_some_and(|f| f.channels > 1)))
    };
    if multichannel {
        item(app, ui, "Expand Channels to New Tracks", "clip.expand_channels");
    }
    let alternates: Vec<(u64, u64, String)> = app
        .engine
        .execute("clip.field_matches", &json!({"clip": c.0}))
        .ok()
        .and_then(|v| v.get("matches").and_then(serde_json::Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|m| Some((m.get("source")?.as_u64()?, m.get("channel")?.as_u64()?, m.get("label")?.as_str()?.to_string())))
        .collect();
    if !alternates.is_empty() {
        ui.menu_button(t!("Field Recorder Channels"), |ui| {
            for (src, ch, label) in &alternates {
                if ui.button(label).clicked() {
                    if let Err(e) = app.run("clip.field_replace", json!({"clip": c.0, "source": src, "channel": ch})) {
                        app.ui.status = e;
                    }
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    ui.menu_button(t!("Clip Gain"), |ui| {
        let (line_on, info_on) = {
            let ed = &app.engine.session().edit;
            (ed.flag("view.clip.gain_line"), ed.flag("view.clip.gain_info"))
        };
        for (label, id) in [
            ("Bypass", "clip.gain_bypass"),
            ("Render", "clip.gain_render"),
            ("Clear", "edit.clear_clip_gain"),
            ("Cut", "edit.cut_clip_gain"),
            ("Copy", "edit.copy_clip_gain"),
            (if line_on { "Hide Clip Gain Line" } else { "Show Clip Gain Line" }, "view.clip_gain_line"),
            (if info_on { "Hide Clip Gain Info" } else { "Show Clip Gain Info" }, "view.clip_gain_info"),
        ] {
            item(app, ui, label, id);
        }
    });
    if elastic {
        ui.menu_button(t!("Elastic Audio"), |ui| {
            for (label, id) in [
                ("Elastic Properties...", "clip.elastic_properties"),
                ("Remove Warp", "clip.remove_warp"),
                ("Remove Pitch Shift", "clip.remove_pitch_shift"),
                ("Conform Song to Tempo...", "clip.warp_conform"),
            ] {
                item(app, ui, label, id);
            }
            if ui.button(t!("Add Warp Markers at Events")).clicked() {
                let _ = app.run("clip.warp_at_events", json!({"clip": c.0}));
                ui.close();
            }
            if ui.button(t!("Elastic Pitch...")).clicked() {
                let cents = app.engine.session().find_clip(c).and_then(|(_, x)| x.warp.as_ref()).map_or(0, |w| w.pitch_cents);
                app.dialogs.open = Some(crate::dialogs::Dialog::Number {
                    cmd: "clip.elastic_pitch".into(),
                    title: "Elastic Pitch (semitones)".into(),
                    key: "semitones".into(),
                    value: f64::from(cents) / 100.0,
                    suffix: "st".into(),
                });
                ui.close();
            }
        });
    }
    ui.menu_button(t!("Rating"), |ui| {
        let now = app.engine.session().find_clip(c).map_or(0, |(_, x)| x.rating);
        for r in 0..=5u8 {
            let label = if r == 0 { "No Rating".to_string() } else { "★".repeat(usize::from(r)) };
            if ui.selectable_label(now == r, label).clicked() {
                let _ = app.run("clip.rating", json!({"clips": ids, "rating": r}));
                ui.close();
            }
        }
    });
    ui.separator();
    for (label, id) in [
        ("Mute/Unmute", "edit.mute_clips"),
        ("Edit Lock/Unlock", "clip.edit_lock"),
        ("Time Lock/Unlock", "clip.time_lock"),
        ("Loop...", "clip.loop"),
        ("Unloop", "clip.unloop"),
        ("Group", "clip.group"),
        ("Ungroup", "clip.ungroup"),
        ("Regroup", "clip.regroup"),
    ] {
        item(app, ui, label, id);
    }
    if ui.button(t!("Spot...")).clicked() {
        let s = app.engine.session_arc();
        app.dialogs.open = crate::spot::Spot::clips(&s, vec![c], None, 0).map(crate::dialogs::Dialog::Spot);
        ui.close();
    }
    if ui.button(t!("Quantize to Grid")).clicked() {
        if elastic {
            let _ = app.run("event.quantize", json!({"clips": ids, "grid": grid}));
        } else {
            let _ = app.run("clip.quantize_to_grid", json!({"clips": ids}));
        }
        ui.close();
    }
    #[cfg(not(target_arch = "wasm32"))]
    if ui.button(t!("Audio to MIDI...")).clicked() {
        let track = app.engine.session().find_clip(c).map(|(t, _)| t);
        crate::audio_to_midi::open(app, track);
        ui.close();
    }
    item(app, ui, "Identify Sync Point", "clip.identify_sync_point");
    item(app, ui, "Bring to Front", "clip.bring_to_front");
    item(app, ui, "Send to Back", "clip.send_to_back");
    ui.separator();
    if ui.button(t!("Rename...")).clicked() {
        let name = app.engine.session().find_clip(c).map(|(_, x)| x.name.clone()).unwrap_or_default();
        app.dialogs.open_rename_clip(c, &name);
        ui.close();
    }
}

fn follow_update(
    playing: bool,
    mode_follow: bool,
    playhead_visible: bool,
    cur: Samples,
    last_scroll: Samples,
    last_follow_to: Option<Samples>,
    hold: bool,
    pos: Samples,
) -> (bool, Option<Samples>) {
    if !playing || playhead_visible {
        return (false, None);
    }
    if cur != last_scroll && Some(cur) != last_follow_to {
        return (mode_follow, None);
    }
    if hold || !mode_follow {
        return (hold, None);
    }
    (false, Some(pos))
}

fn overlay(app: &mut SoundApp, ui: &mut Ui, tl: Rect, area: Rect) {
    let _prof = crate::prof::scope("overlay");
    let t = Tokens::current();
    let mut scroll_to: Option<Samples> = None;
    let s = app.engine.session();
    let painter = ui.painter().with_clip_rect(area);
    if s.edit.flag("view.marker.ruler_lines") {
        for m in &s.markers {
            let x = x_of(s, tl, m.start);
            if x > tl.min.x && x < tl.max.x {
                painter.line_segment(
                    [pos2(x, tl.min.y), pos2(x, tl.max.y)],
                    Stroke::new(1.0, m.color.map_or(Color32::from_rgba_unmultiplied(232, 200, 64, 70), |c| rgb(c).gamma_multiply(0.4))),
                );
            }
        }
    }
    let sel = s.edit.selection;
    if !sel.is_empty() {
        for x in [x_of(s, tl, sel.start), x_of(s, tl, sel.end)] {
            painter.add(Shape::convex_polygon(
                vec![pos2(x - 5.0, area.min.y + 2.0), pos2(x + 5.0, area.min.y + 2.0), pos2(x, area.min.y + 9.0)],
                t.accent,
                Stroke::NONE,
            ));
        }
    } else if !app.is_playing() {
        let x = x_of(s, tl, sel.start);
        if x >= tl.min.x && x <= tl.max.x {
            let top = area.min.y + 2.0;
            painter.line_segment([pos2(x, top), pos2(x, tl.min.y)], Stroke::new(1.0, t.accent));
            painter.add(Shape::convex_polygon(vec![pos2(x - 5.0, top), pos2(x + 5.0, top), pos2(x, top + 7.0)], t.accent, Stroke::NONE));
        }
        let now = ui.input(|i| i.time);
        let (id, key) = (ui.id().with("insertion_blink"), (sel.start, s.edit.selected_tracks.clone()));
        let since = ui.ctx().data_mut(|d| {
            let (last, since) = d.get_temp_mut_or_insert_with(id, || (key.clone(), now));
            if *last != key {
                *last = key;
                *since = now;
            }
            *since
        });
        let phase = (now - since) * 2.0;
        if (phase as i64) % 2 == 0 {
            for (id, r) in &app.edit_layout.rows {
                if s.edit.selected_tracks.contains(&TrackId(*id)) {
                    painter.line_segment([pos2(x, r[1].max(tl.min.y)), pos2(x, r[3])], Stroke::new(1.0, t.insertion));
                }
            }
        }
        ui.ctx().request_repaint_after_secs(((1.0 - phase.fract()) / 2.0) as f32);
    }
    if app.is_playing() {
        let x = x_of(s, tl, app.position());
        painter.line_segment([pos2(x, area.min.y), pos2(x, area.max.y)], Stroke::new(1.5, t.playhead));
        let pos = app.position();
        let cur = s.edit.zoom.scroll;
        let mode_follow = matches!(s.edit.scrolling.as_str(), "page" | "continuous" | "center");
        let visible = x >= tl.min.x && x <= tl.max.x;
        let layout = &mut app.edit_layout;
        let (hold, follow_to) = follow_update(true, mode_follow, visible, cur, layout.last_scroll, layout.last_follow_to, layout.follow_hold, pos);
        layout.follow_hold = hold;
        layout.last_scroll = cur;
        layout.last_follow_to = follow_to;
        scroll_to = follow_to;
    }
    if let Some(Gesture::MoveClips { clips, delta, from_track, to_track, grab_at }) = &app.gesture
        && let plan = drag_plan(ui.ctx(), s, app.engine.revision, clips, (*from_track, *to_track), *grab_at)
        && let Some(dest) = &plan.dest
    {
        for &(t, start, len) in &plan.moving {
            let d = ops::lands(dest, t);
            let start = plan
                .groups
                .iter()
                .find(|g| g.0 == d)
                .map_or(start + delta, |(_, first, slots)| ops::nearest_slot(slots, first + delta) + (start - first));
            if let Some((_, r)) = app.edit_layout.rows.iter().find(|(i, _)| *i == d.0) {
                let x0 = x_of(s, tl, start);
                let x1 = x_of(s, tl, start + len);
                let ghost = Rect::from_min_max(pos2(x0, r[1] + 1.0), pos2(x1, r[3] - 1.0));
                let moved = s.track(t).and_then(|tr| tr.clips().iter().find(|c| clips.contains(&c.id) && c.length == len).map(|c| (tr, c)));
                if let Some((tr, c)) = moved
                    && let Some(audio) = c.source().and_then(|src| s.pool.get(src))
                {
                    painter.rect_filled(ghost, 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 28));
                    let mut shown = c.clone();
                    shown.start = start;
                    crate::waveform::draw(
                        &painter.with_clip_rect(ghost),
                        s,
                        tl,
                        &shown,
                        audio,
                        tr.channels(),
                        ghost.shrink2(vec2(0.0, 2.0)),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 170),
                    );
                }
                painter.rect_stroke(ghost, 2.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
            }
        }
    }
    if let Some(Gesture::MidiClip { track, from, to }) = &app.gesture
        && let Some(r) = midi_clip_span(s, *track, *from, *to)
        && let Some((_, row)) = app.edit_layout.rows.iter().find(|(i, _)| *i == track.0)
    {
        let ghost = Rect::from_min_max(pos2(x_of(s, tl, r.start), row[1] + 1.0), pos2(x_of(s, tl, r.end), row[3] - 1.0));
        painter.rect_stroke(ghost, 2.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
    }
    if let Some(Gesture::TrimStart { to, clip, .. } | Gesture::TrimEnd { to, clip, .. }) = &app.gesture
        && let Some((tid, _)) = s.find_clip(*clip)
        && let Some((_, r)) = app.edit_layout.rows.iter().find(|(i, _)| *i == tid.0)
    {
        let x = x_of(s, tl, *to);
        painter.line_segment([pos2(x, r[1]), pos2(x, r[3])], Stroke::new(2.0, Color32::WHITE));
    }
    if let Some(at) = scroll_to {
        let _ = app.engine.execute("view.scroll", &json!({"to": at}));
    }
    if matches!(app.gesture, Some(Gesture::Fade { .. })) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    } else if matches!(app.gesture, Some(Gesture::FadeCurve { .. })) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;

    #[test]
    fn follow_jumps_to_offscreen_playhead_while_playing() {
        assert_eq!(follow_update(true, true, false, 1_000, 1_000, None, false, 96_000), (false, Some(96_000)));
    }

    #[test]
    fn follow_leaves_onscreen_playhead_alone() {
        assert_eq!(follow_update(true, true, true, 1_000, 1_000, None, false, 96_000), (false, None));
    }

    #[test]
    fn follow_never_scrolls_when_stopped_nor_in_free_modes() {
        assert_eq!(follow_update(false, true, false, 1_000, 1_000, None, false, 96_000), (false, None));
        assert_eq!(follow_update(true, false, false, 1_000, 1_000, None, false, 96_000), (false, None));
        assert_eq!(follow_update(true, false, false, 9_000, 1_000, None, false, 96_000), (false, None));
    }

    #[test]
    fn outside_view_move_pauses_the_follow() {
        assert_eq!(follow_update(true, true, false, 9_000, 1_000, None, false, 96_000), (true, None));
        assert_eq!(follow_update(true, true, false, 9_000, 9_000, None, true, 96_000), (true, None));
    }

    #[test]
    fn own_follow_jump_is_not_mistaken_for_a_takeover() {
        assert_eq!(follow_update(true, true, false, 96_000, 1_000, Some(96_000), false, 97_000), (false, Some(97_000)));
    }

    #[test]
    fn hold_clears_when_playhead_returns_or_transport_stops() {
        assert_eq!(follow_update(true, true, true, 9_000, 9_000, None, true, 96_000), (false, None));
        assert_eq!(follow_update(false, true, false, 9_000, 9_000, None, true, 96_000), (false, None));
    }

    fn harness(n: usize) -> Harness<'static, SoundApp> {
        let mut engine = openpt_engine::Engine::default();
        engine.execute("track.new", &json!({"count": n})).unwrap();
        harness_with(engine)
    }

    fn harness_with(engine: openpt_engine::Engine) -> Harness<'static, SoundApp> {
        let app = SoundApp::new(engine, None, crate::Services::default());
        let builder = Harness::builder().with_size(vec2(1400.0, 900.0)).with_step_dt(1.0 / 60.0);
        let builder = if std::env::var_os("OPENPT_FADE_SHOTS").is_some() { builder.wgpu() } else { builder };
        let mut h = builder.build_ui_state(
            |ui, app: &mut SoundApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.input_mut().max_texture_side = Some(8192);
        h.run_steps(4);
        h
    }

    #[test]
    fn a_file_time_stamp_at_the_end_of_the_range_draws() {
        let mut engine = openpt_engine::demo::demo_engine();
        let s = engine.session_mut();
        s.edit.flags.insert("view.clip.time.original".into());
        s.sources.iter_mut().for_each(|src| src.time_reference = i64::MAX as u64);
        harness_with(engine).run_steps(2);
    }

    fn smart_demo() -> Harness<'static, SoundApp> {
        let mut engine = openpt_engine::demo::demo_engine();
        engine.execute("edit.tool", &json!({"tool": "smart"})).unwrap();
        engine.execute("edit.mode", &json!({"mode": "slip"})).unwrap();
        harness_with(engine)
    }

    fn row(h: &Harness<SoundApp>, i: usize) -> Rect {
        rect(h.state().edit_layout.rows[i].1)
    }

    fn row_ids(h: &Harness<SoundApp>) -> Vec<TrackId> {
        h.state().edit_layout.rows.iter().map(|(i, _)| TrackId(*i)).collect()
    }

    fn timeline(h: &Harness<SoundApp>) -> Rect {
        rect(h.state().edit_layout.timeline)
    }

    fn lane_point(h: &Harness<SoundApp>, i: usize) -> Pos2 {
        pos2(timeline(h).min.x + 100.0, row(h, i).min.y + 10.0)
    }

    fn clip_on_screen(h: &Harness<SoundApp>, ok: impl Fn(f32, f32) -> bool) -> (Clip, Rect) {
        let (s, tl) = (h.state().engine.session(), timeline(h));
        h.state()
            .edit_layout
            .rows
            .iter()
            .filter_map(|(id, r)| s.track(TrackId(*id)).map(|t| (t, r)))
            .find_map(|(t, r)| {
                let c = t.clips().iter().find(|c| ok(x_of(s, tl, c.start), x_of(s, tl, c.end())))?;
                Some((c.clone(), lane_rect(t, rect(*r), tl)))
            })
            .expect("no such clip on screen")
    }

    fn start_drag(h: &mut Harness<SoundApp>, at: Pos2) {
        h.hover_at(at);
        h.drag_at(at);
        h.hover_at(at + vec2(20.0, 0.0));
        h.step();
    }

    fn drag(h: &mut Harness<SoundApp>, from: Pos2, to: Pos2) {
        h.hover_at(from);
        h.drag_at(from);
        for k in 1..=8 {
            h.hover_at(from + (to - from) * (k as f32 / 8.0));
        }
        h.drop_at(to);
        h.step();
    }

    fn quick_drag(h: &mut Harness<SoundApp>, at: Pos2, to: Pos2) {
        h.hover_at(at);
        h.drag_at(at);
        h.hover_at(at + (to - at) * 0.75);
        h.hover_at(to);
        h.drop_at(to);
        h.step();
    }

    fn click(h: &mut Harness<SoundApp>, at: Pos2) {
        h.hover_at(at);
        h.drag_at(at);
        h.drop_at(at);
        h.step();
    }

    fn click_with(h: &mut Harness<SoundApp>, at: Pos2, mods: egui::Modifiers) {
        h.event(egui::Event::ModifiersChanged(mods));
        click(h, at);
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    }

    fn painted_rows(h: &Harness<SoundApp>, y_of: impl Fn(&Shape) -> Option<f32>) -> Vec<usize> {
        let rows = &h.state().edit_layout.rows;
        let mut out: Vec<usize> = h
            .output()
            .shapes
            .iter()
            .filter_map(|c| y_of(&c.shape))
            .filter_map(|y| rows.iter().position(|(_, r)| (r[1]..=r[3]).contains(&y)))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn highlighted_rows(h: &Harness<SoundApp>) -> Vec<usize> {
        painted_rows(h, |shape| match shape {
            Shape::Rect(r) if r.fill == Tokens::current().selection => Some(r.rect.center().y),
            _ => None,
        })
    }

    fn insertion_rows(h: &Harness<SoundApp>) -> Vec<usize> {
        painted_rows(h, |shape| match shape {
            Shape::LineSegment { points, stroke } if stroke.color == Tokens::current().insertion => Some((points[0].y + points[1].y) / 2.0),
            _ => None,
        })
    }

    #[test]
    fn drag_selection_spans_the_rows_from_anchor_to_pointer() {
        let mut h = harness(4);
        let ids = row_ids(&h);
        for (from, to) in [(3, 2), (0, 1), (2, 0), (1, 3)] {
            let (a, b) = (lane_point(&h, from), lane_point(&h, to) + vec2(80.0, 0.0));
            drag(&mut h, a, b);
            let want = ids.get(from.min(to)..=from.max(to)).unwrap();
            assert_eq!(h.state().engine.session().edit.selected_tracks, want, "drag from row {from} to row {to}");
        }
    }

    #[test]
    fn the_frame_a_drag_reaches_a_row_paints_it_selected() {
        let mut h = harness(4);
        let (a, b) = (lane_point(&h, 3), lane_point(&h, 2) + vec2(60.0, 0.0));
        start_drag(&mut h, a);
        h.hover_at(b);
        h.step();
        assert_eq!(highlighted_rows(&h), [2, 3]);
        h.drop_at(b);
        h.step();
    }

    #[test]
    fn a_drag_paints_each_frame_once() {
        let mut h = harness(4);
        let (a, b) = (lane_point(&h, 3), lane_point(&h, 0) + vec2(300.0, 0.0));
        start_drag(&mut h, a);
        for k in 1..=10 {
            h.hover_at(a + (b - a) * (k as f32 / 10.0));
            h.step();
            assert_eq!(h.output().platform_output.num_completed_passes, 1, "move {k}");
        }
        h.drop_at(b);
        h.step();
    }

    #[test]
    fn a_drag_frame_changes_the_document_once() {
        let mut h = harness(4);
        let (a, b) = (lane_point(&h, 3), lane_point(&h, 2) + vec2(60.0, 0.0));
        start_drag(&mut h, a);
        let rev = h.state().engine.revision;
        h.hover_at(b);
        h.step();
        assert_eq!(h.state().engine.revision, rev + 1);
        h.drop_at(b);
        h.step();
    }

    #[test]
    fn a_drag_selection_starts_where_the_button_went_down() {
        let mut h = harness(4);
        let a = lane_point(&h, 1);
        drag(&mut h, a, a + vec2(200.0, 0.0));
        let s = h.state().engine.session();
        assert_eq!(s.edit.selection.start, sample_at(s, timeline(&h), a.x));
    }

    #[test]
    fn pressing_in_a_lane_places_the_insertion_point_before_release() {
        let mut h = harness(4);
        let a = lane_point(&h, 2);
        h.hover_at(a);
        h.drag_at(a);
        h.step();
        let s = h.state().engine.session();
        assert_eq!(s.edit.selection, Range::point(sample_at(s, timeline(&h), a.x)));
        assert_eq!(s.edit.selected_tracks, row_ids(&h)[2..3]);
        h.drop_at(a);
        h.step();
    }

    #[test]
    fn a_moved_insertion_point_shows_at_once_even_mid_blink() {
        let mut h = harness(4);
        let (a, b) = (lane_point(&h, 0), lane_point(&h, 2) + vec2(150.0, 0.0));
        click(&mut h, a);
        for _ in 0..90 {
            if insertion_rows(&h).is_empty() {
                break;
            }
            h.step();
        }
        assert!(insertion_rows(&h).is_empty(), "the insertion point never blinked off");
        click(&mut h, b);
        assert!(!insertion_rows(&h).is_empty());
    }

    #[test]
    fn the_insertion_point_shows_only_on_selected_tracks() {
        let mut h = harness(4);
        let a = lane_point(&h, 2);
        click(&mut h, a);
        assert_eq!(insertion_rows(&h), [2]);
    }

    #[test]
    fn shift_click_adds_another_track_to_the_selection() {
        let mut h = harness(4);
        let ids = row_ids(&h);
        let (a, b, c) = (lane_point(&h, 0), lane_point(&h, 2) + vec2(100.0, 0.0), lane_point(&h, 3) + vec2(300.0, 0.0));
        drag(&mut h, a, a + vec2(200.0, 0.0));
        let sel = h.state().engine.session().edit.selection;
        click_with(&mut h, b, egui::Modifiers::SHIFT);
        assert_eq!(h.state().engine.session().edit.selected_tracks, [ids[0], ids[2]]);
        assert_eq!(h.state().engine.session().edit.selection, sel);
        click_with(&mut h, c, egui::Modifiers::SHIFT);
        let s = h.state().engine.session();
        assert_eq!(s.edit.selected_tracks, [ids[0], ids[2], ids[3]]);
        assert_eq!(s.edit.selection, Range::new(sel.start, sample_at(s, timeline(&h), c.x)));
        assert_eq!(highlighted_rows(&h), [0, 2, 3]);
    }

    #[test]
    fn shift_and_cmd_click_on_track_names_extend_the_selection() {
        let mut h = harness(5);
        let ids = row_ids(&h);
        let (none, shift, cmd) = (egui::Modifiers::NONE, egui::Modifiers::SHIFT, egui::Modifiers::COMMAND);
        for (i, mods, want) in [(1, none, vec![1]), (3, shift, vec![1, 2, 3]), (2, cmd, vec![1, 3]), (0, cmd, vec![0, 1, 3]), (4, none, vec![4])] {
            let at = row(&h, i).min + vec2(60.0, 10.0);
            click_with(&mut h, at, mods);
            let want: Vec<TrackId> = want.into_iter().map(|k| ids[k]).collect();
            assert_eq!(h.state().engine.session().edit.selected_tracks, want, "row {i} clicked with {mods:?}");
        }
    }

    #[test]
    fn a_quick_drag_from_a_clip_edge_trims_it() {
        let mut h = smart_demo();
        let tl = timeline(&h);
        let (clip, lane) = clip_on_screen(&h, |xs, xe| xe > tl.min.x + 100.0 && xe < tl.max.x - 20.0 && xe - xs > 100.0);
        let press = pos2(x_of(h.state().engine.session(), tl, clip.end()) - 2.0, lane.min.y + lane.height() * 0.75);
        quick_drag(&mut h, press, press - vec2(40.0, 0.0));
        let after = h.state().engine.session().find_clip(clip.id).unwrap().1.clone();
        assert_eq!(after.start, clip.start, "the clip moved instead of being trimmed");
        assert!(after.end() < clip.end(), "the clip end did not move");
    }

    #[test]
    fn a_quick_clip_drag_keeps_the_clip_under_the_pointer() {
        let mut h = smart_demo();
        let tl = timeline(&h);
        let (clip, lane) = clip_on_screen(&h, |xs, xe| xe - xs > 120.0 && (xs + xe) / 2.0 > tl.min.x + 60.0 && (xs + xe) / 2.0 < tl.max.x - 60.0);
        let s = h.state().engine.session();
        let grab = pos2((x_of(s, tl, clip.start) + x_of(s, tl, clip.end())) / 2.0, lane.min.y + lane.height() * 0.75);
        let by = sample_at(s, tl, grab.x + 40.0) - sample_at(s, tl, grab.x);
        quick_drag(&mut h, grab, grab + vec2(40.0, 0.0));
        let after = h.state().engine.session().find_clip(clip.id).unwrap().1.clone();
        assert_eq!(after.start - clip.start, by, "the clip trails the pointer");
    }

    #[test]
    fn fade_drag_ranges_handle_empty_short_and_saturated_clips() {
        let mut c = Clip::audio(ClipId(1), "test", openpt_model::SourceId(1), 0, 100, 1);
        for side in [true, false] {
            for to in [i64::MIN, 100, 101, i64::MAX] {
                assert_eq!(fade_drag_range(&c, side, to), Some(Range::new(100, 101)));
            }
            c.length = 0;
            assert_eq!(fade_drag_range(&c, side, 100), None);
            c.length = -1;
            assert_eq!(fade_drag_range(&c, side, 100), None);
            c.length = 1;
        }
        c.start = i64::MAX - 1;
        c.length = 10;
        for side in [true, false] {
            assert_eq!(fade_drag_range(&c, side, i64::MAX), Some(Range::new(i64::MAX - 1, i64::MAX)));
            c.start = i64::MAX;
            assert_eq!(fade_drag_range(&c, side, i64::MAX), None);
            c.start = i64::MAX - 1;
        }
    }

    fn fade_shot(h: &mut Harness<SoundApp>, name: &str) {
        if let Some(dir) = std::env::var_os("OPENPT_FADE_SHOTS") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        }
    }

    fn fade_curves(h: &Harness<SoundApp>, clip_rect: Rect) -> Vec<(egui::epaint::PathShape, Rect)> {
        h.output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Path(path)
                    if path.stroke == egui::epaint::PathStroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 90))
                        && path.points.iter().all(|point| clip_rect.contains(*point)) =>
                {
                    Some((path.clone(), shape.clip_rect))
                }
                _ => None,
            })
            .collect()
    }

    fn waveform_geometry(h: &Harness<SoundApp>, clip_rect: Rect) -> Vec<Vec<Pos2>> {
        h.output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Mesh(mesh) if !mesh.vertices.is_empty() && mesh.vertices.iter().all(|vertex| clip_rect.expand(1.0).contains(vertex.pos)) => {
                    Some(mesh.vertices.iter().map(|vertex| vertex.pos).collect())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn waveforms_follow_fade_drags_before_release_and_match_the_committed_waveform() {
        for channels in [1, 2] {
            for fade_in in [true, false] {
                for bend in [false, true] {
                    for mode in ["peak", "power", "rectified", "outlines"] {
                        let mut h = smart_demo();
                        let tl = timeline(&h);
                        let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 30.0 && xe < tl.max.x - 100.0 && xe - xs > 100.0);
                        let (tid, _) = h.state().engine.session().find_clip(clip.id).unwrap();
                        let neighbour = h
                            .state()
                            .engine
                            .session()
                            .track(tid)
                            .unwrap()
                            .clips()
                            .iter()
                            .find(|c| c.id != clip.id && c.start >= clip.end())
                            .unwrap()
                            .clone();
                        let source = clip.source().unwrap();
                        if channels == 2 {
                            let audio = h.state().engine.session().pool.get(source).unwrap().clone();
                            let left = audio.channel(0).map(<[f32]>::to_vec).unwrap_or_default();
                            let right = left.iter().map(|sample| sample * 0.5).collect();
                            let audio = openpt_model::SourceAudio::new(openpt_audio_io::AudioBuffer {
                                sample_rate: audio.sample_rate(),
                                channels: vec![left, right],
                            });
                            let s = h.state_mut().engine.session_mut();
                            s.pool.insert(source, std::sync::Arc::new(audio));
                            s.track_mut(tid).unwrap().format = openpt_model::ChannelFormat::Stereo;
                        }
                        if mode == "power" {
                            h.state_mut().engine.execute("view.waveform_power", &json!({})).unwrap();
                        }
                        h.state_mut().engine.execute("view.waveform_rectified", &json!({"value": mode == "rectified"})).unwrap();
                        h.state_mut().engine.execute("view.waveform_outlines", &json!({"value": mode == "outlines"})).unwrap();
                        h.state_mut().engine.execute("view.waveform_zoom", &json!({"value": 1.4})).unwrap();
                        let c = h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap();
                        c.gain_db = -3.0;
                        c.gain_env = vec![(0, -3.0), (c.length, 3.0)];
                        let target = openpt_model::Fade {
                            len: if bend { c.length * 2 / 3 } else { c.length / 4 },
                            shape: openpt_model::FadeShape::SCurve,
                            curvature: 0.0,
                        };
                        let other = openpt_model::Fade { len: c.length / 8, shape: openpt_model::FadeShape::Linear, curvature: 0.2 };
                        (c.fade_in, c.fade_out) = if fade_in { (target, other) } else { (other, target) };
                        h.step();
                        let before = h.state().engine.session().clone();
                        let undo_len = h.state().engine.undo_history().len();
                        let audio = before.pool.get(source).unwrap().clone();
                        let (xs, xe) = (x_of(&before, tl, clip.start), x_of(&before, tl, clip.end()));
                        let clip_rect = Rect::from_min_max(pos2(xs, lane.min.y), pos2(xe, lane.max.y)).intersect(tl);
                        let neighbour_rect = Rect::from_min_max(
                            pos2(x_of(&before, tl, neighbour.start), lane.min.y),
                            pos2(x_of(&before, tl, neighbour.end()), lane.max.y),
                        )
                        .intersect(tl);
                        let original = waveform_geometry(&h, clip_rect);
                        let neighbour_wave = waveform_geometry(&h, neighbour_rect);
                        assert_eq!(original.len(), channels);
                        let side = if fade_in { "in" } else { "out" };
                        let operation = if bend { "bend" } else { "length" };
                        let screenshot = channels == 1 && mode == "peak";
                        if screenshot {
                            fade_shot(&mut h, &format!("waveform-{side}-{operation}-before"));
                        }
                        let (press, to) = if bend {
                            let c = before.find_clip(clip.id).unwrap().1;
                            let midpoint = fade_midpoint(&before, tl, lane, c, fade_in).unwrap();
                            (midpoint, midpoint - vec2(0.0, 16.0))
                        } else {
                            (
                                pos2(if fade_in { xs + 6.0 } else { xe - 6.0 }, lane.min.y + 4.0),
                                pos2(xs + (xe - xs) * if fade_in { 0.7 } else { 0.3 }, lane.min.y + 4.0),
                            )
                        };
                        h.hover_at(press);
                        h.drag_at(press);
                        h.hover_at(to);
                        h.step();
                        h.step();
                        assert!(if bend {
                            matches!(h.state().gesture, Some(Gesture::FadeCurve { .. }))
                        } else {
                            matches!(h.state().gesture, Some(Gesture::Fade { .. }))
                        });
                        let preview = waveform_geometry(&h, clip_rect);
                        assert_eq!(preview.len(), channels);
                        for channel in 0..channels {
                            assert_ne!(
                                preview[channel], original[channel],
                                "the waveform must respond while the button is held: {side}, {operation}, {mode}, channel={channel}"
                            );
                        }
                        assert_eq!(waveform_geometry(&h, neighbour_rect), neighbour_wave);
                        assert_eq!(h.state().engine.session(), &before);
                        assert_eq!(h.state().engine.undo_history().len(), undo_len);
                        assert!(
                            std::sync::Arc::ptr_eq(h.state().engine.session().pool.get(source).unwrap(), &audio),
                            "preview must retain cached media and peaks"
                        );
                        if screenshot {
                            fade_shot(&mut h, &format!("waveform-{side}-{operation}-preview"));
                        }
                        h.drop_at(to);
                        h.step();
                        assert!(h.state().gesture.is_none());
                        assert_eq!(waveform_geometry(&h, clip_rect), preview, "release must not cause a waveform jump");
                        assert_eq!(waveform_geometry(&h, neighbour_rect), neighbour_wave);
                        assert_eq!(h.state().engine.undo_history().len(), undo_len + 1);
                        assert!(std::sync::Arc::ptr_eq(h.state().engine.session().pool.get(source).unwrap(), &audio));
                        if screenshot {
                            fade_shot(&mut h, &format!("waveform-{side}-{operation}-released"));
                        }
                        assert!(h.state_mut().engine.undo());
                        assert_eq!(h.state().engine.session(), &before);
                        h.step();
                        assert_eq!(waveform_geometry(&h, clip_rect), original);
                    }
                }
            }
        }
    }

    #[test]
    fn fade_drag_previews_and_commits_stay_inside_the_clip() {
        for fade_in in [true, false] {
            for release_outside in [false, true] {
                let mut h = smart_demo();
                let tl = timeline(&h);
                let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 30.0 && xe < tl.max.x - 100.0 && xe - xs > 100.0);
                let s = h.state().engine.session();
                let (xs, xe) = (x_of(s, tl, clip.start), x_of(s, tl, clip.end()));
                let corner = pos2(if fade_in { xs + 6.0 } else { xe - 6.0 }, lane.min.y + 4.0);
                let before = s.clone();
                let undo_len = h.state().engine.undo_history().len();
                start_drag(&mut h, corner);
                assert!(matches!(h.state().gesture, Some(Gesture::Fade { fade_in: side, .. }) if side == fade_in));
                let name = if fade_in { "fade-in" } else { "fade-out" };
                for (label, x) in [("left", xs - 60.0), ("right", xe + 60.0), ("inside", (xs + xe) / 2.0)] {
                    h.hover_at(pos2(x, corner.y));
                    h.step();
                    let s = h.state().engine.session();
                    let range = fade_drag_range(&clip, fade_in, sample_at(s, tl, x)).unwrap();
                    let curves = fade_curves(&h, Rect::from_min_max(pos2(xs, lane.min.y), pos2(xe, lane.max.y)));
                    assert_eq!(curves.len(), 1, "only one fade curve should be painted");
                    let (curve, clip_rect) = &curves[0];
                    let points = &curve.points;
                    assert_eq!(points.first().unwrap().x, x_of(s, tl, range.start));
                    assert_eq!(points.last().unwrap().x, x_of(s, tl, range.end));
                    assert!(points.iter().all(|p| p.x >= xs && p.x <= xe && lane.contains(*p)));
                    assert!(clip_rect.min.x >= xs && clip_rect.max.x <= xe);
                    assert_eq!(h.state().engine.session(), &before, "drag must only preview");
                    if !release_outside {
                        fade_shot(&mut h, &format!("{name}-{label}"));
                    }
                }
                let release = pos2(if release_outside { if fade_in { xe + 60.0 } else { xs - 60.0 } } else { xs + (xe - xs) * 0.3 }, corner.y);
                h.drop_at(release);
                h.step();
                assert!(h.state().gesture.is_none());
                let range = fade_drag_range(&clip, fade_in, sample_at(&before, tl, release.x)).unwrap();
                let mut expected = before.clone();
                let c = expected.find_clip_mut(clip.id).unwrap();
                let fade = openpt_model::Fade { len: range.end - range.start, shape: openpt_model::FadeShape::SCurve, curvature: 0.0 };
                if fade_in {
                    c.fade_in = fade;
                } else {
                    c.fade_out = fade;
                }
                assert_eq!(h.state().engine.session(), &expected);
                assert_eq!(h.state().engine.undo_history().len(), undo_len + 1);
                if release_outside {
                    assert_eq!(fade.len, clip.length);
                    fade_shot(&mut h, &format!("{name}-committed"));
                }
                assert!(h.state_mut().engine.undo());
                assert_eq!(h.state().engine.session(), &before);
                assert!(h.state_mut().engine.redo());
                assert_eq!(h.state().engine.session(), &expected);
            }
        }
    }

    #[test]
    fn a_fade_drag_replaces_the_old_curve_and_matches_the_released_curve() {
        for fade_in in [true, false] {
            for show_name in [true, false] {
                let mut h = smart_demo();
                h.state_mut().engine.execute("view.clip_name", &json!({"value": show_name})).unwrap();
                h.step();
                let tl = timeline(&h);
                let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 30.0 && xe < tl.max.x - 100.0 && xe - xs > 100.0);
                let c = h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap();
                c.fade_in = openpt_model::Fade { len: c.length / 8, shape: openpt_model::FadeShape::Linear, curvature: 0.0 };
                c.fade_out = openpt_model::Fade { len: c.length / 8, shape: openpt_model::FadeShape::EqualPower, curvature: 0.0 };
                h.step();
                let s = h.state().engine.session();
                let (xs, xe) = (x_of(s, tl, clip.start), x_of(s, tl, clip.end()));
                let clip_rect = Rect::from_min_max(pos2(xs, lane.min.y), pos2(xe, lane.max.y));
                let original = fade_curves(&h, clip_rect);
                assert_eq!(original.len(), 2);
                let (edited, opposite) = if fade_in { (0, 1) } else { (1, 0) };
                let before = s.clone();
                let corner = pos2(if fade_in { xs + 6.0 } else { xe - 6.0 }, lane.min.y + 4.0);
                start_drag(&mut h, corner);
                let to = pos2(if fade_in { xs + (xe - xs) * 0.65 } else { xs + (xe - xs) * 0.35 }, corner.y);
                h.hover_at(to);
                h.step();
                let preview = fade_curves(&h, clip_rect);
                assert_eq!(preview.len(), 2, "one curve per side, without the old curve underneath");
                assert_ne!(preview[edited], original[edited]);
                assert_eq!(preview[opposite], original[opposite]);
                assert_eq!(h.state().engine.session(), &before);
                assert!(!h.output().shapes.iter().any(|shape| {
                    matches!(&shape.shape, Shape::LineSegment { points, stroke } if stroke.width == 2.0 && stroke.color == Color32::WHITE && points.iter().all(|p| clip_rect.contains(*p)))
                }), "the straight preview must be gone");
                let side = if fade_in { "in" } else { "out" };
                if show_name {
                    fade_shot(&mut h, &format!("fade-{side}-curve-dragging"));
                }
                h.drop_at(to);
                h.step();
                assert_eq!(fade_curves(&h, clip_rect), preview, "curve geometry, thickness and colour must be identical after release");
                if show_name {
                    fade_shot(&mut h, &format!("fade-{side}-curve-released"));
                }
            }
        }
    }

    #[test]
    fn fade_curve_sampling_keeps_steep_bends_below_a_quarter_pixel_error() {
        for (width, height) in [(420.0, 180.0), (75.0, 320.0), (10_000.0, 80.0)] {
            let body = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
            for scale in [1.0, 2.0, 4.0] {
                for shape in openpt_model::FadeShape::ALL {
                    for curvature in [-1.0, 1.0] {
                        for fade_in in [true, false] {
                            let fade = openpt_model::Fade { len: 1000, shape, curvature };
                            let points = fade_curve_points(fade, fade_in, 0.0, width, body, scale);
                            assert!(points.len() > 17 && points.len() <= 4097);
                            assert_eq!((points.len() - 1) % 2, 0);
                            let segments = (points.len() - 1) as f32;
                            for (i, pair) in points.windows(2).enumerate() {
                                let line = pair[1] - pair[0];
                                for fraction in [0.25, 0.5, 0.75] {
                                    let t = (i as f32 + fraction) / segments;
                                    let actual = pos2(width * t, height - height * fade.gain(if fade_in { t } else { 1.0 - t }));
                                    let along = ((actual - pair[0]).dot(line) / line.length_sq()).clamp(0.0, 1.0);
                                    let distance = actual.distance(pair[0] + line * along) * scale;
                                    assert!(
                                        distance < 0.25,
                                        "{width}x{height}, scale={scale}, {shape:?}, curve={curvature}, side={fade_in}, error={distance}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        let body = Rect::from_min_size(Pos2::ZERO, vec2(1e20, 1e20));
        for scale in [f32::NAN, f32::INFINITY, 1.0] {
            let points = fade_curve_points(openpt_model::Fade::default(), true, 0.0, 1e20, body, scale);
            assert!(points.len() <= 4097);
        }
    }

    fn painted_fade_control(h: &Harness<SoundApp>, clip_rect: Rect) -> Pos2 {
        let controls: Vec<_> = h
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Circle(circle) if circle.radius == 3.5 && clip_rect.contains(circle.center) => {
                    let radius = circle.radius + circle.stroke.width * 0.5;
                    for offset in [vec2(radius, 0.0), vec2(-radius, 0.0), vec2(0.0, radius), vec2(0.0, -radius)] {
                        assert!(shape.clip_rect.contains(circle.center + offset), "the complete control must remain visible");
                    }
                    Some(circle.center)
                }
                _ => None,
            })
            .collect();
        assert_eq!(controls.len(), 1, "the midpoint must stay visible without hover or a held mouse button");
        controls[0]
    }

    #[test]
    fn fade_midpoint_handles_remain_visible_and_can_be_grabbed_again() {
        for fade_in in [true, false] {
            for show_name in [true, false] {
                for shape in [openpt_model::FadeShape::SCurve, openpt_model::FadeShape::Exponential] {
                    for height in ["micro", "jumbo"] {
                        let mut h = smart_demo();
                        let tl = timeline(&h);
                        let (clip, _) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 30.0 && xe < tl.max.x - 100.0 && xe - xs > 100.0);
                        let (tid, _) = h.state().engine.session().find_clip(clip.id).unwrap();
                        let spp = h.state().engine.session().edit.zoom.samples_per_px * 0.5;
                        h.state_mut().engine.execute("view.clip_name", &json!({"value": show_name})).unwrap();
                        h.state_mut().engine.execute("track.height", &json!({"tracks": [tid.0], "height": height})).unwrap();
                        h.state_mut().engine.execute("view.zoom_set", &json!({"samples_per_px": spp})).unwrap();
                        h.state_mut().engine.execute("view.scroll", &json!({"to": clip.start - clip.length / 5})).unwrap();
                        let c = h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap();
                        let fade = openpt_model::Fade { len: c.length * 2 / 3, shape, curvature: 0.0 };
                        if fade_in {
                            c.fade_in = fade;
                        } else {
                            c.fade_out = fade;
                        }
                        h.step();
                        let row = h.state().edit_layout.rows.iter().find(|(id, _)| *id == tid.0).unwrap().1;
                        let lane = lane_rect(h.state().engine.session().track(tid).unwrap(), rect(row), tl);
                        let s = h.state().engine.session();
                        let clip_rect = Rect::from_min_max(pos2(x_of(s, tl, clip.start), lane.min.y), pos2(x_of(s, tl, clip.end()), lane.max.y));
                        let control = painted_fade_control(&h, clip_rect);
                        let undo_len = h.state().engine.undo_history().len();
                        start_drag(&mut h, control);
                        let outside = control + vec2(0.0, 500.0);
                        h.hover_at(outside);
                        h.step();
                        h.drop_at(outside);
                        h.step();
                        let c = h.state().engine.session().find_clip(clip.id).unwrap().1;
                        assert_eq!(if fade_in { c.fade_in.curvature } else { c.fade_out.curvature }, -1.0);
                        assert!(h.state().gesture.is_none());
                        painted_fade_control(&h, clip_rect);
                        let side = if fade_in { "in" } else { "out" };
                        let screenshot = show_name && height == "jumbo" && shape == openpt_model::FadeShape::SCurve;
                        if screenshot {
                            fade_shot(&mut h, &format!("fade-{side}-smooth-released"));
                        }
                        for iteration in 0..2 {
                            let before = h.state().engine.session().clone();
                            let control = painted_fade_control(&h, clip_rect);
                            h.hover_at(control);
                            h.step();
                            assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::ResizeVertical);
                            start_drag(&mut h, control);
                            let to = control - vec2(0.0, (lane.height() - 2.0 - clip_name_height(&before, lane)) * 0.1);
                            h.hover_at(to);
                            h.step();
                            assert!(
                                matches!(h.state().gesture, Some(Gesture::FadeCurve { clip: id, fade_in: side, .. }) if id == clip.id && side == fade_in)
                            );
                            h.drop_at(to);
                            h.step();
                            let c = h.state().engine.session().find_clip(clip.id).unwrap().1;
                            let current = if fade_in { c.fade_in } else { c.fade_out };
                            let previous = before.find_clip(clip.id).unwrap().1;
                            let previous = if fade_in { previous.fade_in } else { previous.fade_out };
                            assert!(current.curvature > previous.curvature);
                            assert_eq!((current.len, current.shape), (previous.len, previous.shape));
                            painted_fade_control(&h, clip_rect);
                            assert_eq!(h.state().engine.undo_history().len(), undo_len + iteration + 2);
                            if screenshot && iteration == 1 {
                                fade_shot(&mut h, &format!("fade-{side}-smooth-regrabbed"));
                            }
                            let after = h.state().engine.session().clone();
                            assert!(h.state_mut().engine.undo());
                            assert_eq!(h.state().engine.session(), &before);
                            assert!(h.state_mut().engine.redo());
                            assert_eq!(h.state().engine.session(), &after);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn fade_midpoints_drag_vertically_without_moving_the_endpoints() {
        for fade_in in [true, false] {
            for show_name in [true, false] {
                for dy in [-16.0, 16.0] {
                    let mut h = smart_demo();
                    h.state_mut().engine.execute("view.clip_name", &json!({"value": show_name})).unwrap();
                    h.step();
                    let tl = timeline(&h);
                    let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 30.0 && xe < tl.max.x - 100.0 && xe - xs > 100.0);
                    let c = h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap();
                    let target = openpt_model::Fade { len: c.length * 2 / 3, shape: openpt_model::FadeShape::SCurve, curvature: 0.0 };
                    let other = openpt_model::Fade { len: c.length / 8, shape: openpt_model::FadeShape::Linear, curvature: -0.2 };
                    (c.fade_in, c.fade_out) = if fade_in { (target, other) } else { (other, target) };
                    h.step();
                    let before = h.state().engine.session().clone();
                    let clip_rect =
                        Rect::from_min_max(pos2(x_of(&before, tl, clip.start), lane.min.y), pos2(x_of(&before, tl, clip.end()), lane.max.y));
                    let original = fade_curves(&h, clip_rect);
                    let (edited, opposite) = if fade_in { (0, 1) } else { (1, 0) };
                    let middle = original[edited].0.points.len() / 2;
                    let midpoint = original[edited].0.points[middle];
                    let undo_len = h.state().engine.undo_history().len();
                    h.hover_at(midpoint);
                    h.step();
                    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::ResizeVertical);
                    click(&mut h, midpoint);
                    assert_eq!(h.state().engine.session(), &before, "clicking the curve control should not change the selection");
                    h.drag_at(midpoint);
                    let to = midpoint + vec2(0.0, dy);
                    h.hover_at(to);
                    h.step();
                    h.step();
                    let curvature = match h.state().gesture {
                        Some(Gesture::FadeCurve { clip: id, fade_in: side, curvature, .. }) if id == clip.id && side == fade_in => curvature,
                        _ => panic!("the midpoint must start a curve gesture"),
                    };
                    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::ResizeVertical);
                    assert!(if dy < 0.0 { curvature > 0.0 } else { curvature < 0.0 });
                    let preview = fade_curves(&h, clip_rect);
                    assert_eq!(preview.len(), 2);
                    assert_eq!(preview[opposite], original[opposite]);
                    assert_eq!(preview[edited].0.points.first(), original[edited].0.points.first());
                    assert_eq!(preview[edited].0.points.last(), original[edited].0.points.last());
                    assert_eq!(preview[edited].0.points[middle].x, midpoint.x);
                    assert!(
                        (preview[edited].0.points[middle].y - (midpoint.y + dy)).abs() < 0.001,
                        "side={fade_in}, names={show_name}, dy={dy}, midpoint={midpoint:?}, drawn={:?}, gesture={:?}",
                        preview[edited].0.points[middle],
                        h.state().gesture
                    );
                    assert_eq!(h.state().engine.session(), &before);
                    let side = if fade_in { "in" } else { "out" };
                    let direction = if dy < 0.0 { "up" } else { "down" };
                    if show_name {
                        fade_shot(&mut h, &format!("fade-{side}-bend-{direction}-preview"));
                    }
                    h.drop_at(to);
                    h.step();
                    let mut expected = before.clone();
                    let c = expected.find_clip_mut(clip.id).unwrap();
                    if fade_in {
                        c.fade_in.curvature = curvature;
                    } else {
                        c.fade_out.curvature = curvature;
                    }
                    assert_eq!(h.state().engine.session(), &expected);
                    assert_eq!(fade_curves(&h, clip_rect), preview, "the released envelope must match the preview");
                    let rel = if fade_in { target.len / 2 } else { clip.length - target.len / 2 };
                    let previous_gain = before.find_clip(clip.id).unwrap().1.gain_at(rel);
                    let new_gain = expected.find_clip(clip.id).unwrap().1.gain_at(rel);
                    assert!(if dy < 0.0 { new_gain > previous_gain } else { new_gain < previous_gain });
                    assert_eq!(h.state().engine.undo_history().len(), undo_len + 1);
                    if show_name {
                        fade_shot(&mut h, &format!("fade-{side}-bend-{direction}-released"));
                    }
                    assert!(h.state_mut().engine.undo());
                    assert_eq!(h.state().engine.session(), &before);
                    assert!(h.state_mut().engine.redo());
                    assert_eq!(h.state().engine.session(), &expected);
                }
            }
        }
    }

    #[test]
    fn fade_curve_drags_cancel_safely_or_return_to_the_original_curve() {
        for invalidate in [0, 1, 2] {
            let mut h = smart_demo();
            let tl = timeline(&h);
            let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 30.0 && xe < tl.max.x - 100.0 && xe - xs > 100.0);
            let c = h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap();
            c.fade_out = openpt_model::Fade { len: c.length * 2 / 3, shape: openpt_model::FadeShape::SCurve, curvature: 0.0 };
            h.step();
            let midpoint =
                fade_midpoint(h.state().engine.session(), tl, lane, h.state().engine.session().find_clip(clip.id).unwrap().1, false).unwrap();
            let before = h.state().engine.session().clone();
            let undo_len = h.state().engine.undo_history().len();
            start_drag(&mut h, midpoint);
            h.hover_at(midpoint - vec2(0.0, 16.0));
            h.step();
            assert!(matches!(h.state().gesture, Some(Gesture::FadeCurve { .. })));
            if invalidate == 1 {
                h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap().length = 0;
            } else if invalidate == 2 {
                let (tid, _) = before.find_clip(clip.id).unwrap();
                h.state_mut().engine.session_mut().track_mut(tid).unwrap().playlist_mut().unwrap().clips.retain(|c| c.id != clip.id);
            }
            h.hover_at(midpoint);
            h.step();
            h.drop_at(midpoint);
            h.step();
            assert!(h.state().gesture.is_none());
            assert_eq!(h.state().engine.undo_history().len(), undo_len);
            if invalidate == 0 {
                assert_eq!(h.state().engine.session(), &before);
            }
        }
    }

    #[test]
    fn existing_fades_drag_from_their_upper_curve_endpoints() {
        for fade_in in [true, false] {
            for show_name in [true, false] {
                for full_length in [false, true] {
                    let mut h = smart_demo();
                    h.state_mut().engine.execute("view.clip_name", &json!({"value": show_name})).unwrap();
                    h.step();
                    let tl = timeline(&h);
                    let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 30.0 && xe < tl.max.x - 100.0 && xe - xs > 100.0);
                    let len = if full_length { clip.length } else { clip.length * 2 / 3 };
                    let c = h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap();
                    let fade = openpt_model::Fade { len, shape: openpt_model::FadeShape::SCurve, curvature: 0.35 };
                    if fade_in {
                        c.fade_in = fade;
                    } else {
                        c.fade_out = fade;
                    }
                    h.step();
                    let s = h.state().engine.session();
                    let (xs, xe) = (x_of(s, tl, clip.start), x_of(s, tl, clip.end()));
                    let curves = fade_curves(&h, Rect::from_min_max(pos2(xs, lane.min.y), pos2(xe, lane.max.y)));
                    assert_eq!(curves.len(), 1);
                    let curve = &curves[0].0;
                    let head = *if fade_in { curve.points.last() } else { curve.points.first() }.unwrap();
                    let press = head + vec2(3.0, 2.0);
                    if fade_in && full_length {
                        let (tid, _) = s.find_clip(clip.id).unwrap();
                        assert_ne!(
                            clip_at(s.track(tid).unwrap(), sample_at(s, tl, press.x)).unwrap().id,
                            clip.id,
                            "the pointer should be over the adjacent clip"
                        );
                    }
                    let before = s.clone();
                    let undo_len = h.state().engine.undo_history().len();
                    h.hover_at(press);
                    h.step();
                    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::ResizeNwSe);
                    let side = if fade_in { "in" } else { "out" };
                    if show_name && !full_length {
                        fade_shot(&mut h, &format!("fade-{side}-endpoint-hover"));
                    }
                    h.drag_at(press);
                    let to = head + vec2(if fade_in { -35.0 } else { 35.0 }, 0.0);
                    h.hover_at(to);
                    h.step();
                    assert!(matches!(h.state().gesture, Some(Gesture::Fade { clip: id, fade_in: side, .. }) if id == clip.id && side == fade_in));
                    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::ResizeNwSe);
                    assert_eq!(h.state().engine.session(), &before, "pressing the handle must not move the edit selection");
                    if show_name && !full_length {
                        fade_shot(&mut h, &format!("fade-{side}-endpoint-dragging"));
                    }
                    h.drop_at(to);
                    h.step();
                    let range = fade_drag_range(&clip, fade_in, sample_at(&before, tl, to.x)).unwrap();
                    let mut expected = before.clone();
                    let c = expected.find_clip_mut(clip.id).unwrap();
                    let fade = openpt_model::Fade { len: range.end - range.start, shape: openpt_model::FadeShape::SCurve, curvature: 0.35 };
                    assert!(fade.len < len);
                    if fade_in {
                        c.fade_in = fade;
                    } else {
                        c.fade_out = fade;
                    }
                    assert_eq!(h.state().engine.session(), &expected);
                    assert_eq!(h.state().engine.undo_history().len(), undo_len + 1);
                    assert!(h.state_mut().engine.undo());
                    assert_eq!(h.state().engine.session(), &before);
                }
            }
        }
    }

    #[test]
    fn existing_fade_handles_preserve_selector_and_other_smart_tool_zones() {
        let mut h = smart_demo();
        let tl = timeline(&h);
        let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 30.0 && xe < tl.max.x - 100.0 && xe - xs > 100.0);
        let c = h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap();
        c.fade_out = openpt_model::Fade { len: c.length / 2, shape: openpt_model::FadeShape::SCurve, curvature: 0.0 };
        h.step();
        let s = h.state().engine.session();
        let rect = Rect::from_min_max(pos2(x_of(s, tl, clip.start), lane.min.y), pos2(x_of(s, tl, clip.end()), lane.max.y));
        let curves = fade_curves(&h, rect);
        let head = *curves[0].0.points.first().unwrap();
        h.hover_at(head + vec2(0.0, 16.0));
        h.step();
        assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Text);
        h.state_mut().engine.execute("edit.tool", &json!({"tool": "selector"})).unwrap();
        h.step();
        h.hover_at(head);
        h.step();
        assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Text);
        start_drag(&mut h, head);
        assert!(matches!(h.state().gesture, Some(Gesture::Select { .. })));
        h.drop_at(head + vec2(20.0, 0.0));
        h.step();
    }

    #[test]
    fn a_fade_drag_handles_its_clip_shrinking_to_one_sample() {
        for fade_in in [true, false] {
            let mut h = smart_demo();
            let tl = timeline(&h);
            let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 20.0 && xe < tl.max.x - 20.0 && xe - xs > 100.0);
            let s = h.state().engine.session();
            let corner = pos2(x_of(s, tl, if fade_in { clip.start } else { clip.end() }) + if fade_in { 6.0 } else { -6.0 }, lane.min.y + 4.0);
            start_drag(&mut h, corner);
            assert!(matches!(h.state().gesture, Some(Gesture::Fade { .. })));
            let c = h.state_mut().engine.session_mut().find_clip_mut(clip.id).unwrap();
            c.length = 1;
            c.clamp_fades();
            let undo_len = h.state().engine.undo_history().len();
            h.drop_at(corner + vec2(40.0, 0.0));
            h.step();
            let c = h.state().engine.session().find_clip(clip.id).unwrap().1;
            assert_eq!(if fade_in { c.fade_in.len } else { c.fade_out.len }, 1);
            assert_eq!(h.state().engine.undo_history().len(), undo_len + 1);
            assert!(h.state().gesture.is_none());
        }
    }

    #[test]
    fn a_fade_drag_cancels_if_its_clip_disappears() {
        let mut h = smart_demo();
        let tl = timeline(&h);
        let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 20.0 && xe - xs > 100.0);
        let corner = pos2(x_of(h.state().engine.session(), tl, clip.start) + 6.0, lane.min.y + 4.0);
        start_drag(&mut h, corner);
        assert!(matches!(h.state().gesture, Some(Gesture::Fade { .. })));
        let (tid, _) = h.state().engine.session().find_clip(clip.id).unwrap();
        h.state_mut().engine.session_mut().track_mut(tid).unwrap().playlist_mut().unwrap().clips.retain(|c| c.id != clip.id);
        let undo_len = h.state().engine.undo_history().len();
        h.hover_at(corner + vec2(40.0, 0.0));
        h.step();
        h.drop_at(corner + vec2(40.0, 0.0));
        h.step();
        assert!(h.state().gesture.is_none());
        assert_eq!(h.state().engine.undo_history().len(), undo_len);
    }

    #[test]
    fn a_fade_drag_survives_its_clip_shrinking_to_nothing() {
        let mut h = smart_demo();
        let tl = timeline(&h);
        let (clip, lane) = clip_on_screen(&h, |xs, xe| xs > tl.min.x + 20.0 && xe - xs > 100.0);
        let corner = pos2(x_of(h.state().engine.session(), tl, clip.start) + 6.0, lane.min.y + 4.0);
        start_drag(&mut h, corner);
        assert!(matches!(h.state().gesture, Some(Gesture::Fade { .. })));
        if let Some(c) = h.state_mut().engine.session_mut().find_clip_mut(clip.id) {
            c.length = 0;
        }
        let undo_len = h.state().engine.undo_history().len();
        h.hover_at(corner + vec2(20.0, 0.0));
        h.step();
        assert!(h.state().gesture.is_none());
        h.drop_at(corner + vec2(20.0, 0.0));
        h.step();
        assert!(h.state().gesture.is_none());
        assert_eq!(h.state().engine.undo_history().len(), undo_len);
    }

    #[test]
    fn a_drag_keeps_going_when_its_row_scrolls_away() {
        let mut h = harness(20);
        let (ids, a) = (row_ids(&h), lane_point(&h, 0));
        start_drag(&mut h, a);
        h.state_mut().edit_layout.scroll_y = 500.0;
        h.step();
        assert!(row(&h, 0).max.y < timeline(&h).min.y, "the first row is still on screen");
        let b = lane_point(&h, 8);
        h.hover_at(b);
        h.drop_at(b);
        h.step();
        assert_eq!(h.state().engine.session().edit.selected_tracks, ids[..=8]);
        assert!(h.state().gesture.is_none(), "the drag outlived the release");
    }

    #[test]
    fn a_gesture_left_over_after_the_release_is_dropped() {
        let mut h = harness(1);
        h.state_mut().gesture = Some(Gesture::Scrub { last: 0 });
        h.step();
        assert!(h.state().gesture.is_none());
    }

    #[test]
    fn a_flick_past_the_last_track_selects_down_to_it() {
        let mut h = harness(4);
        let ids = row_ids(&h);
        let a = lane_point(&h, 1);
        let below = pos2(a.x + 60.0, row(&h, 3).max.y + 100.0);
        start_drag(&mut h, a);
        h.hover_at(below);
        h.drop_at(below);
        h.step();
        assert_eq!(h.state().engine.session().edit.selected_tracks, ids[1..]);
    }

    #[test]
    fn dragging_past_the_bottom_scrolls_and_keeps_selecting() {
        let mut h = harness(20);
        let first = row_ids(&h)[0];
        let a = lane_point(&h, 0);
        let below = pos2(a.x + 60.0, timeline(&h).max.y + 40.0);
        start_drag(&mut h, a);
        h.hover_at(below);
        h.step();
        h.run_steps(60);
        assert!(h.state().edit_layout.scroll_y > 300.0, "scrolled {} px", h.state().edit_layout.scroll_y);
        h.drop_at(below);
        h.step();
        let tl = timeline(&h);
        let last_seen = h.state().edit_layout.rows.iter().filter(|(_, r)| r[1] < tl.max.y).count();
        let sel = &h.state().engine.session().edit.selected_tracks;
        assert_eq!((sel.first(), sel.len()), (Some(&first), last_seen));
    }

    #[test]
    fn dragging_past_the_right_edge_scrolls_the_timeline() {
        let mut h = harness(2);
        let a = lane_point(&h, 0);
        let right = pos2(timeline(&h).max.x + 40.0, a.y);
        let s = h.state().engine.session();
        let (before, pointed) = (s.edit.zoom.scroll, sample_at(s, timeline(&h), right.x));
        start_drag(&mut h, a);
        h.hover_at(right);
        h.step();
        h.run_steps(30);
        h.drop_at(right);
        h.step();
        let s = h.state().engine.session();
        assert!(s.edit.zoom.scroll > before, "the timeline did not scroll");
        assert!(s.edit.selection.end > pointed, "the selection did not follow the scroll");
    }

    #[test]
    fn a_redrawn_frame_counts_once_in_the_frame_time() {
        let mut h = harness(4);
        let mut t = 1.0;
        let mut frame = |h: &mut Harness<SoundApp>| {
            t += 1.0 / 60.0;
            h.input_mut().time = Some(t);
            h.step();
        };
        for _ in 0..120 {
            frame(&mut h);
        }
        let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for k in 0..30 {
            let at = lane_point(&h, k % 4) + vec2(k as f32 * 7.0, 0.0);
            h.hover_at(at);
            frame(&mut h);
            h.event(button(at, true));
            frame(&mut h);
            h.event(button(at, false));
            frame(&mut h);
        }
        let ms = h.state().frame_ms;
        assert!((ms - 1000.0 / 60.0).abs() < 0.5, "{ms} ms/frame");
    }

    #[test]
    fn dragging_a_name_plate_down_drops_it_where_released() {
        let mut h = harness(4);
        h.state_mut().engine.session_mut().edit.selected_tracks.clear();
        let order = |h: &Harness<SoundApp>| -> Vec<TrackId> { h.state().engine.session().tracks.iter().map(|t| t.id).collect() };
        let before = order(&h);
        let grab = row(&h, 0).min + vec2(40.0, 12.0);
        let release = pos2(grab.x, row(&h, 2).min.y);
        drag(&mut h, grab, release);
        let want: Vec<TrackId> = [1, 0, 2, 3].iter().map(|&i| before[i]).collect();
        assert_eq!(order(&h), want);
    }

    #[test]
    fn an_empty_plugin_lane_sits_at_the_current_value_on_its_own_curve() {
        let mut engine = openpt_engine::demo::demo_engine();
        let info = openpt_dsp::plugin_info("eq_7band").unwrap();
        let p = info.params.iter().find(|p| p.taper == openpt_dsp::Taper::Log && p.min > 0.0).unwrap();
        let t = engine.session().track_by_name("Kick").unwrap().id;
        let mut ins = openpt_model::Insert::new("eq_7band");
        let value = p.from_normalized(0.75);
        ins.params.insert(p.id.to_string(), value);
        engine.session_mut().track_mut(t).unwrap().mixer.inserts[0] = Some(ins);
        let track = engine.session().track(t).unwrap();
        let param = AutoParam::Plugin { slot: 0, param: p.id.into() };
        let lane = Rect::from_min_max(pos2(0.0, 0.0), pos2(500.0, 108.0));
        let scale = auto_range(track, &param);
        let y = auto_y(lane, scale, auto_default(track, &param));
        assert!((y - (104.0 - 75.0)).abs() < 0.1, "{y}");
        assert!((p.to_normalized(auto_value(lane, scale, y)) - 0.75).abs() < 1e-3);
        let untouched = AutoParam::Plugin { slot: 0, param: info.params.iter().find(|q| q.id != p.id).unwrap().id.into() };
        let q = info.params.iter().find(|q| q.id != p.id).unwrap();
        assert_eq!(auto_default(track, &untouched), q.default);
    }

    #[test]
    fn a_pencil_click_on_a_plugin_lane_uses_the_plugin_range() {
        let mut engine = openpt_engine::demo::demo_engine();
        engine.execute("track.view", &json!({"track": "Kick", "view": "plugin:a:input_gain"})).unwrap();
        engine.execute("edit.tool", &json!({"tool": "pencil"})).unwrap();
        let mut h = harness_with(engine);
        let s = h.state().engine.session_arc();
        let kick = s.track_by_name("Kick").unwrap();
        let i = h.state().edit_layout.rows.iter().position(|(id, _)| *id == kick.id.0).unwrap();
        let lane = lane_rect(kick, row(&h, i), timeline(&h));
        let at = pos2(lane.min.x + 100.0, lane.max.y - 4.0 - (lane.height() - 8.0) * 0.25);
        click(&mut h, at);
        let s = h.state().engine.session_arc();
        let param = AutoParam::Plugin { slot: 0, param: "input_gain".into() };
        let points = s.track_by_name("Kick").and_then(|t| t.lane(&param)).map(|l| l.points.clone()).unwrap_or_default();
        assert_eq!(points.len(), 1, "status: {}", h.state().ui.status);
        assert!((points[0].value + 12.0).abs() < 0.01, "{}", points[0].value);
    }
}
