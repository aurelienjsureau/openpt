use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use openpt_ui_egui::{Services, SoundApp};

fn harness(welcome: bool) -> Harness<'static, SoundApp> {
    let mut app = SoundApp::new(openpt_engine::Engine::default(), None, Services::default());
    app.ui.show_dashboard = true;
    app.ui.show_audio_welcome = welcome;
    let mut h = Harness::builder().with_size(vec2(1400.0, 1000.0)).build_ui_state(
        |ui, app: &mut SoundApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

#[test]
fn the_first_launch_asks_for_the_audio_interface_before_the_dashboard() {
    let mut h = harness(true);
    assert!(h.query_by_label("Choose your audio interface").is_some());
    assert!(h.query_by_label("Dashboard").is_none(), "the dashboard waits for the audio choice");
    let before = h.state().ui.audio.clone();

    h.get_by_label("Later").click();
    h.run_steps(4);
    assert!(!h.state().ui.show_audio_welcome);
    assert_eq!(h.state().ui.audio, before, "Later keeps the device as it was");
    assert!(h.query_by_label("Choose your audio interface").is_none());
    assert!(h.query_by_label("Dashboard").is_some(), "the dashboard follows");
}

#[test]
fn later_launches_go_straight_to_the_dashboard() {
    let h = harness(false);
    assert!(h.query_by_label("Choose your audio interface").is_none());
    assert!(h.query_by_label("Dashboard").is_some());
}
