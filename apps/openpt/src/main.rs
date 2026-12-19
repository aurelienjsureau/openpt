#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod config;
mod control_server;
#[cfg(any(target_os = "windows", test))]
mod graphics;
mod logging;
#[cfg(target_os = "macos")]
mod native_menu;

use openpt_engine::Engine;
use openpt_ui_egui::{Services, SoundApp, UiState, dialogs};
use std::sync::Arc;

struct App(SoundApp, Option<&'static logging::AppLogger>, #[cfg(target_os = "macos")] Option<native_menu::NativeMenu>);

fn set_title(ctx: &egui::Context, title: String) {
    let id = egui::Id::new("window_title");
    if ctx.data(|d| d.get_temp::<String>(id)).as_deref() != Some(title.as_str()) {
        ctx.data_mut(|d| d.insert_temp(id, title.clone()));
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
}

fn note_frame_time(ms: f32) {
    use std::cell::Cell;
    use std::time::Instant;
    std::thread_local! {
        static SLOW: Cell<(Option<Instant>, u32, f32)> = const { Cell::new((None, 0, 0.0)) };
    }
    if ms < 50.0 {
        return;
    }
    let (last, n, worst) = SLOW.get();
    let (n, worst) = (n + 1, worst.max(ms));
    if last.is_none_or(|t| t.elapsed().as_secs() >= 2) {
        log::warn!("slow frames: {n} of 50 ms or more, worst {worst:.0} ms");
        SLOW.set((Some(Instant::now()), 0, 0.0));
    } else {
        SLOW.set((last, n, worst));
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(cpu) = frame.info().cpu_usage {
            self.0.cpu_ms = self.0.cpu_ms * 0.9 + cpu * 1000.0 * 0.1;
            note_frame_time(cpu * 1000.0);
        }
        if let Some(logger) = self.1 {
            logger.report_audio_thread();
        }
        #[cfg(target_os = "macos")]
        if let Some(menu) = &mut self.2 {
            menu.process(&mut self.0);
        }
        self.0.guarded(|app| app.logic(ctx));
        #[cfg(target_os = "macos")]
        if let Some(menu) = &mut self.2 {
            menu.sync(&self.0);
        }
        let dropped: Vec<String> =
            self.0.take_dropped_files(ctx).iter().map(|f| f.path().to_string_lossy().into_owned()).filter(|s| !s.is_empty()).collect();
        open_paths(&mut self.0, &dropped);
        if self.0.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if ctx.input(|i| i.viewport().close_requested()) && dialogs::ask_to_save(&mut self.0, "app.quit", &serde_json::json!({})) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        #[cfg(not(target_arch = "wasm32"))]
        openpt_vst3_host::hold_editors(self.0.needs_front());
        openpt_ui_egui::fit_window_to_screen(ctx);
        openpt_ui_egui::maximize_at_launch(ctx);
        let (inner, maximized) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().maximized.unwrap_or(false)));
        self.0.ui.window_maximized = maximized;
        if let Some(r) = inner.filter(|_| !maximized) {
            self.0.ui.window_size = (r.size() * ctx.zoom_factor()).round().into();
        }
        self.0.ui.ui_scale = self.0.extra.ui_scale;
        if self.0.take_recent_changed() {
            save_prefs(&self.0.ui);
        }
        let title = if self.0.native_menu_bar {
            format!(
                "{}{} — OpenPT — {}",
                self.0.engine.session().name,
                if self.0.engine.is_dirty() { " *" } else { "" },
                if self.0.ui.window == openpt_ui_egui::MainWindow::Edit { "Edit" } else { "Mix" }
            )
        } else {
            format!("{} — OpenPT", self.0.engine.session().name)
        };
        set_title(ctx, title);
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.0.raw_input_hook(raw);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.guarded(|app| app.ui(ui));
    }
    fn on_exit(&mut self) {
        self.0.close_autosave();
        save_prefs(&self.0.ui);
        if let Some(logger) = self.1 {
            logger.report_audio_thread();
        }
        self.0.recorder = None;
        self.0.player = None;
        openpt_playback::devices::release_asio();
        #[cfg(not(target_arch = "wasm32"))]
        if openpt_vst3_host::contain::any() {
            openpt_vst3_host::contain::end_process();
        }
        openpt_engine::shutdown_plugin_hosts();
    }
}

