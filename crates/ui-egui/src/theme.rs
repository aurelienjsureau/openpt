use egui::{Color32, FontFamily, FontId};
use std::sync::atomic::{AtomicBool, Ordering};

static LIGHT_THEME: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(crate) fn lock_test_palette() -> TestPaletteGuard {
    TestPaletteGuard::acquire()
}

#[cfg(test)]
pub(crate) struct TestPaletteGuard;

#[cfg(test)]
impl TestPaletteGuard {
    fn acquire() -> Self {
        palette_lock::acquire();
        Self
    }
}

#[cfg(test)]
impl Drop for TestPaletteGuard {
    fn drop(&mut self) {
        palette_lock::release();
    }
}

#[cfg(test)]
mod palette_lock {
    use std::cell::{Cell, RefCell};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    static PALETTE: Mutex<()> = Mutex::new(());

    thread_local! {
        static DEPTH: Cell<usize> = const { Cell::new(0) };
        static GUARD: RefCell<Option<MutexGuard<'static, ()>>> = const { RefCell::new(None) };
    }

    pub(super) fn acquire() {
        DEPTH.with(|depth| {
            if depth.get() == 0 {
                GUARD.with(|guard| *guard.borrow_mut() = Some(PALETTE.lock().unwrap_or_else(PoisonError::into_inner)));
            }
            depth.set(depth.get() + 1);
        });
    }

    pub(super) fn release() {
        DEPTH.with(|depth| {
            let left = depth.get().saturating_sub(1);
            depth.set(left);
            if left == 0 {
                GUARD.with(|guard| *guard.borrow_mut() = None);
            }
        });
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    System,
    Light,
    #[default]
    Dark,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Classic",
            Self::Dark => "Dark",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id().eq_ignore_ascii_case(s.trim()))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub window_bg: Color32,
    pub panel_bg: Color32,
    pub panel_bg2: Color32,
    pub toolbar_bg: Color32,
    pub toolbar_group: Color32,
    pub border: Color32,
    pub border_light: Color32,
    pub edge_light: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_dark: Color32,
    pub header_text: Color32,
    pub counter_bg: Color32,
    pub counter_text: Color32,
    pub counter_label: Color32,
    pub accent: Color32,
    pub accent_dark: Color32,
    pub mode_on: Color32,
    pub mode_on_text: Color32,
    pub mode_off_text: Color32,
    pub button: Color32,
    pub button_hi: Color32,
    pub button_border: Color32,
    pub name_field: Color32,
    pub name_field_sel: Color32,
    pub ruler_bg: Color32,
    pub ruler_label_bg: Color32,
    pub ruler_text: Color32,
    pub ruler_tick: Color32,
    pub tempo_ruler: Color32,
    pub meter_ruler: Color32,
    pub marker_ruler: Color32,
    pub playlist_bg: Color32,
    pub playlist_alt: Color32,
    pub grid_line: Color32,
    pub bar_line: Color32,
    pub selection: Color32,
    pub playhead: Color32,
    pub insertion: Color32,
    pub solo: Color32,
    pub mute: Color32,
    pub rec: Color32,
    pub input: Color32,
    pub auto_read: Color32,
    pub auto_write: Color32,
    pub auto_touch: Color32,
    pub auto_latch: Color32,
    pub meter_green: Color32,
    pub meter_yellow: Color32,
    pub meter_red: Color32,
    pub fader_track: Color32,
    pub strip_bg: Color32,
    pub strip_section: Color32,
    pub slot_bg: Color32,
    pub automation_line: Color32,
    pub menu_bar: Color32,
    pub group_border: Color32,
    pub mode_off: Color32,
    pub counter_off: Color32,
    pub counter_border: Color32,
    pub counter_rule: Color32,
    pub tool_bracket_off: Color32,
    pub row_selected: Color32,
    pub visible_dot: Color32,
    pub big_counter_bg: Color32,
    pub header_selected: Color32,
    pub strip_selected: Color32,
    pub marker_text: Color32,
    pub playlist_lane: Color32,
    pub universe_bg: Color32,
    pub universe_view: Color32,
    pub meter_bg: Color32,
    pub meter_clip_off: Color32,
    pub knob_bg: Color32,
    pub knob_ring: Color32,
    pub knob_pointer: Color32,
    pub section_label: Color32,
    pub slot_well: Color32,
    pub slot_empty: Color32,
    pub slot_face: [Color32; 2],
    pub slot_bypassed: [Color32; 2],
    pub slot_mark: Color32,
    pub dialog_bg: Color32,
    pub group_bg: Color32,
    pub group_header: Color32,
    pub field_bg: Color32,
    pub field_text: Color32,
    pub check: Color32,
    pub name_text: Color32,
    pub strip_text: Color32,
    pub strip_dim: Color32,
    pub strip_key: Color32,
    pub track_header: Color32,
    pub col_header: Color32,
    pub list_header: Color32,
    pub tab_bg: Color32,
    pub tab_on: Color32,
    pub name_sel_text: Color32,
    pub screen_dim: Color32,
    pub ruler_ink: Color32,
}

