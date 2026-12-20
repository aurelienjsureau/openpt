#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

macro_rules! t {
    ($s:expr) => {
        $crate::i18n::tr($s)
    };
}

#[cfg(not(target_arch = "wasm32"))]
pub mod audio_to_midi;
pub mod bounce;
pub mod control;
pub mod dashboard;
pub mod dialogs;
pub mod docking;
pub mod edit_window;
pub mod extra_windows;
pub mod fonts;
pub mod i18n;
pub mod icons;
pub mod import_jobs;
pub mod menus;
pub mod midi_editor;
pub mod midi_learn;
pub mod mix_window;
pub mod open_ui;
pub mod ops_windows;
pub mod palette;
pub mod panels;
pub mod peripherals;
pub mod plugin_ui;
pub mod preferences;
pub mod prof;
pub mod progress;
mod recent;
pub mod recovery;
pub mod sampler_window;
pub mod score_editor;
pub mod shortcuts;
pub mod spot;
pub mod sync;
pub mod theme;
pub mod toolbar;
pub mod track_presets;
pub mod video_track;
pub mod video_window;
pub mod warp_view;
pub mod waveform;
pub mod widgets;
pub mod windows;
pub mod winkeys;

use openpt_engine::{Engine, TransportRequest};
use openpt_model::TrackId;
use openpt_playback::record::Trouble;
use openpt_playback::{OutputTrouble, Player};
use openpt_time::{Range, Samples};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::mpsc::Receiver;

pub use control::ControlRequest;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MainWindow {
    Edit,
    Mix,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct UiState {
    pub recent_sessions: Vec<String>,
    pub docking: docking::Workspace,
    #[serde(default = "docking::mix_default")]
    pub mix_docking: docking::Workspace,
    pub window: MainWindow,
    pub show_tracks_list: bool,
    pub show_clip_list: bool,
    pub show_transport: bool,
    pub show_memory_locations: bool,
    pub show_big_counter: bool,
    pub show_undo_history: bool,
    pub show_session_info: bool,
    pub show_audio_health: bool,
    pub show_about: bool,
    pub show_midi_editor: bool,
    pub show_universe: bool,
    pub narrow_mix: bool,
    pub mix_fader_frac: f32,
    pub mix_views: Vec<String>,
    pub edit_views: Vec<String>,
    pub track_tint: f32,
    pub plugin_windows: Vec<(TrackId, usize)>,
    #[serde(skip)]
    pub send_window: Option<(TrackId, usize)>,
    pub audiosuite: Option<String>,
    pub status: String,
    pub show_automation: bool,
    pub show_color_palette: bool,
    pub show_disk_usage: bool,
    pub show_system_usage: bool,
    pub show_task_manager: bool,
    pub show_metadata: bool,
    pub show_event_list: bool,
    pub show_midi_keyboard: bool,
    pub show_workspace: bool,
    pub show_configurations: bool,
    pub show_playback_engine: bool,
    pub audio: openpt_playback::AudioConfig,
    pub mix_separate: bool,
    pub show_io_setup: bool,
    pub show_shortcuts: bool,
    pub show_clip_effects: bool,
    pub show_beat_detective: bool,
    pub show_tempo_ops: bool,
    pub show_time_ops: bool,
    pub show_midi_ops: bool,
    pub show_rtp: bool,
    pub show_score: bool,
    pub show_search: bool,
    pub show_video: bool,
    pub show_video_universe: bool,
    pub video_burn_in: bool,
    pub workspace_dir: String,
    pub configurations: Vec<(String, Value)>,
    pub theme: theme::ThemeMode,
    pub window_size: [f32; 2],
    pub window_maximized: bool,
    pub ui_scale: f32,
    #[serde(skip)]
    pub show_dashboard: bool,
    #[serde(skip)]
    pub show_audio_welcome: bool,
    pub dashboard_at_startup: bool,
    pub dashboard_tab_recent: bool,
    pub session_dir: String,
    pub show_preferences: bool,
    pub show_peripherals: bool,
    pub peripherals: Vec<peripherals::Controller>,
    pub record_offset: i32,
    pub sync: sync::SyncPrefs,
    pub language: String,
    pub plugin_native_editor: bool,
    pub vst3_folders: Vec<String>,
    pub hrtf_sofa: String,
    pub plugin_menu_org: String,
    pub plugin_favorites: Vec<String>,
    pub dashboard_after_close: bool,
    pub autosave_enabled: bool,
    pub autosave_minutes: u32,
    pub undo_levels: usize,
    pub meter_peak_hold: String,
    pub meter_clip_hold: String,
    pub meter_decay_db_s: f32,
    pub note_names: String,
    pub numeric_keypad: String,
    pub meter_type: String,
    pub fade_presets: [Option<dialogs::BatchFades>; 5],
    pub clip_list_show: [bool; 4],
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            recent_sessions: Vec::new(),
            docking: docking::Workspace::default(),
            mix_docking: docking::mix_default(),
            window: MainWindow::Edit,
            show_tracks_list: true,
            show_clip_list: true,
            show_transport: false,
            show_memory_locations: false,
            show_big_counter: false,
            show_undo_history: false,
            show_session_info: false,
            show_audio_health: false,
            show_about: false,
            show_midi_editor: false,
            show_universe: false,
            narrow_mix: false,
            mix_fader_frac: crate::mix_window::DEFAULT_FADER_FRAC,
            mix_views: vec!["inserts_ae".into(), "sends_ae".into(), "io".into(), "color".into()],
            edit_views: vec!["inserts_ae".into(), "sends_ae".into(), "io".into(), "color".into()],
            track_tint: 0.0,
            plugin_windows: Vec::new(),
            send_window: None,
            audiosuite: None,
            status: String::new(),
            show_automation: false,
            show_color_palette: false,
            show_disk_usage: false,
            show_system_usage: false,
            show_task_manager: false,
            show_metadata: false,
            show_event_list: false,
            show_midi_keyboard: false,
            show_workspace: false,
            show_configurations: false,
            show_playback_engine: false,
            audio: openpt_playback::AudioConfig::default(),
            mix_separate: false,
            show_io_setup: false,
            show_shortcuts: false,
            show_clip_effects: false,
            show_beat_detective: false,
            show_tempo_ops: false,
            show_time_ops: false,
            show_midi_ops: false,
            show_rtp: false,
            show_score: false,
            show_search: false,
            show_video: false,
            show_video_universe: false,
            video_burn_in: false,
            workspace_dir: String::new(),
            configurations: Vec::new(),
            theme: theme::ThemeMode::Dark,
            window_size: [1600.0, 1000.0],
            window_maximized: true,
            ui_scale: 1.0,
            show_dashboard: false,
            show_audio_welcome: false,
            dashboard_at_startup: true,
            dashboard_tab_recent: false,
            session_dir: String::new(),
            show_preferences: false,
            show_peripherals: false,
            peripherals: Vec::new(),
            record_offset: 0,
            sync: sync::SyncPrefs::default(),
            language: String::new(),
            plugin_native_editor: true,
            vst3_folders: Vec::new(),
            hrtf_sofa: String::new(),
            plugin_menu_org: "manufacturer".into(),
            plugin_favorites: Vec::new(),
            dashboard_after_close: false,
            autosave_enabled: true,
            autosave_minutes: 2,
            undo_levels: 200,
            meter_peak_hold: "3s".into(),
            meter_clip_hold: "infinite".into(),
            meter_decay_db_s: 26.0,
            note_names: "c3".into(),
            numeric_keypad: "transport".into(),
            meter_type: "peak".into(),
            fade_presets: Default::default(),
            clip_list_show: [true; 4],
        }
    }
}

#[derive(Default)]
pub struct Services {
    pub pick_open: Option<Box<dyn Fn(&str, &[&str]) -> Option<String>>>,
    pub pick_audio: Option<Box<dyn Fn() -> Vec<String>>>,
    pub pick_save: Option<Box<dyn Fn(&str, &str) -> Option<String>>>,
    pub pick_folder: Option<Box<dyn Fn(&str) -> Option<String>>>,
    pub trash: Option<Box<dyn Fn(&std::path::Path) -> Result<(), String>>>,
}

pub fn preset_folder_name(plugin: &str) -> String {
    plugin.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect()
}

pub fn fit_window_to_screen(ctx: &egui::Context) {
    let (inner, monitor) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().monitor_size));
    if ctx.cumulative_pass_nr() == 0 && inner.zip(monitor).is_some_and(|(r, m)| (r.size() - m).max_elem() > 0.0) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }
}

pub fn maximize_at_launch(ctx: &egui::Context) {
    if (1..=3).contains(&ctx.cumulative_pass_nr()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }
}

#[derive(Debug, Clone)]
pub struct DragSource(pub Vec<u64>);

