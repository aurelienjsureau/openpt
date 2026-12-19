use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use openpt_ui_egui::{Services, SoundApp};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn click(h: &mut Harness<'_, SoundApp>, label: &str) {
    h.get_by_label(label).click();
    for _ in 0..4 {
        h.step();
    }
}

#[test]
fn a_session_is_deleted_from_the_dashboard_only_after_confirming() {
    let root = std::env::temp_dir().join(format!("openpt-dashboard-delete-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("Mix");
    std::fs::create_dir_all(dir.join("Audio Files")).unwrap();
    let file = dir.join("Mix.openpt");
    std::fs::write(&file, "{}").unwrap();

    let sent: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
    let log = Rc::clone(&sent);
    let trash = move |p: &Path| {
        log.borrow_mut().push(p.to_path_buf());
        Ok(())
    };
    let mut app = SoundApp::new(openpt_engine::Engine::default(), None, Services { trash: Some(Box::new(trash)), ..Default::default() });
    app.ui.show_audio_welcome = false;
    app.ui.show_dashboard = true;
    app.ui.dashboard_tab_recent = true;
    app.ui.recent_sessions = vec![file.to_string_lossy().into_owned()];
    let mut h = Harness::builder().with_size(egui::vec2(1600.0, 1000.0)).build_ui_state(
        |ui, app: &mut SoundApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    for _ in 0..4 {
        h.step();
    }
    click(&mut h, "Delete…");
    click(&mut h, "Keep Session");
    assert_eq!(h.state().ui.recent_sessions.len(), 1);
    click(&mut h, "Delete…");
    assert!(sent.borrow().is_empty());
    click(&mut h, "Move to Recycle Bin");
    assert_eq!(*sent.borrow(), [dir]);
    assert!(h.state().ui.recent_sessions.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}