impl Tokens {
    pub const DARK: Tokens = Tokens {
        window_bg: Color32::from_rgb(36, 36, 36),
        panel_bg: Color32::from_rgb(47, 47, 47),
        panel_bg2: Color32::from_rgb(43, 43, 43),
        toolbar_bg: Color32::from_rgb(37, 37, 37),
        toolbar_group: Color32::from_rgb(30, 30, 30),
        border: Color32::from_rgb(14, 14, 14),
        border_light: Color32::from_rgb(64, 64, 66),
        edge_light: Color32::from_rgba_premultiplied(20, 20, 20, 20),
        text: Color32::from_rgb(216, 216, 216),
        text_dim: Color32::from_rgb(150, 150, 152),
        text_dark: Color32::from_rgb(16, 16, 16),
        header_text: Color32::from_rgb(207, 207, 207),
        counter_bg: Color32::from_rgb(0, 0, 0),
        counter_text: Color32::from_rgb(56, 209, 119),
        counter_label: Color32::from_rgb(200, 200, 200),
        accent: Color32::from_rgb(30, 110, 153),
        accent_dark: Color32::from_rgb(40, 92, 146),
        mode_on: Color32::from_rgb(56, 209, 119),
        mode_on_text: Color32::from_rgb(4, 26, 14),
        mode_off_text: Color32::from_rgb(50, 196, 111),
        button: Color32::from_rgb(60, 60, 60),
        button_hi: Color32::from_rgb(80, 80, 82),
        button_border: Color32::from_rgb(20, 20, 20),
        name_field: Color32::from_rgb(46, 46, 46),
        name_field_sel: Color32::from_rgb(210, 210, 210),
        ruler_bg: Color32::from_rgb(35, 35, 35),
        ruler_label_bg: Color32::from_rgb(35, 35, 35),
        ruler_text: Color32::from_rgb(207, 207, 207),
        ruler_tick: Color32::from_rgb(96, 96, 98),
        tempo_ruler: Color32::from_rgb(0, 100, 68),
        meter_ruler: Color32::from_rgb(0, 96, 116),
        marker_ruler: Color32::from_rgb(35, 35, 35),
        playlist_bg: Color32::from_rgb(78, 79, 76),
        playlist_alt: Color32::from_rgb(78, 79, 76),
        grid_line: Color32::from_rgb(66, 67, 64),
        bar_line: Color32::from_rgb(59, 60, 57),
        selection: Color32::from_rgba_premultiplied(51, 51, 51, 51),
        playhead: Color32::from_rgb(254, 0, 0),
        insertion: Color32::from_rgb(230, 230, 230),
        solo: Color32::from_rgb(222, 196, 52),
        mute: Color32::from_rgb(232, 148, 40),
        rec: Color32::from_rgb(214, 52, 46),
        input: Color32::from_rgb(70, 170, 90),
        auto_read: Color32::from_rgb(44, 190, 104),
        auto_write: Color32::from_rgb(220, 70, 60),
        auto_touch: Color32::from_rgb(230, 170, 50),
        auto_latch: Color32::from_rgb(160, 120, 220),
        meter_green: Color32::from_rgb(60, 200, 80),
        meter_yellow: Color32::from_rgb(230, 210, 60),
        meter_red: Color32::from_rgb(230, 50, 40),
        fader_track: Color32::from_rgb(12, 12, 12),
        strip_bg: Color32::from_rgb(42, 42, 42),
        strip_section: Color32::from_rgb(39, 39, 39),
        slot_bg: Color32::from_rgb(28, 28, 29),
        automation_line: Color32::from_rgb(186, 235, 108),
        menu_bar: Color32::from_rgb(20, 20, 20),
        group_border: Color32::from_rgb(8, 8, 8),
        mode_off: Color32::from_rgb(8, 30, 18),
        counter_off: Color32::from_rgb(8, 30, 18),
        counter_border: Color32::from_rgb(50, 50, 50),
        counter_rule: Color32::from_rgb(40, 40, 40),
        tool_bracket_off: Color32::from_rgb(64, 64, 66),
        row_selected: Color32::from_rgb(30, 110, 153),
        visible_dot: Color32::from_rgb(200, 200, 200),
        big_counter_bg: Color32::from_rgb(0, 0, 0),
        header_selected: Color32::from_rgb(46, 46, 46),
        strip_selected: Color32::from_rgb(42, 42, 42),
        marker_text: Color32::from_rgb(228, 228, 228),
        playlist_lane: Color32::from_rgb(78, 79, 76),
        universe_bg: Color32::from_rgb(30, 30, 30),
        universe_view: Color32::from_rgb(255, 255, 255),
        meter_bg: Color32::from_rgb(8, 8, 8),
        meter_clip_off: Color32::from_rgb(60, 20, 20),
        knob_bg: Color32::from_rgb(26, 26, 28),
        knob_ring: Color32::from_rgb(150, 150, 154),
        knob_pointer: Color32::from_rgb(230, 230, 230),
        section_label: Color32::from_rgb(222, 222, 222),
        slot_well: Color32::from_rgb(43, 43, 43),
        slot_empty: Color32::from_rgb(39, 39, 39),
        slot_face: [Color32::from_rgb(92, 92, 92), Color32::from_rgb(75, 75, 75)],
        slot_bypassed: [Color32::from_rgb(66, 96, 146), Color32::from_rgb(50, 76, 120)],
        slot_mark: Color32::from_rgb(159, 159, 159),
        dialog_bg: Color32::from_rgb(64, 64, 64),
        group_bg: Color32::from_rgb(72, 72, 72),
        group_header: Color32::from_rgb(56, 56, 56),
        field_bg: Color32::from_rgb(10, 10, 10),
        field_text: Color32::from_rgb(56, 209, 119),
        check: Color32::from_rgb(56, 209, 119),
        name_text: Color32::from_rgb(179, 179, 179),
        strip_text: Color32::from_rgb(216, 216, 216),
        strip_dim: Color32::from_rgb(150, 150, 152),
        strip_key: Color32::from_rgb(92, 92, 92),
        track_header: Color32::from_rgb(46, 46, 46),
        col_header: Color32::from_rgb(57, 57, 57),
        list_header: Color32::from_rgb(34, 34, 35),
        tab_bg: Color32::from_rgb(29, 29, 29),
        tab_on: Color32::from_rgb(48, 48, 48),
        name_sel_text: Color32::from_rgb(16, 16, 16),
        screen_dim: Color32::from_rgb(140, 140, 142),
        ruler_ink: Color32::from_rgb(94, 177, 142),
    };