impl MeterDisplay {
    pub fn shown(&self, c: usize) -> f32 {
        let v = if widgets::meter_kind() == widgets::MeterKind::Peak { self.level } else { self.rms };
        v.get(c).copied().unwrap_or(0.0)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MeterDisplay {
    pub level: [f32; 2],
    pub hold: [f32; 2],
    pub hold_age: f32,
    pub clip: bool,
    pub clip_age: f32,
    pub gr: f32,
    pub heat: f32,
    pub rms: [f32; 2],
    pub plugin_failures: u32,
}

#[derive(Debug, Clone)]
pub enum Gesture {
    Select {
        track: TrackId,
        anchor: Samples,
        tracks: Vec<TrackId>,
    },
    MoveClips {
        clips: Vec<openpt_model::ClipId>,
        grab_at: Samples,
        delta: Samples,
        from_track: TrackId,
        to_track: TrackId,
    },
    TrimStart {
        clip: openpt_model::ClipId,
        track: TrackId,
        to: Samples,
    },
    TrimEnd {
        clip: openpt_model::ClipId,
        track: TrackId,
        to: Samples,
    },
    Fade {
        clip: openpt_model::ClipId,
        track: TrackId,
        fade_in: bool,
        to: Samples,
    },
    FadeCurve {
        clip: openpt_model::ClipId,
        fade_in: bool,
        curvature: f32,
        anchor: (f32, f32),
        height: f32,
    },
    Scrub {
        last: Samples,
    },
    Fader {
        track: TrackId,
        start_db: f32,
    },
    ClipGain {
        clip: openpt_model::ClipId,
        track: TrackId,
        pos: f32,
        anchor: (f32, f32),
        fine: bool,
        fader_bottom: egui::Pos2,
    },
    AutoPoint {
        track: TrackId,
        param: String,
        at: Samples,
        grab: egui::Vec2,
        press: egui::Pos2,
        moved: bool,
    },
    GainPoint {
        clip: openpt_model::ClipId,
        track: TrackId,
        at: Samples,
        grab: egui::Vec2,
        press: egui::Pos2,
        moved: bool,
    },
    LineTrim {
        track: TrackId,
        param: Option<String>,
        clip: Option<openpt_model::ClipId>,
        start: Samples,
        end: Samples,
        points_only: bool,
        anchor_y: f32,
        per_px: f32,
        applied: f32,
    },
    Pencil {
        track: TrackId,
        points: Vec<(Samples, f32)>,
    },
    MidiClip {
        track: TrackId,
        from: Samples,
        to: Samples,
    },
    ZoomBox {
        start: f32,
    },
}

pub struct SoundApp {
    pub engine: Engine,
    recent_seen: Option<String>,
    recent_changed: bool,
    pub(crate) pending_editor: Option<(TrackId, usize, u32)>,
    pub(crate) import_job: Option<import_jobs::ImportJob>,
    pub command_log: std::collections::VecDeque<String>,
    pub(crate) discard_take: bool,
    pub(crate) focus_clip_find: bool,
    recent_checked: Option<(f64, Vec<String>, Vec<bool>)>,
    pub player: Option<Player>,
    pub(crate) surfaces: peripherals::Surfaces,
    pub(crate) sync_state: sync::SyncState,
    pub(crate) learn: midi_learn::Learn,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) audio_to_midi: Option<audio_to_midi::Converter>,
    play_sel: Option<Range>,
    pub(crate) grab_anchor: Option<(Range, Range)>,
    pub recorder: Option<openpt_playback::record::Recorder>,
    pub printer: Option<openpt_playback::record::PrintRecorder>,
    pub midi_recorder: Option<openpt_playback::midi::MidiRecorder>,
    pub midi_manager: Option<openpt_playback::midi::MidiManager>,
    record_start: Samples,
    punch: Option<Range>,
    recorder_failed: bool,
    lost_shown: u64,
    take_plan: Option<openpt_engine::io::Recording>,
    pub ui: UiState,
    pub audio_health_report: Option<Result<Value, String>>,
    pub services: Services,
    pub native_menu_bar: bool,
    pub autosave_dir: Option<std::path::PathBuf>,
    autosaver: Option<openpt_engine::autosave::Autosaver>,
    autosaved_rev: u64,
    state_sweep: Option<Vec<(TrackId, usize)>>,
    ara_unsaved: bool,
    pub leftovers: Vec<openpt_engine::autosave::Leftover>,
    pub autosave_history: Option<Vec<openpt_engine::autosave::Leftover>>,
    panic_rev: u64,
    pub preset_dir: Option<std::path::PathBuf>,
    preset_cache: HashMap<String, (std::time::Instant, Vec<String>)>,
    reopen_editor: Option<(TrackId, usize)>,
    ara_edited_at: Option<std::time::Instant>,
    last_autosave: Option<std::time::Instant>,
    pub plugin_crash: Option<String>,
    pub dialogs: dialogs::Dialogs,
    pub meters: HashMap<TrackId, MeterDisplay>,
    pub main_meter: MeterDisplay,
    pub(crate) meter_snapshot: openpt_playback::MeterSnapshot,
    pub gesture: Option<Gesture>,
    pub edit_layout: edit_window::EditLayout,
    pub midi: midi_editor::MidiEditorState,
    pub ops: ops_windows::OpsState,
    pub extra: extra_windows::ExtraState,
    pub palette: palette::PaletteState,
    pub(crate) focus_mix: bool,
    pub synthetic: Vec<egui::Event>,
    pub sample_drop_targets: Vec<(egui::Rect, TrackId)>,
    sample_reads: Vec<sampler_window::SampleRead>,
    synthetic_grace: u32,
    control_rx: Option<Receiver<ControlRequest>>,
    pending_shots: Vec<control::PendingShot>,
    last_rev: u64,
    last_session_rate: u32,
    fonts_ready: bool,
    fonts_installed: bool,
    theme_applied: Option<bool>,
    pub(crate) docking_context: Option<egui::Context>,
    pub(crate) pad: shortcuts::Pad,
    shuttle_back: Option<f64>,
    half_speed_take: bool,
    sim: Option<(Samples, Option<Samples>, Option<Range>)>,
    record_hint: Option<(f64, &'static str)>,
    pub quit_requested: bool,
    pub arrange_request: bool,
    touched: std::collections::HashSet<TrackId>,
    param_touch: std::collections::HashMap<(TrackId, String), (f32, std::time::Instant)>,
    editor_touch: std::collections::HashMap<(TrackId, usize, String), std::time::Instant>,
    editor_driven: std::collections::HashMap<(TrackId, usize, String), f32>,
    send_seen: std::collections::HashMap<(TrackId, usize), (f32, f32, bool)>,
    bypass_seen: std::collections::HashMap<(TrackId, usize), bool>,
    send_touch: std::collections::HashMap<(TrackId, String), std::time::Instant>,
    pub(crate) ruler_focus: Option<&'static str>,
    late_log_at: Option<std::time::Instant>,
    last_write_at: Samples,
    pub frame_ms: f32,
    pub cpu_ms: f32,
    last_frame: Option<f64>,
    last_meter_poll: f64,
    pub video: video_track::VideoPool,
    pub bounce: Option<bounce::Job>,
    pub(crate) rt_bounce: Option<bounce::RealtimeBounce>,
    pub(crate) live_commit: Option<bounce::LiveCommit>,
    pub(crate) ara_selection: Option<Vec<openpt_model::ClipId>>,
    pub(crate) plugin_load: Option<openpt_playback::LoadProgress>,
    pub(crate) track_drag: Option<TrackId>,
    #[cfg(test)]
    _palette_lock: theme::TestPaletteGuard,
}

fn automation_step_due(pos: Samples, last: Samples, step: Samples) -> bool {
    last == i64::MIN || pos.saturating_sub(last) >= step || last.saturating_sub(pos) >= step
}

const SWEEP_BUDGET: std::time::Duration = std::time::Duration::from_millis(4);

fn captured(t: TrackId, slot: usize, data: &[u8]) -> (TrackId, Option<usize>, String) {
    (t, (slot != openpt_mix::INSTRUMENT_SLOT).then_some(slot), openpt_model::b64::encode(data))
}

impl SoundApp {
    pub fn new(engine: Engine, player: Option<Player>, services: Services) -> Self {
        SoundApp {
            recent_seen: engine.path.clone(),
            recent_changed: false,
            pending_editor: None,
            import_job: None,
            command_log: std::collections::VecDeque::new(),
            discard_take: false,
            focus_clip_find: false,
            recent_checked: None,
            midi_manager: player.as_ref().map(|p| {
                let mut mm = openpt_playback::midi::MidiManager::new(p.midi_input_ring());
                let flags = &engine.session().edit.flags;
                let enabled: Vec<String> = flags.iter().filter_map(|f| f.strip_prefix("midi.input.").map(str::to_string)).collect();
                mm.sync_enabled(&enabled);
                mm
            }),
            engine,
            player,
            surfaces: Default::default(),
            sync_state: Default::default(),
            learn: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            audio_to_midi: None,
            play_sel: None,
            grab_anchor: None,
            recorder: None,
            printer: None,
            midi_recorder: None,
            record_start: 0,
            punch: None,
            recorder_failed: false,
            lost_shown: 0,
            take_plan: None,
            ui: UiState::default(),
            audio_health_report: None,
            services,
            native_menu_bar: false,
            autosave_dir: None,
            autosaver: None,
            autosaved_rev: 0,
            state_sweep: None,
            ara_unsaved: false,
            leftovers: Vec::new(),
            autosave_history: None,
            panic_rev: 0,
            preset_dir: None,
            preset_cache: HashMap::new(),
            reopen_editor: None,
            ara_edited_at: None,
            last_autosave: None,
            plugin_crash: None,
            dialogs: dialogs::Dialogs::default(),
            meters: HashMap::new(),
            main_meter: MeterDisplay::default(),
            meter_snapshot: openpt_playback::MeterSnapshot::default(),
            gesture: None,
            edit_layout: edit_window::EditLayout::default(),
            midi: midi_editor::MidiEditorState::default(),
            ops: ops_windows::OpsState::default(),
            extra: extra_windows::ExtraState::default(),
            palette: palette::PaletteState::default(),
            focus_mix: false,
            synthetic: Vec::new(),
            sample_drop_targets: Vec::new(),
            sample_reads: Vec::new(),
            synthetic_grace: 0,
            control_rx: None,
            pending_shots: Vec::new(),
            last_rev: 0,
            last_session_rate: 0,
            fonts_ready: false,
            fonts_installed: false,
            theme_applied: None,
            docking_context: None,
            pad: shortcuts::Pad::default(),
            shuttle_back: None,
            half_speed_take: false,
            sim: None,
            record_hint: None,
            quit_requested: false,
            arrange_request: false,
            touched: std::collections::HashSet::new(),
            param_touch: std::collections::HashMap::new(),
            editor_touch: std::collections::HashMap::new(),
            editor_driven: std::collections::HashMap::new(),
            send_seen: std::collections::HashMap::new(),
            bypass_seen: std::collections::HashMap::new(),
            send_touch: std::collections::HashMap::new(),
            ruler_focus: None,
            late_log_at: None,
            last_write_at: i64::MIN,
            frame_ms: 0.0,
            cpu_ms: 0.0,
            last_frame: None,
            last_meter_poll: f64::NEG_INFINITY,
            video: video_track::VideoPool::default(),
            bounce: None,
            rt_bounce: None,
            live_commit: None,
            ara_selection: None,
            plugin_load: None,
            track_drag: None,
            #[cfg(test)]
            _palette_lock: theme::lock_test_palette(),
        }
    }

    pub fn with_control(mut self, rx: Receiver<ControlRequest>) -> Self {
        self.control_rx = Some(rx);
        self
    }

    pub fn run(&mut self, id: &str, params: Value) -> Result<Value, String> {
        if self.command_log.len() >= 64 {
            self.command_log.pop_front();
        }
        self.command_log.push_back(id.to_string());
        if matches!(id, "session.new" | "session.open" | "session.close" | "session.revert") && bounce::refuses_session_switch(self) {
            return Err(self.ui.status.clone());
        }
        if let Some(r) = menus::run_ui_command(self, id, &params) {
            return r;
        }
        let freezing = id == "track.freeze" && params.get("value").and_then(Value::as_bool) != Some(false) && {
            let s = self.engine.session();
            let tracks = openpt_engine::cmd::tracks_param(&self.engine, id, &params).unwrap_or_default();
            !tracks.iter().all(|t| s.track(*t).is_some_and(openpt_model::Track::is_frozen))
        };
        if (freezing || matches!(id, "track.commit" | "track.bounce")) && self.player.is_some() {
            let tracks = openpt_engine::cmd::tracks_param(&self.engine, id, &params).map_err(|e| e.to_string())?;
            let s = self.engine.session();
            let (live, offline): (Vec<TrackId>, Vec<TrackId>) = tracks.into_iter().partition(|t| {
                (bounce::commits_live(s, *t) || bounce::renders_live(s, *t)) && !(freezing && s.track(*t).is_some_and(openpt_model::Track::is_frozen))
            });
            if !live.is_empty() {
                let out = json!({"live": live.iter().map(|t| t.0).collect::<Vec<_>>(), "then": offline.iter().map(|t| t.0).collect::<Vec<_>>()});
                bounce::start_live_commit(self, live, id, offline);
                return Ok(out);
            }
        }
        if id.starts_with("session.save") || id.starts_with("file.bounce") || id == "mix.insert_ara" {
            self.capture_plugin_states();
        }
        let replacing = matches!(id, "session.new" | "session.open" | "session.close" | "session.revert");
        match self.engine.execute(id, &params) {
            Ok(v) => {
                if replacing && let Some(w) = &self.autosaver {
                    w.keep();
                }
                if replacing || (id.starts_with("session.save") && !self.engine.is_dirty()) {
                    self.release_autosave(false);
                }
                let lost = if id.starts_with("session.save") { openpt_mix::ara_crashed() } else { Vec::new() };
                if !lost.is_empty() {
                    self.ui.status = format!(
                        "{}: {}",
                        lost.join(", "),
                        t!("crashed while saving. The session is saved, but not this plug-in's latest ARA edits.")
                    );
                }
                if id == "app.quit" {
                    self.quit_requested = true;
                }
                if id == "session.close" && self.ui.dashboard_after_close {
                    self.ui.show_dashboard = true;
                }
                if id == "options.scrolling" {
                    self.edit_layout.follow_hold = false;
                }
                if id == "track.clear_clip_indicators" {
                    self.meters.values_mut().chain([&mut self.main_meter]).for_each(|m| m.clip = false);
                }
                Ok(v)
            }
            Err(e) => {
                self.ui.status = e.to_string();
                log::warn!("{id}: {e}");
                Err(e.to_string())
            }
        }
    }

    pub fn is_playing(&self) -> bool {
        self.engine.transport.playing
    }

    pub(crate) fn record_hint(&self) -> Option<&'static str> {
        let (at, why) = self.record_hint?;
        let fresh = self.last_frame.unwrap_or_default() - at < 4.0;
        (fresh && !self.engine.session().tracks.iter().any(|t| t.mixer.record_arm)).then_some(why)
    }

    pub fn needs_front(&self) -> bool {
        self.dialogs.open.is_some() || self.ui.show_dashboard || self.ui.show_audio_welcome || self.ui.show_preferences
    }

    pub(crate) fn modal_open(&self) -> bool {
        self.dialogs.open.is_some()
            || self.ui.show_dashboard
            || self.ui.show_audio_welcome
            || self.ui.show_preferences
            || self.import_job.is_some()
            || self.plugin_load.is_some()
    }

    pub fn position(&self) -> Samples {
        if self.engine.transport.playing {
            return self.engine.transport.position;
        }
        self.engine.session().edit.selection.start
    }

    fn start_play(&mut self, from: Samples, end: Option<Samples>, looped: Option<Range>) {
        if let Some(p) = &self.player {
            p.update_session(self.engine.session_arc());
            p.play(from, end, looped);
        } else {
            self.sim = Some((from, end, looped));
        }
        self.engine.transport.playing = true;
        self.engine.transport.position = from;
        self.last_write_at = i64::MIN;
        self.edit_layout.follow_hold = false;
        self.edit_layout.last_scroll = self.engine.session().edit.zoom.scroll;
        self.edit_layout.last_follow_to = None;
    }

    fn shuttle(&mut self, milli: i32) {
        self.shuttle_back = None;
        if milli <= 0 {
            if self.is_playing() {
                self.stop_play();
            }
            if milli < 0 {
                self.shuttle_back = Some(f64::from(-milli) / 1000.0);
            }
            return;
        }
        if let Some(p) = &self.player {
            p.set_speed(milli as f32 / 1000.0);
        }
        if !self.is_playing() {
            let at = self.position();
            self.start_play(at, None, None);
        }
    }

    fn stop_play(&mut self) {
        self.shuttle_back = None;
        if let Some(p) = &self.player {
            p.set_speed(1.0);
            p.stop();
        }
        if self.engine.transport.recording {
            self.finish_recording();
        }
        self.sim = None;
        self.engine.transport.playing = false;
        self.engine.transport.recording = false;
        let stop_at = self.engine.transport.position;
        let (follow_insertion, after_playback) = {
            let s = self.engine.session();
            (s.edit.insertion_follows_playback, s.edit.scrolling == "after_playback")
        };
        if follow_insertion {
            let pos = self.engine.transport.position;
            self.engine.session_mut().edit.selection = Range::point(pos);
        }
        if after_playback {
            let at = stop_at.max(0);
            let (scroll, spp) = {
                let z = &self.engine.session().edit.zoom;
                (z.scroll, z.samples_per_px.max(0.01))
            };
            let width = f64::from(self.edit_layout.timeline[2] - self.edit_layout.timeline[0]).max(0.0);
            let end = scroll.saturating_add((width * spp) as Samples);
            if at < scroll || at >= end {
                let _ = self.engine.execute("view.scroll", &json!({ "to": at }));
            }
        }
        self.edit_layout.follow_hold = false;
    }

    fn start_recording(&mut self) {
        let armed = self.engine.session().tracks.iter().any(|t| t.mixer.record_arm);
        if !armed {
            let why = if self.engine.session().tracks.is_empty() {
                "Nothing to record on yet: add a track with Track › New…, then click its R button."
            } else {
                "No track is record-enabled: click the R button on the track to record."
            };
            self.ui.status = why.into();
            self.record_hint = Some((self.last_frame.unwrap_or_default(), why));
            return;
        }
        self.ensure_input();
        let takes = match self.arm_recorder() {
            Ok(takes) => takes,
            Err(err) => {
                self.ui.status = format!("Cannot record: {err}");
                return;
            }
        };
        self.lost_shown = 0;
        if let Some(p) = &self.player {
            p.set_recording(true);
        }
        let already_playing = self.is_playing();
        self.engine.transport.recording = true;
        if already_playing {
            self.record_start = self.position();
            self.punch = None;
            self.plan_recording(takes, None);
            return;
        }
        let e = self.engine.session().edit.clone();
        let sel = e.selection;
        if e.loop_record && !sel.is_empty() {
            self.record_start = sel.start;
            self.punch = None;
            self.start_play(sel.start, None, Some(sel));
            self.plan_recording(takes, Some(sel.len()));
        } else {
            let (pre, post) = if e.pre_post_roll { (e.pre_roll, e.post_roll) } else { (0, 0) };
            let from = (sel.start - pre).max(0);
            self.record_start = from;
            self.punch = (!sel.is_empty()).then_some(sel);
            let end = (!sel.is_empty()).then_some(sel.end + post);
            self.start_play(from, end, None);
            self.plan_recording(takes, None);
        }
    }

    fn plan_recording(&mut self, takes: Vec<openpt_engine::io::Take>, pass: Option<Samples>) {
        let rate = match (&self.recorder, &self.printer) {
            (_, Some(p)) if takes.len() == p.taps().len() => p.sample_rate,
            (r, _) => r.as_ref().map_or(0, |r| r.sample_rate),
        };
        self.take_plan = Some(openpt_engine::io::Recording { start: self.record_start, pass, punch: self.punch, rate, takes, skip: 0 });
        if let Some(root) = self.autosave_dir.clone() {
            self.queue_autosave(root);
        }
    }

    fn arm_recorder(&mut self) -> Result<Vec<openpt_engine::io::Take>, String> {
        let name = openpt_engine::io::sanitize_name(&self.engine.session().name);
        let unsaved_dir = self.autosave_dir.as_ref().map_or_else(std::env::temp_dir, |d| d.join(name));
        let midi_tracks = openpt_engine::io::plan_midi_takes(&self.engine);
        let plan = if let Some(r) = &mut self.recorder { openpt_engine::io::plan_takes(&self.engine, &unsaved_dir, r.channels) } else { Vec::new() };
        let prints = openpt_engine::io::plan_prints(&self.engine, &unsaved_dir);
        if plan.is_empty() && prints.is_empty() && midi_tracks.is_empty() {
            let has_armed_audio = self.engine.session().tracks.iter().any(|t| t.mixer.record_arm && t.kind == openpt_model::TrackKind::Audio);
            if has_armed_audio && self.recorder.is_none() {
                return Err("no audio input device".into());
            }
            return Err("no track is record-enabled".into());
        }
        let mut takes: Vec<openpt_engine::io::Take> =
            plan.iter().map(|(track, inputs, path)| openpt_engine::io::Take { track: *track, path: path.clone(), channels: inputs.len() }).collect();
        takes.extend(prints.iter().map(|(track, channels, path)| openpt_engine::io::Take { track: *track, path: path.clone(), channels: *channels }));
        self.printer = if prints.is_empty() {
            None
        } else {
            Some(openpt_playback::record::PrintRecorder::start(prints, self.engine.session().sample_rate.hz())?)
        };
        if !plan.is_empty()
            && let Some(r) = &mut self.recorder
            && let Err(e) = r.arm(plan)
        {
            self.printer = None;
            return Err(e);
        }
        if let Some(p) = &self.player {
            p.set_prints(self.printer.as_ref().map(openpt_playback::record::PrintRecorder::taps).unwrap_or_default());
        }
        if !midi_tracks.is_empty()
            && let Some(player) = &self.player
        {
            self.midi_recorder = Some(openpt_playback::midi::MidiRecorder::new(player.midi_record_ring(), midi_tracks, self.record_start));
        }
        Ok(takes)
    }

    pub fn capture_plugin_state(&mut self, t: TrackId, slot: usize) {
        let Some(data) = self.player.as_ref().and_then(|p| p.capture_state(t, slot)) else { return };
        let state = openpt_model::b64::encode(&data);
        if let Err(e) = self.engine.execute("mix.insert_state", &json!({"track": t.0, "slot": slot, "state": state})) {
            log::warn!("storing plugin state: {e}");
        }
    }

    pub fn capture_plugin_states(&mut self) {
        let Some(p) = &self.player else { return };
        let states = p.capture_states().into_iter().map(|(t, slot, data)| captured(t, slot, &data)).collect();
        self.engine.store_plugin_states(states);
    }

    fn sweep_plugin_states(&mut self, mut left: Vec<(TrackId, usize)>, budget: std::time::Duration) -> Vec<(TrackId, usize)> {
        let Some(p) = &self.player else { return Vec::new() };
        let started = std::time::Instant::now();
        let mut states = Vec::new();
        while let Some((t, slot)) = left.pop() {
            let one = std::time::Instant::now();
            states.extend(p.capture_state(t, slot).map(|data| captured(t, slot, &data)));
            if one.elapsed().as_millis() >= 50 {
                log::warn!("slow plugin state: track {} slot {slot} took {} ms", t.0, one.elapsed().as_millis());
            }
            if started.elapsed() >= budget {
                break;
            }
        }
        self.engine.store_plugin_states(states);
        left
    }

    pub(crate) fn touch_param(&mut self, t: TrackId, slot: usize, param: &str, value: f32) {
        if self.learn.last_param.as_ref().is_none_or(|(a, b, c)| (*a, *b, c.as_str()) != (t, slot, param)) {
            self.learn.last_param = Some((t, slot, param.to_string()));
        }
        self.editor_touch.insert((t, slot, param.to_string()), std::time::Instant::now());
        use openpt_model::AutomationMode as M;
        let writing =
            self.engine.session().track(t).is_some_and(|tr| matches!(tr.mixer.automation_mode, M::Write | M::Touch | M::Latch | M::TouchLatch));
        if writing && self.is_playing() && slot < 26 && self.automation_enabled(t, slot, param) {
            let lane = format!("plugin:{}:{param}", char::from(b'a' + slot as u8));
            self.param_touch.insert((t, lane), (value, std::time::Instant::now()));
        }
    }

    fn log_late_blocks(&mut self) {
        if self.late_log_at.is_some_and(|t| t.elapsed().as_secs() < 2) {
            return;
        }
        self.late_log_at = Some(std::time::Instant::now());
        let Some(l) = self.player.as_ref().and_then(Player::take_late_blocks) else { return };
        let s = self.engine.session();
        let slowest = l.slowest.map_or_else(String::new, |(t, slot, us, name)| {
            let track = s.track(t).map_or_else(|| format!("track {}", t.0), |x| x.name.clone());
            let place = if slot == openpt_mix::INSTRUMENT_SLOT {
                "instrument".to_string()
            } else {
                format!("insert {}", char::from(b'a'.saturating_add(slot as u8)))
            };
            format!("; slowest plugin then: {name} on {track} ({place}) {:.1} ms", f64::from(us) / 1000.0)
        });
        log::warn!(
            "audio: {} late callbacks (dropouts) and {} near late, of {}; worst {:.1} ms for a {:.1} ms buffer (session updates {:.1} ms){slowest}",
            l.late,
            l.close,
            l.blocks,
            f64::from(l.worst_us) / 1000.0,
            f64::from(l.budget_us) / 1000.0,
            f64::from(l.session_us) / 1000.0,
        );
    }

    pub(crate) fn automation_enabled(&self, t: TrackId, slot: usize, param: &str) -> bool {
        let Some(tr) = self.engine.session().track(t) else { return false };
        tr.mixer.inserts.get(slot).and_then(Option::as_ref).is_some_and(|i| i.is_automated(param))
            || tr.automation.iter().any(|l| {
                matches!(&l.param, openpt_model::AutoParam::Plugin { slot: s, param: p } if usize::from(*s) == slot && p == param)
                    && !l.points.is_empty()
            })
    }

    pub(crate) fn automate_param(&mut self, t: TrackId, slot: usize, param: &str) {
        if slot >= 26 {
            return;
        }
        if let Err(e) = self.run("mix.insert_automation", json!({"track": t.0, "slot": slot, "params": [param], "enable": true})) {
            self.ui.status = e;
            return;
        }
        let view = format!("plugin:{}:{param}", char::from(b'a' + slot as u8));
        let _ = self.run("track.view", json!({"tracks": [t.0], "view": view}));
    }

    pub(crate) fn touching_param(&self, t: TrackId, slot: usize, param: &str) -> bool {
        self.editor_touch.get(&(t, slot, param.to_string())).is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(500))
    }

