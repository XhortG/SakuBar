use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use crate::ask::{evaluate_query, AskResult};
use crate::clock::{
    is_caps_lock_on, now_local, read_battery_status, BatteryStatus, LocalDateTime,
};
use crate::media::{
    spawn_lrclib_lookup, AlbumArt, LiveMediaSnapshot, LyricsResult, MediaBridge, MediaControlCmd,
};
use crate::prayer::{
    compute_prayer_schedule, compute_prayer_schedule_coords, PrayerSchedule, PRAYER_NAMES,
};
pub use crate::settings::{DockStyle, WorkspacePreset};
use crate::settings::{PageId, Settings};
use crate::sys::{self, MonitorDesc, PcTelemetry};

/// Notch presentation mode state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotchMode {
    Expanded,
    Collapsed,
    Minimal,
    Peek,
    Ask,
}

/// Non-destructive CLI launch & screenshot preview options (applied strictly in-memory,
/// never persisted to `%LOCALAPPDATA%\SakuBar\settings.txt`).
#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    pub screenshot_path: Option<PathBuf>,
    pub open_settings: bool,
    pub preview_page: Option<PageId>,
    pub preview_skin: Option<u32>,
    pub preview_collapsed: bool,
    pub preview_minimal: bool,
    pub preview_ask: bool,
    pub preview_pomo_custom: bool,
    pub preview_ai_provider: Option<u32>,
    pub preview_all_pages: bool,
    pub preview_welcome: bool,
    pub preview_settings_tab: Option<SettingsSection>,
    pub preview_empty: bool,
    pub preview_text_scale: Option<u32>,
    pub preview_style: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroPhase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl PomodoroPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::ShortBreak => "Short break",
            Self::LongBreak => "Long break",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DemoTrack {
    pub title: &'static str,
    pub artist: &'static str,
    pub album: &'static str,
    pub duration_sec: f32,
    pub accent: [u8; 3],
    pub accent2: [u8; 3],
    pub lyrics: &'static [(f32, &'static str)],
}

pub const DEMO_TRACKS: [DemoTrack; 3] = [
    DemoTrack {
        title: "Midnight Drift",
        artist: "Aurora Signals",
        album: "Quiet Horizon",
        duration_sec: 196.0,
        accent: [74, 216, 255],
        accent2: [130, 88, 255],
        lyrics: &[
            (0.0, "Soft rain tapping on the glass tonight"),
            (18.0, "Lost inside the neon glow"),
            (36.0, "Breathe in slow, let the static clear"),
            (54.0, "Watching signals start to flow"),
            (74.0, "Floating through the calm above the noise"),
            (98.0, "Steady rhythm finding gentle poise"),
            (126.0, "Drifting past the midnight hour"),
        ],
    },
    DemoTrack {
        title: "Cedar & Rain",
        artist: "Kaito Waves",
        album: "Study Notes Vol. 2",
        duration_sec: 214.0,
        accent: [46, 204, 148],
        accent2: [32, 138, 178],
        lyrics: &[
            (0.0, "Warm cup resting by the window frame"),
            (10.0, "Pages turning softly in the gentle rain"),
            (22.0, "Focus steady like a quiet stream"),
            (35.0, "Building piece by piece a calmer scene"),
            (50.0, "Step by step until the task is done"),
        ],
    },
    DemoTrack {
        title: "Amber Dusk",
        artist: "Solis Echo",
        album: "Golden Hour",
        duration_sec: 178.0,
        accent: [242, 140, 68],
        accent2: [214, 78, 128],
        lyrics: &[
            (0.0, "Lanterns glowing on the evening street"),
            (12.0, "Shadows stretching where the rooftops meet"),
            (25.0, "Golden skyline cooling into deep blue"),
            (40.0, "Tomorrow waiting fresh and bright and new"),
        ],
    },
];

#[derive(Debug, Clone)]
pub struct TodoItem {
    pub id: u64,
    pub title: String,
    pub done: bool,
    pub start_hhmm: String,
    pub end_hhmm: String,
}

/// Reversible 5-second undo payload for destructive actions (task delete, clipboard clear).
#[derive(Debug, Clone)]
pub enum UndoAction {
    RestoreTodo { index: usize, item: TodoItem },
    RestoreClipboard(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct ShelfFile {
    pub name: String,
    pub path: String,
    pub size_label: String,
}

#[derive(Debug, Clone)]
pub struct NotificationItem {
    pub app: String,
    pub title: String,
    pub body: String,
    pub time_label: String,
    pub accent: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct HudOverlay {
    pub title: String,
    pub subtitle: String,
    pub level: Option<f32>,
    pub accent: [u8; 3],
    pub remaining_sec: f32, // 4.5s default display lifetime
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShelfTab {
    Files,
    Clipboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Workspace,
    Appearance,
    DailyTools,
    AiShortcuts,
    System,
}

impl SettingsSection {
    pub const ALL: [SettingsSection; 5] = [
        Self::Workspace,
        Self::Appearance,
        Self::DailyTools,
        Self::AiShortcuts,
        Self::System,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Workspace => "Workspace",
            Self::Appearance => "Appearance",
            Self::DailyTools => "Daily Tools",
            Self::AiShortcuts => "AI & Shortcuts",
            Self::System => "System",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "workspace" | "pages" | "presets" => Some(Self::Workspace),
            "appearance" | "look" | "theme" => Some(Self::Appearance),
            "daily" | "dailytools" | "daily-tools" | "tools" => Some(Self::DailyTools),
            "ai" | "aishortcuts" | "ai-shortcuts" | "shortcuts" => Some(Self::AiShortcuts),
            "system" | "general" | "about" => Some(Self::System),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DailyToolTab {
    Music,
    Focus,
    Water,
    Tasks,
    Prayer,
    Shelf,
    Widgets,
}

impl DailyToolTab {
    pub const ALL: [DailyToolTab; 7] = [
        Self::Music,
        Self::Focus,
        Self::Water,
        Self::Tasks,
        Self::Prayer,
        Self::Shelf,
        Self::Widgets,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Focus => "Focus",
            Self::Water => "Water",
            Self::Tasks => "Tasks",
            Self::Prayer => "Prayer",
            Self::Shelf => "Shelf",
            Self::Widgets => "Widgets",
        }
    }
}

/// Critically damped spring integrator using 0.004s substeps and 1.35x fast animation multiplier.
#[derive(Debug, Clone, Copy)]
pub struct SpringVal {
    pub value: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringVal {
    pub fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            stiffness: 300.0,
            damping: 25.63,
        }
    }

    pub fn set_params(&mut self, stiffness: f32, damping: f32) {
        self.stiffness = stiffness;
        self.damping = damping;
    }

    pub fn step(&mut self, target: f32, dt: f32, fast: bool) {
        let substeps = ((dt / 0.004).ceil() as u32).max(1);
        let base_sub_dt = dt / substeps as f32;
        let sub_dt = if fast { base_sub_dt * 1.35 } else { base_sub_dt };
        for _ in 0..substeps {
            let force = (target - self.value) * self.stiffness;
            let accel = force - self.velocity * self.damping;
            self.velocity += accel * sub_dt;
            self.value += self.velocity * sub_dt;
        }
        // Snap cleanly once position and velocity settle below threshold
        if (target - self.value).abs() < 0.05 && self.velocity.abs() < 0.05 {
            self.value = target;
            self.velocity = 0.0;
        }
    }

    pub fn is_moving(&self, target: f32) -> bool {
        (target - self.value).abs() >= 0.05 || self.velocity.abs() >= 0.05
    }
}

/// Water hydration tracker state persisted to `water.txt`.
#[derive(Debug, Clone)]
pub struct WaterState {
    pub bottle_ml: u32,
    pub goal_ml: u32,
    pub start_min: u32,
    pub end_min: u32,
    pub day_key: u32,
    pub taken_ml: u32,
    pub in_bottle_ml: u32,
    pub hours: [u32; 24],
    pub reminders_enabled: bool,
    pub reset_armed: bool,
    pub sip_ml: u32,
    pub persist_disabled: bool,
}

impl WaterState {
    pub fn empty_for_today(day_key: u32) -> Self {
        Self {
            bottle_ml: 500,
            goal_ml: 1500,
            start_min: 480,
            end_min: 1020,
            day_key,
            taken_ml: 0,
            in_bottle_ml: 500,
            hours: [0; 24],
            reminders_enabled: true,
            reset_armed: false,
            sip_ml: 250,
            persist_disabled: false,
        }
    }

    pub fn default_for_today(day_key: u32) -> Self {
        Self::empty_for_today(day_key)
    }

    pub fn demo_for_today(day_key: u32) -> Self {
        let mut st = Self::empty_for_today(day_key);
        st.taken_ml = 500;
        st.hours[9] = 250;
        st.hours[11] = 250;
        st
    }

    pub fn load(day_key: u32) -> Self {
        let mut st = Self::empty_for_today(day_key);
        let path = Settings::data_dir().join("water.txt");
        let Ok(txt) = fs::read_to_string(path) else {
            return st;
        };
        let mut loaded_day = day_key;
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "bottle" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        st.bottle_ml = n.clamp(200, 2000);
                    }
                }
                "goal" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        st.goal_ml = n.clamp(500, 5000);
                    }
                }
                "start" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        st.start_min = n.min(1380);
                    }
                }
                "end" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        st.end_min = n.min(1439);
                    }
                }
                "day" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        loaded_day = n;
                    }
                }
                "taken" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        st.taken_ml = n;
                    }
                }
                "inb" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        st.in_bottle_ml = n;
                    }
                }
                "hours" => {
                    for (i, part) in v.split(',').take(24).enumerate() {
                        if let Ok(n) = part.trim().parse::<u32>() {
                            st.hours[i] = n;
                        }
                    }
                }
                _ => {}
            }
        }
        if loaded_day != day_key {
            st.day_key = day_key;
            st.taken_ml = 0;
            st.in_bottle_ml = st.bottle_ml;
            st.hours = [0; 24];
        }
        st
    }

    pub fn save(&self) {
        if self.persist_disabled || cfg!(test) {
            return;
        }
        let path = Settings::data_dir().join("water.txt");
        let hours_str = self
            .hours
            .iter()
            .map(|h| h.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let out = format!(
            "bottle={}\ngoal={}\nstart={}\nend={}\nday={}\ntaken={}\ninb={}\nhours={}\n",
            self.bottle_ml,
            self.goal_ml,
            self.start_min,
            self.end_min,
            self.day_key,
            self.taken_ml,
            self.in_bottle_ml,
            hours_str
        );
        if let Err(e) = sys::atomic_write_file(&path, out.as_bytes()) {
            crate::logger::error(&format!("Failed to save water data: {}", e));
        }
    }

    /// Hourly chart Y-axis maximum rounded up to the nearest 100 ml step.
    pub fn chart_y_max(&self) -> f32 {
        let max_hour = self.hours.iter().copied().max().unwrap_or(0) as f32;
        let span_hours = ((self.end_min.saturating_sub(self.start_min)) as f32 / 60.0).max(1.0);
        let expected_hourly = self.goal_ml as f32 / span_hours;
        let peak = (expected_hourly * 2.0).max(max_hour).max(100.0);
        (peak / 100.0).ceil() * 100.0
    }

    pub fn progress(&self) -> f32 {
        (self.taken_ml as f32 / self.goal_ml.max(1) as f32).clamp(0.0, 1.0)
    }
}

pub struct AppState {
    pub settings: Settings,
    pub mode: NotchMode,
    pub active_page: PageId,
    pub settings_open: bool,
    pub settings_section: SettingsSection,
    pub daily_tool_tab: DailyToolTab,
    pub show_welcome_setup: bool,
    pub first_tip_timer: f32,
    pub undo_banner: Option<(String, UndoAction, f32)>,

    // Background tray, hover-to-open, smart auto-peek & ghost click-through tracking
    pub notch_hwnd_raw: usize,
    pub hidden_to_tray: bool,
    pub fullscreen_hidden: bool,
    pub fg_maximized: bool,
    pub ghost_mode: bool,
    pub ghost_alpha: f32,
    pub want_exit: bool,
    pub want_drag: bool,
    pub want_pick_file: bool,
    pub last_notch_rect: egui::Rect,
    pub mouse_inside: bool,
    pub text_input_focused: bool,
    pub hover_enter_timer: f32,
    pub hover_leave_timer: f32,
    pub monitors: Vec<MonitorDesc>,
    pub startup_enabled: bool,
    pub last_win_size: (f32, f32),
    pub last_win_pos: (f32, f32),
    pub idle_trim_accum: f32,
    pub did_startup_trim: bool,

    // Animation & Modular Living Companion
    pub spring_w: SpringVal,
    pub spring_h: SpringVal,
    pub bounce: SpringVal,
    pub anim_time: f32,
    pub blink_timer: f32,
    pub blink_progress: f32,
    pub mascot: crate::mascot::MascotState,
    pub global_cursor_logical: Option<egui::Pos2>,
    pub user_idle_sec: u32,
    pub last_mascot_center: egui::Pos2,
    pub mascot_happy_sec: f32,
    pub mascot_celebrate_sec: f32,
    pub header_hover_alpha: f32,
    pub pill_hover_sec: f32,
    pub page_anim: f32,
    pub page_slide_dir: f32,
    pub blend_accent1: [f32; 3],
    pub blend_accent2: [f32; 3],
    pub audio_peak: f32,
    pub hover_page_dots: bool,
    pub shelf_drag_hover: bool,

    // Live clock & system state
    pub now: LocalDateTime,
    pub battery: BatteryStatus,
    pub pc_telemetry: PcTelemetry,
    pub prev_battery_pct: u8,
    pub prev_charging: bool,
    pub caps_lock: bool,
    pub prev_input_lang: String,
    pub last_prayer_notified_min: i32,
    pub volume_level: f32,
    pub volume_muted: bool,
    pub prev_sys_vol: f32,
    pub prev_sys_muted: bool,
    pub vol_hud_initialized: bool,
    pub brightness_level: f32,
    pub prev_brightness: Option<u32>,
    pub prev_wifi_ssid: Option<Option<String>>,
    pub prev_audio_dev: Option<String>,
    pub hw_poll_tick: u32,
    pub hud: Option<HudOverlay>,
    pub system_poll_accum: f32,

    // Page 0: Music & Lyrics (Live Windows GSMTC + LRCLIB + opt-in demo preview)
    pub track_idx: usize,
    pub is_playing: bool,
    pub demo_music_preview: bool,
    pub track_pos_sec: f32,
    pub show_lyrics_panel: bool,
    pub media_bridge: Option<MediaBridge>,
    pub live_media: LiveMediaSnapshot,
    pub last_live_track_key: String,
    pub album_art: Option<AlbumArt>,
    pub album_art_dirty: bool,
    pub album_art_tex: Option<egui::TextureHandle>,
    pub live_lyrics: Vec<(f32, String)>,
    pub live_lyrics_synced: bool,
    pub lyrics_fine_offset_sec: f32,
    pub lyric_scroll_pos: f32,
    pub lyric_active_idx: usize,
    pub lyric_line_anim: f32,
    pub lyrics_peek_offset: f32,
    pub lyrics_peek_timer: f32,
    pub show_remaining_time: bool,
    pub prev_timeline_ft: i64,
    pub prev_timeline_raw_pos: f32,
    pub lyrics_loading: bool,
    pub lyrics_rx: Option<Receiver<LyricsResult>>,

    // Page 1: Pomodoro
    pub pomo_phase: PomodoroPhase,
    pub pomo_running: bool,
    pub pomo_remaining_sec: f32,
    pub pomo_session_in_round: u32,
    pub pomo_custom_open: bool,
    pub focus_sessions_today: u32,
    pub focus_last_7_days: [u32; 7],

