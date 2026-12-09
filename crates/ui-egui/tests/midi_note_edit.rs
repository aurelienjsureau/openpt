use egui::{Event, Id, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use openpt_model::ClipContent;
use openpt_ui_egui::{Services, SoundApp, midi_editor};
use serde_json::json;

fn frame(ctx: &egui::Context, app: &mut SoundApp, events: Vec<Event>) {
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0))), events, ..Default::default() };
    ctx.run_ui(raw, |ui| {
        app.logic(ui.ctx());
        app.ui(ui);
    })
    .textures_delta
    .clear();
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
}

fn first_note(app: &SoundApp) -> (i64, u8) {
    let cid = midi_editor::target_clip(app).unwrap();
    let s = app.engine.session();
    let (_, c) = s.find_clip(cid).unwrap();
    let ClipContent::Midi { sequence } = &c.content else { panic!() };
    let n = sequence.notes.iter().min_by_key(|n| (n.start, n.pitch)).unwrap();
    (n.start, n.pitch)
}

#[test]
fn a_note_can_be_dragged_in_the_midi_editor() {
    let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
    app.ui.show_midi_editor = true;
    app.run("edit.select", json!({"tracks": ["Keys"]})).unwrap();
    let ctx = egui::Context::default();
    for _ in 0..6 {
        frame(&ctx, &mut app, vec![]);
    }
    let (start, pitch) = first_note(&app);
    let (roll, hstart, ppt, scroll, rh): (Rect, f32, f32, f32, f32) = ctx.data(|d| d.get_temp(Id::new("openpt-midi-roll"))).unwrap();
    let x = roll.min.x + (start as f32 - hstart) * ppt + 2.0;
    let y = roll.min.y + (127.0 - f32::from(pitch)) * rh - scroll + rh * 0.5;
    let from = pos2(x, y);
    assert!(roll.contains(from), "note off screen: {from:?} in {roll:?}");
    let to = from + vec2(0.0, -3.0 * rh);
    frame(&ctx, &mut app, vec![Event::PointerMoved(from)]);
    frame(&ctx, &mut app, vec![button(from, true)]);
    for k in 1..=6 {
        frame(&ctx, &mut app, vec![Event::PointerMoved(from.lerp(to, k as f32 / 6.0))]);
    }
    frame(&ctx, &mut app, vec![button(to, false)]);
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    let cid = midi_editor::target_clip(&app).unwrap();
    let s = app.engine.session();
    let (_, c) = s.find_clip(cid).unwrap();
    let ClipContent::Midi { sequence } = &c.content else { panic!() };
    assert!(sequence.notes.iter().any(|n| n.start == start && n.pitch == pitch + 3), "note was not moved up 3 semitones");
}

fn note_count(app: &SoundApp) -> usize {
    let cid = midi_editor::target_clip(app).unwrap();
    let s = app.engine.session();
    let (_, c) = s.find_clip(cid).unwrap();
    let ClipContent::Midi { sequence } = &c.content else { panic!() };
    sequence.notes.len()
}

#[test]
fn delete_removes_only_the_selected_note() {
    let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
    app.ui.show_midi_editor = true;
    app.run("edit.select", json!({"tracks": ["Keys"]})).unwrap();
    let ctx = egui::Context::default();
    for _ in 0..6 {
        frame(&ctx, &mut app, vec![]);
    }
    let before = note_count(&app);
    assert!(before > 2);
    let (start, pitch) = first_note(&app);
    let (roll, hstart, ppt, scroll, rh): (Rect, f32, f32, f32, f32) = ctx.data(|d| d.get_temp(Id::new("openpt-midi-roll"))).unwrap();
    let at = pos2(roll.min.x + (start as f32 - hstart) * ppt + 2.0, roll.min.y + (127.0 - f32::from(pitch)) * rh - scroll + rh * 0.5);
    frame(&ctx, &mut app, vec![Event::PointerMoved(at)]);
    frame(&ctx, &mut app, vec![button(at, true)]);
    frame(&ctx, &mut app, vec![button(at, false)]);
    frame(&ctx, &mut app, vec![]);
    let key = |pressed| Event::Key { key: egui::Key::Delete, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
    frame(&ctx, &mut app, vec![key(true)]);
    frame(&ctx, &mut app, vec![key(false)]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(note_count(&app), before - 1);
}