    pub(crate) fn automated_values(&self, t: TrackId, slot: usize) -> Vec<(String, f32)> {
        use openpt_model::{AutoParam, BYPASS_PARAM};
        let pos = self.engine.transport.position;
        let Some(tr) = self.engine.session().track(t).filter(|tr| tr.mixer.automation_mode.reads()) else { return Vec::new() };
        let Some(Some(ins)) = tr.mixer.inserts.get(slot) else { return Vec::new() };
        let lanes = tr.automation.iter().filter_map(|l| match &l.param {
            AutoParam::Plugin { slot: n, param } if usize::from(*n) == slot && param != BYPASS_PARAM && !l.points.is_empty() => Some((l, param)),
            _ => None,
        });
        let mut out = Vec::new();
        for (l, param) in lanes {
            let Some(pi) = mix_window::plugin_info(&ins.plugin).and_then(|i| i.param(param)) else { continue };
            if !self.touching_param(t, slot, param) {
                out.push((param.clone(), openpt_mix::param_value_at(l, Some(pi), pos, pi.default)));
            }
        }
        out
    }

    fn sync_automated_params(&mut self) {
        use openpt_model::AutoParam;
        let Some(p) = &self.player else { return };
        let s = self.engine.session_arc();
        let mut now = std::collections::HashMap::new();
        for t in &s.tracks {
            if let Some(AutoParam::Plugin { slot, param }) = AutoParam::parse(&t.view) {
                let slot = usize::from(slot);
                for (id, v) in p.editor_params(t.id, slot, &[param]) {
                    now.insert((t.id.0, slot, id), v);
                }
            }
        }
        edit_window::set_params_now(now);
        if !p.any_editor_open() {
            self.editor_driven.clear();
            return;
        }
        let slots: std::collections::BTreeSet<(TrackId, usize)> = s
            .tracks
            .iter()
            .flat_map(|t| {
                t.automation.iter().filter_map(|l| match &l.param {
                    AutoParam::Plugin { slot, .. } if !l.points.is_empty() => Some((t.id, usize::from(*slot))),
                    _ => None,
                })
            })
            .collect();
        let mut driven = std::collections::HashMap::new();
        for (t, slot) in slots {
            if !p.editor_open(t, slot) {
                continue;
            }
            for (id, v) in self.automated_values(t, slot) {
                let key = (t, slot, id);
                if self.editor_driven.get(&key).is_none_or(|last| last.to_bits() != v.to_bits()) {
                    p.editor_set_param(t, slot, &key.2, v);
                }
                driven.insert(key, v);
            }
        }
        for (t, slot, id) in self.editor_driven.keys().filter(|k| !driven.contains_key(*k)) {
            let base = s.track(*t).and_then(|tr| tr.mixer.inserts.get(*slot)?.as_ref()?.params.get(id).copied());
            if let Some(v) = base.filter(|_| !self.touching_param(*t, *slot, id) && p.editor_open(*t, *slot)) {
                p.editor_set_param(*t, *slot, id, v);
            }
        }
        self.editor_driven = driven;
    }

    pub(crate) fn touch_lane(&mut self, t: TrackId, lane: String, value: f32) {
        use openpt_model::AutomationMode as M;
        let now = std::time::Instant::now();
        let writing =
            self.engine.session().track(t).is_some_and(|tr| matches!(tr.mixer.automation_mode, M::Write | M::Touch | M::Latch | M::TouchLatch));
        if writing && self.is_playing() && lane != "volume" {
            self.param_touch.insert((t, lane.clone()), (value, now));
        }
        self.send_touch.insert((t, lane), now);
    }

    pub(crate) fn shown_send(&self, track: &openpt_model::Track, slot: usize, send: &openpt_model::SendSlot) -> openpt_model::SendSlot {
        let mut shown = send.clone();
        if slot >= 26 {
            return shown;
        }
        let pos = self.position();
        let which = char::from(b'a' + slot as u8);
        let free = |what: &str| {
            self.send_touch.get(&(track.id, format!("send_{which}_{what}"))).is_none_or(|at| at.elapsed() >= std::time::Duration::from_millis(500))
        };
        if free("level") {
            shown.level_db = openpt_mix::send_level(track, slot, send.level_db, pos);
        }
        if free("pan") {
            shown.pan = openpt_mix::send_pan(track, slot, send.pan, pos);
        }
        if free("mute") {
            shown.mute = openpt_mix::send_muted(track, slot, send.mute, pos);
        }
        shown
    }

    pub(crate) fn shown_bypass(&self, t: TrackId, slot: usize) -> bool {
        self.engine.session().track(t).is_some_and(|tr| openpt_mix::insert_bypassed(tr, slot, self.position()))
    }