fn open_paths(app: &mut SoundApp, paths: &[String]) {
    let mut audio = Vec::new();
    for p in paths {
        let lower = p.to_ascii_lowercase();
        let r = if lower.ends_with(".openpt") || lower.ends_with(".ptx") || lower.ends_with(".ptxt") {
            dialogs::run_or_ask(app, "session.open", serde_json::json!({"path": p}))
        } else if lower.ends_with(".mid") || lower.ends_with(".midi") || lower.ends_with(".smf") {
            app.run("file.import_midi", serde_json::json!({"path": p}))
        } else {
            audio.push(p.clone());
            continue;
        };
        if let Err(e) = r {
            log::warn!("{p}: {e}");
        }
    }
    let at = app.engine.session().edit.selection.start;
    openpt_ui_egui::import_jobs::start(app, audio, at);
}

fn config_dir() -> Option<std::path::PathBuf> {
    config::config_dir()
}

fn prefs_path() -> Option<std::path::PathBuf> {
    config_dir().map(|b| b.join("ui.json"))
}

fn prefs_enabled() -> bool {
    std::env::var_os("OPENPT_NO_PREFS").is_none()
}

fn load_prefs() -> Option<UiState> {
    if !prefs_enabled() {
        return None;
    }
    let path = prefs_path()?;
    match config::load_ui(&path) {
        Ok(state) => state,
        Err(error) => {
            log::warn!("{error}");
            None
        }
    }
}

fn save_prefs(ui: &UiState) {
    if !prefs_enabled() {
        return;
    }
    if let Some(path) = prefs_path()
        && let Err(error) = config::save_ui(&path, ui)
    {
        log::warn!("{error}");
    }
}

const AUDIO_FILES: &[&str] =
    &["wav", "wave", "bwf", "aif", "aiff", "aifc", "flac", "mp3", "ogg", "oga", "m4a", "m4b", "aac", "mp4", "caf", "mkv", "webm"];

fn services() -> Services {
    Services {
        pick_open: Some(Box::new(|purpose: &str, _exts: &[&str]| {
            let d = rfd::FileDialog::new();
            let d = match purpose {
                "session.open" | "file.import_session_data" => d
                    .add_filter("Sessions (OpenPT, Pro Tools)", &["openpt", "ptx", "ptxt"])
                    .add_filter("OpenPT Session", &["openpt"])
                    .add_filter("Pro Tools Session", &["ptx", "ptxt"]),
                "file.import_midi" => d.add_filter("MIDI", &["mid", "midi", "smf"]),
                "renderer.hrtf" => d.add_filter("SOFA HRTF", &["sofa"]),
                _ => d.add_filter("Audio", AUDIO_FILES),
            };
            d.pick_file().map(|p| p.to_string_lossy().into_owned())
        })),
        pick_audio: Some(Box::new(|| {
            let files = rfd::FileDialog::new().add_filter("Audio", AUDIO_FILES).pick_files().unwrap_or_default();
            files.into_iter().map(|p| p.to_string_lossy().into_owned()).collect()
        })),
        pick_save: Some(Box::new(|purpose: &str, default: &str| {
            let path = std::path::Path::new(default);
            let mut d = match purpose {
                "file.bounce_mix" => rfd::FileDialog::new().add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3"]),
                _ => rfd::FileDialog::new().add_filter("OpenPT Session", &["openpt"]),
            };
            if let Some(dir) = path.parent().filter(|dir| dir.is_dir()) {
                d = d.set_directory(dir);
            }
            if let Some(n) = path.file_name().and_then(|n| n.to_str()) {
                d = d.set_file_name(n);
            }
            d.save_file().map(|p| p.to_string_lossy().into_owned())
        })),
        trash: Some(Box::new(|p: &std::path::Path| trash::delete(p).map_err(|e| e.to_string()))),
        pick_folder: Some(Box::new(|start: &str| {
            rfd::FileDialog::new().set_directory(start).pick_folder().map(|p| p.to_string_lossy().into_owned())
        })),
    }
}