    pub const LIGHT: Tokens = Tokens {
        window_bg: Color32::from_rgb(60, 60, 60),
        panel_bg: Color32::from_rgb(220, 220, 220),
        panel_bg2: Color32::from_rgb(191, 191, 191),
        toolbar_bg: Color32::from_rgb(183, 185, 186),
        toolbar_group: Color32::from_rgb(196, 198, 199),
        border: Color32::from_rgb(72, 72, 74),
        border_light: Color32::from_rgb(150, 153, 159),
        edge_light: Color32::from_rgba_premultiplied(150, 150, 150, 150),
        text: Color32::from_rgb(24, 25, 28),
        text_dim: Color32::from_rgb(68, 70, 76),
        text_dark: Color32::from_rgb(16, 17, 20),
        header_text: Color32::from_rgb(240, 240, 240),
        counter_bg: Color32::from_rgb(18, 25, 15),
        counter_text: Color32::from_rgb(149, 223, 17),
        counter_label: Color32::from_rgb(226, 230, 220),
        accent: Color32::from_rgb(84, 138, 198),
        accent_dark: Color32::from_rgb(43, 88, 145),
        mode_on: Color32::from_rgb(155, 223, 17),
        mode_on_text: Color32::from_rgb(20, 34, 4),
        mode_off_text: Color32::from_rgb(150, 196, 60),
        button: Color32::from_rgb(206, 206, 206),
        button_hi: Color32::from_rgb(222, 222, 222),
        button_border: Color32::from_rgb(70, 70, 70),
        name_field: Color32::from_rgb(46, 46, 46),
        name_field_sel: Color32::from_rgb(255, 255, 255),
        ruler_bg: Color32::from_rgb(66, 66, 66),
        ruler_label_bg: Color32::from_rgb(66, 66, 66),
        ruler_text: Color32::from_rgb(222, 222, 222),
        ruler_tick: Color32::from_rgb(140, 140, 140),
        tempo_ruler: Color32::from_rgb(149, 172, 96),
        meter_ruler: Color32::from_rgb(105, 132, 165),
        marker_ruler: Color32::from_rgb(66, 66, 66),
        playlist_bg: Color32::from_rgb(169, 171, 165),
        playlist_alt: Color32::from_rgb(169, 171, 165),
        grid_line: Color32::from_rgb(158, 160, 154),
        bar_line: Color32::from_rgb(146, 149, 142),
        selection: Color32::from_rgba_premultiplied(100, 145, 205, 90),
        playhead: Color32::from_rgb(210, 48, 42),
        insertion: Color32::from_rgb(35, 36, 40),
        solo: Color32::from_rgb(222, 196, 52),
        mute: Color32::from_rgb(232, 148, 40),
        rec: Color32::from_rgb(206, 48, 42),
        input: Color32::from_rgb(45, 126, 64),
        auto_read: Color32::from_rgb(52, 142, 68),
        auto_write: Color32::from_rgb(190, 50, 45),
        auto_touch: Color32::from_rgb(180, 122, 24),
        auto_latch: Color32::from_rgb(118, 80, 170),
        meter_green: Color32::from_rgb(60, 200, 80),
        meter_yellow: Color32::from_rgb(230, 210, 60),
        meter_red: Color32::from_rgb(230, 50, 40),
        fader_track: Color32::from_rgb(14, 14, 14),
        strip_bg: Color32::from_rgb(108, 108, 108),
        strip_section: Color32::from_rgb(39, 39, 39),
        slot_bg: Color32::from_rgb(61, 61, 61),
        automation_line: Color32::from_rgb(0, 0, 0),
        menu_bar: Color32::from_rgb(204, 206, 210),
        group_border: Color32::from_rgb(118, 121, 127),
        mode_off: Color32::from_rgb(42, 58, 21),
        counter_off: Color32::from_rgb(42, 58, 21),
        counter_border: Color32::from_rgb(60, 66, 56),
        counter_rule: Color32::from_rgb(48, 58, 42),
        tool_bracket_off: Color32::from_rgb(172, 175, 181),
        row_selected: Color32::from_rgb(146, 156, 173),
        visible_dot: Color32::from_rgb(86, 89, 96),
        big_counter_bg: Color32::from_rgb(18, 25, 15),
        header_selected: Color32::from_rgb(102, 102, 102),
        strip_selected: Color32::from_rgb(108, 108, 108),
        marker_text: Color32::from_rgb(16, 16, 18),
        playlist_lane: Color32::from_rgb(169, 171, 165),
        universe_bg: Color32::from_rgb(103, 103, 103),
        universe_view: Color32::from_rgb(255, 255, 255),
        meter_bg: Color32::from_rgb(20, 21, 16),
        meter_clip_off: Color32::from_rgb(92, 54, 54),
        knob_bg: Color32::from_rgb(232, 233, 236),
        knob_ring: Color32::from_rgb(116, 120, 128),
        knob_pointer: Color32::from_rgb(30, 32, 38),
        section_label: Color32::from_rgb(236, 236, 236),
        slot_well: Color32::from_rgb(39, 39, 39),
        slot_empty: Color32::from_rgb(68, 68, 68),
        slot_face: [Color32::from_rgb(196, 196, 196), Color32::from_rgb(176, 176, 176)],
        slot_bypassed: [Color32::from_rgb(190, 210, 240), Color32::from_rgb(160, 186, 228)],
        slot_mark: Color32::from_rgb(150, 150, 150),
        dialog_bg: Color32::from_rgb(214, 216, 220),
        group_bg: Color32::from_rgb(224, 226, 230),
        group_header: Color32::from_rgb(196, 199, 204),
        field_bg: Color32::from_rgb(250, 250, 250),
        field_text: Color32::from_rgb(18, 108, 40),
        check: Color32::from_rgb(30, 130, 50),
        name_text: Color32::from_rgb(240, 240, 240),
        strip_text: Color32::from_rgb(240, 240, 240),
        strip_dim: Color32::from_rgb(214, 214, 214),
        strip_key: Color32::from_rgb(128, 128, 128),
        track_header: Color32::from_rgb(102, 102, 102),
        col_header: Color32::from_rgb(79, 79, 79),
        list_header: Color32::from_rgb(81, 81, 81),
        tab_bg: Color32::from_rgb(153, 153, 153),
        tab_on: Color32::from_rgb(191, 191, 191),
        name_sel_text: Color32::from_rgb(22, 96, 235),
        screen_dim: Color32::from_rgb(150, 164, 136),
        ruler_ink: Color32::from_rgb(24, 30, 16),
    };