    fn by_hand(&self, t: TrackId, lane: &str, within_ms: u64) -> bool {
        self.send_touch.get(&(t, lane.to_string())).is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(within_ms))
    }

    pub(crate) fn shown_volume(&self, track: &openpt_model::Track) -> f32 {
        if self.by_hand(track.id, "volume", 500) { track.mixer.volume_db } else { openpt_mix::volume_db_at(track, self.position()) }
    }

    pub(crate) fn shown_pan(&self, track: &openpt_model::Track, i: usize) -> f32 {
        let lane = if i == 0 { "pan" } else { "pan2" };
        if self.by_hand(track.id, lane, 500) {
            track.mixer.pan.get(i).copied().unwrap_or(if i == 0 { 0.0 } else { 1.0 })
        } else {
            openpt_mix::pan_at(track, i, self.position())
        }
    }

    pub(crate) fn hold_lane(&mut self, t: TrackId, lane: &str) {
        let now = std::time::Instant::now();
        let key = (t, lane.to_string());
        if let Some(at) = self.send_touch.get_mut(&key) {
            *at = now;
        }
        if let Some(touch) = self.param_touch.get_mut(&key) {
            touch.1 = now;
        }
    }

    pub(crate) fn toggle_bypass(&mut self, t: TrackId, slot: usize) {
        let on = !self.shown_bypass(t, slot);
        if let Err(e) = self.run("mix.insert_bypass", json!({"track": t.0, "slot": slot, "value": on})) {
            self.ui.status = e;
            return;
        }
        if slot < 26 && self.automation_enabled(t, slot, openpt_model::BYPASS_PARAM) {
            let lane = format!("plugin:{}:{}", char::from(b'a' + slot as u8), openpt_model::BYPASS_PARAM);
            self.touch_lane(t, lane, f32::from(u8::from(on)));
        }
    }

    fn hold_touched_sends(&mut self) {
        let now = std::time::Instant::now();
        for (key, at) in &mut self.send_touch {
            if at.elapsed() < std::time::Duration::from_millis(300) {
                *at = now;
                if let Some(touch) = self.param_touch.get_mut(key) {
                    touch.1 = now;
                }
            }
        }
    }

    fn touch_moved_sends(&mut self, may_write: bool) {
        use openpt_model::AutomationMode as M;
        let now = std::time::Instant::now();
        let mut bypass_seen = std::collections::HashMap::new();
        let mut seen = std::collections::HashMap::new();
        for t in &self.engine.session().tracks {
            let writing = matches!(t.mixer.automation_mode, M::Write | M::Touch | M::Latch | M::TouchLatch);
            for (i, snd) in t.mixer.sends.iter().enumerate() {
                let Some(snd) = snd else { continue };
                let cur = (snd.level_db, snd.pan, snd.mute);
                seen.insert((t.id, i), cur);
                let Some(&(level, pan, mute)) = self.send_seen.get(&(t.id, i)) else { continue };
                if i >= 26 {
                    continue;
                }
                let which = char::from(b'a' + i as u8);
                for (what, moved) in
                    [("level", level.to_bits() != cur.0.to_bits()), ("pan", pan.to_bits() != cur.1.to_bits()), ("mute", mute != cur.2)]
                {
                    if moved {
                        self.send_touch.insert((t.id, format!("send_{which}_{what}")), now);
                    }
                }
                if !(may_write && writing) {
                    continue;
                }
                if level.to_bits() != cur.0.to_bits() {
                    self.param_touch.insert((t.id, format!("send_{which}_level")), (cur.0, now));
                }
                if pan.to_bits() != cur.1.to_bits() {
                    self.param_touch.insert((t.id, format!("send_{which}_pan")), (cur.1, now));
                }
                if mute != cur.2 {
                    self.param_touch.insert((t.id, format!("send_{which}_mute")), (f32::from(u8::from(cur.2)), now));
                }
            }
            for (i, ins) in t.mixer.inserts.iter().enumerate() {
                let Some(ins) = ins else { continue };
                bypass_seen.insert((t.id, i), ins.bypass);
                if may_write
                    && writing
                    && i < 26
                    && ins.is_automated(openpt_model::BYPASS_PARAM)
                    && self.bypass_seen.get(&(t.id, i)).is_some_and(|b| *b != ins.bypass)
                {
                    let lane = format!("plugin:{}:{}", char::from(b'a' + i as u8), openpt_model::BYPASS_PARAM);
                    self.param_touch.insert((t.id, lane), (f32::from(u8::from(ins.bypass)), now));
                }
            }
        }
        self.send_seen = seen;
        self.bypass_seen = bypass_seen;
    }

    fn is_automation_echo(&self, key: &(TrackId, usize, String), value: f32) -> bool {
        let Some(sent) = self.editor_driven.get(key) else { return false };
        let ins = self.engine.session().track(key.0).and_then(|t| t.mixer.inserts.get(key.1)?.as_ref());
        let Some(pi) = ins.and_then(|i| mix_window::plugin_info(&i.plugin)).and_then(|i| i.param(&key.2)) else { return false };
        (pi.to_normalized(*sent) - pi.to_normalized(value)).abs() < 0.002
    }

    fn apply_editor_edits(&mut self) {
        let Some(p) = &self.player else { return };
        if p.any_editor_open() {
            openpt_vst3_host::pump_editor_timers();
        }
        let held = p.held_params();
        for (t, slot, param, value) in p.idle() {
            if slot == openpt_mix::INSTRUMENT_SLOT {
                continue;
            }
            let key = (t, slot, param);
            if !held.contains(&key) && self.is_automation_echo(&key, value) {
                continue;
            }
            let param = key.2;
            let key = format!("param:{}:{slot}:{param}", t.0);
            let _ = self.engine.execute_merged("mix.insert_param", &json!({"track": t.0, "slot": slot, "param": param, "value": value}), &key);
            self.touch_param(t, slot, &param, value);
        }
        let now = std::time::Instant::now();
        for (t, slot, param) in held {
            if slot >= 26 {
                continue;
            }
            let lane = format!("plugin:{}:{param}", char::from(b'a' + slot as u8));
            if let Some(touch) = self.param_touch.get_mut(&(t, lane)) {
                touch.1 = now;
            }
            if let Some(at) = self.editor_touch.get_mut(&(t, slot, param)) {
                *at = now;
            }
        }
        self.editor_touch.retain(|_, at| at.elapsed().as_secs() < 2);
    }

    fn cached_presets(&mut self, plugin: &str) -> Vec<String> {
        if let Some((at, names)) = self.preset_cache.get(plugin)
            && at.elapsed().as_secs() < 3
        {
            return names.clone();
        }
        let names = panels::preset_names(self, plugin);
        self.preset_cache.insert(plugin.to_string(), (std::time::Instant::now(), names.clone()));
        names
    }

    fn automated_params(&self, t: TrackId, slot: usize, info: &openpt_dsp::PluginInfo) -> Vec<&'static openpt_dsp::ParamInfo> {
        info.params.iter().filter(|p| self.automation_enabled(t, slot, p.id)).collect()
    }

    pub(crate) fn last_touched(&self, t: TrackId, slot: usize, info: &openpt_dsp::PluginInfo) -> Option<&'static openpt_dsp::ParamInfo> {
        let (lt, ls, id) = self.learn.last_param.as_ref()?;
        if (*lt, *ls) == (t, slot) { info.param(id) } else { None }
    }

    fn sync_editor_headers(&mut self, ctx: &egui::Context) {
        if let (Some((t, slot)), Some(p)) = (self.reopen_editor, &self.player)
            && !p.editor_open(t, slot)
            && p.has_editor(t, slot)
        {
            self.reopen_editor = None;
            if let Err(e) = p.open_editor(t, slot) {
                self.ui.status = e;
            }
        }
        if !self.player.as_ref().is_some_and(Player::any_editor_open) {
            return;
        }
        let busses: Vec<(u64, String)> = self.engine.session().busses.iter().map(|b| (b.id.0, b.name.clone())).collect();
        let open: Vec<(TrackId, usize, String, openpt_model::Insert)> = self
            .engine
            .session()
            .tracks
            .iter()
            .flat_map(|t| t.mixer.inserts.iter().enumerate().filter_map(move |(i, ins)| Some((t.id, i, t.name.clone(), ins.clone()?))))
            .filter(|(t, i, _, ins)| openpt_mix::is_third_party(&ins.plugin) && self.player.as_ref().is_some_and(|p| p.editor_open(*t, *i)))
            .collect();
        for (tid, slot, track, ins) in open {
            let Some(info) = mix_window::plugin_info(&ins.plugin) else { continue };
            let presets = self.cached_presets(info.id);
            let header = openpt_dsp::EditorHeader {
                track,
                slot: char::from(b'a'.saturating_add(slot as u8)).to_string(),
                preset: ins.preset.clone(),
                presets: presets.clone(),
                bypass: self.shown_bypass(tid, slot),
                takes_key: true,
                busses: busses.iter().map(|(_, n)| n.clone()).collect(),
                key: ins.key.and_then(|k| busses.iter().position(|(id, _)| *id == k.0)),
                key_on: ins.key_on,
                key_listen: ins.key_listen,
                automated: self.automated_params(tid, slot, info).into_iter().map(|p| p.name.to_string()).collect(),
                last_touched: self.last_touched(tid, slot, info).map(|p| p.name.to_string()),
                ara: (ins.no_ara || openpt_mix::speaks_ara(&ins.plugin)).then_some(!ins.no_ara),
            };
            let Some(p) = &self.player else { return };
            p.set_editor_header(tid, slot, &header);
        }
        let actions = self.player.as_ref().map(Player::header_actions).unwrap_or_default();
        for (tid, slot, a) in actions {
            let Some(ins) = self.engine.session().track(tid).and_then(|t| t.mixer.inserts.get(slot).cloned().flatten()) else { continue };
            let Some(info) = mix_window::plugin_info(&ins.plugin) else { continue };
            let presets = self.cached_presets(info.id);
            let at = presets.iter().position(|n| *n == ins.preset);
            let step = |d: isize| -> Option<usize> {
                let n = presets.len() as isize;
                (n > 0).then(|| match at {
                    Some(i) => (i as isize + d).rem_euclid(n) as usize,
                    None if d > 0 => 0,
                    None => (n - 1) as usize,
                })
            };
            use openpt_dsp::HeaderAction as A;
            match a {
                A::Bypass => {
                    self.toggle_bypass(tid, slot);
                }
                A::Ara => {
                    if self.run("mix.insert_ara", json!({"track": tid.0, "slot": slot})).is_ok() {
                        self.reopen_editor = Some((tid, slot));
                    }
                }
                A::Preset(None) => panels::recall_preset(self, tid, slot, info, None),
                A::Preset(Some(_)) | A::PrevPreset | A::NextPreset => {
                    let i = match a {
                        A::Preset(i) => i,
                        A::PrevPreset => step(-1),
                        _ => step(1),
                    };
                    if let Some(name) = i.and_then(|i| presets.get(i)) {
                        panels::recall_preset(self, tid, slot, info, Some(name));
                    }
                }
                A::SavePreset => {
                    let name = (1..).map(|n| format!("{} {n}", info.name)).find(|n| !presets.contains(n)).unwrap_or_default();
                    panels::save_preset(self, tid, slot, info, &ins, &name);
                    self.preset_cache.remove(info.id);
                }
                A::Key(k) => {
                    let bus = k.and_then(|i| busses.get(i)).map(|(id, _)| *id);
                    let _ = self.run("mix.insert_key", json!({"track": tid.0, "slot": slot, "bus": bus}));
                }
                A::ExternalKey => {
                    let _ = self.run("mix.insert_key", json!({"track": tid.0, "slot": slot, "on": !ins.key_on}));
                }
                A::ShowLane(i) => {
                    if let Some(p) = self.automated_params(tid, slot, info).get(i) {
                        self.automate_param(tid, slot, p.id);
                    }
                }
                A::AutomateLast => {
                    if let Some(p) = self.last_touched(tid, slot, info) {
                        self.automate_param(tid, slot, p.id);
                    }
                }
                A::AutomationSetup => plugin_ui::open_automation_dialog(ctx, tid, slot),
                A::KeyListen => {
                    let _ = self.run("mix.insert_key", json!({"track": tid.0, "slot": slot, "listen": !ins.key_listen}));
                }
            }
        }
    }

    fn autosave(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.autosave_dir.clone() else { return };
        let left = match self.state_sweep.take() {
            Some(left) => left,
            None => {
                let last = *self.last_autosave.get_or_insert_with(std::time::Instant::now);
                let every = u64::from(self.ui.autosave_minutes.clamp(1, 120)) * 60;
                if !self.ui.autosave_enabled || last.elapsed().as_secs() < every || !self.engine.is_dirty() {
                    return;
                }
                self.player.as_ref().map(Player::state_keys).unwrap_or_default()
            }
        };
        if self.engine.transport.recording {
            return;
        }
        self.last_autosave = Some(std::time::Instant::now());
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        let left = self.sweep_plugin_states(left, if minimized { std::time::Duration::MAX } else { SWEEP_BUDGET });
        if !left.is_empty() {
            self.state_sweep = Some(left);
            ctx.request_repaint();
            return;
        }
        if self.ara_unsaved || self.player.as_ref().is_some_and(Player::any_editor_open) {
            self.capture_ara_edits();
        }
        self.queue_autosave(dir);
        if let Some(w) = &self.autosaver {
            w.keep();
        }
    }

    fn autosave_changes(&mut self) {
        if let Some(e) = self.autosaver.as_ref().and_then(openpt_engine::autosave::Autosaver::failure) {
            self.ui.status = format!("Autosave failed: {e}");
        }
        if self.autosave_dir.is_none() || self.engine.revision == self.autosaved_rev {
            return;
        }
        self.autosaved_rev = self.engine.revision;
        if !self.engine.is_dirty() {
            self.release_autosave(false);
        } else if let Some(root) = self.autosave_dir.clone() {
            self.queue_autosave(root);
        }
    }

    fn notice_crashed_plugins(&mut self) {
        let crashed = openpt_mix::take_crashed_plugins();
        if crashed.is_empty() {
            return;
        }
        let what = if self.write_autosave() {
            t!("crashed in the background and no longer works. Your session was autosaved: save it, then restart OpenPT.")
        } else {
            t!("crashed in the background and no longer works. Save your session, then restart OpenPT.")
        };
        self.plugin_crash = Some(format!("{} {what}", crashed.join(", ")));
    }

    fn notice_ara_edits(&mut self) {
        let edited = openpt_mix::ara_take_edited();
        self.ara_unsaved |= edited;
        if edited && self.player.as_ref().is_some_and(Player::any_editor_open) {
            self.ara_edited_at = Some(std::time::Instant::now());
        }
        if self.ara_edited_at.is_some_and(|at| at.elapsed().as_secs() >= 2) && !self.engine.transport.recording {
            self.ara_edited_at = None;
            self.capture_ara_edits();
        }
    }

    fn capture_ara_edits(&mut self) {
        if !openpt_mix::ara_bindings().is_empty() {
            let started = std::time::Instant::now();
            self.engine.store_ara_edits();
            let took = started.elapsed().as_millis();
            if took >= 50 {
                log::warn!("slow ARA store: {took} ms");
            }
        }
        self.ara_unsaved = false;
    }

    fn queue_autosave(&mut self, root: std::path::PathBuf) {
        self.autosaved_rev = self.engine.revision;
        let w = self.autosaver.get_or_insert_with(|| openpt_engine::autosave::Autosaver::new(root));
        w.write(self.engine.session_arc(), self.engine.path.clone(), self.take_plan.clone());
    }

    fn autosave_to(&mut self, root: &std::path::Path) -> bool {
        self.queue_autosave(root.to_path_buf());
        let Some(w) = &self.autosaver else { return false };
        let written = w.flush();
        if let Err(e) = &written {
            self.ui.status = format!("Autosave failed: {e}");
        }
        written.is_ok()
    }

    fn write_autosave(&mut self) -> bool {
        self.autosave_dir.clone().is_some_and(|root| self.autosave_to(&root))
    }

    fn release_autosave(&mut self, keep: bool) {
        self.state_sweep = None;
        if let Some(w) = &self.autosaver {
            w.close(keep);
        }
    }

    pub fn close_autosave(&mut self) {
        let recording = self.engine.transport.recording;
        if recording {
            self.stop_play();
        }
        let keep = self.engine.is_dirty() && (recording || !self.quit_requested);
        if keep {
            self.capture_plugin_states();
            self.capture_ara_edits();
            self.write_autosave();
        } else if self.engine.is_dirty()
            && self.write_autosave()
            && let Some(w) = &self.autosaver
        {
            w.keep();
        }
        self.release_autosave(keep);
        if let Some(w) = &self.autosaver {
            let _ = w.flush();
        }
    }

    pub fn guarded(&mut self, f: impl FnOnce(&mut SoundApp)) {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self))).is_ok() || self.panic_rev == self.engine.revision {
            return;
        }
        self.panic_rev = self.engine.revision;
        let saved = self.engine.is_dirty() && self.write_autosave();
        self.ui.status = if saved {
            "OpenPT hit an internal error (see the log). Your changes were autosaved: save them, then restart OpenPT.".into()
        } else {
            "OpenPT hit an internal error (see the log). Restart OpenPT to be safe.".into()
        };
    }

    pub fn recover(&mut self, left: &openpt_engine::autosave::Leftover) {
        if self.engine.transport.recording {
            self.ui.status = t!("Stop recording before recovering other work.").into();
            return;
        }
        self.close_autosave();
        match openpt_engine::autosave::recover(&mut self.engine, left) {
            Ok(missing) => {
                if self.write_autosave() && self.autosave_dir.as_deref() == left.dir.parent() {
                    openpt_engine::autosave::discard(left);
                }
                self.ui.status = match missing.len() {
                    0 => format!("Recovered “{}”. Save it to keep the changes.", left.name),
                    n => format!("Recovered “{}”, but {n} audio file(s) are missing. Save it to keep the changes.", left.name),
                };
            }
            Err(e) => self.ui.status = format!("Couldn't recover “{}”: {e}", left.name),
        }
    }

    pub fn latest_autosave(&self) -> Option<std::path::PathBuf> {
        let dir = self.autosave_dir.as_ref()?;
        let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
        for d in std::fs::read_dir(dir).ok()?.flatten() {
            for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                let p = f.path();
                if p.extension().and_then(|x| x.to_str()) == Some("openpt")
                    && let Ok(m) = f.metadata().and_then(|m| m.modified())
                    && best.as_ref().is_none_or(|(t, _)| m > *t)
                {
                    best = Some((m, p));
                }
            }
        }
        best.map(|(_, p)| p)
    }

    fn meters_live(&self) -> bool {
        self.engine.transport.playing
            || (self.recorder.is_some() && self.engine.session().tracks.iter().any(|t| t.mixer.input_monitor || t.mixer.record_arm))
    }

    pub fn apply_audio_config(&mut self, cfg: openpt_playback::AudioConfig) -> Result<(), String> {
        if self.engine.transport.recording {
            return Err("stop recording before changing the audio device".into());
        }
        self.ui.audio = cfg;
        let at = self.position();
        if let Some(p) = &self.player {
            p.stop();
            p.close_editors();
        }
        self.recorder = None;
        self.recorder_failed = false;
        self.player = None;
        openpt_playback::devices::release_asio();
        let player = openpt_playback::Player::with_config_queued(self.engine.session_arc(), &self.ui.audio);
        player.locate(at);
        self.player = Some(player);
        self.sync_midi_devices();
        Ok(())
    }

    fn follow_session_rate(&mut self) {
        let sr = self.engine.session().sample_rate.hz();
        if sr == self.last_session_rate {
            return;
        }
        let first = self.last_session_rate == 0;
        self.last_session_rate = sr;
        if first && self.engine.session().tracks.is_empty() {
            return;
        }
        let mismatch = self.player.as_ref().is_some_and(|p| !p.silent && p.device_rate != sr);
        if !mismatch || self.engine.transport.recording {
            return;
        }
        let cfg = openpt_playback::AudioConfig { sample_rate: Some(sr), ..self.ui.audio.clone() };
        match self.apply_audio_config(cfg) {
            Ok(()) => self.last_rev = self.engine.revision,
            Err(e) => self.ui.status = e,
        }
    }

    pub fn sync_midi_devices(&mut self) {
        if let Some(player) = &self.player {
            let flags = &self.engine.session().edit.flags;
            let mut enabled: Vec<String> = flags.iter().filter_map(|f| f.strip_prefix("midi.input.").map(str::to_string)).collect();
            enabled.retain(|n| !self.ui.peripherals.iter().any(|c| c.kind != "none" && &c.input == n) && *n != self.ui.sync.mtc_in);
            if let Some(mm) = &mut self.midi_manager {
                mm.sync_enabled(&enabled);
            } else {
                let mut mm = openpt_playback::midi::MidiManager::new(player.midi_input_ring());
                mm.sync_enabled(&enabled);
                self.midi_manager = Some(mm);
            }
        }
    }

    fn ensure_input(&mut self) {
        if self.recorder.is_some() || self.recorder_failed || self.player.is_none() {
            return;
        }
        match openpt_playback::record::Recorder::open_with(&self.ui.audio) {
            Ok(r) => {
                if let Some(p) = &self.player {
                    p.set_input(std::sync::Arc::clone(&r.monitor));
                }
                self.recorder = Some(r);
            }
            Err(e) => {
                self.recorder_failed = true;
                self.ui.status = format!("No audio input: {e}");
            }
        }
    }

    fn watch_output(&mut self) {
        let Some(p) = &self.player else { return };
        let Some(trouble) = p.trouble() else { return };
        let name = p.device_name.clone();
        let (cause, then) = match trouble {
            OutputTrouble::Bug => (
                "the audio engine hit an internal error (see the log)".to_string(),
                "Use Reconnect audio device in Setup ▸ Playback Engine, or restart OpenPT.",
            ),
            OutputTrouble::Gone => {
                (format!("“{name}” was disconnected"), "Plug it back in, then use Reconnect audio device in Setup ▸ Playback Engine.")
            }
            OutputTrouble::Stalled => (format!("“{name}” stopped asking for audio"), "Use Reconnect audio device in Setup ▸ Playback Engine."),
        };
        let (recording, playing) = (self.engine.transport.recording, self.engine.transport.playing);
        if recording || playing {
            self.stop_play();
        }
        self.ui.status = if recording {
            format!("Recording stopped: {cause}. The take is kept up to there. {then}")
        } else if playing {
            format!("Playback stopped: {cause}. {then}")
        } else {
            format!("Audio output: {cause}. {then}")
        };
    }

    fn watch_input(&mut self) {
        if let Some(mr) = &mut self.midi_recorder {
            mr.poll(self.engine.session());
        }
        let recording = self.engine.transport.recording;
        if let Some(Trouble::Disk(what)) = self.printer.as_ref().and_then(openpt_playback::record::PrintRecorder::trouble) {
            self.stop_play();
            self.ui.status = format!("Recording stopped: {what}. The take is kept up to there. Check the disk, then record again.");
            return;
        }
        let Some(r) = &mut self.recorder else { return };
        let Some(trouble) = r.trouble() else {
            let lost = r.lost_ms();
            if recording && lost > self.lost_shown {
                self.lost_shown = lost;
                self.ui.status = format!("The disk is too slow: this take has lost {lost} ms of input so far.");
            }
            return;
        };
        if recording {
            self.stop_play();
        }
        let (what, then) = match trouble {
            Trouble::Device(what) => {
                self.recorder = None;
                self.recorder_failed = true;
                (what, "Reconnect it, then use Reconnect audio device in Setup ▸ Playback Engine.")
            }
            Trouble::Disk(what) => (what, "Check the disk, then record again."),
        };
        self.ui.status = if recording {
            format!("Recording stopped: {what}. The take is kept up to there. {then}")
        } else {
            format!("Audio input: {what}. {then}")
        };
    }

    pub fn reconnect_audio(&mut self) {
        if self.is_playing() || self.engine.transport.recording {
            self.stop_play();
        }
        if let Some(p) = &self.player {
            p.close_editors();
        }
        self.recorder = None;
        self.recorder_failed = false;
        self.player = None;
        openpt_playback::devices::release_asio();
        self.player = Some(Player::with_config_queued(self.engine.session_arc(), &self.ui.audio));
        self.sync_midi_devices();
    }

    fn finish_recording(&mut self) {
        self.engine.transport.recording = false;
        if let Some(p) = &self.player {
            p.set_recording(false);
        }
        let pos = self.position();
        let plan = self.take_plan.take();
        let first_capture = self.recorder.as_ref().and_then(openpt_playback::record::Recorder::first_capture_us);
        let anchor = self.player.as_ref().and_then(openpt_playback::Player::take_record_anchor);
        let aligned = !self.half_speed_take;
        let (audio_takes, mut problem) = self.recorder.as_mut().map(|r| r.finish()).unwrap_or_default();
        if std::mem::take(&mut self.half_speed_take) {
            for (_, path) in &audio_takes {
                if let Err(e) = openpt_engine::io::halve_take(path) {
                    problem = Some(format!("half-speed take not converted: {e}"));
                }
            }
        }
        let (print_start, (prints, lost)) = self.printer.take().map(|mut p| p.finish()).unwrap_or_default();
        if let Some(p) = &self.player {
            p.set_prints(Vec::new());
        }
        problem = problem.or(lost);
        let midi_takes = self.midi_recorder.take().map(|mut r| r.finish(self.engine.session(), pos)).unwrap_or_default();
        if std::mem::take(&mut self.discard_take) {
            self.punch = None;
            self.ui.status = t!("Take discarded").into();
            return;
        }
        let tracks = (audio_takes.len() + prints.len()).max(1);
        let plan = plan.unwrap_or_else(|| openpt_engine::io::Recording {
            start: self.record_start,
            pass: None,
            punch: self.punch,
            rate: 0,
            takes: Vec::new(),
            skip: 0,
        });
        let punch = self.punch;
        self.punch = None;
        self.autosaved_rev = 0;
        let mut audio_ids = Vec::new();
        if !audio_takes.is_empty() {
            let mut plan = plan.clone();
            let rate = self.engine.session().sample_rate.hz();
            let offset = self.ui.record_offset;
            (plan.start, plan.skip) = if aligned {
                openpt_engine::io::align_take(plan.start, anchor, first_capture, rate, offset)
            } else {
                openpt_engine::io::align_take(plan.start, None, None, rate, offset)
            };
            audio_ids = openpt_engine::io::place_recording(&mut self.engine, &plan, audio_takes);
        }
        if !prints.is_empty() {
            let at = print_start.unwrap_or(plan.start);
            let skip = (plan.start - at).max(0);
            let plan = openpt_engine::io::Recording { start: plan.start.max(at), skip, ..plan.clone() };
            audio_ids.extend(openpt_engine::io::place_recording(&mut self.engine, &plan, prints));
        }
        let mut midi_ids = Vec::new();
        if !midi_takes.is_empty() {
            let merge = self.engine.session().edit.flag("options.midi_merge");
            midi_ids = openpt_engine::io::place_midi_takes(&mut self.engine, midi_takes, punch, merge, plan.pass);
        }
        let total_clips = audio_ids.len() + midi_ids.len();
        self.ui.status = if plan.pass.is_some() {
            format!("Loop-recorded {} take(s)", audio_ids.len() / tracks)
        } else {
            format!("Recorded {} clip(s)", total_clips)
        };
        if let Some(p) = problem {
            log::warn!("recording: {p}");
            self.ui.status = format!("{} ({p})", self.ui.status);
        }
    }

    fn write_automation(&mut self, ctx: &egui::Context) {
        use openpt_model::AutomationMode as M;
        const PASS: &str = "automation_pass";
        let playing = self.is_playing();
        let may_write =
            playing && self.engine.session().tracks.iter().any(|t| matches!(t.mixer.automation_mode, M::Write | M::Touch | M::Latch | M::TouchLatch));
        self.engine.hold_merge(may_write.then_some(PASS));
        if !playing {
            self.param_touch.clear();
        }
        self.touch_moved_sends(may_write);
        if ctx.input(|i| i.pointer.any_down()) {
            self.hold_touched_sends();
        }
        self.send_touch.retain(|_, at| at.elapsed().as_secs() < 2);
        if !playing && self.touched.is_empty() {
            self.last_write_at = i64::MIN;
            return;
        }
        let pos = self.engine.transport.position;
        let step = self.engine.session().sample_rate.samples(0.02);
        if playing && !automation_step_due(pos, self.last_write_at, step) {
            return;
        }
        let from = std::mem::replace(&mut self.last_write_at, if playing { pos } else { i64::MIN });
        let dragging = ctx.input(|i| i.pointer.any_down());
        let fader_track = match &self.gesture {
            Some(Gesture::Fader { track, .. }) => Some(*track),
            _ => None,
        };
        let writes: Vec<(TrackId, f32)> = self
            .engine
            .session()
            .tracks
            .iter()
            .filter_map(|t| {
                let m = t.mixer.automation_mode;
                let touched_now = (dragging && fader_track == Some(t.id)) || self.by_hand(t.id, "volume", 300);
                let write = match m {
                    M::Write => true,
                    M::Touch => touched_now,
                    M::Latch | M::TouchLatch => touched_now || self.touched.contains(&t.id),
                    _ => false,
                };
                write.then_some((t.id, t.mixer.volume_db))
            })
            .collect();
        let params: Vec<(TrackId, String, f32)> = self
            .param_touch
            .iter()
            .filter(|((t, _), (_, at))| {
                self.engine.session().track(*t).is_some_and(|tr| match tr.mixer.automation_mode {
                    M::Write | M::Latch | M::TouchLatch => true,
                    M::Touch => at.elapsed() < std::time::Duration::from_millis(300),
                    _ => false,
                })
            })
            .map(|((t, lane), (v, _))| (*t, lane.clone(), *v))
            .collect();
        for (t, lane, v) in params {
            let mut point = serde_json::json!({"track": t.0, "param": lane, "at": pos, "value": v});
            if from != i64::MIN {
                point["from"] = from.into();
            }
            let _ = self.engine.execute_merged("automation.set_point", &point, PASS);
        }
        for (t, v) in writes {
            self.touched.insert(t);
            let mut point = serde_json::json!({"track": t.0, "param": "volume", "at": pos, "value": v});
            if from != i64::MIN {
                point["from"] = from.into();
            }
            let _ = self.engine.execute_merged("automation.set_point", &point, PASS);
        }
        if !playing {
            self.touched.clear();
            self.engine.end_merge();
        }
    }

    fn ara_requests(&mut self) {
        let rate = self.engine.session().sample_rate.as_f64();
        for r in openpt_mix::ara_requests() {
            let at = |t: f64| (t.max(0.0) * rate) as i64;
            let _ = match r {
                openpt_mix::AraRequest::Start => self.run("transport.play", json!({})),
                openpt_mix::AraRequest::Stop => self.run("transport.stop", json!({})),
                openpt_mix::AraRequest::Locate(t) => self.run("transport.locate", json!({"at": at(t)})),
                openpt_mix::AraRequest::Cycle(a, d) => self.run("edit.select", json!({"start": at(a), "end": at(a + d)})),
                openpt_mix::AraRequest::EnableCycle(on) => self.run("options.loop_playback", json!({"value": on})),
            };
        }
    }

    fn follow_selection_while_playing(&mut self, ctx: &egui::Context) {
        if !self.engine.transport.playing || self.engine.transport.recording {
            self.play_sel = None;
            return;
        }
        if ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let from = self.effective_play_selection();
        match self.play_sel {
            Some(was) if was != from => self.play_from_selection(),
            None => self.play_sel = Some(from),
            _ => {}
        }
    }

    fn effective_play_selection(&self) -> Range {
        let sel = self.engine.session().edit.selection;
        match self.grab_anchor {
            Some((clip_sel, before)) if clip_sel == sel => before,
            _ => sel,
        }
    }

    pub fn play_from_selection(&mut self) {
        self.play_sel = Some(self.effective_play_selection());
        let s = self.engine.session();
        let sel = s.edit.selection;
        let preroll = if s.edit.pre_post_roll { s.edit.pre_roll } else { 0 };
        let postroll = if s.edit.pre_post_roll { s.edit.post_roll } else { 0 };
        if s.edit.loop_playback && !sel.is_empty() {
            self.start_play(sel.start, None, Some(sel));
        } else if !sel.is_empty() {
            self.start_play((sel.start - preroll).max(0), Some(sel.end + postroll), None);
        } else {
            self.start_play((sel.start - preroll).max(0), None, None);
        }
    }

    fn handle_transport(&mut self, dt: f32) {
        let reqs: Vec<TransportRequest> = std::mem::take(&mut self.engine.transport_requests);
        for r in reqs {
            match r {
                TransportRequest::ResetSession => {
                    if let Some(p) = &self.player {
                        p.stop();
                        p.set_recording(false);
                        p.set_speed(1.0);
                        p.locate(self.engine.transport.position);
                    }
                    self.sim = None;
                    self.recorder = None;
                    self.recorder_failed = false;
                    self.punch = None;
                    self.gesture = None;
                    self.touched.clear();
                    self.last_write_at = i64::MIN;
                    self.edit_layout.follow_hold = false;
                    self.meters.clear();
                    self.main_meter = MeterDisplay::default();
                }
                TransportRequest::Play => {
                    if !self.is_playing() {
                        self.play_from_selection();
                    }
                }
                TransportRequest::Stop | TransportRequest::Pause => self.stop_play(),
                TransportRequest::TogglePlay => {
                    if self.is_playing() {
                        self.stop_play();
                    } else {
                        self.play_from_selection();
                    }
                }
                TransportRequest::Record => {
                    if self.engine.transport.recording {
                        self.stop_play();
                    } else {
                        self.start_recording();
                    }
                }
                TransportRequest::Locate(at) => {
                    if self.is_playing() {
                        if let Some(p) = &self.player {
                            p.locate(at);
                        }
                        if let Some(sim) = &mut self.sim {
                            sim.0 = at;
                        }
                        self.last_write_at = i64::MIN;
                    }
                    self.engine.transport.position = at;
                }
                TransportRequest::PlaySelection => {
                    let sel = self.engine.session().edit.selection;
                    self.start_play(sel.start, Some(sel.end.max(sel.start + 1)), None);
                }
                TransportRequest::HalfSpeed => {
                    if let Some(p) = &self.player {
                        p.set_speed(0.5);
                    }
                    self.play_from_selection();
                }
                TransportRequest::HalfSpeedRecord => {
                    if self.engine.transport.recording {
                        self.stop_play();
                    } else {
                        if let Some(p) = &self.player {
                            p.set_speed(0.5);
                        }
                        self.half_speed_take = true;
                        self.start_recording();
                    }
                }
                TransportRequest::Shuttle(milli) => self.shuttle(milli),
                TransportRequest::LoopSelection => {
                    let sel = self.engine.session().edit.selection;
                    let end = sel.end.max(sel.start + 1);
                    self.start_play(sel.start, None, Some(Range::new(sel.start, end)));
                }
                TransportRequest::Scrub(at) => self.engine.transport.position = at,
                TransportRequest::AllNotesOff => {
                    if let Some(p) = &self.player {
                        p.panic_all_notes_off();
                    }
                }
            }
        }
        if let Some(v) = self.shuttle_back {
            let sr = self.engine.session().sample_rate.as_f64();
            let at = (self.engine.transport.position as f64 - f64::from(dt) * v * sr).max(0.0) as i64;
            let _ = self.engine.execute("transport.locate", &json!({"at": at}));
            self.engine.transport.position = at;
            if at == 0 {
                self.shuttle_back = None;
            }
        }
        if let Some(p) = &self.player {
            let playing = p.is_playing();
            let ended = self.engine.transport.playing && !playing;
            if ended {
                p.set_speed(1.0);
            }
            if self.engine.transport.playing {
                self.engine.transport.position = p.position();
            }
            let now = self.last_frame.unwrap_or_default();
            let meter_interval = if self.ui.window == MainWindow::Mix { 1.0 / 60.0 } else { 1.0 / 20.0 };
            if now - self.last_meter_poll >= meter_interval {
                p.copy_meters(&mut self.meter_snapshot);
                self.last_meter_poll = now;
            }
            let snap = &self.meter_snapshot;
            let b = Ballistics::from_prefs(&self.ui);
            for (_, d) in self.meters.iter_mut().filter(|(id, _)| !snap.tracks.contains_key(*id)) {
                feed_meter(d, [0.0, 0.0], [0.0, 0.0], 0.0, dt, &b);
            }
            for (id, m) in &snap.tracks {
                let d = self.meters.entry(*id).or_default();
                feed_meter(d, m.peak, m.rms, m.gain_reduction_db, dt, &b);
                d.heat = m.heat_peak.max(d.heat * 10f32.powf(-b.decay_db_s * dt / 20.0));
                if m.plugin_failures.count != d.plugin_failures {
                    d.plugin_failures = m.plugin_failures.count;
                    if let Some(msg) = failed_plugin_status(self.engine.session(), *id, m.plugin_failures.last) {
                        self.ui.status = msg;
                    }
                }
            }
            let main = snap.main.peak;
            feed_meter(&mut self.main_meter, main, snap.main.rms, 0.0, dt, &b);
            if ended {
                self.stop_play();
            }
        } else if let Some((pos, end, looped)) = &mut self.sim {
            let sr = self.engine.session().sample_rate.as_f64();
            *pos += (f64::from(dt) * sr) as i64;
            if let Some(l) = looped
                && *pos >= l.end
            {
                *pos = l.start;
            }
            let stop = end.is_some_and(|e| *pos >= e);
            self.engine.transport.position = *pos;
            if stop {
                self.stop_play();
            }
        }
        if !self.meters_live() {
            for d in self.meters.values_mut() {
                feed_meter(d, [0.0, 0.0], [0.0, 0.0], 0.0, dt, &Ballistics::from_prefs(&self.ui));
            }
            feed_meter(&mut self.main_meter, [0.0, 0.0], [0.0, 0.0], 0.0, dt, &Ballistics::from_prefs(&self.ui));
        }
    }

    pub fn logic(&mut self, ctx: &egui::Context) {
        let _prof = crate::prof::scope("logic");
        self.engine.history_limit = self.ui.undo_levels.clamp(1, 10_000);
        openpt_midi::set_middle_c(match self.ui.note_names.as_str() {
            "c4" => openpt_midi::MiddleC::C4,
            "number" => openpt_midi::MiddleC::Number,
            _ => openpt_midi::MiddleC::C3,
        });
        if ctx.current_pass_index() > 0 {
            return;
        }
        if !self.fonts_ready {
            if self.fonts_installed {
                self.fonts_ready = true;
            } else {
                fonts::install(ctx);
                self.fonts_installed = true;
                ctx.request_repaint();
            }
        }
        self.notice_crashed_plugins();
        widgets::set_meter_kind(&self.ui.meter_type);
        let light = theme::wants_light(ctx, self.ui.theme);
        if self.theme_applied != Some(light) || theme::is_light() != light {
            theme::apply(ctx, light);
            self.theme_applied = Some(light);
        }
        let now = ctx.input(|i| i.time);
        let dt = self.last_frame.replace(now).map_or(1.0 / 60.0, |t| (now - t) as f32).clamp(0.0, 0.25);
        self.frame_ms = self.frame_ms * 0.9 + dt * 1000.0 * 0.1;
        control::drain(self, ctx);
        i18n::set_language(if self.ui.language.is_empty() { i18n::default_language() } else { &self.ui.language });
        peripherals::run(self, ctx);
        sync::run(self, ctx);
        midi_learn::run(self, ctx);
        self.follow_selection_while_playing(ctx);
        self.ara_requests();
        self.notice_ara_edits();
        self.note_recent_session();
        self.apply_editor_edits();
        let press = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::PointerButton { pressed: true, modifiers, .. } => Some(*modifiers | i.modifiers),
                _ => None,
            })
        });
        if let Some(m) = press {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("press_modifiers"), m));
        }
        self.sync_editor_headers(ctx);
        bounce::step(self, ctx);
        bounce::step_realtime(self, ctx);
        bounce::step_live_commit(self, ctx);
        let clips = &self.engine.session().edit.selected_clips;
        if self.ara_selection.as_ref() != Some(clips) {
            openpt_mix::ara_select_clips(clips);
            self.ara_selection = Some(clips.clone());
        }
        if !ctx.input(|i| i.pointer.any_down()) {
            if matches!(self.gesture, Some(Gesture::Fader { .. })) {
                self.gesture = None;
            }
            if !ctx.egui_wants_keyboard_input() && self.touched.is_empty() {
                self.engine.end_merge();
            }
        }
        self.watch_output();
        self.watch_input();
        self.log_late_blocks();
        self.handle_transport(dt);
        self.sync_automated_params();
        self.follow_session_rate();
        if self.engine.revision != self.last_rev {
            self.last_rev = self.engine.revision;
            if let Some(p) = &self.player {
                p.queue_session(self.engine.session_arc());
            }
        }
        self.plugin_load = self.player.as_ref().and_then(|p| p.pump_session(std::time::Duration::from_millis(40)));
        if self.fonts_ready {
            progress::plugin_load(self, ctx);
            progress::plugin_scan(ctx);
        }
        self.autosave_changes();
        self.write_automation(ctx);
        self.autosave(ctx);
        if self.recorder.is_none()
            && !self.recorder_failed
            && self.engine.session().tracks.iter().any(|t| {
                t.mixer.input_monitor
                    || t.mixer.record_arm
                    || (t.kind == openpt_model::TrackKind::Aux && !t.inactive && matches!(t.mixer.input, openpt_model::Route::Hardware(_)))
            })
        {
            self.ensure_input();
        }
        static WAKER: std::sync::Once = std::sync::Once::new();
        WAKER.call_once(|| {
            let c = ctx.clone();
            openpt_vst3_host::set_ui_waker(move || c.request_repaint());
        });
        let editors = self.player.as_ref().is_some_and(Player::any_editor_open);
        ctx.request_repaint_after_secs(if editors { 0.03 } else { 1.0 } + ctx.input(|i| i.predicted_dt));
        control::collect_screenshots(self, ctx);
    }

    pub fn raw_input_hook(&mut self, raw: &mut egui::RawInput) {
        if !self.synthetic.is_empty() {
            self.synthetic_grace = 6;
        }
        if self.synthetic_grace > 0 {
            self.synthetic_grace -= 1;
            raw.events.retain(|e| {
                !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::PointerGone | egui::Event::MouseMoved(_))
            });
        }
        let Some(first) = self.synthetic.first().cloned() else { return };
        let take = match first {
            egui::Event::Key { pressed: true, .. } => {
                if matches!(self.synthetic.get(1), Some(egui::Event::Key { pressed: false, .. })) {
                    2
                } else {
                    1
                }
            }
            _ => 1,
        };
        let n = take.min(self.synthetic.len());
        let evs: Vec<egui::Event> = self.synthetic.drain(..n).collect();
        for e in &evs {
            if let egui::Event::PointerButton { pos, .. } | egui::Event::PointerMoved(pos) = e {
                raw.events.push(egui::Event::PointerMoved(*pos));
            }
        }
        raw.events.extend(evs);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        crate::prof::frame();
        let _prof = crate::prof::scope("ui_total");
        let ctx = ui.ctx().clone();
        ui.set_style(ctx.global_style());
        if !self.fonts_ready {
            ctx.request_repaint();
            return;
        }
        if self.arrange_request {
            self.arrange_request = false;
            ctx.memory_mut(|m| m.reset_areas());
        }
        shortcuts::handle(self, &ctx);
        self.sample_drop_targets.clear();
        if !self.native_menu_bar {
            menus::menu_bar(self, ui);
        }
        match if self.ui.mix_separate { MainWindow::Edit } else { self.ui.window } {
            MainWindow::Edit => {
                let _p = crate::prof::scope("edit_window");
                edit_window::show(self, ui)
            }
            MainWindow::Mix => mix_window::show(self, ui),
        }
        if self.ui.mix_separate {
            mix_window::show_separate(self, &ctx);
        }
        let _pw = crate::prof::scope("windows");
        panels::floating(self, &ctx);
        windows::show(self, &ctx);
        video_window::show(self, &ctx);
        ops_windows::show(self, &ctx);
        extra_windows::show(self, &ctx);
        recovery::show(self, &ctx);
        score_editor::show(self, &ctx);
        palette::show(self, &ctx);
        mix_window::pending_editor(self, &ctx);
        edit_window::io_mini_fader(self, &ctx);
        import_jobs::show(self, &ctx);
        dashboard::show(self, &ctx);
        windows::audio_welcome(self, &ctx);
        preferences::show(self, &ctx);
        peripherals::window(self, &ctx);
        midi_learn::popup(self, &ctx);
        #[cfg(not(target_arch = "wasm32"))]
        audio_to_midi::window(self, &ctx);
        dialogs::show(self, &ctx);
        if self.meters_live() {
            let editors = self.player.as_ref().is_some_and(Player::any_editor_open);
            let hz = if editors { 30 } else { 60 };
            ctx.request_repaint_after(std::time::Duration::from_millis(1000 / hz));
        } else if self.meters.values().any(|m| m.level[0] > 0.0001) {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        } else if !self.pending_shots.is_empty() || !self.synthetic.is_empty() {
            ctx.request_repaint();
        }
    }

    pub fn inspect(&self, ctx: &egui::Context) -> Value {
        let size = ctx.content_rect().size();
        json!({
            "ui": self.ui,
            "window_size": [size.x, size.y],
            "playing": self.is_playing(),
            "position": self.position(),
            "dialog": self.dialogs.open_name(),
            "frame_ms": self.frame_ms,
            "cpu_ms": self.cpu_ms,
            "profile": crate::prof::last(),
            "audio_device": self.player.as_ref().map(|p| p.device_name.clone()),
            "status": self.ui.status,
        })
    }
}