    // Page 2: Water
    pub water: WaterState,
    pub water_snooze_until_min: i32,
    pub last_water_reminded_min: i32,

    // Page 3: Shelf & Clipboard
    pub shelf_tab: ShelfTab,
    pub shelf_files: Vec<ShelfFile>,
    pub shelf_thumbs: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    pub clipboard_items: Vec<String>,
    pub clipboard_search: String,
    pub last_clipboard_seen: String,
    pub last_clipboard_seq: u32,
    pub copied_toast_sec: f32,

    // Page 4: To-do & Calendar
    pub todos: Vec<TodoItem>,
    pub last_todo_reminded_min: i32,
    pub next_todo_id: u64,
    pub new_todo_title: String,
    pub new_todo_start: String,
    pub new_todo_end: String,
    pub show_calendar_pane: bool,
    pub todo_show_time_inputs: bool,

    // Page 5: Prayer
    pub prayer_schedule: PrayerSchedule,
    pub city_search: String,

    // Page 6: Today / Notifications
    pub notifications: Vec<NotificationItem>,

    // Quick Ask / AI / Math / Currency / Smart OCR / Calendar Pro
    pub ask_input: String,
    pub ask_result: Option<AskResult>,
    pub ask_request_focus: bool,
    pub ai_api_key: String,
    pub ai_busy: bool,
    pub ai_rx: Option<Receiver<Result<String, String>>>,
    pub ocr_busy: bool,
    pub ocr_last_text: String,
    pub ocr_result_open: bool,
    pub ocr_rx: Option<Receiver<Result<String, String>>>,
    pub calendar_ics_url: String,
    pub ics_events: Vec<crate::http::IcsEvent>,
    pub ics_rx: Option<Receiver<Vec<crate::http::IcsEvent>>>,
    pub ics_refresh_accum: f32,

    // Screenshot automation
    pub screenshot_path: Option<PathBuf>,
    pub frame_count: u32,
    pub screenshot_requested: bool,
    pub screenshot_saved: bool,
}

impl AppState {
    pub fn new(screenshot_path: Option<PathBuf>, open_settings: bool) -> Self {
        Self::new_with_options(LaunchOptions {
            screenshot_path,
            open_settings,
            ..LaunchOptions::default()
        })
    }

    pub fn new_with_options(opts: LaunchOptions) -> Self {
        let screenshot_path = opts.screenshot_path;
        let open_settings = opts.open_settings;
        let mut settings = Settings::load();

        // Apply non-destructive in-memory preview overrides (never saved to settings.txt)
        if opts.preview_all_pages {
            settings.page_hidden = 0;
            settings.prayer = true;
            settings.today_page = true;
            settings.widgets_page = true;
            settings.page_order = 0x7654_3210;
        }
        if let Some(skin) = opts.preview_skin {
            settings.mascot_skin = skin.min(3);
        }
        if let Some(ts) = opts.preview_text_scale {
            settings.text_scale = ts.min(2);
        }
        if let Some(st) = opts.preview_style {
            settings.notch_style = st.min(3);
        }
        if let Some(prov) = opts.preview_ai_provider {
            settings.ai_provider = prov.min(5);
        }
        if opts.preview_welcome {
            settings.apply_workspace_preset(WorkspacePreset::Productivity);
        }
        if let Some(page) = opts.preview_page {
            match page {
                PageId::Prayer => settings.prayer = true,
                PageId::Today => settings.today_page = true,
                PageId::Widgets => settings.widgets_page = true,
                _ => settings.page_hidden &= !(1u32 << (page as u32)),
            }
        }

        let seed_demo_data = screenshot_path.is_some() && !opts.preview_empty;
        let now = now_local();
        let battery = read_battery_status();
        let caps_lock = is_caps_lock_on();
        let mut water = if opts.preview_empty {
            WaterState::empty_for_today(now.day_key())
        } else if seed_demo_data {
            let loaded = WaterState::load(now.day_key());
            if loaded.taken_ml == 0 {
                WaterState::demo_for_today(now.day_key())
            } else {
                loaded
            }
        } else {
            WaterState::load(now.day_key())
        };
        water.persist_disabled = screenshot_path.is_some() || cfg!(test);
        let prayer_schedule = compute_prayer_schedule(
            now,
            settings.prayer_city as usize,
            settings.prayer_method as usize,
            settings.prayer_adj,
        );

        let mut todos = if opts.preview_empty {
            Vec::new()
        } else {
            Self::load_todos()
        };
        if seed_demo_data && todos.is_empty() {
            todos.push(TodoItem {
                id: 1,
                title: "Write tests".to_string(),
                done: false,
                start_hhmm: "14:00".to_string(),
                end_hhmm: String::new(),
            });
        }
        let next_todo_id = todos.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        let shelf_files = if opts.preview_empty || settings.shelf_clear {
            Vec::new()
        } else {
            Self::load_shelf()
        };
        let mut clipboard_items = if opts.preview_empty {
            Vec::new()
        } else if settings.clipboard_keep {
            Self::load_clipboard(settings.clipboard_limit())
        } else {
            Vec::new()
        };
        if seed_demo_data && clipboard_items.is_empty() {
            clipboard_items = vec![
                "100 usd to idr =".to_string(),
                "Focus sprint checklist".to_string(),
            ];
        }

        let (focus_sessions_today, focus_last_7_days) = Self::load_focus(now.day_key());

        let notifications: Vec<NotificationItem> = Vec::new();

        let active_page = opts.preview_page.unwrap_or_else(|| {
            settings
                .visible_pages()
                .first()
                .copied()
                .unwrap_or(PageId::Music)
        });

        let (mode, settings_open, show_welcome_setup) = if opts.preview_welcome {
            (NotchMode::Expanded, false, true)
        } else if opts.preview_ask {
            (NotchMode::Ask, false, false)
        } else if opts.preview_minimal {
            (NotchMode::Minimal, false, false)
        } else if opts.preview_collapsed {
            (NotchMode::Collapsed, false, false)
        } else if open_settings || opts.preview_settings_tab.is_some() {
            (NotchMode::Expanded, true, false)
        } else if screenshot_path.is_some() || opts.preview_page.is_some() {
            (NotchMode::Expanded, false, false)
        } else {
            (NotchMode::Expanded, false, !settings.onboarding_done)
        };
        let settings_section = opts
            .preview_settings_tab
            .unwrap_or(SettingsSection::Workspace);

        if screenshot_path.is_none() && !cfg!(test) {
            sys::start_wasapi_bridge();
        }
        let mut pc_telemetry = sys::read_pc_telemetry();
        if screenshot_path.is_some() && pc_telemetry.cpu_percent < 1.0 {
            // Avoid cold-start 0% first-delta reading in headless screenshot captures
            pc_telemetry.cpu_percent = 14.0;
        }
        let volume_level = if screenshot_path.is_none() && !cfg!(test) {
            sys::read_master_volume()
        } else {
            0.68
        };
        let calendar_ics_url = fs::read_to_string(Settings::data_dir().join("calendar_url.txt"))
            .unwrap_or_default()
            .trim()
            .to_string();

        let (ask_input, ask_result) = if seed_demo_data {
            (
                "100 usd to idr =".to_string(),
                evaluate_query("100 usd to idr ="),
            )
        } else {
            (String::new(), None)
        };

        let mut st = Self {
            pomo_remaining_sec: (settings.focus as f32) * 60.0,
            settings,
            mode,
            active_page,
            settings_open,
            settings_section,
            daily_tool_tab: DailyToolTab::Music,
            show_welcome_setup,
            first_tip_timer: 0.0,
            undo_banner: None,
            notch_hwnd_raw: 0,
            hidden_to_tray: false,
            fullscreen_hidden: false,
            fg_maximized: false,
            ghost_mode: false,
            ghost_alpha: 1.0,
            want_exit: false,
            want_drag: false,
            want_pick_file: false,
            last_notch_rect: egui::Rect::NOTHING,
            mouse_inside: false,
            text_input_focused: false,
            hover_enter_timer: 0.0,
            hover_leave_timer: 0.0,
            monitors: sys::enumerate_monitors(),
            startup_enabled: sys::get_startup_enabled(),
            last_win_size: (628.0, 206.0),
            last_win_pos: (-1.0, -1.0),
            idle_trim_accum: 0.0,
            did_startup_trim: false,
            spring_w: SpringVal::new(628.0),
            spring_h: SpringVal::new(206.0),
            bounce: SpringVal::new(0.0),
            anim_time: 0.0,
            blink_timer: 2.8,
            blink_progress: 0.0,
            mascot: crate::mascot::MascotState::default(),
            global_cursor_logical: None,
            user_idle_sec: 0,
            last_mascot_center: egui::Pos2::new(72.0, 56.0),
            mascot_happy_sec: 0.0,
            mascot_celebrate_sec: 0.0,
            header_hover_alpha: 0.35,
            pill_hover_sec: 0.0,
            page_anim: 1.0,
            page_slide_dir: 1.0,
            blend_accent1: [74.0, 216.0, 255.0],
            blend_accent2: [130.0, 88.0, 255.0],
            audio_peak: 0.0,
            hover_page_dots: false,
            shelf_drag_hover: false,
            now,
            prev_battery_pct: battery.percent,
            prev_charging: battery.charging,
            battery,
            pc_telemetry,
            caps_lock,
            prev_input_lang: sys::current_input_language(),
            last_prayer_notified_min: -1,
            volume_level,
            volume_muted: false,
            prev_sys_vol: volume_level,
            prev_sys_muted: false,
            vol_hud_initialized: false,
            brightness_level: 0.80,
            prev_brightness: None,
            prev_wifi_ssid: None,
            prev_audio_dev: None,
            hw_poll_tick: 0,
            hud: None,
            system_poll_accum: 0.0,
            track_idx: 0,
            is_playing: seed_demo_data,
            demo_music_preview: seed_demo_data,
            track_pos_sec: if seed_demo_data { 41.5 } else { 0.0 },
            show_lyrics_panel: true,
            media_bridge: if screenshot_path.is_none() && !cfg!(test) {
                Some(MediaBridge::start())
            } else {
                None
            },
            live_media: LiveMediaSnapshot::default(),
            last_live_track_key: String::new(),
            album_art: None,
            album_art_dirty: false,
            album_art_tex: None,
            live_lyrics: Vec::new(),
            live_lyrics_synced: false,
            lyrics_fine_offset_sec: 0.0,
            lyric_scroll_pos: if seed_demo_data { 2.0 } else { 0.0 },
            lyric_active_idx: if seed_demo_data { 2 } else { 0 },
            lyric_line_anim: 1.0,
            lyrics_peek_offset: 0.0,
            lyrics_peek_timer: 0.0,
            show_remaining_time: false,
            prev_timeline_ft: 0,
            prev_timeline_raw_pos: 0.0,
            lyrics_loading: false,
            lyrics_rx: None,
            pomo_phase: PomodoroPhase::Focus,
            pomo_running: false,
            pomo_session_in_round: 1,
            pomo_custom_open: opts.preview_pomo_custom,
            focus_sessions_today,
            focus_last_7_days,
            water,
            water_snooze_until_min: -1,
            last_water_reminded_min: -100,
            shelf_tab: ShelfTab::Files,
            shelf_files,
            shelf_thumbs: std::collections::HashMap::new(),
            clipboard_items,
            clipboard_search: String::new(),
            last_clipboard_seen: String::new(),
            last_clipboard_seq: 0,
            copied_toast_sec: 0.0,
            todos,
            last_todo_reminded_min: -1,
            next_todo_id,
            new_todo_title: String::new(),
            new_todo_start: String::new(),
            new_todo_end: String::new(),
            show_calendar_pane: false,
            todo_show_time_inputs: false,
            prayer_schedule,
            city_search: String::new(),
            notifications,
            ask_input,
            ask_result,
            ask_request_focus: false,
            ai_api_key: sys::load_protected_secret(&Settings::data_dir().join("api_key.txt")),
            ai_busy: false,
            ai_rx: None,
            ocr_busy: false,
            ocr_last_text: String::new(),
            ocr_result_open: false,
            ocr_rx: None,
            calendar_ics_url,
            ics_events: Vec::new(),
            ics_rx: None,
            ics_refresh_accum: 0.0,
            screenshot_path,
            frame_count: 0,
            screenshot_requested: false,
            screenshot_saved: false,
        };
        st.refresh_prayer();
        let (init_w, init_h) = st.target_notch_size();
        st.spring_w.value = init_w;
        st.spring_h.value = init_h;
        st.last_win_size = (init_w, init_h);
        let (a1, a2) = st.active_track_accent();
        st.blend_accent1 = [a1[0] as f32, a1[1] as f32, a1[2] as f32];
        st.blend_accent2 = [a2[0] as f32, a2[1] as f32, a2[2] as f32];
        if st.screenshot_path.is_none() && !cfg!(test) && !st.calendar_ics_url.is_empty() {
            st.refresh_ics_calendar();
        }
        st
    }

