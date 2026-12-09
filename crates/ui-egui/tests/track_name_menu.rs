use egui::{Event, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use openpt_ui_egui::{MainWindow, Services, SoundApp};

fn right_click(h: &mut Harness<SoundApp>, at: Pos2) {
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(3);
}

#[test]
fn right_click_on_a_track_name_opens_the_track_menu() {
    let mut engine = openpt_engine::Engine::default();
    engine.execute("track.new", &serde_json::json!({"name": "Voice"})).unwrap();
    let app = SoundApp::new(engine, None, Services::default());
    let mut h = Harness::builder().with_size(vec2(1400.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut SoundApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    let row = h.state().edit_layout.rows[0].1;
    right_click(&mut h, pos2(row[0] + 60.0, row[1] + 10.0));
    assert!(h.query_by_label("Make Inactive").is_some(), "the Edit window's name plate");

    h.key_press(egui::Key::Escape);
    h.state_mut().ui.window = MainWindow::Mix;
    h.state_mut().ui.mix_fader_frac = 1.0;
    h.run_steps(4);
    assert!(h.query_by_label("Make Inactive").is_none());
    let strip = h.get_by_label("Record enable · Ctrl-click: Record Safe").rect();
    right_click(&mut h, pos2(strip.center().x, 900.0 - 17.0));
    assert!(h.query_by_label("Make Inactive").is_some(), "the Mix strip's name plate");
}

#[test]
fn an_inactive_track_offers_make_active() {
    let mut engine = openpt_engine::Engine::default();
    engine.execute("track.new", &serde_json::json!({"name": "Voice"})).unwrap();
    let id = engine.session().tracks[0].id.0;
    engine.execute("track.make_inactive", &serde_json::json!({"tracks": [id]})).unwrap();
    let app = SoundApp::new(engine, None, Services::default());
    let mut h = Harness::builder().with_size(vec2(1400.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut SoundApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    let row = h.state().edit_layout.rows[0].1;
    right_click(&mut h, pos2(row[0] + 60.0, row[1] + 10.0));
    assert!(h.query_by_label("Make Inactive").is_none());
    h.get_by_label("Make Active").click();
    h.run_steps(3);
    assert!(!h.state().engine.session().tracks[0].inactive, "the track is active again");
}