struct Ballistics {
    decay_db_s: f32,
    hold: f32,
    clip: f32,
}

impl Ballistics {
    fn from_prefs(ui: &UiState) -> Self {
        let secs = |s: &str| match s {
            "infinite" => f32::INFINITY,
            "none" => 0.0,
            _ => 3.0,
        };
        Ballistics { decay_db_s: ui.meter_decay_db_s.clamp(1.0, 300.0), hold: secs(&ui.meter_peak_hold), clip: secs(&ui.meter_clip_hold) }
    }
}

fn feed_meter(d: &mut MeterDisplay, peak: [f32; 2], rms: [f32; 2], gr: f32, dt: f32, b: &Ballistics) {
    let a = 1.0 - (-dt / 0.3).exp();
    for (s, r) in d.rms.iter_mut().zip(rms) {
        let r = if r.is_finite() { r } else { 0.0 };
        let p = *s * *s + a * (r * r - *s * *s);
        *s = if p < 1e-10 { 0.0 } else { p.sqrt() };
    }
    let fall = 10f32.powf(-b.decay_db_s * dt / 20.0);
    for c in 0..2 {
        let v = peak.get(c).copied().unwrap_or(0.0);
        let lvl = d.level.get(c).copied().unwrap_or(0.0);
        let nv = if v >= lvl { v } else { (lvl * fall).max(v) };
        if let Some(x) = d.level.get_mut(c) {
            *x = if nv < 1e-5 { 0.0 } else { nv };
        }
        if v >= d.hold.get(c).copied().unwrap_or(0.0) {
            if let Some(h) = d.hold.get_mut(c) {
                *h = v;
            }
            d.hold_age = 0.0;
        }
        if v >= 1.0 && b.clip > 0.0 {
            d.clip = true;
            d.clip_age = 0.0;
        }
    }
    d.hold_age += dt;
    if d.hold_age > b.hold {
        d.hold = d.level;
    }
    d.clip_age += dt;
    if d.clip_age > b.clip {
        d.clip = false;
    }
    d.gr = if gr > d.gr { gr } else { d.gr * fall };
}