    pub fn current() -> Tokens {
        if is_light() { Self::LIGHT } else { Self::DARK }
    }
}

pub fn is_light() -> bool {
    LIGHT_THEME.load(Ordering::Relaxed)
}

pub fn wants_light(ctx: &egui::Context, mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::System => ctx.system_theme() == Some(egui::Theme::Light),
        ThemeMode::Light => true,
        ThemeMode::Dark => false,
    }
}

pub fn track_backgrounds(color: [u8; 3], selected: bool, tint: f32) -> (Color32, Color32) {
    let t = Tokens::current();
    let k = tint.clamp(0.0, 1.0);
    if k <= 0.0 {
        return if selected { (t.header_selected, t.playlist_alt) } else { (t.track_header, t.playlist_bg) };
    }
    let c = rgb(color);
    let header = t.track_header.lerp_to_gamma(c, k * 0.55);
    let header = if selected { crate::widgets::shade(header, 0.1) } else { header };
    let lane = if selected { t.playlist_alt } else { t.playlist_bg }.lerp_to_gamma(c, k * 0.2);
    (header, lane)
}

pub fn clip_colors(rgb: [u8; 3], selected: bool) -> (Color32, Color32, Color32) {
    let [r, g, b] = rgb;
    let shade = |k: f32| Color32::from_rgb((f32::from(r) * k) as u8, (f32::from(g) * k) as u8, (f32::from(b) * k) as u8);
    let tint = |k: f32| {
        let t = |c: u8| (f32::from(c) + (255.0 - f32::from(c)) * k) as u8;
        Color32::from_rgb(t(r), t(g), t(b))
    };
    let bar = shade(0.9);
    if is_light() {
        let low = f32::from(r.min(g).min(b)) * 0.6;
        let deep = |c: u8| ((f32::from(c) - low) * 0.65) as u8;
        let wave = Color32::from_rgb(deep(r), deep(g), deep(b));
        return if selected { (shade(0.42), bar, tint(0.75)) } else { (tint(0.5), bar, wave) };
    }
    let base = Color32::from_rgb(28, 28, 27);
    let color = Color32::from_rgb(r, g, b);
    if selected { (shade(0.8), bar, Color32::from_rgb(16, 16, 18)) } else { (base.lerp_to_gamma(color, 0.27), bar, tint(0.08)) }
}