fn app_icon() -> Option<egui::IconData> {
    #[cfg(target_os = "macos")]
    let png: &[u8] = include_bytes!("../../../assets/app-icon/openpt-macos-512.png");
    #[cfg(not(target_os = "macos"))]
    let png: &[u8] = include_bytes!("../../../assets/app-icon/hicolor/256x256/apps/fr.bourrinaudio.openpt.png");
    eframe::icon_data::from_png_bytes(png).map_err(|e| log::warn!("app icon: {e}")).ok()
}

#[cfg(not(target_arch = "wasm32"))]
const VST3_SCAN_ARG: &str = "--vst3-scan-child";

#[cfg(not(target_arch = "wasm32"))]
fn register_vst3_scanner() {
    let Ok(exe) = std::env::current_exe() else { return };
    let jobs = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    openpt_vst3_host::set_scanner(openpt_vst3_host::Scanner {
        command: exe,
        args: vec![VST3_SCAN_ARG.to_string()],
        cache: config_dir().filter(|_| prefs_enabled()).map(|d| d.join("vst3-scan.tsv")),
        timeout: std::time::Duration::from_secs(60),
        jobs,
    });
}

fn main() -> eframe::Result {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut a = std::env::args().skip(1);
        if a.next().as_deref() == Some(VST3_SCAN_ARG) {
            let code = a.next().map_or(2, |p| openpt_vst3_host::scan_child(std::path::Path::new(&p)));
            std::process::exit(code);
        }
        openpt_vst3_host::disable_ime();
        openpt_playback::set_wait_pump(openpt_vst3_host::pump_plugin_messages);
        openpt_ui_egui::winkeys::install();
        register_vst3_scanner();
    }
    let logger = logging::install();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let failed = openpt_vst3_host::boost_process();
        if !failed.is_empty() {
            log::warn!("scheduling: could not set {}", failed.join(", "));
        }
        if std::env::var_os("OPENPT_NO_AUDIO_CACHE").is_none() {
            openpt_engine::audio_cache::set_dir(openpt_engine::audio_cache::default_dir());
        }
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("OpenPT {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let demo = args.iter().any(|a| a == "--demo" || a == "--sample");
    let no_audio = args.iter().any(|a| a == "--no-audio");
    let control_port: Option<u16> = args
        .iter()
        .position(|a| a == "--control")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
        .or_else(|| std::env::var("OPENPT_CONTROL_PORT").ok().and_then(|p| p.parse().ok()));
    let files: Vec<String> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| !(a.starts_with("--") || (i > &0 && args.get(i - 1).is_some_and(|p| p == "--control"))))
        .map(|(_, a)| a.clone())
        .collect();
    log::info!("OpenPT {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    if let Some(logger) = logger {
        match config_dir() {
            _ if !prefs_enabled() => logger.no_file(),
            Some(dir) => match logger.attach_dir(&dir.join(logging::LOG_DIR)) {
                Ok(path) => log::info!("log file {}", path.display()),
                Err(e) => log::warn!("no log file: {e}"),
            },
            None => {
                logger.no_file();
                log::warn!("no log file: no settings directory (profile override is empty or platform configuration is unavailable)");
            }
        }
    }

    let first_run = prefs_enabled() && prefs_path().is_some_and(|p| !p.exists());
    let prefs = load_prefs().unwrap_or_default();
    #[cfg(not(target_arch = "wasm32"))]
    {
        openpt_vst3_host::set_search_dirs(prefs.vst3_folders.iter().map(std::path::PathBuf::from).collect());
        openpt_vst3_host::scan_in_background();
        openpt_vst3_host::presets::index_in_background();
        if !prefs.hrtf_sofa.is_empty()
            && let Err(e) = openpt_mix::hrtf::load_sofa(std::path::Path::new(&prefs.hrtf_sofa))
        {
            log::warn!("headphone profile {}: {e}", prefs.hrtf_sofa);
        }
    }
    let engine = if demo { openpt_engine::demo::demo_engine() } else { Engine::default() };
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenPT")
            .with_inner_size(sane_window_size(prefs.window_size))
            .with_min_inner_size([960.0, 600.0])
            .with_drag_and_drop(true)
            .with_app_id("fr.bourrinaudio.openpt"),
        ..Default::default()
    };
    if let Some(icon) = app_icon() {
        options.viewport = options.viewport.with_icon(icon);
    }
    options.wgpu_options.surface = eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY;
    #[cfg(target_os = "windows")]
    graphics::configure(&mut options, eframe::wgpu::Backends::from_env(), eframe::wgpu::Dx12Compiler::from_env());
    openpt_ui_egui::i18n::follow_system_language();
    let result = eframe::run_native(
        "OpenPT",
        options,
        Box::new(move |cc| {
            if let Some(rs) = &cc.wgpu_render_state {
                let i = rs.adapter.get_info();
                log::info!("graphics adapter: {} ({:?}, {:?}, driver {} {})", i.name, i.device_type, i.backend, i.driver, i.driver_info);
                if i.device_type == eframe::wgpu::DeviceType::Cpu {
                    log::warn!("graphics adapter is a software renderer: drawing runs on the CPU and will be slow (update the graphics driver)");
                }
            }
            let player =
                if no_audio { None } else { Some(openpt_playback::Player::with_config_queued(Arc::new(engine.session().clone()), &prefs.audio)) };
            let mut app = SoundApp::new(engine, player, services());
            app.autosave_dir = prefs_path().and_then(|p| p.parent().map(|d| d.join("Autosave")));
            app.leftovers = app.autosave_dir.as_deref().map(openpt_engine::autosave::leftovers).unwrap_or_default();
            app.preset_dir = prefs_path().and_then(|p| p.parent().map(|d| d.join("Presets")));
            app.extra.ui_scale = prefs.ui_scale;
            app.ui = prefs;
            if let Some(port) = control_port {
                let rx = control_server::start(port, cc.egui_ctx.clone());
                app = app.with_control(rx);
            }
            open_paths(&mut app, &files);
            app.ui.show_dashboard = files.is_empty() && !demo && app.ui.dashboard_at_startup;
            app.ui.show_audio_welcome = first_run && !no_audio;
            #[cfg(target_os = "macos")]
            let menu = match native_menu::NativeMenu::new(&app, &cc.egui_ctx) {
                Ok(m) => {
                    app.native_menu_bar = true;
                    Some(m)
                }
                Err(e) => {
                    log::warn!("system menu bar unavailable, using the in-window menu bar: {e}");
                    None
                }
            };
            Ok(Box::new(App(
                app,
                logger,
                #[cfg(target_os = "macos")]
                menu,
            )))
        }),
    );
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Err(e) = &result {
            log::error!("{e}");
        }
        log::info!("exit");
        openpt_vst3_host::exit_skipping_unload(if result.is_ok() { 0 } else { 1 })
    }
    #[cfg(target_arch = "wasm32")]
    result
}

fn sane_window_size([w, h]: [f32; 2]) -> [f32; 2] {
    if w.is_finite() && h.is_finite() && w >= 960.0 && h >= 600.0 { [w.min(16_384.0), h.min(16_384.0)] } else { [1600.0, 1000.0] }
}

#[cfg(test)]
mod tests {
    use super::set_title;

    #[test]
    fn the_title_is_sent_only_when_it_changes() {
        let ctx = egui::Context::default();
        let titles = |title: &str| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| set_title(ui.ctx(), title.to_string()));
            out.textures_delta.clear();
            out.viewport_output.values().flat_map(|v| &v.commands).filter(|c| matches!(c, egui::ViewportCommand::Title(_))).count()
        };
        assert_eq!(titles("Song — OpenPT"), 1);
        assert_eq!(titles("Song — OpenPT"), 0);
        assert_eq!(titles("Song * — OpenPT"), 1);
    }
}