fn failed_plugin_status(s: &openpt_model::Session, track: TrackId, slot: usize) -> Option<String> {
    let t = s.track(track)?;
    let ins = if slot == openpt_mix::INSTRUMENT_SLOT { t.instrument.as_ref() } else { t.mixer.inserts.get(slot)?.as_ref() }?;
    let name = crate::mix_window::plugin_info(&ins.plugin).map_or(ins.plugin.as_str(), |p| p.name);
    Some(format!("{name} on {} put out invalid audio, so it is bypassed until playback stops or starts again.", t.name))
}

#[cfg(test)]
mod tests {
    use super::{Services, SoundApp, automation_step_due};
    use serde_json::json;

    #[test]
    fn new_session_stops_playback_and_the_old_clock() {
        for (command, params) in [
            ("session.new", json!({"name": "New project", "sample_rate": 96_000})),
            ("session.new", json!({"template": "demo"})),
            ("session.close", json!({})),
        ] {
            let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
            app.run("transport.play", json!({"from": 48_000})).unwrap();
            app.handle_transport(0.25);
            assert!(app.is_playing());
            assert!(app.position() > 48_000);
            app.run(command, params).unwrap();
            let insertion = app.engine.session().edit.selection.start;
            app.handle_transport(0.25);
            assert!(!app.is_playing(), "{command}");
            assert_eq!(app.position(), insertion, "{command}");
            assert_eq!(app.engine.transport.position, insertion, "{command}");
            app.handle_transport(0.25);
            assert_eq!(app.engine.transport.position, insertion, "the old clock must stay stopped");
            app.run("transport.play", json!({})).unwrap();
            app.handle_transport(0.25);
            assert!(app.is_playing());
            assert_eq!(app.position(), insertion + i64::from(app.engine.session().sample_rate.hz()) / 4);
        }
    }

