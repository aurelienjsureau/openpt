use crate::SoundApp;
use crate::theme::{Tokens, bold};
use crate::widgets::FitScreen;
use egui::{Align2, vec2};

fn show_history(app: &mut SoundApp, ctx: &egui::Context) {
    let Some(list) = app.autosave_history.clone() else { return };
    let mut open = true;
    let mut chosen = None;
    egui::Window::new(egui::RichText::new(t!("Recover Autosave")).font(bold(13.0)))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -80.0))
        .fit_screen(ctx)
        .show(ctx, |ui| {
            if list.is_empty() {
                ui.label(t!("No autosave has been kept yet."));
                return;
            }
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                egui::Grid::new("autosave_history").num_columns(3).spacing(vec2(16.0, 6.0)).show(ui, |ui| {
                    for left in &list {
                        ui.label(&left.name).on_hover_text(left.origin.as_deref().unwrap_or_default());
                        ui.label(left.saved.elapsed().map_or_else(|_| "recently".into(), |d| ago(d.as_secs())));
                        let button = egui::Button::new(t!("Recover"));
                        if ui.add_enabled(!app.engine.transport.recording, button).on_disabled_hover_text(t!("Stop recording first")).clicked() {
                            chosen = Some(left.clone());
                        }
                        ui.end_row();
                    }
                });
            });
        });
    if !open || chosen.is_some() {
        app.autosave_history = None;
    }
    if let Some(left) = chosen
        && !crate::bounce::refuses_session_switch(app)
    {
        app.recover(&left);
    }
}

fn show_crash(app: &mut SoundApp, ctx: &egui::Context) {
    let Some(text) = app.plugin_crash.clone() else { return };
    let mut open = true;
    let mut close = false;
    egui::Window::new(egui::RichText::new(t!("Plug-in crashed")).font(bold(13.0)))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -80.0))
        .fit_screen(ctx)
        .show(ctx, |ui| {
            ui.label(text);
            ui.separator();
            close = ui.button(t!("OK")).clicked();
        });
    if close || !open {
        app.plugin_crash = None;
    }
}

pub fn show(app: &mut SoundApp, ctx: &egui::Context) {
    show_history(app, ctx);
    show_crash(app, ctx);
    let Some(left) = app.leftovers.first().cloned() else { return };
    let mut open = true;
    let mut recover = None;
    egui::Window::new(egui::RichText::new(t!("Recover Unsaved Work")).font(bold(13.0)))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -80.0))
        .fit_screen(ctx)
        .show(ctx, |ui| {
            let age = left.saved.elapsed().map_or_else(|_| "recently".into(), |d| ago(d.as_secs()));
            let what = if left.recording { "unsaved changes and an unfinished recording" } else { "unsaved changes" };
            ui.label(format!("“{}” has {what} from an earlier run, autosaved {age}.", left.name));
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(t!("Discard")).clicked() {
                    recover = Some(false);
                }
                let recover_button = egui::Button::new(egui::RichText::new(t!("Recover")).strong()).fill(Tokens::current().accent);
                if ui.add_enabled(!app.engine.transport.recording, recover_button).on_disabled_hover_text(t!("Stop recording first")).clicked() {
                    recover = Some(true);
                }
            });
        });
    if !open || recover.is_some() {
        app.leftovers.retain(|l| *l != left);
    }
    match recover {
        Some(true) => app.recover(&left),
        Some(false) => openpt_engine::autosave::set_aside(&left.dir),
        None => {}
    }
}

fn ago(secs: u64) -> String {
    let (n, unit) = match secs {
        0..60 => return "less than a minute ago".into(),
        60..3_600 => (secs / 60, "minute"),
        3_600..86_400 => (secs / 3_600, "hour"),
        _ => (secs / 86_400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod autosave_tests {
    use crate::{Services, SoundApp};
    use std::time::{Duration, Instant};

    #[test]
    fn the_timed_autosave_keeps_a_copy_without_waiting_for_the_disk() {
        let root = std::env::temp_dir().join(format!("openpt-timed-autosave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        app.autosave_dir = Some(root.clone());
        app.run("mix.mute", serde_json::json!({"track": "Kick"})).unwrap();
        let Some(past) = Instant::now().checked_sub(Duration::from_secs(600)) else { return };
        app.last_autosave = Some(past);
        let ctx = egui::Context::default();
        app.autosave(&ctx);
        assert!(app.state_sweep.is_none());
        let end = Instant::now() + Duration::from_secs(10);
        while openpt_engine::autosave::history(&root).is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(openpt_engine::autosave::history(&root).len(), 1);
        app.release_autosave(false);
        drop(app);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(root.with_file_name(format!("{} History", root.file_name().unwrap().to_string_lossy())));
    }
}