pub fn pick(dark: u8, light: u8) -> Color32 {
    Color32::from_gray(if is_light() { light } else { dark })
}

pub fn over_clip(alpha: u8) -> Color32 {
    if is_light() { Color32::from_black_alpha(alpha) } else { Color32::from_white_alpha(alpha) }
}

pub fn marker_span(color: Color32) -> Color32 {
    let base = if is_light() { 205 } else { 70 };
    Color32::from_gray(base).lerp_to_gamma(color, 0.35)
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn control_colors(light: bool) -> [Color32; 5] {
    let t = if light { Tokens::LIGHT } else { Tokens::DARK };
    if light {
        [t.button, t.button_hi, t.slot_bg, t.button_border, t.border]
    } else {
        [
            Color32::from_rgb(34, 34, 34),
            Color32::from_rgb(48, 48, 48),
            Color32::from_rgb(22, 22, 22),
            Color32::from_rgb(104, 104, 104),
            Color32::from_rgb(170, 170, 170),
        ]
    }
}

pub fn apply(ctx: &egui::Context, light: bool) {
    LIGHT_THEME.store(light, Ordering::Relaxed);
    let t = Tokens::current();
    let mut v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
    let stroke = |c: Color32| egui::Stroke::new(1.0, c);
    let r2 = egui::CornerRadius::same(2);
    v.panel_fill = t.panel_bg;
    v.window_fill = t.dialog_bg;
    v.window_stroke = stroke(t.border);
    v.window_shadow = egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(140) };
    v.popup_shadow = egui::Shadow { offset: [0, 3], blur: 8, spread: 0, color: Color32::from_black_alpha(120) };
    v.extreme_bg_color = t.field_bg;
    v.text_edit_bg_color = Some(t.field_bg);
    v.faint_bg_color = t.panel_bg2;
    v.selection.bg_fill = t.accent;
    v.selection.stroke = stroke(Color32::WHITE);
    v.hyperlink_color = t.accent;
    let [rest, hover, press, rim, rim_hi] = control_colors(light);
    for (w, fill, rim) in [
        (&mut v.widgets.inactive, rest, rim),
        (&mut v.widgets.hovered, hover, rim_hi),
        (&mut v.widgets.active, press, rim_hi),
        (&mut v.widgets.open, press, rim_hi),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = stroke(rim);
        w.corner_radius = r2;
        w.fg_stroke = stroke(t.text);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_fill = t.group_bg;
    v.widgets.noninteractive.weak_bg_fill = t.group_bg;
    v.widgets.noninteractive.bg_stroke = stroke(t.border);
    v.widgets.noninteractive.fg_stroke = stroke(t.text);
    v.widgets.noninteractive.corner_radius = r2;
    v.window_corner_radius = egui::CornerRadius::same(3);
    v.menu_corner_radius = egui::CornerRadius::same(2);
    v.striped = false;
    v.slider_trailing_fill = true;
    ctx.set_theme(egui::ThemePreference::System);
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.item_spacing = egui::vec2(6.0, 5.0);
        s.spacing.button_padding = egui::vec2(8.0, 2.0);
        s.spacing.interact_size.y = 20.0;
        s.spacing.icon_width = 13.0;
        s.spacing.icon_width_inner = 9.0;
        s.spacing.combo_width = 160.0;
        s.spacing.window_margin = egui::Margin::same(10);
        s.spacing.menu_margin = egui::Margin::same(4);
        s.text_styles.insert(egui::TextStyle::Body, regular(12.5));
        s.text_styles.insert(egui::TextStyle::Button, regular(12.5));
        s.text_styles.insert(egui::TextStyle::Small, regular(10.5));
        s.text_styles.insert(egui::TextStyle::Heading, bold(15.0));
        s.text_styles.insert(egui::TextStyle::Monospace, mono(12.0));
        s.interaction.tooltip_delay = 0.4;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Services, SoundApp, UiState};
    use serde_json::json;

    #[test]
    fn test_palette_lock_is_reentrant_and_excludes_other_threads() {
        let outer = lock_test_palette();
        let inner = lock_test_palette();
        let app = SoundApp::new(openpt_engine::Engine::default(), None, Services::default());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _held = lock_test_palette();
            let _ = tx.send(());
        });
        assert!(rx.recv_timeout(std::time::Duration::from_millis(100)).is_err(), "another thread must wait for the palette lock");
        drop(inner);
        drop(outer);
        drop(app);
        assert!(rx.recv_timeout(std::time::Duration::from_secs(120)).is_ok(), "the palette lock must be released when every holder drops it");
    }

    #[test]
    fn dark_is_the_default() {
        assert_eq!(ThemeMode::default(), ThemeMode::Dark);
        assert_eq!(UiState::default().theme, ThemeMode::Dark);
        let old: UiState = serde_json::from_value(json!({"show_tracks_list": true})).unwrap_or_default();
        assert_eq!(old.theme, ThemeMode::Dark);
    }

    #[test]
    fn prefs_saved_before_track_tint_get_the_default() {
        let ui: UiState = serde_json::from_value(json!({"theme": "light"})).unwrap();
        assert!(ui.track_tint.abs() < f32::EPSILON);
    }

    #[test]
    fn modes_round_trip_through_prefs() {
        for mode in ThemeMode::ALL {
            assert_eq!(ThemeMode::parse(mode.id()), Some(mode));
            let ui = UiState { theme: mode, ..UiState::default() };
            let back: UiState = serde_json::from_value(serde_json::to_value(&ui).unwrap_or_default()).unwrap_or_default();
            assert_eq!(back.theme, mode);
        }
        assert_eq!(ThemeMode::parse(" Light "), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::parse("sepia"), None);
    }

    #[test]
    fn theme_command_sets_and_reports_the_mode() {
        let mut app = SoundApp::new(openpt_engine::Engine::default(), None, Services::default());
        assert_eq!(app.run("ui.theme", json!({})), Ok(json!({"mode": "dark"})));
        assert_eq!(app.run("ui.theme", json!({"mode": "light"})), Ok(json!({"mode": "light"})));
        assert_eq!(app.ui.theme, ThemeMode::Light);
        assert!(app.run("ui.theme", json!({"mode": "sepia"})).is_err());
        assert_eq!(app.ui.theme, ThemeMode::Light);
        assert_eq!(app.run("ui.theme", json!({"mode": "system"})), Ok(json!({"mode": "system"})));
        assert!(crate::menus::UI_COMMANDS.iter().any(|c| c.0 == "ui.theme"));
    }
}