    #[test]
    fn the_status_names_a_plugin_the_engine_took_out() {
        use openpt_model::{ChannelFormat, Insert, TrackKind};
        let mut s = openpt_model::Session::default();
        let t = s.add_track(TrackKind::Audio, ChannelFormat::Mono, Some("Vox"));
        s.track_mut(t).unwrap().mixer.inserts[3] = Some(Insert::new("gain"));
        let msg = super::failed_plugin_status(&s, t, 3).unwrap();
        assert!(msg.starts_with("Gain on Vox put out invalid audio"), "{msg}");
        assert_eq!(super::failed_plugin_status(&s, t, 0), None);
        assert_eq!(super::failed_plugin_status(&s, t, openpt_mix::INSTRUMENT_SLOT), None);
    }

    #[test]
    fn new_session_cancels_play_queued_before_the_next_frame() {
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        app.run("transport.play", json!({})).unwrap();
        app.run("session.new", json!({})).unwrap();
        app.handle_transport(0.25);
        assert!(!app.is_playing());
        assert_eq!(app.engine.transport.position, 0);
    }

    #[test]
    fn record_with_nothing_armed_says_what_to_do() {
        let mut app = SoundApp::new(openpt_engine::Engine::default(), None, Services::default());
        app.run("transport.record", json!({})).unwrap();
        app.handle_transport(0.25);
        assert!(!app.is_playing() && !app.engine.transport.recording);
        assert!(app.record_hint().is_some_and(|why| why.contains("Track › New")), "{:?}", app.record_hint());

        app.run("track.new", json!({"count": 1, "format": "mono"})).unwrap();
        app.run("transport.record", json!({})).unwrap();
        app.handle_transport(0.25);
        assert!(app.record_hint().is_some_and(|why| why.contains("R button")), "{:?}", app.record_hint());
        assert_eq!(Some(app.ui.status.as_str()), app.record_hint());
        app.last_frame = Some(5.0);
        assert_eq!(app.record_hint(), None, "the hint shows for a few seconds");

        app.last_frame = None;
        app.run("transport.record", json!({})).unwrap();
        app.handle_transport(0.25);
        app.run("mix.record_arm", json!({})).unwrap();
        assert_eq!(app.record_hint(), None, "arming a track answers the hint");
    }

