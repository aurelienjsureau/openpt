use crate::SoundApp;
use crate::theme::{Tokens, bold};

pub(crate) fn plugin_name(id: &str) -> String {
    let bare = id.strip_prefix(openpt_model::MULTI_OUT_PREFIX).unwrap_or(id);
    let bare = bare.strip_prefix(openpt_model::MULTI_MONO_PREFIX).unwrap_or(bare);
    crate::mix_window::plugin_info(bare).map_or_else(|| bare.to_string(), |p| p.name.to_string())
}

pub fn plugin_load(app: &SoundApp, ctx: &egui::Context) {
    let Some(load) = &app.plugin_load else { return };
    let (done, total) = (load.done, load.total.max(1));
    let next = load.next.as_deref().map(plugin_name).unwrap_or_default();
    let session = app.engine.session().name.clone();
    egui::Modal::new(egui::Id::new("plugin_load_progress")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.label(egui::RichText::new(format!("Opening {session}")).font(bold(13.0)));
        ui.label(format!("Loading plug-ins: {done} of {total}"));
        ui.add(egui::ProgressBar::new(done as f32 / total as f32).show_percentage());
        ui.label(egui::RichText::new(next).small().color(Tokens::current().text_dim));
    });
    ctx.request_repaint();
}

pub fn plugin_scan(ctx: &egui::Context) {
    let (done, total) = openpt_vst3_host::scan_progress();
    if total == 0 || done >= total {
        return;
    }
    let t = Tokens::current();
    let current = openpt_vst3_host::scan_current().unwrap_or_default();
    egui::Area::new(egui::Id::new("plugin_scan_progress"))
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -40.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(320.0);
                ui.label(egui::RichText::new(t!("Scanning plug-ins")).font(bold(12.5)));
                ui.add(egui::ProgressBar::new(done as f32 / total as f32).text(format!("{done} / {total}")));
                ui.label(egui::RichText::new(current).small().color(t.text_dim));
            });
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}