    pub fn current_track(&self) -> &'static DemoTrack {
        &DEMO_TRACKS[self.track_idx % DEMO_TRACKS.len()]
    }

    pub fn has_live_media(&self) -> bool {
        self.live_media.has_session && !self.live_media.title.trim().is_empty()
    }

    pub fn active_track_title(&self) -> &str {
        if self.has_live_media() {
            &self.live_media.title
        } else if self.demo_music_preview {
            self.current_track().title
        } else {
            ""
        }
    }

    pub fn active_track_artist(&self) -> &str {
        if self.has_live_media() {
            if self.live_media.artist.trim().is_empty() {
                &self.live_media.source_app
            } else {
                &self.live_media.artist
            }
        } else if self.demo_music_preview {
            self.current_track().artist
        } else {
            ""
        }
    }

    pub fn active_track_source(&self) -> &str {
        if self.has_live_media() {
            &self.live_media.source_app
        } else if self.demo_music_preview {
            "Preview"
        } else {
            ""
        }
    }

    pub fn active_track_duration(&self) -> f32 {
        if self.has_live_media() {
            self.live_media.duration_sec.max(1.0)
        } else if self.demo_music_preview {
            self.current_track().duration_sec
        } else {
            1.0
        }
    }

    pub fn active_track_accent(&self) -> ([u8; 3], [u8; 3]) {
        if self.has_live_media() {
            if let Some(ref art) = self.album_art {
                return (art.accent, art.accent2);
            }
            let src = self.live_media.source_app.to_ascii_lowercase();
            if src.contains("youtube") {
                ([255, 68, 86], [190, 32, 68])
            } else if src.contains("spotify") {
                ([30, 215, 96], [20, 132, 74])
            } else if src.contains("apple") {
                ([250, 74, 118], [164, 48, 128])
            } else {
                ([64, 156, 255], [120, 86, 255])
            }
        } else if self.demo_music_preview {
            let t = self.current_track();
            (t.accent, t.accent2)
        } else {
            ([74, 216, 255], [130, 88, 255])
        }
    }

    pub fn media_toggle_play_pause(&mut self) {
        if let Some(ref bridge) = self.media_bridge {
            if self.has_live_media() {
                self.is_playing = !self.is_playing;
                self.live_media.is_playing = self.is_playing;
                bridge.send(MediaControlCmd::TogglePlayPause);
                self.trigger_bounce();
                return;
            }
        }
        if self.demo_music_preview {
            self.is_playing = !self.is_playing;
            self.trigger_bounce();
            return;
        }
        // No live media or demo preview: forward OS media key without faking local playback
        if self.screenshot_path.is_none() && !cfg!(test) {
            sys::send_media_key(sys::MediaAction::PlayPause);
        }
        self.trigger_bounce();
    }

    pub fn media_next(&mut self) {
        if let Some(ref bridge) = self.media_bridge {
            if self.has_live_media() {
                bridge.send(MediaControlCmd::Next);
                self.trigger_bounce();
                return;
            }
        }
        if self.demo_music_preview {
            self.track_idx = (self.track_idx + 1) % DEMO_TRACKS.len();
            self.track_pos_sec = 0.0;
            self.trigger_bounce();
            return;
        }
        if self.screenshot_path.is_none() && !cfg!(test) {
            sys::send_media_key(sys::MediaAction::Next);
        }
    }

    pub fn media_previous(&mut self) {
        if let Some(ref bridge) = self.media_bridge {
            if self.has_live_media() {
                bridge.send(MediaControlCmd::Previous);
                self.trigger_bounce();
                return;
            }
        }
        if self.demo_music_preview {
            self.track_idx = (self.track_idx + DEMO_TRACKS.len() - 1) % DEMO_TRACKS.len();
            self.track_pos_sec = 0.0;
            self.trigger_bounce();
            return;
        }
        if self.screenshot_path.is_none() && !cfg!(test) {
            sys::send_media_key(sys::MediaAction::Prev);
        }
    }

    pub fn media_seek(&mut self, sec: f32) {
        self.track_pos_sec = sec.max(0.0);
        if let Some(ref bridge) = self.media_bridge {
            if self.has_live_media() {
                bridge.send(MediaControlCmd::SeekSec(self.track_pos_sec));
            }
        }
    }

    /// Seeks playback directly to the timestamp of lyric line `idx`, accounting for offset.
    pub fn seek_to_lyric_index(&mut self, idx: usize) {
        let Some((ts, _)) = self.active_lyric_at(idx) else {
            return;
        };
        let target_sec = (ts - self.total_lyrics_offset_secs()).max(0.0);
        self.media_seek(target_sec);
        self.lyric_active_idx = idx;
        self.lyric_line_anim = 0.0;
        self.lyrics_peek_offset = 0.0;
        self.lyrics_peek_timer = 0.0;
        self.trigger_bounce();
    }

    /// Re-fetches synced lyrics from LRCLIB for the currently playing live track.
    pub fn refresh_live_lyrics(&mut self) {
        if !self.has_live_media() || self.lyrics_loading {
            return;
        }
        let key = format!(
            "{}|{}",
            self.live_media.title.trim(),
            self.live_media.artist.trim()
        );
        self.last_live_track_key = key.clone();
        self.live_lyrics.clear();
        self.live_lyrics_synced = false;
        self.lyrics_loading = true;
        let (tx, rx) = mpsc::channel();
        self.lyrics_rx = Some(rx);
        spawn_lrclib_lookup(
            key,
            self.live_media.title.clone(),
            self.live_media.artist.clone(),
            self.live_media.album.clone(),
            self.live_media.duration_sec,
            tx,
        );
    }

    pub fn adjust_focus_minutes(&mut self, delta: i32) {
        let next = (self.settings.focus as i32 + delta).clamp(1, 180) as u32;
        if next != self.settings.focus {
            self.settings.focus = next;
            if !self.pomo_running && self.pomo_phase == PomodoroPhase::Focus {
                self.reset_pomodoro_current();
            }
            if self.screenshot_path.is_none() && !cfg!(test) {
                self.settings.save();
            }
        }
    }

    pub fn adjust_break_minutes(&mut self, delta: i32) {
        let next = (self.settings.short_break as i32 + delta).clamp(1, 60) as u32;
        if next != self.settings.short_break {
            self.settings.short_break = next;
            if !self.pomo_running && self.pomo_phase == PomodoroPhase::ShortBreak {
                self.reset_pomodoro_current();
            }
            if self.screenshot_path.is_none() && !cfg!(test) {
                self.settings.save();
            }
        }
    }

    pub fn total_lyrics_offset_secs(&self) -> f32 {
        (self.settings.lyrics_offset_secs() + self.lyrics_fine_offset_sec).clamp(-15.0, 15.0)
    }

    pub fn nudge_lyrics_offset(&mut self, delta_sec: f32) {
        self.lyrics_fine_offset_sec =
            ((self.lyrics_fine_offset_sec + delta_sec) * 10.0).round() / 10.0;
        self.lyrics_fine_offset_sec = self.lyrics_fine_offset_sec.clamp(-12.0, 12.0);
    }

    pub fn active_lyric_count(&self) -> usize {
        if self.has_live_media() {
            self.live_lyrics.len()
        } else if self.demo_music_preview {
            self.current_track().lyrics.len()
        } else {
            0
        }
    }

    pub fn active_lyric_at(&self, idx: usize) -> Option<(f32, &str)> {
        if self.has_live_media() {
            self.live_lyrics.get(idx).map(|(ts, s)| (*ts, s.as_str()))
        } else if self.demo_music_preview {
            self.current_track().lyrics.get(idx).map(|&(ts, s)| (ts, s))
        } else {
            None
        }
    }

    /// Returns `(active_index, line_progress_0_to_1, total_lines)` using combined offset.
    pub fn active_lyric_index_and_progress(&self) -> (usize, f32, usize) {
        let len = self.active_lyric_count();
        if len == 0 {
            return (0, 0.0, 0);
        }
        let t = self.track_pos_sec + self.total_lyrics_offset_secs();
        let mut cur_i = 0usize;
        for i in 0..len {
            if let Some((ts, _)) = self.active_lyric_at(i) {
                if t >= ts {
                    cur_i = i;
                } else {
                    break;
                }
            }
        }
        let cur_ts = self.active_lyric_at(cur_i).map(|(ts, _)| ts).unwrap_or(0.0);
        let next_ts = self
            .active_lyric_at(cur_i + 1)
            .map(|(ts, _)| ts)
            .unwrap_or_else(|| self.active_track_duration().max(cur_ts + 4.0));
        let span = (next_ts - cur_ts).max(0.8);
        let prog = ((t - cur_ts) / span).clamp(0.0, 1.0);
        (cur_i, prog, len)
    }

    pub fn current_lyric_line(&self) -> String {
        let (cur_i, _, len) = self.active_lyric_index_and_progress();
        if len > 0 {
            if let Some((_, text)) = self.active_lyric_at(cur_i) {
                if !text.is_empty() {
                    return text.to_string();
                }
            }
        }
        if self.has_live_media() {
            self.live_media.title.clone()
        } else if self.demo_music_preview {
            self.current_track().title.to_string()
        } else {
            String::new()
        }
    }

    pub fn trigger_bounce(&mut self) {
        self.bounce.velocity = 6.5;
    }

    pub fn show_hud(&mut self, title: &str, subtitle: &str, level: Option<f32>, accent: [u8; 3]) {
        self.hud = Some(HudOverlay {
            title: title.to_string(),
            subtitle: subtitle.to_string(),
            level,
            accent,
            remaining_sec: 4.5,
        });
        self.trigger_bounce();
    }

    pub fn push_notification(&mut self, app: &str, title: &str, body: &str, accent: [u8; 3]) {
        self.push_notification_with_sound(app, title, body, accent, self.settings.sound);
    }

    pub fn push_notification_with_sound(
        &mut self,
        app: &str,
        title: &str,
        body: &str,
        accent: [u8; 3],
        play_sound: bool,
    ) {
        if !self.settings.notifications {
            return;
        }
        let time_label = format!("{:02}:{:02}", self.now.hour, self.now.minute);
        self.notifications.insert(
            0,
            NotificationItem {
                app: app.to_string(),
                title: title.to_string(),
                body: body.to_string(),
                time_label,
                accent,
            },
        );
        self.notifications.truncate(20);
        if play_sound && self.screenshot_path.is_none() && !cfg!(test) {
            sys::play_chime();
        }
        self.show_hud(title, body, None, accent);
    }

    pub fn save_api_key(&self) {
        sys::save_protected_secret(&Settings::data_dir().join("api_key.txt"), &self.ai_api_key);
    }

    pub fn save_calendar_url(&mut self) {
        let path = Settings::data_dir().join("calendar_url.txt");
        if let Err(e) = sys::atomic_write_file(&path, self.calendar_ics_url.trim().as_bytes()) {
            crate::logger::error(&format!("Failed to save calendar URL: {}", e));
        }
        self.refresh_ics_calendar();
    }

    pub fn refresh_ics_calendar(&mut self) {
        let url = self.calendar_ics_url.trim().to_string();
        if url.is_empty() {
            self.ics_events.clear();
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.ics_rx = Some(rx);
        self.ics_refresh_accum = 0.0;
        sys::spawn_ics_fetch(url, tx);
    }

    fn format_file_size(bytes: u64) -> String {
        if bytes >= 1024 * 1024 {
            format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
        } else if bytes >= 1024 {
            format!("{} KB", bytes / 1024)
        } else {
            format!("{} B", bytes)
        }
    }

    /// Pins a single file path to the File Shelf (deduplicating, computing size label, and saving).
    pub fn add_shelf_file_path(&mut self, path: PathBuf) {
        if self.shelf_files.len() >= 100 {
            return;
        }
        let path_str = path.to_string_lossy().to_string();
        if path_str.trim().is_empty() {
            return;
        }
        if self
            .shelf_files
            .iter()
            .any(|f| f.path.eq_ignore_ascii_case(&path_str))
        {
            return;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("File")
            .to_string();
        let size_label = fs::metadata(&path)
            .map(|m| Self::format_file_size(m.len()))
            .unwrap_or_else(|_| "File".to_string());
        self.shelf_files.push(ShelfFile {
            name,
            path: path_str,
            size_label,
        });
        self.save_shelf();
    }

    pub fn copy_shelf_files(&mut self, paths: &[PathBuf]) {
        if sys::clipboard_set_files(paths) {
            self.copied_toast_sec = 2.0;
            let label = if paths.len() == 1 {
                paths[0]
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("File")
                    .to_string()
            } else {
                format!("{} files ready to paste", paths.len())
            };
            self.show_hud("Copied to Clipboard", &label, None, [72, 168, 255]);
        } else {
            self.show_hud("File unavailable", "Path no longer exists on disk", None, [244, 114, 78]);
        }
    }

    pub fn move_todo_up(&mut self, id: u64) {
        if let Some(pos) = self.todos.iter().position(|t| t.id == id) {
            if pos > 0 {
                self.todos.swap(pos, pos - 1);
                self.save_todos();
            }
        }
    }

    pub fn move_todo_down(&mut self, id: u64) {
        if let Some(pos) = self.todos.iter().position(|t| t.id == id) {
            if pos + 1 < self.todos.len() {
                self.todos.swap(pos, pos + 1);
                self.save_todos();
            }
        }
    }

    pub fn open_ocr_in_ask(&mut self) {
        if self.ocr_last_text.trim().is_empty() {
            return;
        }
        self.ask_input = format!("Explain this text: {}", self.ocr_last_text.trim());
        self.ocr_result_open = false;
        self.mode = NotchMode::Ask;
        self.submit_ask_query();
        self.trigger_bounce();
    }

    pub fn current_tray_tooltip(&self) -> String {
        if self.has_live_media() && self.is_playing {
            let t: String = self.live_media.title.chars().take(42).collect();
            format!("SakuBar — ♫ {}", t)
        } else if self.pomo_running {
            let m = (self.pomo_remaining_sec.max(0.0) as u32) / 60;
            let s = (self.pomo_remaining_sec.max(0.0) as u32) % 60;
            format!("SakuBar — {} {:02}:{:02}", self.pomo_phase.label(), m, s)
        } else if !self.battery.has_battery {
            format!(
                "SakuBar — CPU {:.0}% · RAM {}%",
                self.pc_telemetry.cpu_percent, self.pc_telemetry.ram_percent
            )
        } else {
            format!("SakuBar — Battery {}%", self.battery.percent)
        }
    }

    /// Smoothly cross-faded track accent colors (0.6s blend on song/art change).
    pub fn blended_track_accent(&self) -> ([u8; 3], [u8; 3]) {
        (
            [
                self.blend_accent1[0].clamp(0.0, 255.0) as u8,
                self.blend_accent1[1].clamp(0.0, 255.0) as u8,
                self.blend_accent1[2].clamp(0.0, 255.0) as u8,
            ],
            [
                self.blend_accent2[0].clamp(0.0, 255.0) as u8,
                self.blend_accent2[1].clamp(0.0, 255.0) as u8,
                self.blend_accent2[2].clamp(0.0, 255.0) as u8,
            ],
        )
    }

    pub fn mascot_skin(&self) -> crate::mascot::MascotSkin {
        crate::mascot::MascotSkin::from_u32(self.settings.mascot_skin)
    }

    pub fn mascot_context(&self) -> crate::mascot::MascotContext {
        let (acc1, _) = self.blended_track_accent();
        crate::mascot::MascotContext {
            global_cursor: self.global_cursor_logical,
            pod_center: self.last_mascot_center,
            user_idle_sec: self.user_idle_sec,
            is_late_night: self.now.hour >= 23 || self.now.hour < 5,
            is_playing: self.is_playing,
            audio_peak: self.audio_peak,
            pomo_running: self.pomo_running,
            pomo_is_focus: self.pomo_phase == PomodoroPhase::Focus,
            shelf_drag_hover: self.shelf_drag_hover,
            cpu_percent: self.pc_telemetry.cpu_percent,
            ram_percent: self.pc_telemetry.ram_percent,
            accent_rgb: acc1,
        }
    }

    pub fn set_mascot_skin(&mut self, skin_idx: u32) {
        let skin = crate::mascot::MascotSkin::from_u32(skin_idx);
        self.settings.mascot_skin = skin.as_u32();
        self.settings.save();
        self.mascot.on_skin_changed(skin);
        self.trigger_bounce();
    }

    pub fn cycle_mascot_skin(&mut self) {
        let next = self.mascot_skin().next();
        self.set_mascot_skin(next.as_u32());
    }

    pub fn trigger_mascot_happy(&mut self) {
        self.mascot_happy_sec = 1.4;
        self.mascot.on_click();
        self.trigger_bounce();
    }

    pub fn apply_workspace_preset(&mut self, preset: WorkspacePreset) {
        self.settings.apply_workspace_preset(preset);
        let vis = self.settings.visible_pages();
        if !vis.contains(&self.active_page) {
            self.active_page = vis.first().copied().unwrap_or(PageId::Music);
        }
        self.settings.save();
        self.trigger_bounce();
    }

    pub fn active_workspace_preset(&self) -> Option<WorkspacePreset> {
        self.settings.active_workspace_preset()
    }

    pub fn finish_welcome_setup(&mut self) {
        self.settings.onboarding_done = true;
        self.show_welcome_setup = false;
        if !self.settings.first_tip_shown {
            self.first_tip_timer = 7.5;
            self.settings.first_tip_shown = true;
        }
        let vis = self.settings.visible_pages();
        if !vis.contains(&self.active_page) {
            self.active_page = vis.first().copied().unwrap_or(PageId::Music);
        }
        self.settings.save();
        self.trigger_bounce();
    }

    pub fn dismiss_first_tip(&mut self) {
        self.first_tip_timer = 0.0;
    }

    pub fn open_welcome_setup(&mut self) {
        self.settings_open = false;
        self.mode = NotchMode::Expanded;
        self.show_welcome_setup = true;
        self.trigger_bounce();
    }

    pub fn start_demo_music_preview(&mut self) {
        self.demo_music_preview = true;
        self.is_playing = true;
        self.track_idx = 0;
        self.track_pos_sec = 41.5;
        self.lyric_active_idx = 2;
        self.lyric_scroll_pos = 2.0;
        self.lyric_line_anim = 1.0;
        self.trigger_bounce();
    }

    pub fn stop_demo_music_preview(&mut self) {
        self.demo_music_preview = false;
        if !self.has_live_media() {
            self.is_playing = false;
        }
        self.trigger_bounce();
    }

    pub fn delete_todo(&mut self, id: u64) {
        if let Some(index) = self.todos.iter().position(|t| t.id == id) {
            let item = self.todos.remove(index);
            self.undo_banner = Some((
                "Task deleted".to_string(),
                UndoAction::RestoreTodo { index, item },
                5.0,
            ));
            self.save_todos();
        }
    }

    pub fn clear_clipboard(&mut self) {
        if self.clipboard_items.is_empty() {
            return;
        }
        let prev = std::mem::take(&mut self.clipboard_items);
        self.undo_banner = Some((
            "Clipboard cleared".to_string(),
            UndoAction::RestoreClipboard(prev),
            5.0,
        ));
        if self.settings.clipboard_keep {
            self.save_clipboard();
        }
    }

    pub fn apply_undo(&mut self) {
        let Some((_, action, _)) = self.undo_banner.take() else {
            return;
        };
        match action {
            UndoAction::RestoreTodo { index, item } => {
                let pos = index.min(self.todos.len());
                self.todos.insert(pos, item);
                self.save_todos();
            }
            UndoAction::RestoreClipboard(items) => {
                // Keep newly copied items from the 5-second undo window ahead of restored items
                let mut merged = std::mem::take(&mut self.clipboard_items);
                for item in items {
                    if !merged.contains(&item) {
                        merged.push(item);
                    }
                }
                merged.truncate(self.settings.clipboard_limit());
                self.clipboard_items = merged;
                if self.settings.clipboard_keep {
                    self.save_clipboard();
                }
            }
        }
        self.trigger_bounce();
    }

    pub fn dismiss_undo(&mut self) {
        self.undo_banner = None;
    }

    /// Switches to `next` page with a smooth directional horizontal slide + cross-fade.
    pub fn switch_page(&mut self, next: PageId) {
        if next == self.active_page {
            return;
        }
        let pages = self.settings.visible_pages();
        let cur_idx = pages.iter().position(|&p| p == self.active_page).unwrap_or(0);
        let next_idx = pages.iter().position(|&p| p == next).unwrap_or(0);
        self.page_slide_dir = if next_idx >= cur_idx { 1.0 } else { -1.0 };
        self.active_page = next;
        self.page_anim = 0.0;
        self.trigger_bounce();
    }

    /// Adjusts Windows master volume via WASAPI and pops the Volume HUD pill.
    pub fn scroll_adjust_volume(&mut self, delta: f32) {
        if delta > 0.0 && (self.volume_muted || sys::read_master_muted()) {
            sys::set_master_mute(false);
            self.volume_muted = false;
        }
        let lvl = sys::adjust_master_volume(delta);
        self.volume_level = lvl;
        self.prev_sys_vol = lvl;
        self.volume_muted = if delta > 0.0 {
            lvl <= 0.005
        } else {
            self.volume_muted || lvl <= 0.005
        };
        self.prev_sys_muted = self.volume_muted;
        if self.settings.hud_volume {
            let is_muted = self.volume_muted || lvl <= 0.005;
            let accent = if is_muted {
                [154, 164, 184]
            } else {
                [72, 168, 255]
            };
            let title = if is_muted { "Muted" } else { "Volume" };
            let disp = if is_muted { 0.0 } else { lvl };
            self.show_hud(title, "", Some(disp), accent);
        }
    }

    pub fn cycle_page(&mut self, step: i32) {
        let pages = self.settings.visible_pages();
        if pages.len() <= 1 {
            return;
        }
        let cur = pages.iter().position(|&p| p == self.active_page).unwrap_or(0) as i32;
        let next = (cur + step).rem_euclid(pages.len() as i32) as usize;
        self.page_slide_dir = if step >= 0 { 1.0 } else { -1.0 };
        self.active_page = pages[next];
        self.page_anim = 0.0;
        self.trigger_bounce();
    }

    pub fn trigger_smart_ocr(&mut self) {
        if self.ocr_busy {
            return;
        }
        self.ocr_busy = true;
        self.ocr_result_open = false;
        let (tx, rx) = mpsc::channel();
        self.ocr_rx = Some(rx);
        sys::spawn_smart_ocr(self.notch_hwnd_raw, tx);
    }

    pub fn submit_ask_query(&mut self) {
        let q = self.ask_input.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.ocr_result_open = false;
        if let Some(res) = evaluate_query(&q) {
            if res.is_instant || q.ends_with('=') {
                self.ask_result = Some(res);
                return;
            }
        }
        let provider = self.settings.ai_provider();
        let has_auth = !self.ai_api_key.trim().is_empty() || !provider.requires_api_key();
        if has_auth {
            if self.ai_busy {
                return;
            }
            self.ai_busy = true;
            let model = self.settings.effective_ai_model();
            let detail = format!("Asking {} ({})", provider.label(), model);
            self.ask_result = Some(AskResult {
                headline: "Thinking...".to_string(),
                detail,
                is_instant: false,
            });
            let (tx, rx) = mpsc::channel();
            self.ai_rx = Some(rx);
            sys::spawn_ai_ask(
                sys::AiRequestConfig {
                    provider,
                    api_key: self.ai_api_key.clone(),
                    model,
                    base_url: self.settings.effective_ai_endpoint(),
                },
                q,
                tx,
            );
        } else {
            self.ask_result = Some(AskResult {
                headline: format!(
                    "Add {} API key in Settings -> AI & Shortcuts",
                    provider.label()
                ),
                detail: "Tip: end math/currency queries with = (e.g. 100 usd to idr =) or choose Custom (Ollama) for local AI.".to_string(),
                is_instant: false,
            });
        }
    }

    /// Base logical notch dimensions; visual size preset (`Small 100% .. Extra large 150%`)
    /// is applied cleanly as proportional UI zoom (`effective_ppp = dpi_scale * scale_factor`)
    /// so there is zero wasted empty space at any size preset.
    pub fn target_notch_size(&self) -> (f32, f32) {
        if self.settings_open {
            // 640x480 inner Settings shell + 6px shadow margin on all 4 edges
            return (652.0, 492.0);
        }
        if self.hud.is_some() && matches!(self.mode, NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek) {
            return (322.0, 72.0); // 310x60 HUD pill + 6px Floating margin on all 4 edges
        }
        let style = self.settings.dock_style();
        let is_side = style.is_side();
        let has_media_visual = self.is_playing && (self.has_live_media() || self.demo_music_preview);
        let (mut w, mut h) = match self.mode {
            NotchMode::Collapsed => {
                if is_side {
                    // Sleek vertical edge capsule (~46px wide) docked flush to left/right edge
                    if has_media_visual || self.pomo_running {
                        (46.0, 194.0)
                    } else {
                        (46.0, 162.0)
                    }
                } else {
                    // Dynamic collapsed lyrics width bonus (0.0..200.0 px)
                    let mut lyrics_bonus = if has_media_visual && self.settings.lyrics {
                        let cols = crate::media::visual_width_units(&self.current_lyric_line()) as f32;
                        let art_pad = if self.album_art_tex.is_some() { 24.0 } else { 0.0 };
                        ((cols * 6.0 - 90.0).max(48.0) + art_pad).clamp(0.0, 200.0)
                    } else if has_media_visual && self.album_art_tex.is_some() {
                        28.0
                    } else {
                        0.0
                    };
                    // Hover peek quick media controls when open_click is enabled
                    if self.settings.open_click && self.pill_hover_sec >= 0.35 && (has_media_visual || self.has_live_media()) {
                        lyrics_bonus = (lyrics_bonus + 66.0).min(210.0);
                    }
                    (300.0 + lyrics_bonus, 34.0)
                }
            }
            NotchMode::Minimal => {
                if is_side {
                    if has_media_visual || self.pomo_running {
                        (46.0, 144.0)
                    } else {
                        (44.0, 128.0)
                    }
                } else if has_media_visual || self.pomo_running {
                    (160.0, 34.0)
                } else {
                    (150.0, 30.0)
                }
            }
            NotchMode::Peek => {
                if is_side {
                    (6.0, 56.0)
                } else {
                    (56.0, 6.0)
                }
            }
            NotchMode::Ask => {
                let has_tall_body = self.ocr_result_open
                    || self
                        .ask_result
                        .as_ref()
                        .map(|r| r.headline.len() > 54 || r.headline.contains('\n'))
                        .unwrap_or(false);
                if has_tall_body {
                    (484.0, 240.0)
                } else {
                    (472.0, 174.0)
                }
            }
            NotchMode::Expanded => {
                if self.show_welcome_setup {
                    // Uniform calm Neo-Bento dock geometry for Welcome Setup
                    (616.0, 196.0)
                } else {
                    match self.active_page {
                        PageId::Music => {
                            if self.settings.lyrics && self.show_lyrics_panel {
                                (616.0, 196.0)
                            } else {
                                (452.0, 196.0)
                            }
                        }
                        // Lock all other 7 expanded pages to the exact same 616x196 calm dock size
                        PageId::Pomodoro
                        | PageId::Water
                        | PageId::Shelf
                        | PageId::Todo
                        | PageId::Prayer
                        | PageId::Today
                        | PageId::Widgets => (616.0, 196.0),
                    }
                }
            }
        };
        // Reserve clean dedicated height when a HUD toast is shown inside Expanded mode
        if self.mode == NotchMode::Expanded && self.hud.is_some() {
            h += 42.0;
        }
        let b = self.bounce.value.clamp(-0.25, 0.25);
        w *= 1.0 + 0.035 * b;
        h *= 1.0 - 0.06 * b;
        // Reserve clean margin for soft outer drop shadow + seamless concave shoulder fillets
        let (pad_w, pad_h) = if self.mode == NotchMode::Peek {
            (4.0, 4.0)
        } else {
            match style {
                DockStyle::TopEdge => (24.0, 8.0),
                DockStyle::Floating => (12.0, 12.0),
                DockStyle::LeftEdge | DockStyle::RightEdge => (8.0, 24.0),
            }
        };
        ((w + pad_w).min(680.0), (h + pad_h).min(500.0))
    }

    /// Fixed transparent live canvas bounds so `UpdateLayeredWindow` NEVER resizes the OS
    /// window mid-animation (eliminating DWM resize stutter & 1px centering jitter while
    /// Win32 alpha=0 pixels remain 100% natively click-through). Generous padding ensures
    /// outer drop shadow + ambient glow never clip at window edges even during spring bounce.
    pub fn live_canvas_size(&self) -> (f32, f32) {
        if self.settings_open {
            (668.0, 508.0)
        } else {
            (688.0, 304.0)
        }
    }

    pub fn spring_moving(&self) -> bool {
        let (tw, th) = self.target_notch_size();
        self.spring_w.is_moving(tw) || self.spring_h.is_moving(th) || self.bounce.is_moving(0.0)
    }

    /// Returns true if the global cursor (in egui logical coordinates) lies inside `last_notch_rect`.
    pub fn cursor_over_notch(&self) -> bool {
        if let Some(pos) = self.global_cursor_logical {
            if self.last_notch_rect.is_positive() {
                return self.last_notch_rect.contains(pos);
            }
        }
        false
    }

    /// True if springs or active foreground visual elements need high-FPS repainting.
    pub fn is_actively_animating(&self) -> bool {
        if self.hidden_to_tray {
            return false;
        }
        if self.spring_moving() {
            return true;
        }
        if self.hud.is_some() || self.first_tip_timer > 0.0 || self.undo_banner.is_some() {
            return true;
        }
        let has_media_visual = self.is_playing && (self.has_live_media() || self.demo_music_preview);
        if has_media_visual
            && ((self.mode == NotchMode::Expanded && self.active_page == PageId::Music)
                || self.mode == NotchMode::Collapsed)
        {
            return true;
        }
        let (cur_i, _, len) = self.active_lyric_index_and_progress();
        if len > 0 && self.settings.lyrics {
            let target = (cur_i as f32 + self.lyrics_peek_offset)
                .clamp(0.0, (len - 1) as f32);
            if (self.lyric_scroll_pos - target).abs() > 0.008
                || self.lyric_line_anim < 0.99
                || self.lyrics_peek_offset.abs() > 0.01
            {
                return true;
            }
        }
        if self.ai_busy
            || self.page_anim < 0.99
            || self.mascot_happy_sec > 0.0
            || self.mascot_celebrate_sec > 0.0
            || self.mascot.needs_high_fps(has_media_visual)
        {
            return true;
        }
        if (self.ghost_alpha - if self.ghost_mode { 0.28 } else { 1.0 }).abs() > 0.01 {
            return true;
        }
        if !self.settings.open_click
            && self.mouse_inside
            && !self.ghost_mode
            && matches!(self.mode, NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek)
            && self.hover_enter_timer < 0.25
        {
            return true;
        }
        if self.settings.open_click
            && self.mouse_inside
            && !self.ghost_mode
            && matches!(self.mode, NotchMode::Collapsed | NotchMode::Minimal)
            && self.pill_hover_sec < 0.45
        {
            return true;
        }
        false
    }

    pub fn tick(&mut self, dt_raw: f32) {
        // Keep `anim_dt` tightly clamped for spring/lerp stability, while wall-clock timers
        // (Pomodoro, polling, playback clock, toasts, HUD, hover) advance with `real_dt`.
        let real_dt = if dt_raw.is_finite() {
            dt_raw.clamp(0.0, 5.0)
        } else {
            0.0
        };
        let anim_dt = if dt_raw.is_finite() {
            dt_raw.clamp(0.0, 0.05)
        } else {
            0.0
        };
        self.anim_time += anim_dt;

        self.blink_timer -= anim_dt;
        if self.blink_timer <= 0.0 {
            self.blink_progress += anim_dt * 7.0;
            if self.blink_progress >= 1.0 {
                self.blink_progress = 0.0;
                self.blink_timer = 2.6 + (self.anim_time.sin().abs() * 2.4);
            }
        }
        if self.mascot_happy_sec > 0.0 {
            self.mascot_happy_sec = (self.mascot_happy_sec - real_dt).max(0.0);
        }
        if self.mascot_celebrate_sec > 0.0 {
            self.mascot_celebrate_sec = (self.mascot_celebrate_sec - real_dt).max(0.0);
        }
        let mctx = self.mascot_context();
        self.mascot.tick(anim_dt, &mctx);
        if self.page_anim < 1.0 {
            self.page_anim = (self.page_anim + anim_dt * 6.8).min(1.0); // ~145ms smooth cross-fade + slide
        }
        if self.mouse_inside
            && !self.ghost_mode
            && matches!(self.mode, NotchMode::Collapsed | NotchMode::Minimal)
        {
            self.pill_hover_sec = (self.pill_hover_sec + real_dt).min(2.0);
        } else {
            self.pill_hover_sec = 0.0;
        }

        // Smooth 0.6s album accent palette cross-fade
        let (tgt1, tgt2) = self.active_track_accent();
        let pal_step = 1.0 - (-5.2 * anim_dt).exp();
        for c in 0..3 {
            self.blend_accent1[c] += (tgt1[c] as f32 - self.blend_accent1[c]) * pal_step;
            self.blend_accent2[c] += (tgt2[c] as f32 - self.blend_accent2[c]) * pal_step;
        }

        // Real Windows WASAPI peak meter + physical keyboard Volume/Mute HUD sync
        if self.screenshot_path.is_none() {
            let meter_on = self.is_playing
                && (self.has_live_media() || self.demo_music_preview)
                && !self.hidden_to_tray
                && !self.fullscreen_hidden;
            sys::set_audio_meter_active(meter_on);
            let raw_peak = if meter_on { sys::read_audio_peak() } else { 0.0 };
            let attack = if raw_peak > self.audio_peak { 0.45 } else { 0.16 };
            self.audio_peak += (raw_peak - self.audio_peak) * attack;

            if sys::is_wasapi_vol_ready() {
                let live_vol = sys::read_master_volume();
                let live_muted = sys::read_master_muted();
                if !self.vol_hud_initialized {
                    self.vol_hud_initialized = true;
                    self.volume_level = live_vol;
                    self.volume_muted = live_muted;
                    self.prev_sys_vol = live_vol;
                    self.prev_sys_muted = live_muted;
                } else {
                    let vol_changed = (live_vol - self.prev_sys_vol).abs() >= 0.01;
                    let mute_changed = live_muted != self.prev_sys_muted;
                    if vol_changed || mute_changed {
                        self.volume_level = live_vol;
                        self.volume_muted = live_muted;
                        self.prev_sys_vol = live_vol;
                        self.prev_sys_muted = live_muted;
                        if self.settings.hud_volume {
                            let is_muted = live_muted || live_vol <= 0.005;
                            let title = if is_muted { "Muted" } else { "Volume" };
                            let accent = if is_muted { [154, 164, 184] } else { [72, 168, 255] };
                            let disp = if is_muted { 0.0 } else { live_vol };
                            self.show_hud(title, "", Some(disp), accent);
                        }
                    }
                }
            }

            // Ghost click-through mode: check `global_cursor_logical` vs `last_notch_rect`
            // (never `WM_MOUSEMOVE`-driven `mouse_inside`) so WS_EX_TRANSPARENT never oscillates.
            let over_notch =
                if self.last_notch_rect.is_positive() && self.global_cursor_logical.is_some() {
                    self.cursor_over_notch()
                } else {
                    self.mouse_inside
                };
            let want_ghost = sys::is_ctrl_only_held()
                && !self.text_input_focused
                && !self.settings_open
                && (matches!(self.mode, NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek)
                    || over_notch);
            self.ghost_mode = want_ghost;
            let tgt_alpha = if want_ghost { 0.28 } else { 1.0 };
            let step = 1.0 - (-18.0 * anim_dt).exp();
            self.ghost_alpha += (tgt_alpha - self.ghost_alpha) * step;
            if (tgt_alpha - self.ghost_alpha).abs() < 0.005 {
                self.ghost_alpha = tgt_alpha;
            }
        }

        // Transition spring parameters per mode
        let (k, d) = if self.settings_open {
            (300.0, 25.63)
        } else if self.hud.is_some()
            && matches!(self.mode, NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek)
        {
            (110.0, 15.5)
        } else {
            match self.mode {
                NotchMode::Expanded => (300.0, 25.63),
                NotchMode::Collapsed | NotchMode::Peek => (420.0, 32.79),
                NotchMode::Minimal => (200.0, 29.0),
                NotchMode::Ask => (230.0, 19.0),
            }
        };
        self.spring_w.set_params(k, d);
        self.spring_h.set_params(k, d);

        let (tw, th) = self.target_notch_size();
        self.spring_w.step(tw, anim_dt, self.settings.fast_animation);
        self.spring_h.step(th, anim_dt, self.settings.fast_animation);
        self.bounce.step(0.0, anim_dt, true);

        // Poll live Windows GSMTC media sessions + live album artwork
        let mut latest_snap: Option<LiveMediaSnapshot> = None;
        let mut latest_art: Option<AlbumArt> = None;
        if let Some(ref bridge) = self.media_bridge {
            while let Ok(s) = bridge.rx.try_recv() {
                latest_snap = Some(s);
            }
            while let Ok(a) = bridge.art_rx.try_recv() {
                latest_art = Some(a);
            }
        }
        if let Some(snap) = latest_snap {
            let had_live = self.has_live_media();
            let prev_playing = self.live_media.is_playing;
            self.live_media = snap;
            if self.has_live_media() {
                self.demo_music_preview = false;
                self.is_playing = self.live_media.is_playing;
                let key = format!(
                    "{}|{}",
                    self.live_media.title.trim(),
                    self.live_media.artist.trim()
                );
                let track_changed = key != self.last_live_track_key;
                if track_changed {
                    // Clear stale album art from previous track
                    if self.album_art.as_ref().map(|a| a.track_key.as_str()) != Some(key.as_str()) {
                        self.album_art = None;
                        self.album_art_dirty = true;
                    }
                }
                let timeline_changed = self.live_media.timeline_updated_ft != self.prev_timeline_ft
                    || (self.live_media.timeline_raw_pos_sec - self.prev_timeline_raw_pos).abs() > 0.25;
                self.prev_timeline_ft = self.live_media.timeline_updated_ft;
                self.prev_timeline_raw_pos = self.live_media.timeline_raw_pos_sec;

                if track_changed {
                    self.track_pos_sec = self.live_media.position_sec;
                    self.lyrics_fine_offset_sec = 0.0;
                    self.lyric_scroll_pos = 0.0;
                    self.lyric_active_idx = 0;
                    self.lyric_line_anim = 1.0;
                } else if !self.live_media.is_playing {
                    self.track_pos_sec = self.live_media.position_sec;
                } else {
                    // Extrapolated position already includes (UtcNow - LastUpdatedTime), so compare smoothly:
                    let diff = self.live_media.position_sec - self.track_pos_sec;
                    if diff.abs() > 1.25 {
                        // User seeked or jumped cleanly
                        self.track_pos_sec = self.live_media.position_sec;
                    } else if (timeline_changed && diff.abs() > 0.20) || diff.abs() > 0.55 {
                        // Gentle phase lock without jarring backward jumps
                        self.track_pos_sec += diff * 0.65;
                    }
                }
                if track_changed || (!had_live && self.live_media.is_playing) || (!prev_playing && self.live_media.is_playing && self.hud.is_none()) {
                    let is_new_track = track_changed;
                    self.last_live_track_key = key.clone();
                    if is_new_track {
                        self.live_lyrics.clear();
                        self.live_lyrics_synced = false;
                        if self.settings.lyrics {
                            self.lyrics_loading = true;
                            let (tx, rx) = mpsc::channel();
                            self.lyrics_rx = Some(rx);
                            spawn_lrclib_lookup(
                                key,
                                self.live_media.title.clone(),
                                self.live_media.artist.clone(),
                                self.live_media.album.clone(),
                                self.live_media.duration_sec,
                                tx,
                            );
                        }
                    }
                    // Show Now Playing pill notification automatically when a song starts/changes,
                    // EXCEPT when the user is already looking at the Expanded Music player (avoids redundant overlap!)
                    if self.live_media.is_playing {
                        let (accent, _) = self.active_track_accent();
                        let src = self.active_track_source().to_string();
                        let artist = self.active_track_artist().to_string();
                        let already_viewing_music =
                            self.mode == NotchMode::Expanded && self.active_page == PageId::Music && !self.settings_open;
                        if !already_viewing_music {
                            let title = format!("♫ {}", self.live_media.title);
                            let sub = if artist.eq_ignore_ascii_case(&src) {
                                src.clone()
                            } else {
                                format!("{} · {}", artist, src)
                            };
                            self.show_hud(&title, &sub, None, accent);
                        }
                        if is_new_track && self.settings.notifications {
                            let time_label = format!("{:02}:{:02}", self.now.hour, self.now.minute);
                            self.notifications.insert(
                                0,
                                NotificationItem {
                                    app: src,
                                    title: self.live_media.title.clone(),
                                    body: artist,
                                    time_label,
                                    accent,
                                },
                            );
                            self.notifications.truncate(20);
                        }
                    }
                }
            } else if had_live {
                self.is_playing = false;
                self.last_live_track_key.clear();
                self.live_lyrics.clear();
                self.album_art = None;
                self.album_art_dirty = true;
            }
        }
        // Apply decoded album art after snapshot processing so key matches current track
        // and late browser thumbnails cleanly replace stale covers.
        if let Some(art) = latest_art {
            if self.has_live_media() && art.track_key == self.last_live_track_key {
                self.album_art = Some(art);
                self.album_art_dirty = true;
            }
        }

        // Poll async LRCLIB synced lyrics result
        let mut lrc_done = None;
        let mut lrc_disconnected = false;
        if let Some(rx) = &self.lyrics_rx {
            match rx.try_recv() {
                Ok(res) => lrc_done = Some(res),
                Err(mpsc::TryRecvError::Disconnected) => lrc_disconnected = true,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(res) = lrc_done {
            self.lyrics_rx = None;
            self.lyrics_loading = false;
            if res.track_key == self.last_live_track_key {
                self.live_lyrics = res.lines;
                self.live_lyrics_synced = res.is_synced;
                let (cur_i, _, _) = self.active_lyric_index_and_progress();
                self.lyric_active_idx = cur_i;
                self.lyric_scroll_pos = cur_i as f32;
                self.lyric_line_anim = 0.0;
            }
        } else if lrc_disconnected {
            self.lyrics_rx = None;
            self.lyrics_loading = false;
        }

        if self.is_playing && (self.has_live_media() || self.demo_music_preview) {
            self.track_pos_sec += real_dt;
            let dur = self.active_track_duration();
            if self.has_live_media() {
                if self.live_media.duration_sec > 1.0 && self.track_pos_sec > dur {
                    self.track_pos_sec = dur;
                }
            } else if self.demo_music_preview && self.track_pos_sec >= dur {
                self.track_pos_sec = 0.0;
                self.track_idx = (self.track_idx + 1) % DEMO_TRACKS.len();
            }
        }

        // Smoothly animate synced lyrics scroll position & line entrance transition
        if self.lyrics_peek_timer > 0.0 {
            self.lyrics_peek_timer -= real_dt;
            if self.lyrics_peek_timer <= 0.0 {
                self.lyrics_peek_offset = 0.0;
            }
        }
        let (cur_lrc_i, _, lrc_len) = self.active_lyric_index_and_progress();
        if lrc_len > 0 {
            if cur_lrc_i != self.lyric_active_idx {
                self.lyric_active_idx = cur_lrc_i;
                self.lyric_line_anim = 0.0;
            }
            let target = (cur_lrc_i as f32 + self.lyrics_peek_offset)
                .clamp(0.0, (lrc_len - 1) as f32);
            let delta = target - self.lyric_scroll_pos;
            if delta.abs() > 5.0 {
                // Jump close on big seek so scroll settles crisply
                self.lyric_scroll_pos = target - delta.signum() * 0.85;
            } else {
                let speed = if self.settings.fast_animation { 15.0 } else { 10.5 };
                let factor = 1.0 - (-speed * anim_dt).exp();
                self.lyric_scroll_pos += delta * factor;
                if (target - self.lyric_scroll_pos).abs() < 0.002 {
                    self.lyric_scroll_pos = target;
                }
            }
            self.lyric_line_anim = (self.lyric_line_anim + anim_dt * 3.4).min(1.0);
        }

        if self.pomo_running {
            self.pomo_remaining_sec -= real_dt;
            if self.pomo_remaining_sec <= 0.0 {
                self.complete_pomodoro_phase();
            }
        }

        if let Some(hud) = &mut self.hud {
            hud.remaining_sec -= real_dt;
            if hud.remaining_sec <= 0.0 {
                self.hud = None;
            }
        }

        if self.first_tip_timer > 0.0 {
            self.first_tip_timer = (self.first_tip_timer - real_dt).max(0.0);
        }

        if let Some((_, _, ref mut rem)) = self.undo_banner {
            *rem -= real_dt;
            if *rem <= 0.0 {
                self.undo_banner = None;
            }
        }

        if self.copied_toast_sec > 0.0 {
            self.copied_toast_sec = (self.copied_toast_sec - real_dt).max(0.0);
        }

        // Poll async Smart OCR result
        let mut ocr_done = None;
        let mut ocr_disconnected = false;
        if let Some(rx) = &self.ocr_rx {
            match rx.try_recv() {
                Ok(res) => ocr_done = Some(res),
                Err(mpsc::TryRecvError::Disconnected) => ocr_disconnected = true,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(res) = ocr_done {
            self.ocr_rx = None;
            self.ocr_busy = false;
            match res {
                Ok(text) => {
                    self.ocr_last_text = text.clone();
                    self.copy_to_clipboard(&text);
                    self.record_clipboard_item(text.clone());
                    self.ocr_result_open = true;
                    self.settings_open = false;
                    self.mode = NotchMode::Ask;
                    let preview: String = text.replace('\n', " ").chars().take(42).collect();
                    self.push_notification("Smart OCR", "Copied text from screen", &preview, [66, 214, 146]);
                }
                Err(err) => {
                    if err != "Cancelled" {
                        self.show_hud("Smart OCR", &err, None, [244, 114, 78]);
                    }
                }
            }
        } else if ocr_disconnected {
            self.ocr_rx = None;
            self.ocr_busy = false;
            self.show_hud("Smart OCR", "Capture ended unexpectedly", None, [244, 114, 78]);
        }

        // Poll async .ics calendar events
        let mut ics_done = None;
        let mut ics_disconnected = false;
        if let Some(rx) = &self.ics_rx {
            match rx.try_recv() {
                Ok(evts) => ics_done = Some(evts),
                Err(mpsc::TryRecvError::Disconnected) => ics_disconnected = true,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(evts) = ics_done {
            self.ics_rx = None;
            self.ics_events = evts;
        } else if ics_disconnected {
            self.ics_rx = None;
        }

        // Poll async AI Ask result
        let mut ai_done = None;
        let mut ai_disconnected = false;
        if let Some(rx) = &self.ai_rx {
            match rx.try_recv() {
                Ok(res) => ai_done = Some(res),
                Err(mpsc::TryRecvError::Disconnected) => ai_disconnected = true,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(res) = ai_done {
            self.ai_rx = None;
            self.ai_busy = false;
            match res {
                Ok(ans) => {
                    self.ask_result = Some(AskResult {
                        headline: ans,
                        detail: "Gemini AI".to_string(),
                        is_instant: true,
                    });
                }
                Err(err) => {
                    self.ask_result = Some(AskResult {
                        headline: err,
                        detail: "Check Settings -> Ask & AI".to_string(),
                        is_instant: false,
                    });
                }
            }
        } else if ai_disconnected {
            self.ai_rx = None;
            self.ai_busy = false;
            self.ask_result = Some(AskResult {
                headline: "AI request interrupted".to_string(),
                detail: "Please try again or check your connection.".to_string(),
                is_instant: false,
            });
        }

        // Hover-to-open (with 200ms dwell delay to prevent browser tab collisions),
        // Mouse-leave auto-collapse, and Smart Auto-Peek when foreground window is maximized.
        if self.screenshot_path.is_none() && !self.settings_open && !self.hidden_to_tray {
            self.update_ergonomics(real_dt);
        }

        // Periodic 1s sensor polling + runtime midnight rollover + 30-min ICS refresh + idle memory trim
        self.system_poll_accum += real_dt;
        if self.system_poll_accum >= 1.0 {
            let poll_elapsed = self.system_poll_accum;
            self.system_poll_accum = 0.0;
            let prev_day_key = self.now.day_key();
            self.now = now_local();
            let new_day_key = self.now.day_key();
            if new_day_key != prev_day_key {
                self.handle_day_rollover(prev_day_key, new_day_key);
            } else if self.water.day_key != new_day_key {
                let water_old = self.water.day_key;
                self.handle_day_rollover(water_old, new_day_key);
            }
            self.refresh_prayer();
            self.poll_system_sensors();

            if !self.calendar_ics_url.is_empty() {
                self.ics_refresh_accum += poll_elapsed;
                if self.ics_refresh_accum >= 1800.0 {
                    self.refresh_ics_calendar();
                }
            }

            if self.is_actively_animating() {
                self.idle_trim_accum = 0.0;
            } else if self.idle_trim_accum < 31.0 {
                self.idle_trim_accum += poll_elapsed;
                if self.idle_trim_accum >= 30.0 {
                    // Trim once after 30s of sustained idle (avoids periodic page-fault jitter)
                    if self.screenshot_path.is_none() && !cfg!(test) {
                        sys::trim_memory();
                    }
                    self.idle_trim_accum = 31.0;
                }
            }
        }
    }

    /// Shifts a 7-day focus history array forward by the exact calendar day delta.
    pub fn shift_focus_history(hist: &mut [u32; 7], from_day_key: u32, to_day_key: u32) -> bool {
        if from_day_key == to_day_key {
            return false;
        }
        let delta = match (
            crate::clock::days_from_day_key(from_day_key),
            crate::clock::days_from_day_key(to_day_key),
        ) {
            (Some(d1), Some(d2)) => d2 - d1,
            _ => 1,
        };
        if delta <= 0 {
            return false;
        }
        if delta >= 7 {
            *hist = [0; 7];
        } else {
            let shift = delta as usize;
            for i in 0..(7 - shift) {
                hist[i] = hist[i + shift];
            }
            for slot in &mut hist[(7 - shift)..] {
                *slot = 0;
            }
        }
        true
    }

    /// Rolls over Water, Focus 7-day history, and daily reminder/snooze gates at midnight.
    pub fn handle_day_rollover(&mut self, old_day_key: u32, new_day_key: u32) {
        if old_day_key == new_day_key {
            return;
        }
        let mut next_water = WaterState::empty_for_today(new_day_key);
        next_water.bottle_ml = self.water.bottle_ml;
        next_water.goal_ml = self.water.goal_ml;
        next_water.start_min = self.water.start_min;
        next_water.end_min = self.water.end_min;
        next_water.in_bottle_ml = self.water.bottle_ml;
        next_water.reminders_enabled = self.water.reminders_enabled;
        next_water.sip_ml = self.water.sip_ml;
        next_water.persist_disabled = self.water.persist_disabled;
        self.water = next_water;
        self.save_water();

        if Self::shift_focus_history(&mut self.focus_last_7_days, old_day_key, new_day_key) {
            self.focus_sessions_today = 0;
            self.save_focus();
        }

        self.water_snooze_until_min = -1;
        self.last_water_reminded_min = -100;
        self.last_prayer_notified_min = -1;
        self.last_todo_reminded_min = -1;
    }

    /// Handles 200ms hover dwell delay, auto-collapse, and Smart Auto-Peek when foreground
    /// windows on the notch's monitor are maximized (keeping browser tabs unobstructed).
    pub fn update_ergonomics(&mut self, dt: f32) {
        let pointer_over = self.mouse_inside || self.cursor_over_notch();
        if pointer_over {
            // Never collapse while the cursor is over the notch (even during Ghost Ctrl hold)
            self.hover_leave_timer = 0.0;
            if !self.ghost_mode
                && !self.settings.open_click
                && matches!(self.mode, NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek)
            {
                self.hover_enter_timer += dt;
                if self.hover_enter_timer >= 0.20 {
                    self.hover_enter_timer = 0.0;
                    self.mode = NotchMode::Expanded;
                    self.trigger_bounce();
                }
            } else {
                self.hover_enter_timer = 0.0;
            }
        } else {
            self.hover_enter_timer = 0.0;
            if self.mode == NotchMode::Expanded
                && !self.text_input_focused
                && !self.show_welcome_setup
            {
                self.hover_leave_timer += dt;
                if self.hover_leave_timer >= 0.65 {
                    self.hover_leave_timer = 0.0;
                    self.mode = if self.fg_maximized && self.settings.auto_peek {
                        NotchMode::Peek
                    } else if self.settings.minimal_notch {
                        NotchMode::Minimal
                    } else {
                        NotchMode::Collapsed
                    };
                    self.trigger_bounce();
                }
            } else if matches!(self.mode, NotchMode::Collapsed | NotchMode::Minimal)
                && self.fg_maximized
                && self.settings.auto_peek
                && self.hud.is_none()
            {
                self.mode = NotchMode::Peek;
            } else if self.mode == NotchMode::Peek && (!self.fg_maximized || !self.settings.auto_peek) {
                self.mode = if self.settings.minimal_notch {
                    NotchMode::Minimal
                } else {
                    NotchMode::Collapsed
                };
            }
        }
    }

    fn poll_system_sensors(&mut self) {
        // Keep headless --screenshot captures 100% side-effect free (no clipboard writes, no popups)
        if self.screenshot_path.is_some() {
            return;
        }
        let raw = sys::read_pc_telemetry();
        self.pc_telemetry = apply_telemetry_ema(self.pc_telemetry, raw);
        self.user_idle_sec = sys::user_idle_seconds();
        self.hw_poll_tick = self.hw_poll_tick.wrapping_add(1);

        // Wi-Fi SSID change popup (every 3s, zero subprocesses via wlanapi.dll)
        if self.settings.popup_wifi && self.hw_poll_tick % 3 == 0 {
            let ssid = sys::read_wifi_ssid();
            if let Some(ref prev) = self.prev_wifi_ssid {
                if *prev != ssid {
                    match &ssid {
                        Some(name) => {
                            self.show_hud("Wi-Fi Connected", name, None, [66, 214, 146]);
                        }
                        None => {
                            self.show_hud("Wi-Fi Disconnected", "No wireless network", None, [244, 114, 78]);
                        }
                    }
                }
            }
            self.prev_wifi_ssid = Some(ssid);
        }

        // Bluetooth / Wireless audio device switch popup (every 2s via WASAPI friendly name)
        if self.settings.popup_bluetooth && self.hw_poll_tick % 2 == 0 {
            let dev = sys::read_audio_device_name();
            if !dev.is_empty() {
                if let Some(ref prev) = self.prev_audio_dev {
                    if *prev != dev {
                        self.show_hud("Audio Connected", &dev, None, [82, 168, 255]);
                    }
                }
                self.prev_audio_dev = Some(dev);
            }
        }

        // Display brightness HUD via DDC/CI (every 2s, cached gently)
        if self.settings.hud_brightness && self.hw_poll_tick % 2 == 0 {
            if let Some(pct) = sys::read_display_brightness() {
                self.brightness_level = (pct as f32 / 100.0).clamp(0.0, 1.0);
                if let Some(prev) = self.prev_brightness {
                    if prev != pct {
                        self.show_hud(
                            "Brightness",
                            "",
                            Some(self.brightness_level),
                            [250, 206, 86],
                        );
                    }
                }
                self.prev_brightness = Some(pct);
            }
        }
        let bat = read_battery_status();
        if self.settings.popup_battery && bat.has_battery {
            if bat.charging != self.prev_charging {
                if bat.charging {
                    self.show_hud("Charging", "Charger connected", None, [56, 217, 132]);
                } else {
                    let msg = format!("{}% remaining", bat.percent);
                    self.show_hud("Charger unplugged", &msg, None, [242, 178, 68]);
                }
            } else if bat.charging && bat.percent >= 100 && self.prev_battery_pct < 100 {
                self.show_hud("Fully charged", "You can unplug", None, [56, 217, 132]);
            } else if !bat.charging && bat.percent < 11 && self.prev_battery_pct >= 11 {
                self.show_hud("Battery critical", "Plug in now", None, [242, 74, 74]);
            } else if !bat.charging && bat.percent < 21 && self.prev_battery_pct >= 21 {
                self.show_hud("Low battery", "Plug in soon", None, [242, 168, 56]);
            }
        }
        self.prev_battery_pct = bat.percent;
        self.prev_charging = bat.charging;
        self.battery = bat;

        let caps = is_caps_lock_on();
        if caps != self.caps_lock {
            self.caps_lock = caps;
            if self.settings.hud_caps {
                self.show_hud(
                    "Caps Lock",
                    if caps { "On" } else { "Off" },
                    None,
                    [150, 170, 255],
                );
            }
        }

        let lang = sys::current_input_language();
        if lang != self.prev_input_lang {
            self.prev_input_lang = lang.clone();
            if self.settings.hud_language {
                self.show_hud("Input language", &lang, None, [120, 190, 255]);
            }
        }

        // Prayer time reminder (on time and optional 10 min early)
        if self.settings.prayer && self.settings.prayer_reminder {
            let now_min = self.now.minutes_of_day() as i32;
            if now_min != self.last_prayer_notified_min {
                for i in 0..5 {
                    let pm = self.prayer_schedule.minutes[i] as i32;
                    if now_min == pm {
                        self.last_prayer_notified_min = now_min;
                        if self.settings.prayer_pause_media && self.is_playing {
                            self.media_toggle_play_pause();
                        }
                        let play_chime = self.settings.prayer_sound;
                        if self.settings.notifications {
                            self.push_notification_with_sound(
                                "Prayer",
                                PRAYER_NAMES[i],
                                "Time for prayer",
                                [66, 214, 146],
                                play_chime,
                            );
                        } else if play_chime {
                            sys::play_chime();
                        }
                        break;
                    } else if self.settings.prayer_early && now_min + 10 == pm {
                        self.last_prayer_notified_min = now_min;
                        self.push_notification_with_sound(
                            "Prayer",
                            PRAYER_NAMES[i],
                            "In 10 minutes",
                            [66, 214, 146],
                            self.settings.prayer_sound,
                        );
                        break;
                    }
                }
            }
        }

        // Gate 1 Hz clipboard polling on GetClipboardSequenceNumber to avoid OpenClipboard contention
        if self.settings.clipboard {
            let seq = sys::clipboard_sequence_number();
            if seq != 0 && seq != self.last_clipboard_seq {
                self.last_clipboard_seq = seq;
                if let Some(txt) = sys::clipboard_get_text() {
                    let trimmed = txt.trim().to_string();
                    if !trimmed.is_empty() && trimmed != self.last_clipboard_seen {
                        self.last_clipboard_seen = trimmed.clone();
                        self.record_clipboard_item(trimmed);
                    }
                }
            }
        }

        // Scheduled To-do start & end time reminders
        let now_min = self.now.minutes_of_day() as i32;
        if (self.settings.todo_start || self.settings.todo_end) && now_min != self.last_todo_reminded_min {
            let hhmm = format!("{:02}:{:02}", self.now.hour, self.now.minute);
            let mut alerts: Vec<(&'static str, String)> = Vec::new();
            for item in &self.todos {
                if item.done {
                    continue;
                }
                if self.settings.todo_start && !item.start_hhmm.is_empty() && item.start_hhmm == hhmm {
                    alerts.push(("Task starting", item.title.clone()));
                } else if self.settings.todo_end && !item.end_hhmm.is_empty() && item.end_hhmm == hhmm {
                    alerts.push(("Task time up", item.title.clone()));
                }
            }
            if !alerts.is_empty() {
                self.last_todo_reminded_min = now_min;
                for (kind, title) in alerts {
                    self.push_notification("To-do", kind, &title, [246, 194, 76]);
                }
            }
        }

        // Scheduled Water hydration reminder (respects active hours + Snooze)
        if self.water.reminders_enabled
            && self.water.taken_ml < self.water.goal_ml
            && now_min >= self.water.start_min as i32
            && now_min <= self.water.end_min as i32
            && now_min >= self.water_snooze_until_min
            && (now_min - self.last_water_reminded_min).abs() >= 60
        {
            let span = (self.water.end_min.saturating_sub(self.water.start_min)).max(60) as f32;
            let elapsed = (now_min - self.water.start_min as i32).max(0) as f32;
            let expected_ml = ((elapsed / span) * self.water.goal_ml as f32) as u32;
            if self.water.taken_ml + 150 < expected_ml {
                self.last_water_reminded_min = now_min;
                let rem = self.water.goal_ml.saturating_sub(self.water.taken_ml);
                self.push_notification(
                    "Water",
                    "Time for a sip",
                    &format!("{} ml left to reach your daily goal", rem),
                    [56, 189, 248],
                );
            }
        }
    }

    pub fn snooze_water(&mut self) {
        let mins = self.settings.snooze.max(1) as i32;
        self.water_snooze_until_min = (self.now.minutes_of_day() as i32 + mins).min(1439);
        self.show_hud(
            "Water snoozed",
            &format!("Next reminder in {}m", mins),
            None,
            [56, 189, 248],
        );
    }

    pub fn record_clipboard_item(&mut self, item: String) {
        self.clipboard_items.retain(|x| x != &item);
        self.clipboard_items.insert(0, item);
        let max = self.settings.clipboard_limit();
        self.clipboard_items.truncate(max);
        if self.settings.clipboard_keep {
            self.save_clipboard();
        }
    }

    pub fn copy_to_clipboard(&mut self, text: &str) {
        sys::clipboard_set_text(text);
        self.last_clipboard_seen = text.to_string();
        self.last_clipboard_seq = sys::clipboard_sequence_number();
        self.copied_toast_sec = 1.8;
    }

    pub fn complete_pomodoro_phase(&mut self) {
        self.pomo_running = false;
        match self.pomo_phase {
            PomodoroPhase::Focus => {
                self.focus_sessions_today += 1;
                self.focus_last_7_days[6] = self.focus_sessions_today;
                self.save_focus();
                self.mascot_celebrate_sec = 2.4;
                self.mascot.on_focus_complete();
                if self.pomo_session_in_round >= 4 {
                    self.pomo_phase = PomodoroPhase::LongBreak;
                    self.pomo_remaining_sec = (self.settings.long_break as f32) * 60.0;
                    self.push_notification(
                        "Pomodoro",
                        "Long break earned!",
                        &format!("{} min, you earned it", self.settings.long_break),
                        [62, 206, 148],
                    );
                } else {
                    self.pomo_phase = PomodoroPhase::ShortBreak;
                    self.pomo_remaining_sec = (self.settings.short_break as f32) * 60.0;
                    self.push_notification(
                        "Pomodoro",
                        "Time for a break",
                        &format!("{} min break", self.settings.short_break),
                        [62, 206, 148],
                    );
                }
            }
            PomodoroPhase::ShortBreak => {
                self.pomo_session_in_round = (self.pomo_session_in_round % 4) + 1;
                self.pomo_phase = PomodoroPhase::Focus;
                self.pomo_remaining_sec = (self.settings.focus as f32) * 60.0;
                self.push_notification(
                    "Pomodoro",
                    "Back to focus",
                    &format!("Session {} of 4 ({}m)", self.pomo_session_in_round, self.settings.focus),
                    [242, 118, 72],
                );
            }
            PomodoroPhase::LongBreak => {
                self.pomo_session_in_round = 1;
                self.pomo_phase = PomodoroPhase::Focus;
                self.pomo_remaining_sec = (self.settings.focus as f32) * 60.0;
                self.push_notification(
                    "Pomodoro",
                    "New round ready",
                    &format!("Back to focus, {}m", self.settings.focus),
                    [242, 118, 72],
                );
            }
        }
    }

    pub fn reset_pomodoro_current(&mut self) {
        self.pomo_running = false;
        self.pomo_remaining_sec = match self.pomo_phase {
            PomodoroPhase::Focus => (self.settings.focus as f32) * 60.0,
            PomodoroPhase::ShortBreak => (self.settings.short_break as f32) * 60.0,
            PomodoroPhase::LongBreak => (self.settings.long_break as f32) * 60.0,
        };
    }

    pub fn save_water(&self) {
        if self.screenshot_path.is_some() || cfg!(test) {
            return;
        }
        self.water.save();
    }

    pub fn drink_water(&mut self, amount_ml: u32) {
        self.water.taken_ml = self.water.taken_ml.saturating_add(amount_ml);
        self.water.in_bottle_ml = self.water.in_bottle_ml.saturating_sub(amount_ml);
        let h = (self.now.hour as usize) % 24;
        self.water.hours[h] = self.water.hours[h].saturating_add(amount_ml);
        self.water.reset_armed = false;
        self.save_water();
        self.mascot.on_water_logged();
        self.trigger_bounce();
        if self.water.in_bottle_ml == 0 {
            self.push_notification(
                "Water",
                "Time to Refill",
                "Your bottle is probably empty",
                [56, 178, 248],
            );
        }
    }

    pub fn refill_bottle(&mut self) {
        self.water.in_bottle_ml = self.water.bottle_ml;
        self.water.reset_armed = false;
        self.save_water();
        self.mascot.on_water_logged();
        self.trigger_bounce();
    }

    pub fn refresh_prayer(&mut self) {
        if self.settings.prayer_location == 1 {
            let lat = self.settings.custom_lat_x100 as f64 / 100.0;
            let lon = self.settings.custom_lon_x100 as f64 / 100.0;
            let tz = self.settings.custom_tz_x10 as f64 / 10.0;
            self.prayer_schedule = compute_prayer_schedule_coords(
                self.now,
                lat,
                lon,
                tz,
                self.settings.prayer_method as usize,
                self.settings.prayer_adj,
            );
        } else {
            self.prayer_schedule = compute_prayer_schedule(
                self.now,
                self.settings.prayer_city as usize,
                self.settings.prayer_method as usize,
                self.settings.prayer_adj,
            );
        }
    }

    /// Device-aware status ring:
    /// - Mode 0 (Auto): shows Battery ring on laptops (`has_battery == true`),
    ///   and automatically shows PC CPU / RAM Load Ring on Desktop PCs (`has_battery == false`)
    ///   with green -> amber -> coral color grading!
    /// - Mode 1: Today's water progress.
    /// - Mode 2: Tasks done today.
    /// - Mode 3: Off.
    pub fn status_ring_progress(&self) -> Option<(f32, [u8; 3], String)> {
        match self.settings.status_ring {
            0 => {
                if self.battery.has_battery {
                    let pct = self.battery.percent as f32 / 100.0;
                    let col = if self.battery.charging {
                        [62, 218, 134]
                    } else if self.battery.percent <= 10 {
                        [242, 74, 74]
                    } else if self.battery.percent <= 20 {
                        [244, 174, 58]
                    } else {
                        [110, 214, 152]
                    };
                    Some((pct, col, format!("{}%", self.battery.percent)))
                } else {
                    let load = (self.pc_telemetry.cpu_percent.max(self.pc_telemetry.ram_percent as f32) / 100.0)
                        .clamp(0.0, 1.0);
                    let col = if load >= 0.80 {
                        [244, 114, 78] // Coral (high load)
                    } else if load >= 0.55 {
                        [246, 194, 76] // Amber (moderate load)
                    } else {
                        [66, 214, 146] // Green (healthy)
                    };
                    let cpu_u = self.pc_telemetry.cpu_percent.round().clamp(0.0, 100.0) as u32;
                    let cpu_prog = (self.pc_telemetry.cpu_percent / 100.0).clamp(0.06, 1.0);
                    let lbl = format!("CPU {}%", cpu_u);
                    Some((cpu_prog, col, lbl))
                }
            }
            1 => {
                let p = self.water.progress();
                Some((p, [56, 178, 248], format!("{}%", (p * 100.0).round() as u32)))
            }
            2 => {
                let total = self.todos.len().max(1);
                let done = self.todos.iter().filter(|t| t.done).count();
                let p = done as f32 / total as f32;
                Some((p, [120, 224, 143], format!("{}/{}", done, self.todos.len())))
            }
            _ => None,
        }
    }

    pub fn update_ask(&mut self) {
        self.ask_result = evaluate_query(&self.ask_input);
    }

    fn sanitize_hhmm(raw: &str) -> String {
        let trimmed = raw.trim();
        if let Some((h_s, m_s)) = trimmed.split_once(':') {
            if let (Ok(h), Ok(m)) = (h_s.parse::<u32>(), m_s.parse::<u32>()) {
                if h <= 23 && m <= 59 {
                    return format!("{:02}:{:02}", h, m);
                }
            }
        }
        String::new()
    }

    pub fn add_todo(&mut self) {
        let title = self.new_todo_title.trim().to_string();
        if title.is_empty() {
            return;
        }
        if self.todos.len() >= 200 {
            self.show_hud("To-do limit", "Maximum 200 tasks reached", None, [244, 174, 58]);
            return;
        }
        self.todos.push(TodoItem {
            id: self.next_todo_id,
            title: title.chars().take(120).collect(),
            done: false,
            start_hhmm: Self::sanitize_hhmm(&self.new_todo_start),
            end_hhmm: Self::sanitize_hhmm(&self.new_todo_end),
        });
        self.next_todo_id += 1;
        self.new_todo_title.clear();
        self.new_todo_start.clear();
        self.new_todo_end.clear();
        self.save_todos();
    }

    pub fn save_todos(&self) {
        if self.screenshot_path.is_some() || cfg!(test) {
            return;
        }
        let path = Settings::data_dir().join("todo.txt");
        let mut out = String::new();
        for t in &self.todos {
            out.push_str(&format!(
                "{}|{}|{}|{}\n",
                if t.done { 1 } else { 0 },
                t.start_hhmm.replace(['|', '\r', '\n'], ""),
                t.end_hhmm.replace(['|', '\r', '\n'], ""),
                t.title.replace(['|', '\r', '\n'], " ")
            ));
        }
        if let Err(e) = sys::atomic_write_file(&path, out.as_bytes()) {
            crate::logger::error(&format!("Failed to save todos: {}", e));
        }
    }

    fn load_todos() -> Vec<TodoItem> {
        let path = Settings::data_dir().join("todo.txt");
        if path.exists() {
            if let Ok(txt) = fs::read_to_string(&path) {
                let mut list = Vec::new();
                for (idx, line) in txt.lines().take(200).enumerate() {
                    let parts: Vec<&str> = line.splitn(4, '|').collect();
                    if parts.len() == 4 {
                        list.push(TodoItem {
                            id: (idx as u64) + 1,
                            done: parts[0] == "1",
                            start_hhmm: parts[1].to_string(),
                            end_hhmm: parts[2].to_string(),
                            title: parts[3].to_string(),
                        });
                    }
                }
                return list;
            }
        }
        Vec::new()
    }

    pub fn save_shelf(&self) {
        if self.screenshot_path.is_some() || cfg!(test) {
            return;
        }
        let path = Settings::data_dir().join("shelf.txt");
        let mut out = String::new();
        for f in self.shelf_files.iter().take(100) {
            out.push_str(&format!(
                "{}|{}|{}\n",
                f.name.replace(['|', '\r', '\n'], " "),
                f.size_label.replace(['|', '\r', '\n'], " "),
                f.path.replace(['|', '\r', '\n'], "")
            ));
        }
        if let Err(e) = sys::atomic_write_file(&path, out.as_bytes()) {
            crate::logger::error(&format!("Failed to save shelf: {}", e));
        }
    }

    fn load_shelf() -> Vec<ShelfFile> {
        let path = Settings::data_dir().join("shelf.txt");
        if let Ok(txt) = fs::read_to_string(path) {
            let mut list = Vec::new();
            for line in txt.lines().take(100) {
                let parts: Vec<&str> = line.splitn(3, '|').collect();
                if parts.len() == 3 {
                    list.push(ShelfFile {
                        name: parts[0].to_string(),
                        size_label: parts[1].to_string(),
                        path: parts[2].to_string(),
                    });
                }
            }
            return list;
        }
        Vec::new()
    }

    pub fn encode_clipboard_line(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                c => out.push(c),
            }
        }
        out
    }

    pub fn decode_clipboard_line(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut chars = s.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        out
    }

    pub fn save_clipboard(&self) {
        if self.screenshot_path.is_some() || cfg!(test) {
            return;
        }
        let path = Settings::data_dir().join("clipboard.txt");
        let out = self
            .clipboard_items
            .iter()
            .map(|s| Self::encode_clipboard_line(s))
            .collect::<Vec<_>>()
            .join("\n");
        if let Err(e) = sys::atomic_write_file(&path, out.as_bytes()) {
            crate::logger::error(&format!("Failed to save clipboard: {}", e));
        }
    }

    fn load_clipboard(limit: usize) -> Vec<String> {
        let path = Settings::data_dir().join("clipboard.txt");
        if let Ok(txt) = fs::read_to_string(path) {
            return txt
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(Self::decode_clipboard_line)
                .take(limit)
                .collect();
        }
        Vec::new()
    }

    pub fn save_focus(&self) {
        if self.screenshot_path.is_some() || cfg!(test) {
            return;
        }
        let path = Settings::data_dir().join("focus.txt");
        let hist = self
            .focus_last_7_days
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let body = format!(
            "day={}\ntoday={}\nhist={}\n",
            self.now.day_key(),
            self.focus_sessions_today,
            hist
        );
        if let Err(e) = sys::atomic_write_file(&path, body.as_bytes()) {
            crate::logger::error(&format!("Failed to save focus history: {}", e));
        }
    }

    fn load_focus(today_key: u32) -> (u32, [u32; 7]) {
        let path = Settings::data_dir().join("focus.txt");
        let mut today = 0u32;
        let mut hist = [0u32; 7];
        if let Ok(txt) = fs::read_to_string(path) {
            let mut saved_day = today_key;
            for line in txt.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    match k.trim() {
                        "day" => saved_day = v.trim().parse().unwrap_or(today_key),
                        "today" => today = v.trim().parse().unwrap_or(0),
                        "hist" => {
                            for (i, p) in v.split(',').take(7).enumerate() {
                                if let Ok(n) = p.trim().parse() {
                                    hist[i] = n;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            if Self::shift_focus_history(&mut hist, saved_day, today_key) {
                today = 0;
            }
        }
        (today, hist)
    }

    pub fn next_prayer_summary(&self) -> (&'static str, String, String) {
        let idx = self.prayer_schedule.next_index;
        let name = PRAYER_NAMES.get(idx).copied().unwrap_or("Subuh");
        let min = self.prayer_schedule.minutes.get(idx).copied().unwrap_or(0);
        let hhmm = crate::prayer::format_hhmm(min);
        let rem = self.prayer_schedule.minutes_until_next;
        let h = rem / 60;
        let m = rem % 60;
        let in_str = if h > 0 {
            format!("in {}h {:02}m", h, m)
        } else {
            format!("in {}m", m)
        };
        (name, hhmm, in_str)
    }
}

/// Applies Exponential Moving Average (EMA) smoothing to live PC CPU & RAM telemetry
/// so transient 1-second background spikes don't cause jittery readouts in the dock.
pub(crate) fn apply_telemetry_ema(
    prev: sys::PcTelemetry,
    raw: sys::PcTelemetry,
) -> sys::PcTelemetry {
    let cpu_percent = if prev.cpu_percent <= 0.01 {
        raw.cpu_percent
    } else {
        (prev.cpu_percent * 0.72 + raw.cpu_percent * 0.28).clamp(0.0, 100.0)
    };
    let ram_percent = if prev.ram_percent == 0 {
        raw.ram_percent
    } else {
        ((prev.ram_percent as f32) * 0.75 + (raw.ram_percent as f32) * 0.25)
            .round()
            .clamp(0.0, 100.0) as u8
    };
    sys::PcTelemetry {
        cpu_percent,
        ram_percent,
        ..raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_ring_auto_adapts_to_laptop_vs_desktop_pc() {
        let mut st = AppState::new(Some(PathBuf::from("dummy.png")), false);
        st.settings.status_ring = 0; // Auto

        // Desktop PC (no battery) -> Auto shows concise PC CPU Load Ring
        st.battery.has_battery = false;
        st.pc_telemetry.cpu_percent = 34.0;
        st.pc_telemetry.ram_percent = 48;
        let pc_ring = st.status_ring_progress().expect("pc auto cpu ring");
        assert_eq!(pc_ring.2, "CPU 34%");

        // Laptop (battery present) -> Auto displays battery ring
        st.battery.has_battery = true;
        st.battery.percent = 72;
        let ring = st.status_ring_progress().expect("laptop auto ring");
        assert_eq!(ring.2, "72%");

        // Water mode still works on Desktop PC if user picks it explicitly
        st.battery.has_battery = false;
        st.settings.status_ring = 1;
        assert!(st.status_ring_progress().is_some());
    }

    #[test]
    fn clicking_lyric_line_seeks_with_offset() {
        let mut st = AppState::new(Some(PathBuf::from("dummy.png")), false);
        st.settings.lyrics_earlier = 2; // +0.6s
        st.lyrics_fine_offset_sec = 0.0;
        // Demo track 0 lyric[3]
        let target_ts = st.active_lyric_at(3).expect("lyric line 3").0;
        st.seek_to_lyric_index(3);
        assert!((st.track_pos_sec - (target_ts - 0.6).max(0.0)).abs() < 0.02);
        assert_eq!(st.lyric_active_idx, 3);
    }

    #[test]
    fn ai_ask_routes_natural_language_instead_of_offline_early_return() {
        let mut st = AppState::new(Some(PathBuf::from("dummy.png")), false);
        // Without API key, natural language should tell user to add Gemini API key (NOT "Offline mode active")
        st.ai_api_key.clear();
        st.ask_input = "explain rust borrow checker".to_string();
        st.submit_ask_query();
        let res = st.ask_result.as_ref().expect("ask result");
        assert!(res.headline.contains("API key"), "got: {}", res.headline);

        // Instant math still returns offline immediately without calling AI
        st.ask_input = "12 * 7 =".to_string();
        st.submit_ask_query();
        let math = st.ask_result.as_ref().expect("math result");
        assert!(math.is_instant);
        assert!(math.headline.contains("84"));
    }

    #[test]
    fn todo_end_time_defaults_empty_and_optional() {
        let mut st = AppState::new(Some(PathBuf::from("dummy.png")), false);
        assert!(st.new_todo_end.is_empty());
        st.todos.clear();
        st.new_todo_title = "Write tests".to_string();
        st.new_todo_start = "14:00".to_string();
        st.new_todo_end.clear();
        st.add_todo();
        assert_eq!(st.todos.len(), 1);
        assert_eq!(st.todos[0].start_hhmm, "14:00");
        assert!(st.todos[0].end_hhmm.is_empty());
    }

    #[test]
    fn hover_dwell_and_auto_peek_transitions() {
        let mut st = AppState::new(Some(PathBuf::from("dummy.png")), false);
        st.settings.open_click = false;
        st.settings.minimal_notch = false;
        st.settings.auto_peek = true;
        st.mode = NotchMode::Collapsed;
        st.mouse_inside = true;

        // 100ms dwell is NOT enough to expand (prevents browser tab accidental opens)
        st.update_ergonomics(0.10);
        assert_eq!(st.mode, NotchMode::Collapsed);

        // Reaching 200ms expands smoothly
        st.update_ergonomics(0.11);
        assert_eq!(st.mode, NotchMode::Expanded);

        // Mouse leaves while maximized window is active -> transitions to Peek after 0.65s
        st.mouse_inside = false;
        st.fg_maximized = true;
        st.update_ergonomics(0.70);
        assert_eq!(st.mode, NotchMode::Peek);

        // When maximized window goes away -> returns to Collapsed
        st.fg_maximized = false;
        st.update_ergonomics(0.05);
        assert_eq!(st.mode, NotchMode::Collapsed);
    }

    #[test]
    fn launch_options_apply_in_memory_overrides_and_live_canvas_fits_all_pages() {
        let mut st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            open_settings: false,
            preview_page: Some(PageId::Prayer),
            preview_skin: Some(2),
            preview_collapsed: false,
            preview_minimal: false,
            preview_ask: false,
            preview_all_pages: true,
            preview_welcome: false,
            preview_settings_tab: None,
            preview_empty: false,
            preview_text_scale: None,
            preview_style: None,
            ..LaunchOptions::default()
        });
        assert_eq!(st.active_page, PageId::Prayer);
        assert_eq!(st.settings.mascot_skin, 2);
        assert_eq!(st.settings.visible_pages().len(), 8);
        assert!(!st.show_welcome_setup);

        // Verify ALL 8 expanded pages share identical calm 616x196 inner dimensions (+ pad)
        // across all 4 dock styles (TopEdge, Floating, LeftEdge, RightEdge) and fit inside live_canvas_size
        let (cw, ch) = st.live_canvas_size();
        for &(style, expected_pad_w, expected_pad_h) in &[
            (0u32, 24.0_f32, 8.0_f32),
            (1u32, 12.0_f32, 12.0_f32),
            (2u32, 8.0_f32, 24.0_f32),
            (3u32, 8.0_f32, 24.0_f32),
        ] {
            st.settings.notch_style = style;
            st.settings.lyrics = true;
            st.show_lyrics_panel = true;
            for page in PageId::ALL {
                st.active_page = page;
                st.mode = NotchMode::Expanded;
                let (tw, th) = st.target_notch_size();
                assert_eq!(
                    (tw, th),
                    (616.0 + expected_pad_w, 196.0 + expected_pad_h),
                    "page {:?} style {} should have uniform 616x196 inner size",
                    page,
                    style
                );
                assert!(tw <= cw, "page {:?} style {} width {} > canvas {}", page, style, tw, cw);
                assert!(th <= ch, "page {:?} style {} height {} > canvas {}", page, style, th, ch);
            }
            // Welcome setup also shares the exact 616x196 dock geometry
            st.show_welcome_setup = true;
            assert_eq!(
                st.target_notch_size(),
                (616.0 + expected_pad_w, 196.0 + expected_pad_h)
            );
            st.show_welcome_setup = false;
        }

        // Side edges use compact vertical idle capsules when Collapsed / Minimal / Peek
        for &side_style in &[2u32, 3u32] {
            st.settings.notch_style = side_style;
            st.is_playing = false;
            st.pomo_running = false;
            st.mode = NotchMode::Collapsed;
            let (sw, sh) = st.target_notch_size();
            assert!(sw < 60.0 && sh > 160.0, "side collapsed should be vertical capsule, got ({}, {})", sw, sh);
            st.mode = NotchMode::Minimal;
            let (mw, mh) = st.target_notch_size();
            assert!(mw < 60.0 && mh > 130.0, "side minimal should be vertical capsule, got ({}, {})", mw, mh);
            st.mode = NotchMode::Peek;
            let (pw, ph) = st.target_notch_size();
            assert!(pw < 16.0 && ph > 48.0, "side peek should be vertical strip, got ({}, {})", pw, ph);
        }

        // Verify Settings canvas encloses Settings target size (640x480 inner + 12px pad)
        st.settings_open = true;
        let (sw, sh) = st.target_notch_size();
        assert_eq!((sw, sh), (652.0, 492.0));
        let (scw, sch) = st.live_canvas_size();
        assert!(sw <= scw && sh <= sch);

        // Verify --welcome and --settings-tab CLI preview overrides
        let welcome_st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            preview_welcome: true,
            ..LaunchOptions::default()
        });
        assert!(welcome_st.show_welcome_setup);
        assert!(!welcome_st.settings_open);
        assert_eq!(welcome_st.mode, NotchMode::Expanded);

        let tab_st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            open_settings: true,
            preview_settings_tab: Some(SettingsSection::DailyTools),
            ..LaunchOptions::default()
        });
        assert!(tab_st.settings_open);
        assert_eq!(tab_st.settings_section, SettingsSection::DailyTools);
        assert!(!tab_st.show_welcome_setup);
    }

    #[test]
    fn real_user_starts_without_fake_demo_data() {
        // Real run (no screenshot_path) must never activate fake demo music or prefill Ask
        let real_st = AppState::new_with_options(LaunchOptions::default());
        assert!(!real_st.demo_music_preview);
        assert!(!real_st.is_playing);
        assert!(real_st.ask_input.is_empty());
        assert!(real_st.ask_result.is_none());

        // --empty preview flag guarantees completely empty Music/Tasks/Clipboard/Ask for QA
        let mut empty_st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            preview_empty: true,
            preview_text_scale: Some(2),
            ..LaunchOptions::default()
        });
        assert!(!empty_st.demo_music_preview);
        assert!(!empty_st.is_playing);
        assert!(empty_st.todos.is_empty());
        assert!(empty_st.clipboard_items.is_empty());
        assert!(empty_st.ask_input.is_empty());
        assert!(empty_st.ask_result.is_none());
        assert_eq!(empty_st.settings.text_scale, 2);

        // Opt-in demo preview works on demand and stops cleanly
        empty_st.start_demo_music_preview();
        assert!(empty_st.demo_music_preview);
        assert!(empty_st.is_playing);
        empty_st.stop_demo_music_preview();
        assert!(!empty_st.demo_music_preview);
        assert!(!empty_st.is_playing);
    }

    #[test]
    fn undo_restores_deleted_todo_and_cleared_clipboard() {
        let mut st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            preview_empty: true,
            ..LaunchOptions::default()
        });
        st.todos.push(TodoItem {
            id: 10,
            title: "Call mom".to_string(),
            done: false,
            start_hhmm: String::new(),
            end_hhmm: String::new(),
        });
        st.todos.push(TodoItem {
            id: 11,
            title: "Ship update".to_string(),
            done: false,
            start_hhmm: String::new(),
            end_hhmm: String::new(),
        });

        st.delete_todo(10);
        assert_eq!(st.todos.len(), 1);
        assert_eq!(st.todos[0].id, 11);
        assert!(st.undo_banner.is_some());

        st.apply_undo();
        assert_eq!(st.todos.len(), 2);
        assert_eq!(st.todos[0].id, 10);
        assert_eq!(st.todos[0].title, "Call mom");
        assert!(st.undo_banner.is_none());

        // Clipboard clear + undo
        st.clipboard_items = vec!["Alpha".to_string(), "Beta".to_string()];
        st.clear_clipboard();
        assert!(st.clipboard_items.is_empty());
        assert!(st.undo_banner.is_some());

        st.apply_undo();
        assert_eq!(
            st.clipboard_items,
            vec!["Alpha".to_string(), "Beta".to_string()]
        );
        assert!(st.undo_banner.is_none());

        // Undo banner expires cleanly after 5s
        st.clear_clipboard();
        assert!(st.undo_banner.is_some());
        for _ in 0..120 {
            st.tick(0.05);
        }
        assert!(st.undo_banner.is_none());
    }

    #[test]
    fn pomodoro_and_timers_use_unclamped_real_dt_at_1hz_idle() {
        let mut st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            preview_empty: true,
            ..LaunchOptions::default()
        });
        st.pomo_running = true;
        st.pomo_remaining_sec = 60.0;
        st.show_hud("Test", "HUD", None, [72, 168, 255]);
        let start_anim = st.anim_time;

        // 10 ticks at 1 Hz (1.0s each) must subtract 10 real seconds from Pomodoro,
        // expire the 4.5s HUD, while keeping `anim_time` clamped to 0.05s per tick.
        for _ in 0..10 {
            st.tick(1.0);
        }
        assert!(
            (st.pomo_remaining_sec - 50.0).abs() < 0.01,
            "Pomodoro should advance by 10s, got remaining {}",
            st.pomo_remaining_sec
        );
        assert!(st.hud.is_none(), "4.5s HUD should expire during 10s of 1 Hz ticks");
        assert!(
            (st.anim_time - start_anim - 0.50).abs() < 0.01,
            "anim_time must remain clamped to 0.05s per tick"
        );
    }

    #[test]
    fn demo_music_preview_guard_blocks_fake_track_and_playback_leakage() {
        let mut st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            preview_empty: true,
            ..LaunchOptions::default()
        });
        assert!(!st.has_live_media());
        assert!(!st.demo_music_preview);
        assert!(st.active_track_title().is_empty());
        assert!(st.active_track_artist().is_empty());
        assert!(st.current_lyric_line().is_empty());
        assert_eq!(st.active_lyric_count(), 0);
        assert_eq!(st.lyric_active_idx, 0);
        assert!((st.lyric_scroll_pos - 0.0).abs() < 1e-4);

        // Toggling play/pause without live media or demo preview must not fake playback
        st.media_toggle_play_pause();
        assert!(!st.is_playing);
        st.tick(1.0);
        assert!((st.track_pos_sec - 0.0).abs() < 1e-4);
    }

    #[test]
    fn clipboard_windows_path_escape_roundtrip_and_undo_merge() {
        let samples = [
            r"C:\new_folder\notes.txt",
            "line1\r\nline2\\nliteral\nline3\\",
            r"\\server\share\readme.md",
        ];
        for s in samples {
            let encoded = AppState::encode_clipboard_line(s);
            assert!(!encoded.contains('\n') && !encoded.contains('\r'));
            assert_eq!(AppState::decode_clipboard_line(&encoded), s);
        }

        // Undo merges freshly copied items ahead of restored items without clobbering
        let mut st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            preview_empty: true,
            ..LaunchOptions::default()
        });
        st.clipboard_items = vec!["Old1".to_string(), "Old2".to_string()];
        st.clear_clipboard();
        st.record_clipboard_item("Fresh".to_string());
        st.apply_undo();
        assert_eq!(
            st.clipboard_items,
            vec!["Fresh".to_string(), "Old1".to_string(), "Old2".to_string()]
        );
    }

    #[test]
    fn midnight_rollover_resets_water_snooze_and_shifts_focus_history() {
        let mut st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            preview_empty: true,
            ..LaunchOptions::default()
        });
        assert_eq!(st.water.taken_ml, 0);
        assert_eq!(st.water.hours, [0; 24]);

        st.water.goal_ml = 2200;
        st.water.day_key = 20261226;
        st.drink_water(300);
        assert_eq!(st.water.taken_ml, 300);
        st.focus_sessions_today = 4;
        st.focus_last_7_days = [1, 2, 3, 4, 5, 6, 4];
        st.water_snooze_until_min = 1439;
        st.last_prayer_notified_min = 1200;
        st.last_todo_reminded_min = 1100;

        st.handle_day_rollover(20261226, 20261227);
        assert_eq!(st.water.day_key, 20261227);
        assert_eq!(st.water.taken_ml, 0);
        assert_eq!(st.water.hours, [0; 24]);
        assert_eq!(st.water.goal_ml, 2200, "User goal must be preserved across midnight");
        assert_eq!(st.focus_sessions_today, 0);
        assert_eq!(st.focus_last_7_days, [2, 3, 4, 5, 6, 4, 0]);
        assert_eq!(st.water_snooze_until_min, -1);
        assert_eq!(st.last_prayer_notified_min, -1);
        assert_eq!(st.last_todo_reminded_min, -1);

        // Multi-day absence (3 days) shifts by 3 slots; >=7 days zeroes all
        let mut hist = [1, 2, 3, 4, 5, 6, 7];
        assert!(AppState::shift_focus_history(&mut hist, 20261220, 20261223));
        assert_eq!(hist, [4, 5, 6, 7, 0, 0, 0]);
        assert!(AppState::shift_focus_history(&mut hist, 20261223, 20261231));
        assert_eq!(hist, [0; 7]);
    }

    #[test]
    fn disconnected_receivers_ghost_mode_and_shared_contracts_work() {
        let mut st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            preview_empty: true,
            ..LaunchOptions::default()
        });

        // 1. Idle HUD size matches shared Floating contract (322x72)
        st.mode = NotchMode::Peek;
        st.show_hud("Volume", "", Some(0.5), [72, 168, 255]);
        assert_eq!(st.target_notch_size(), (322.0, 72.0));
        st.hud = None;

        // 2. All 4 disconnected receivers clear busy flags cleanly
        let (tx1, rx1) = mpsc::channel();
        drop(tx1);
        st.lyrics_loading = true;
        st.lyrics_rx = Some(rx1);

        let (tx3, rx3) = mpsc::channel();
        drop(tx3);
        st.ocr_busy = true;
        st.ocr_rx = Some(rx3);

        let (tx4, rx4) = mpsc::channel();
        drop(tx4);
        st.ics_rx = Some(rx4);

        let (tx5, rx5) = mpsc::channel();
        drop(tx5);
        st.ai_busy = true;
        st.ai_rx = Some(rx5);

        st.tick(0.02);
        assert!(!st.lyrics_loading && st.lyrics_rx.is_none());
        assert!(!st.ocr_busy && st.ocr_rx.is_none());
        assert!(st.ics_rx.is_none());
        assert!(!st.ai_busy && st.ai_rx.is_none());

        // 3. Ghost mode while hovering Expanded notch must NOT collapse it
        st.hud = None;
        st.mode = NotchMode::Expanded;
        st.mouse_inside = true;
        st.ghost_mode = true;
        st.update_ergonomics(1.0);
        assert_eq!(st.mode, NotchMode::Expanded);

        // 4. add_todo clears new_todo_start and new_todo_end
        st.new_todo_title = "First".to_string();
        st.new_todo_start = "09:00".to_string();
        st.new_todo_end = "10:00".to_string();
        st.add_todo();
        assert!(st.new_todo_start.is_empty());
        assert!(st.new_todo_end.is_empty());

        // 5. add_shelf_file_path pins and deduplicates
        st.shelf_files.clear();
        st.add_shelf_file_path(PathBuf::from(r"C:\Temp\demo.txt"));
        st.add_shelf_file_path(PathBuf::from(r"c:\temp\DEMO.txt"));
        assert_eq!(st.shelf_files.len(), 1);
        assert_eq!(st.shelf_files[0].name, "demo.txt");
    }

    #[test]
    fn pomodoro_custom_adjust_clamps_and_updates_idle_timer() {
        let mut st = AppState::new_with_options(LaunchOptions {
            screenshot_path: Some(PathBuf::from("dummy.png")),
            ..LaunchOptions::default()
        });
        st.pomo_running = false;
        st.pomo_phase = PomodoroPhase::Focus;
        st.settings.focus = 25;
        st.adjust_focus_minutes(10);
        assert_eq!(st.settings.focus, 35);
        assert!((st.pomo_remaining_sec - 35.0 * 60.0).abs() < 1.0);

        st.adjust_focus_minutes(500);
        assert_eq!(st.settings.focus, 180);
        st.adjust_focus_minutes(-500);
        assert_eq!(st.settings.focus, 1);

        st.pomo_phase = PomodoroPhase::ShortBreak;
        st.settings.short_break = 5;
        st.adjust_break_minutes(7);
        assert_eq!(st.settings.short_break, 12);
        assert!((st.pomo_remaining_sec - 12.0 * 60.0).abs() < 1.0);
    }
}