    #[test]
    fn a_hidden_window_still_autosaves() {
        let dir = std::env::temp_dir().join(format!("openpt-hidden-autosave-{}", std::process::id()));
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        app.autosave_dir = Some(dir.clone());
        app.run("track.new", json!({"count": 1, "format": "mono"})).unwrap();
        app.last_autosave = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(121));
        let hidden = egui::ViewportInfo { minimized: Some(true), ..Default::default() };
        let raw = egui::RawInput { viewports: [(egui::ViewportId::ROOT, hidden)].into_iter().collect(), ..Default::default() };
        let _ = egui::Context::default().run_logic(&raw, |ctx| app.logic(ctx));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.latest_autosave().is_none() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(app.latest_autosave().is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn session_reset_does_not_apply_old_stop_edits_to_the_new_session() {
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        app.run("transport.play", json!({"from": 48_000})).unwrap();
        app.handle_transport(0.25);
        let mut session = openpt_model::Session::default();
        session.edit.selection = openpt_time::Range::new(12_000, 24_000);
        session.edit.insertion_follows_playback = true;
        session.edit.scrolling = "after_playback".into();
        let selection = session.edit.selection;
        app.engine.replace_session(session);
        app.handle_transport(0.25);
        assert!(!app.is_playing());
        assert_eq!(app.engine.session().edit.selection, selection);
        assert_eq!(app.position(), selection.start);
        assert_eq!(app.engine.session().edit.zoom.scroll, 0);
        assert!(!app.engine.is_dirty());
    }

    #[test]
    fn clear_all_clip_indicators_clears_every_meter() {
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        let kick = app.engine.session().track_by_name("Kick").unwrap().id;
        app.meters.entry(kick).or_default().clip = true;
        app.main_meter.clip = true;
        app.run("track.clear_clip_indicators", json!({})).unwrap();
        assert!(!app.meters[&kick].clip && !app.main_meter.clip);
    }

    #[test]
    fn automation_first_pass_after_start_is_due_without_overflow() {
        assert!(automation_step_due(0, i64::MIN, 960));
        assert!(automation_step_due(48_000, i64::MIN, 960));
    }

    #[test]
    fn automation_write_throttles_to_step() {
        assert!(!automation_step_due(1_000, 900, 960));
        assert!(automation_step_due(2_000, 900, 960));
    }

    #[test]
    fn automation_write_fires_after_loop_wrap() {
        assert!(automation_step_due(0, 1_000_000, 960));
    }

    #[test]
    fn a_write_pass_replaces_the_automation_it_plays_over() {
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        let fader = app.engine.session().track_by_name("Kick").unwrap().mixer.volume_db;
        let q = i64::from(app.engine.session().sample_rate.hz()) / 4;
        for at in (0..12 * q).step_by(usize::try_from(q / 25).unwrap()) {
            app.run("automation.set_point", json!({"track": "Kick", "at": at, "value": -30.0})).unwrap();
        }
        app.run("mix.automation_mode", json!({"tracks": ["Kick"], "mode": "write"})).unwrap();
        app.run("transport.locate", json!({"at": 0})).unwrap();
        app.run("transport.play", json!({})).unwrap();
        let ctx = egui::Context::default();
        let pass = |app: &mut SoundApp| {
            app.handle_transport(0.25);
            app.write_automation(&ctx);
        };
        pass(&mut app);
        pass(&mut app);
        app.run("transport.locate", json!({"at": 4 * q})).unwrap();
        pass(&mut app);
        app.run("edit.select", json!({"tracks": ["Kick"], "start": 7 * q, "end": 11 * q})).unwrap();
        app.run("transport.play_selection", json!({})).unwrap();
        pass(&mut app);
        app.handle_transport(0.25);
        app.run("transport.stop", json!({})).unwrap();
        app.handle_transport(0.0);
        app.write_automation(&ctx);
        let lane = app.engine.session().track_by_name("Kick").unwrap().lane(&openpt_model::AutoParam::Volume).unwrap();
        let values = |from, to| lane.points.iter().filter(|p| (from..=to).contains(&p.at)).map(|p| p.value).collect::<Vec<_>>();
        assert_eq!(values(q, 2 * q), [fader; 2]);
        assert_eq!(lane.value_at(3 * q, 0.0), -30.0);
        assert_eq!(lane.value_at(6 * q, 0.0), -30.0);
        assert_eq!(values(8 * q, 9 * q), [fader; 2]);
        assert_eq!(lane.value_at(10 * q, 0.0), -30.0);
    }

    #[test]
    fn a_panel_follows_its_automation_until_it_is_touched() {
        use openpt_model::{AutoParam, AutomationMode};
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        let kick = app.engine.session().track_by_name("Kick").unwrap().id;
        let param = AutoParam::Plugin { slot: 0, param: "input_gain".into() };
        let tr = app.engine.session_mut().track_mut(kick).unwrap();
        tr.mixer.automation_mode = AutomationMode::Read;
        tr.lane_mut(&param).set_point(0, -6.0);
        tr.lane_mut(&param).set_point(1000, 6.0);
        app.engine.transport.position = 500;
        let v = app.automated_values(kick, 0);
        assert_eq!(v.len(), 1);
        assert!(v[0].1.abs() < 0.01, "{v:?}");
        app.touch_param(kick, 0, "input_gain", 3.0);
        assert!(app.automated_values(kick, 0).is_empty(), "a control being moved by hand is left alone");
        app.editor_touch.clear();
        app.engine.session_mut().track_mut(kick).unwrap().mixer.automation_mode = AutomationMode::Off;
        assert!(app.automated_values(kick, 0).is_empty());
    }

    #[test]
    fn sends_and_bypass_show_their_automation() {
        use openpt_model::{AutoParam, AutomationMode, BYPASS_PARAM};
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        let kick = app.engine.session().track_by_name("Kick").unwrap().id;
        app.run("mix.send", json!({"track": "Kick", "slot": 1, "bus": "Verb", "level_db": -10.0})).unwrap();
        app.run("mix.insert_bypass", json!({"track": "Kick", "slot": 0, "value": false})).unwrap();
        let bypass = AutoParam::Plugin { slot: 0, param: BYPASS_PARAM.into() };
        let tr = app.engine.session_mut().track_mut(kick).unwrap();
        tr.mixer.automation_mode = AutomationMode::Latch;
        for (param, from, to) in
            [(&AutoParam::SendLevel(1), -30.0, 0.0), (&AutoParam::SendMute(1), 0.0, 1.0), (&bypass, 0.0, 1.0), (&AutoParam::Mute, 0.0, 1.0)]
        {
            tr.lane_mut(param).set_point(0, from);
            tr.lane_mut(param).set_point(1000, to);
        }
        let shown = |app: &SoundApp| {
            let tr = app.engine.session().track(kick).unwrap();
            app.shown_send(tr, 1, tr.mixer.sends[1].as_ref().unwrap())
        };
        app.engine.transport.playing = true;
        app.engine.transport.position = 0;
        assert_eq!((shown(&app).level_db, shown(&app).mute, app.shown_bypass(kick, 0)), (-30.0, false, false));
        app.engine.transport.position = 2000;
        assert_eq!((shown(&app).level_db, shown(&app).mute, app.shown_bypass(kick, 0)), (0.0, true, true));
        assert!(openpt_mix::muted_at(app.engine.session().track(kick).unwrap(), app.position()));

        let ctx = egui::Context::default();
        app.write_automation(&ctx);
        app.run("mix.send_level", json!({"track": "Kick", "slot": 1, "db": -5.0})).unwrap();
        app.toggle_bypass(kick, 0);
        app.engine.transport.position = 4000;
        app.write_automation(&ctx);
        assert_eq!(shown(&app).level_db, -5.0, "a send being moved shows the hand");
        app.send_touch.clear();
        assert_eq!(shown(&app).level_db, -5.0, "and Latch wrote it");
        assert!(!app.shown_bypass(kick, 0), "a click on an automated bypass turns it off and writes it");

        app.engine.session_mut().track_mut(kick).unwrap().mixer.automation_mode = AutomationMode::Off;
        app.engine.transport.position = 2000;
        assert!(!app.shown_bypass(kick, 0) && !shown(&app).mute);
    }

    #[test]
    fn a_bypass_lane_wins_over_the_button_and_pan_mute_and_volume_are_written() {
        use openpt_model::{AutoParam, AutomationMode, BYPASS_PARAM};
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        let kick = app.engine.session().track_by_name("Kick").unwrap().id;
        app.run("mix.insert_bypass", json!({"track": "Kick", "slot": 0, "value": true})).unwrap();
        let tr = app.engine.session_mut().track_mut(kick).unwrap();
        tr.mixer.automation_mode = AutomationMode::Read;
        tr.lane_mut(&AutoParam::Plugin { slot: 0, param: BYPASS_PARAM.into() }).set_point(0, 0.0);
        tr.lane_mut(&AutoParam::Pan(0)).set_point(0, -1.0);
        assert!(!app.shown_bypass(kick, 0), "the lane says active, so the plug-in plays");
        app.engine.session_mut().track_mut(kick).unwrap().mixer.automation_mode = AutomationMode::Off;
        assert!(app.shown_bypass(kick, 0), "lanes off: the button again");

        app.engine.session_mut().track_mut(kick).unwrap().mixer.automation_mode = AutomationMode::Latch;
        app.engine.transport.playing = true;
        app.engine.transport.position = 0;
        let ctx = egui::Context::default();
        app.write_automation(&ctx);
        app.run("mix.pan", json!({"track": kick.0, "pan": 0.5})).unwrap();
        app.touch_lane(kick, "pan".into(), 0.5);
        app.touch_lane(kick, "mute".into(), 1.0);
        app.run("mix.volume", json!({"track": kick.0, "db": -7.0})).unwrap();
        app.touch_lane(kick, "volume".into(), -7.0);
        app.engine.transport.position = 4000;
        app.write_automation(&ctx);
        app.send_touch.clear();
        let tr = app.engine.session().track(kick).unwrap();
        assert_eq!(app.shown_pan(tr, 0), 0.5);
        assert_eq!(tr.lane(&AutoParam::Mute).unwrap().value_at(4000, 0.0), 1.0);
        assert_eq!(tr.lane(&AutoParam::Volume).unwrap().value_at(4000, 0.0), -7.0);
    }

    #[test]
    fn automating_a_parameter_enables_it_and_shows_its_lane() {
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        let kick = app.engine.session().track_by_name("Kick").unwrap().id;
        app.automate_param(kick, 0, "input_gain");
        let tr = app.engine.session().track(kick).unwrap();
        assert_eq!(tr.view, "plugin:a:input_gain");
        assert!(app.automation_enabled(kick, 0, "input_gain"));
    }

    #[test]
    fn a_plugin_control_moved_in_latch_is_written_as_automation() {
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        let kick = app.engine.session().track_by_name("Kick").unwrap().id;
        app.run("mix.automation_mode", json!({"tracks": ["Kick"], "mode": "latch"})).unwrap();
        app.run("transport.play", json!({})).unwrap();
        let ctx = egui::Context::default();
        app.handle_transport(0.1);
        app.touch_param(kick, 0, "input_gain", 3.0);
        assert!(app.param_touch.is_empty(), "not enabled for automation yet: nothing to write");
        app.run("mix.insert_automation", json!({"track": "Kick", "slot": 0, "params": ["input_gain"]})).unwrap();
        app.touch_param(kick, 0, "input_gain", 3.0);
        for _ in 0..3 {
            app.handle_transport(0.1);
            app.write_automation(&ctx);
        }
        app.run("transport.stop", json!({})).unwrap();
        let param = openpt_model::AutoParam::parse("plugin:a:input_gain").unwrap();
        let lane = app.engine.session().track(kick).unwrap().lane(&param).expect("a lane for the moved control");
        assert!(lane.points.len() >= 2 && lane.points.iter().all(|p| p.value == 3.0), "{:?}", lane.points);
    }

    #[test]
    fn a_pass_and_the_fader_ride_driving_it_are_one_undo_step() {
        let mut app = SoundApp::new(openpt_engine::demo::demo_engine(), None, Services::default());
        let kick = app.engine.session().track_by_name("Kick").unwrap().id;
        app.run("mix.automation_mode", json!({"tracks": ["Kick"], "mode": "write"})).unwrap();
        app.run("transport.play", json!({})).unwrap();
        let steps = app.engine.undo_history().len();
        let ctx = egui::Context::default();
        for frame in 0..60 {
            app.handle_transport(1.0 / 60.0);
            app.write_automation(&ctx);
            let db = -10.0 + frame as f32 / 10.0;
            app.engine.execute_merged("mix.volume", &json!({"track": kick.0, "db": db}), &format!("fader:{}", kick.0)).unwrap();
        }
        app.run("transport.stop", json!({})).unwrap();
        app.handle_transport(0.0);
        app.write_automation(&ctx);
        assert_eq!(app.engine.undo_history().len(), steps + 1);
    }

    #[test]
    fn preferences_saved_before_the_window_was_remembered_keep_full_scale() {
        let ui: super::UiState = serde_json::from_value(json!({"show_transport": true})).unwrap();
        assert_eq!((ui.window_size, ui.window_maximized, ui.ui_scale), ([1600.0, 1000.0], true, 1.0));
    }

    #[test]
    fn a_window_bigger_than_its_screen_opens_maximized() {
        let maximizes = |w: f32, frames: usize| {
            let ctx = egui::Context::default();
            let info = egui::ViewportInfo {
                inner_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, 1000.0))),
                monitor_size: Some(egui::vec2(1728.0, 1117.0)),
                ..Default::default()
            };
            let mut maximized = false;
            for _ in 0..frames {
                let raw = egui::RawInput { viewports: [(egui::ViewportId::ROOT, info.clone())].into_iter().collect(), ..Default::default() };
                let mut out = ctx.run_ui(raw, |ui| super::fit_window_to_screen(ui.ctx()));
                out.textures_delta.clear();
                maximized = out.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Maximized(true));
            }
            maximized
        };
        assert!(maximizes(2400.0, 1));
        assert!(!maximizes(1600.0, 1));
        assert!(!maximizes(2400.0, 2));
    }

    #[test]
    fn clicking_elsewhere_while_looping_plays_on_from_there() {
        use serde_json::json;
        let engine = openpt_engine::Engine::default();
        let mut app = super::SoundApp::new(engine, None, super::Services::default());
        let ctx = egui::Context::default();
        app.engine.execute("edit.select", &json!({"start": 0, "end": 48000})).unwrap();
        app.engine.execute("options.loop_playback", &json!({"value": true})).unwrap();
        app.play_from_selection();
        assert!(matches!(app.sim, Some((_, _, Some(_)))), "looping the selection");
        app.engine.execute("edit.select", &json!({"start": 200_000})).unwrap();
        app.follow_selection_while_playing(&ctx);
        assert!(matches!(app.sim, Some((200_000, None, None))), "{:?}", app.sim);
        app.engine.execute("edit.select", &json!({"start": 96_000, "end": 144_000})).unwrap();
        app.follow_selection_while_playing(&ctx);
        assert!(matches!(app.sim, Some((96_000, None, Some(r))) if r.start == 96_000 && r.end == 144_000), "{:?}", app.sim);
    }

    #[test]
    fn grabbing_a_clip_while_playing_does_not_restart_playback() {
        use serde_json::json;
        let engine = openpt_engine::Engine::default();
        let mut app = super::SoundApp::new(engine, None, super::Services::default());
        let ctx = egui::Context::default();
        app.engine.execute("edit.select", &json!({"start": 1000})).unwrap();
        app.play_from_selection();
        app.sim.as_mut().unwrap().0 = 30_000;
        let before = app.engine.session().edit.selection;
        app.engine.execute("edit.select", &json!({"start": 48_000, "end": 96_000})).unwrap();
        app.grab_anchor = Some((app.engine.session().edit.selection, before));
        app.follow_selection_while_playing(&ctx);
        assert_eq!(app.sim.map(|s| s.0), Some(30_000), "playback went on where it was");
    }

    #[test]
    fn ordinary_play_after_stop_is_full_speed() {
        use serde_json::json;
        let engine = openpt_engine::Engine::default();
        let player = openpt_playback::Player::new(engine.session_arc());
        let mut app = super::SoundApp::new(engine, Some(player), super::Services::default());
        app.engine.execute("edit.select", &json!({"start": 0, "end": 48000})).unwrap();
        app.engine.execute("options.loop_playback", &json!({"value": true})).unwrap();
        app.engine.execute("options.pre_post_roll", &json!({"value": false})).unwrap();
        let speed = |app: &super::SoundApp| app.player.as_ref().map(|p| p.speed()).unwrap_or(0.0);
        assert!((speed(&app) - 1.0).abs() < 1e-3);

        app.engine.execute("transport.half_speed", &json!({})).unwrap();
        app.handle_transport(1.0 / 60.0);
        assert!(app.is_playing());
        assert!((speed(&app) - 0.5).abs() < 1e-3, "half-speed playback");

        app.engine.execute("transport.stop", &json!({})).unwrap();
        app.handle_transport(1.0 / 60.0);
        assert!(!app.is_playing());
        assert!((speed(&app) - 1.0).abs() < 1e-3, "stop restores full speed");

        app.engine.execute("transport.play", &json!({})).unwrap();
        app.handle_transport(1.0 / 60.0);
        assert!(app.is_playing());
        assert!((speed(&app) - 1.0).abs() < 1e-3, "ordinary play stays at full speed");

        app.engine.execute("transport.stop", &json!({})).unwrap();
        app.handle_transport(1.0 / 60.0);
        app.engine.execute("options.loop_playback", &json!({"value": false})).unwrap();
        app.engine.execute("transport.half_speed", &json!({})).unwrap();
        app.handle_transport(1.0 / 60.0);
        assert!((speed(&app) - 0.5).abs() < 1e-3);
        app.player.as_ref().unwrap().stop();
        app.handle_transport(1.0 / 60.0);
        assert!(!app.is_playing());
        assert!((speed(&app) - 1.0).abs() < 1e-3, "a half-speed pass that ends on its own restores full speed");
    }
}
