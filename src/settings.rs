use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// Page identifiers matching the 8-page architecture (default order 0x76543210).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageId {
    Music = 0,
    Pomodoro = 1,
    Water = 2,
    Shelf = 3,
    Todo = 4,
    Prayer = 5,
    Today = 6,
    Widgets = 7,
}

impl PageId {
    pub const ALL: [PageId; 8] = [
        PageId::Music,
        PageId::Pomodoro,
        PageId::Water,
        PageId::Shelf,
        PageId::Todo,
        PageId::Prayer,
        PageId::Today,
        PageId::Widgets,
    ];

    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Music),
            1 => Some(Self::Pomodoro),
            2 => Some(Self::Water),
            3 => Some(Self::Shelf),
            4 => Some(Self::Todo),
            5 => Some(Self::Prayer),
            6 => Some(Self::Today),
            7 => Some(Self::Widgets),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "music" => Some(Self::Music),
            "pomodoro" | "pomo" => Some(Self::Pomodoro),
            "water" => Some(Self::Water),
            "shelf" => Some(Self::Shelf),
            "todo" | "to-do" => Some(Self::Todo),
            "prayer" => Some(Self::Prayer),
            "today" => Some(Self::Today),
            "widgets" | "widget" => Some(Self::Widgets),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Pomodoro => "Pomodoro",
            Self::Water => "Water",
            Self::Shelf => "Shelf",
            Self::Todo => "To-do",
            Self::Prayer => "Prayer",
            Self::Today => "Today",
            Self::Widgets => "Widgets",
        }
    }

    pub fn short_icon(self) -> &'static str {
        match self {
            Self::Music => "♫",
            Self::Pomodoro => "⏱",
            Self::Water => "💧",
            Self::Shelf => "▣",
            Self::Todo => "☑",
            Self::Prayer => "☆",
            Self::Today => "★",
            Self::Widgets => "⊞",
        }
    }
}

/// Curated workspace presets controlling which pages appear in the dock rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspacePreset {
    Essential,
    Productivity,
    Complete,
}

impl WorkspacePreset {
    pub const ALL: [WorkspacePreset; 3] = [
        Self::Essential,
        Self::Productivity,
        Self::Complete,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Essential => "Essential",
            Self::Productivity => "Productivity",
            Self::Complete => "Complete",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Essential => "Music, File Shelf, Today",
            Self::Productivity => "Music, Focus, Tasks, Shelf, Today",
            Self::Complete => "All 8 daily tools",
        }
    }

    pub fn pages(self) -> &'static [PageId] {
        match self {
            Self::Essential => &[PageId::Music, PageId::Shelf, PageId::Today],
            Self::Productivity => &[
                PageId::Music,
                PageId::Pomodoro,
                PageId::Todo,
                PageId::Shelf,
                PageId::Today,
            ],
            Self::Complete => &PageId::ALL,
        }
    }
}

/// Widget identifiers for the 8 dashboard widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetKind {
    ThisWeek = 0,
    NextPrayer = 1,
    Water = 2,
    FocusToday = 3,
    WorldClock = 4,
    Battery = 5,
    Moon = 6,
    Countdown = 7,
}

impl WidgetKind {
    pub const ALL: [WidgetKind; 8] = [
        WidgetKind::ThisWeek,
        WidgetKind::NextPrayer,
        WidgetKind::Water,
        WidgetKind::FocusToday,
        WidgetKind::WorldClock,
        WidgetKind::Battery,
        WidgetKind::Moon,
        WidgetKind::Countdown,
    ];

    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::ThisWeek,
            1 => Self::NextPrayer,
            2 => Self::Water,
            3 => Self::FocusToday,
            4 => Self::WorldClock,
            5 => Self::Battery,
            6 => Self::Moon,
            7 => Self::Countdown,
            _ => Self::ThisWeek,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ThisWeek => "This week",
            Self::NextPrayer => "Next prayer",
            Self::Water => "Water",
            Self::FocusToday => "Focus today",
            Self::WorldClock => "World clock",
            Self::Battery => "Battery",
            Self::Moon => "Moon",
            Self::Countdown => "Countdown",
        }
    }
}

/// Notch visual size presets.
pub const NOTCH_SIZES: [(u32, &str); 5] = [
    (0, "Auto"),
    (100, "Small (100%)"),
    (115, "Medium (115%)"),
    (130, "Large (130%)"),
    (150, "Extra large (150%)"),
];

/// Status ring display modes.
pub const STATUS_RING_LABELS: [&str; 4] = [
    "Auto (Battery)",
    "Today's water",
    "Tasks done today",
    "No ring",
];

/// Dark theme presets in Settings -> Appearance.
pub const THEME_LABELS: [&str; 3] = [
    "Frosted Obsidian",
    "OLED Pitch Black",
    "Slate Mica",
];

/// Lyrics timing lead presets.
pub const LYRICS_OFFSETS: [(u32, &str, f32); 4] = [
    (0, "Off", 0.0),
    (1, "0.3 s", 0.3),
    (2, "0.6 s", 0.6),
    (3, "1.0 s", 1.0),
];

/// Persisted dock anchor placement modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockStyle {
    TopEdge = 0,
    Floating = 1,
    LeftEdge = 2,
    RightEdge = 3,
}

impl DockStyle {
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::TopEdge,
            2 => Self::LeftEdge,
            3 => Self::RightEdge,
            _ => Self::Floating,
        }
    }

    pub fn is_side(self) -> bool {
        matches!(self, Self::LeftEdge | Self::RightEdge)
    }

    pub fn is_attached_edge(self) -> bool {
        !matches!(self, Self::Floating)
    }

    pub fn edge_phrase(self) -> &'static str {
        match self {
            Self::LeftEdge => "left edge",
            Self::RightEdge => "right edge",
            Self::TopEdge | Self::Floating => "top edge",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiProvider {
    Gemini = 0,
    OpenAi = 1,
    OpenRouter = 2,
    Groq = 3,
    DeepSeek = 4,
    Custom = 5,
}

impl AiProvider {
    pub const ALL: [Self; 6] = [
        Self::Gemini,
        Self::OpenAi,
        Self::OpenRouter,
        Self::Groq,
        Self::DeepSeek,
        Self::Custom,
    ];

    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Gemini,
            1 => Self::OpenAi,
            2 => Self::OpenRouter,
            3 => Self::Groq,
            4 => Self::DeepSeek,
            _ => Self::Custom,
        }
    }

    pub fn as_u32(self) -> u32 {
        self as u32
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Gemini => "Gemini",
            Self::OpenAi => "OpenAI",
            Self::OpenRouter => "OpenRouter",
            Self::Groq => "Groq",
            Self::DeepSeek => "DeepSeek",
            Self::Custom => "Custom",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Gemini => "gemini-2.0-flash",
            Self::OpenAi => "gpt-4o-mini",
            Self::OpenRouter => "google/gemini-2.0-flash-001",
            Self::Groq => "llama-3.3-70b-versatile",
            Self::DeepSeek => "deepseek-chat",
            Self::Custom => "llama3.2",
        }
    }

    pub fn default_endpoint(self) -> &'static str {
        match self {
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta/models",
            Self::OpenAi => "https://api.openai.com/v1/chat/completions",
            Self::OpenRouter => "https://openrouter.ai/api/v1/chat/completions",
            Self::Groq => "https://api.groq.com/openai/v1/chat/completions",
            Self::DeepSeek => "https://api.deepseek.com/chat/completions",
            Self::Custom => "http://localhost:11434/v1/chat/completions",
        }
    }

    pub fn key_url(self) -> &'static str {
        match self {
            Self::Gemini => "https://aistudio.google.com/apikey",
            Self::OpenAi => "https://platform.openai.com/api-keys",
            Self::OpenRouter => "https://openrouter.ai/keys",
            Self::Groq => "https://console.groq.com/keys",
            Self::DeepSeek => "https://platform.deepseek.com/api_keys",
            Self::Custom => "https://ollama.com/download",
        }
    }

    pub fn key_btn_label(self) -> &'static str {
        match self {
            Self::Gemini | Self::OpenRouter | Self::Groq => "Get Free Key",
            Self::OpenAi | Self::DeepSeek => "Get API Key",
            Self::Custom => "Ollama Docs",
        }
    }

    pub fn requires_api_key(self) -> bool {
        !matches!(self, Self::Custom)
    }
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub sound: bool,
    pub lyrics: bool,
    pub todo_start: bool,
    pub todo_end: bool,
    pub snooze: u32,
    pub week_monday: bool,
    pub focus: u32,
    pub short_break: u32,
    pub long_break: u32,
    pub hud_volume: bool,
    pub hud_brightness: bool,
    pub hud_caps: bool,
    pub hud_language: bool,
    pub popup_battery: bool,
    pub popup_wifi: bool,
    pub popup_bluetooth: bool,
    pub open_click: bool,
    pub page_icons: bool,
    pub fast_animation: bool,
    pub shelf_clear: bool,
    pub calendar_week: bool,
    pub hide_fullscreen: bool,
    pub prayer: bool,
    pub prayer_city: u32,
    pub prayer_reminder: bool,
    pub prayer_early: bool,
    pub prayer_sound: bool,
    pub prayer_adj: [u32; 5], // stored 0..20, offset = val - 10
    pub prayer_pause_media: bool,
    pub clipboard: bool,
    pub clipboard_max: u32, // 0 -> 5, 1 -> 15, 2 -> 30, 3 -> 50
    pub clipboard_keep: bool,
    pub status_ring: u32, // 0=Auto/Battery, 1=Water, 2=Tasks, 3=Off
    pub todo_ordered: bool,
    pub notch_style: u32, // 0=TopEdge, 1=Floating, 2=LeftEdge, 3=RightEdge
    pub theme: u32,       // 0=Frosted Obsidian, 1=OLED Pitch Black, 2=Slate Mica
    pub auto_peek: bool,  // Auto-peek slim strip when foreground app is maximized
    pub glass: bool,
    pub glass_tint: u32, // 0..100, default 40
    pub notifications: bool,
    pub notification_preview: bool,
    pub today_page: bool,
    pub widgets_page: bool,
    pub widget_left: u32,
    pub widget_right: u32,
    pub widget_city1: u32,
    pub widget_city2: u32,
    pub widget_event: u32,
    pub lyrics_earlier: u32,
    pub motion_blur: bool,
    pub page_order: u32,
    pub page_hidden: u32,
    pub prayer_location: u32,
    pub prayer_method: u32,
    pub show_clock: bool,
    // Extra UI & Companion settings
    pub show_mascot: bool,
    pub mascot_skin: u32, // 0=Kibo, 1=Mochi, 2=Lumi, 3=Kuro
    pub minimal_notch: bool,
    pub notch_size_pct: u32,
    pub monitor_index: u32,
    pub custom_lat_x100: i32, // Worldwide prayer latitude * 100 (e.g. -621 = -6.21)
    pub custom_lon_x100: i32, // Worldwide prayer longitude * 100
    pub custom_tz_x10: i32,   // UTC offset * 10 (e.g. 70 = UTC+7.0)
    pub onboarding_done: bool,
    pub first_tip_shown: bool,
    pub text_scale: u32, // 0=Standard (1.00x), 1=Comfortable (1.09x), 2=Large (1.16x)
    pub ai_provider: u32, // 0=Gemini, 1=OpenAI, 2=OpenRouter, 3=Groq, 4=DeepSeek, 5=Custom
    pub ai_model: String,
    pub ai_base_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sound: true,
            lyrics: true,
            todo_start: true,
            todo_end: true,
            snooze: 10,
            week_monday: false,
            focus: 25,
            short_break: 5,
            long_break: 15,
            hud_volume: true,
            hud_brightness: true,
            hud_caps: true,
            hud_language: true,
            popup_battery: true,
            popup_wifi: true,
            popup_bluetooth: true,
            open_click: false,
            page_icons: true,
            fast_animation: false,
            shelf_clear: false,
            calendar_week: false,
            hide_fullscreen: true,
            prayer: false, // Brand-new default uses Productivity preset (Music, Focus, Shelf, Tasks, Today)
            prayer_city: 17, // Jakarta
            prayer_reminder: true,
            prayer_early: false,
            prayer_sound: false,
            prayer_adj: [10, 10, 10, 10, 10],
            prayer_pause_media: false,
            clipboard: true,
            clipboard_max: 3, // Pro unlocked: up to 50 items
            clipboard_keep: true, // Pro unlocked: remember after restart
            status_ring: 0,
            todo_ordered: false,
            notch_style: 1, // Floating looks ultra-clean, Classic also 1-click
            theme: 0,       // Frosted Obsidian default
            auto_peek: true,
            glass: true,
            glass_tint: 40,
            notifications: true,
            notification_preview: true,
            today_page: true,
            widgets_page: false,
            widget_left: 0,  // This week
            widget_right: 1, // Next prayer
            widget_city1: 5, // Tokyo
            widget_city2: 13, // London
            widget_event: 1, // Ramadan
            lyrics_earlier: 0,
            motion_blur: false,
            page_order: 0x7654_3210,
            page_hidden: (1 << 2) | (1 << 5) | (1 << 7), // Productivity preset default
            prayer_location: 0,
            prayer_method: 0, // Kemenag RI
            show_clock: true,
            show_mascot: true,
            mascot_skin: 0, // Kibo default
            minimal_notch: false,
            notch_size_pct: 0, // Auto
            monitor_index: 0,
            custom_lat_x100: -621,
            custom_lon_x100: 10685,
            custom_tz_x10: 70,
            onboarding_done: false,
            first_tip_shown: false,
            text_scale: 0,
            ai_provider: 0,
            ai_model: String::new(),
            ai_base_url: String::new(),
        }
    }
}

impl Settings {
    /// Returns a standard writable per-user OS data directory (`%LOCALAPPDATA%\SakuBar`),
    /// seamlessly migrating any existing `%LOCALAPPDATA%\LivingNotch` user data on first launch.
    pub fn data_dir() -> PathBuf {
        let base = if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.trim().is_empty() {
                PathBuf::from(local)
            } else {
                std::env::temp_dir()
            }
        } else if let Ok(profile) = std::env::var("USERPROFILE") {
            PathBuf::from(profile).join("AppData").join("Local")
        } else {
            std::env::temp_dir()
        };
        let dir = base.join("SakuBar");
        let legacy = base.join("LivingNotch");
        if !dir.join("settings.txt").exists() && legacy.join("settings.txt").exists() {
            let _ = fs::create_dir_all(&dir);
            for fname in [
                "settings.txt",
                "todos.txt",
                "shelf.txt",
                "clipboard.txt",
                "water.txt",
                "focus.txt",
                "api_key.txt",
                "calendar_url.txt",
            ] {
                let src = legacy.join(fname);
                let dst = dir.join(fname);
                if src.exists() && !dst.exists() {
                    let _ = fs::copy(&src, &dst);
                }
            }
        }
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn load() -> Self {
        let path = Self::data_dir().join("settings.txt");
        let Ok(content) = fs::read_to_string(path) else {
            // Brand-new user (no settings.txt yet): onboarding_done starts false
            return Self::default();
        };
        Self::load_from_str(&content)
    }

    /// Parses persisted key=value settings text. When `onboarding_done` is absent in an
    /// existing file, safely migrates existing users to `onboarding_done = true`.
    pub fn load_from_str(content: &str) -> Self {
        let mut s = Self::default();
        let mut map = HashMap::new();
        let mut imap = HashMap::new();
        let mut smap = HashMap::new();
        for line in content.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                if let Ok(num) = val.parse::<u32>() {
                    map.insert(key.to_string(), num);
                }
                if let Ok(num) = val.parse::<i32>() {
                    imap.insert(key.to_string(), num);
                }
                smap.insert(key.to_string(), val.to_string());
            }
        }
        let get_b = |k: &str, def: bool| map.get(k).map(|&v| v != 0).unwrap_or(def);
        let get_u = |k: &str, def: u32| map.get(k).copied().unwrap_or(def);
        let get_i = |k: &str, def: i32| imap.get(k).copied().unwrap_or(def);
        let get_s = |k: &str| {
            smap.get(k)
                .map(|v| v.replace(['\r', '\n'], "").trim().to_string())
                .unwrap_or_default()
        };

        s.sound = get_b("sound", s.sound);
        s.lyrics = get_b("lyrics", s.lyrics);
        s.todo_start = get_b("todo_start", s.todo_start);
        s.todo_end = get_b("todo_end", s.todo_end);
        s.snooze = get_u("snooze", s.snooze).clamp(5, 15);
        s.week_monday = get_b("week_monday", s.week_monday);
        s.focus = get_u("focus", s.focus).clamp(1, 180);
        s.short_break = get_u("short_break", s.short_break).clamp(1, 60);
        s.long_break = get_u("long_break", s.long_break).clamp(5, 90);
        s.hud_volume = get_b("hud_volume", s.hud_volume);
        s.hud_brightness = get_b("hud_brightness", s.hud_brightness);
        s.hud_caps = get_b("hud_caps", s.hud_caps);
        s.hud_language = get_b("hud_language", s.hud_language);
        s.popup_battery = get_b("popup_battery", s.popup_battery);
        s.popup_wifi = get_b("popup_wifi", s.popup_wifi);
        s.popup_bluetooth = get_b("popup_bluetooth", s.popup_bluetooth);
        s.open_click = get_b("open_click", s.open_click);
        s.page_icons = get_b("page_icons", s.page_icons);
        s.fast_animation = get_b("fast_animation", s.fast_animation);
        s.shelf_clear = get_b("shelf_clear", s.shelf_clear);
        s.calendar_week = get_b("calendar_week", s.calendar_week);
        s.hide_fullscreen = get_b("hide_fullscreen", s.hide_fullscreen);
        s.prayer = get_b("prayer", s.prayer);
        s.prayer_city = get_u("prayer_city", s.prayer_city);
        s.prayer_reminder = get_b("prayer_reminder", s.prayer_reminder);
        s.prayer_early = get_b("prayer_early", s.prayer_early);
        s.prayer_sound = get_b("prayer_sound", s.prayer_sound);
        s.prayer_adj[0] = get_u("prayer_adj_subuh", 10).min(20);
        s.prayer_adj[1] = get_u("prayer_adj_dzuhur", 10).min(20);
        s.prayer_adj[2] = get_u("prayer_adj_ashar", 10).min(20);
        s.prayer_adj[3] = get_u("prayer_adj_maghrib", 10).min(20);
        s.prayer_adj[4] = get_u("prayer_adj_isya", 10).min(20);
        s.prayer_pause_media = get_b("prayer_pause_media", s.prayer_pause_media);
        s.clipboard = get_b("clipboard", s.clipboard);
        s.clipboard_max = get_u("clipboard_max", s.clipboard_max).min(3);
        s.clipboard_keep = get_b("clipboard_keep", s.clipboard_keep);
        s.status_ring = get_u("status_ring", s.status_ring).min(3);
        s.todo_ordered = get_b("todo_ordered", s.todo_ordered);
        s.notch_style = get_u("notch_style", s.notch_style).min(3);
        s.theme = get_u("theme", s.theme).min(2);
        s.auto_peek = get_b("auto_peek", s.auto_peek);
        s.glass = get_b("glass", s.glass);
        s.glass_tint = get_u("glass_tint", s.glass_tint).min(100);
        s.notifications = get_b("notifications", s.notifications);
        s.notification_preview = get_b("notification_preview", s.notification_preview);
        s.today_page = get_b("today_page", s.today_page);
        s.widgets_page = get_b("widgets_page", s.widgets_page);
        s.widget_left = get_u("widget_left", s.widget_left).min(7);
        s.widget_right = get_u("widget_right", s.widget_right).min(7);
        s.widget_city1 = get_u("widget_city1", s.widget_city1).min(18);
        s.widget_city2 = get_u("widget_city2", s.widget_city2).min(18);
        s.widget_event = get_u("widget_event", s.widget_event).min(5);
        s.lyrics_earlier = get_u("lyrics_earlier", s.lyrics_earlier).min(3);
        s.motion_blur = get_b("motion_blur", s.motion_blur);
        s.page_order = get_u("page_order", s.page_order);
        s.page_hidden = get_u("page_hidden", s.page_hidden);
        s.prayer_location = get_u("prayer_location", s.prayer_location).min(1);
        s.prayer_method = get_u("prayer_method", s.prayer_method).min(14);
        s.show_clock = get_b("show_clock", s.show_clock);
        s.show_mascot = get_b("pet", s.show_mascot);
        s.mascot_skin = get_u("mascot_skin", s.mascot_skin).min(3);
        s.minimal_notch = get_b("minimal", s.minimal_notch);
        s.notch_size_pct = get_u("size", s.notch_size_pct);
        s.monitor_index = get_u("monitor_index", s.monitor_index);
        s.custom_lat_x100 = get_i("custom_lat_x100", s.custom_lat_x100).clamp(-9000, 9000);
        s.custom_lon_x100 = get_i("custom_lon_x100", s.custom_lon_x100).clamp(-18000, 18000);
        s.custom_tz_x10 = get_i("custom_tz_x10", s.custom_tz_x10).clamp(-120, 140);
        // Existing settings.txt without `onboarding_done`/`first_tip_shown` belongs to an existing user -> never interrupt
        s.onboarding_done = get_b("onboarding_done", true);
        s.first_tip_shown = get_b("first_tip_shown", true);
        s.text_scale = get_u("text_scale", s.text_scale).min(2);
        s.ai_provider = get_u("ai_provider", s.ai_provider).min(5);
        s.ai_model = get_s("ai_model");
        s.ai_base_url = get_s("ai_base_url");
        s
    }

    pub fn save(&self) {
        let path = Self::data_dir().join("settings.txt");
        let b = |v: bool| if v { 1u32 } else { 0u32 };
        let content = format!(
            "schema_version=1\nsound={}\nlyrics={}\ntodo_start={}\ntodo_end={}\nsnooze={}\nweek_monday={}\n\
             focus={}\nshort_break={}\nlong_break={}\nhud_volume={}\nhud_brightness={}\n\
             hud_caps={}\nhud_language={}\npopup_battery={}\npopup_wifi={}\npopup_bluetooth={}\n\
             open_click={}\npage_icons={}\nfast_animation={}\nshelf_clear={}\ncalendar_week={}\n\
             hide_fullscreen={}\nprayer={}\nprayer_city={}\nprayer_reminder={}\nprayer_early={}\n\
             prayer_sound={}\nprayer_adj_subuh={}\nprayer_adj_dzuhur={}\nprayer_adj_ashar={}\n\
             prayer_adj_maghrib={}\nprayer_adj_isya={}\nprayer_pause_media={}\nclipboard={}\n\
             clipboard_max={}\nclipboard_keep={}\nstatus_ring={}\ntodo_ordered={}\nnotch_style={}\n\
             glass={}\nglass_tint={}\nnotifications={}\nnotification_preview={}\ntoday_page={}\n\
             widgets_page={}\nwidget_left={}\nwidget_right={}\nwidget_city1={}\nwidget_city2={}\n\
             widget_event={}\nlyrics_earlier={}\nmotion_blur={}\npage_order={}\npage_hidden={}\n\
             prayer_location={}\nprayer_method={}\n\
             show_clock={}\npet={}\nminimal={}\nsize={}\nmonitor_index={}\n\
             custom_lat_x100={}\ncustom_lon_x100={}\ncustom_tz_x10={}\ntheme={}\nauto_peek={}\nmascot_skin={}\nonboarding_done={}\nfirst_tip_shown={}\ntext_scale={}\nai_provider={}\nai_model={}\nai_base_url={}\n",
            b(self.sound),
            b(self.lyrics),
            b(self.todo_start),
            b(self.todo_end),
            self.snooze,
            b(self.week_monday),
            self.focus,
            self.short_break,
            self.long_break,
            b(self.hud_volume),
            b(self.hud_brightness),
            b(self.hud_caps),
            b(self.hud_language),
            b(self.popup_battery),
            b(self.popup_wifi),
            b(self.popup_bluetooth),
            b(self.open_click),
            b(self.page_icons),
            b(self.fast_animation),
            b(self.shelf_clear),
            b(self.calendar_week),
            b(self.hide_fullscreen),
            b(self.prayer),
            self.prayer_city,
            b(self.prayer_reminder),
            b(self.prayer_early),
            b(self.prayer_sound),
            self.prayer_adj[0],
            self.prayer_adj[1],
            self.prayer_adj[2],
            self.prayer_adj[3],
            self.prayer_adj[4],
            b(self.prayer_pause_media),
            b(self.clipboard),
            self.clipboard_max,
            b(self.clipboard_keep),
            self.status_ring,
            b(self.todo_ordered),
            self.notch_style,
            b(self.glass),
            self.glass_tint,
            b(self.notifications),
            b(self.notification_preview),
            b(self.today_page),
            b(self.widgets_page),
            self.widget_left,
            self.widget_right,
            self.widget_city1,
            self.widget_city2,
            self.widget_event,
            self.lyrics_earlier,
            b(self.motion_blur),
            self.page_order,
            self.page_hidden,
            self.prayer_location,
            self.prayer_method,
            b(self.show_clock),
            b(self.show_mascot),
            b(self.minimal_notch),
            self.notch_size_pct,
            self.monitor_index,
            self.custom_lat_x100,
            self.custom_lon_x100,
            self.custom_tz_x10,
            self.theme,
            b(self.auto_peek),
            self.mascot_skin,
            b(self.onboarding_done),
            b(self.first_tip_shown),
            self.text_scale.min(2),
            self.ai_provider.min(5),
            self.ai_model.replace(['\r', '\n'], "").trim(),
            self.ai_base_url.replace(['\r', '\n'], "").trim(),
        );
        if let Err(e) = crate::sys::atomic_write_file(&path, content.as_bytes()) {
            crate::logger::error(&format!("Failed to save settings: {}", e));
        }
    }

    pub fn ordered_all_pages(&self) -> Vec<PageId> {
        let mut out = Vec::with_capacity(8);
        let mut seen = [false; 8];
        for i in 0..8 {
            let nibble = ((self.page_order >> (i * 4)) & 0xF) as u8;
            if let Some(p) = PageId::from_u8(nibble) {
                let idx = p as usize;
                if !seen[idx] {
                    seen[idx] = true;
                    out.push(p);
                }
            }
        }
        for p in PageId::ALL {
            if !seen[p as usize] {
                out.push(p);
            }
        }
        out
    }

    pub fn is_page_visible(&self, page: PageId) -> bool {
        match page {
            PageId::Prayer => self.prayer,
            PageId::Today => self.today_page,
            PageId::Widgets => self.widgets_page,
            _ => ((self.page_hidden >> (page as u32)) & 1) == 0,
        }
    }

    pub fn set_page_visible(&mut self, page: PageId, visible: bool) {
        let bit = 1u32 << (page as u32);
        if visible {
            self.page_hidden &= !bit;
        } else {
            self.page_hidden |= bit;
        }
        match page {
            PageId::Prayer => self.prayer = visible,
            PageId::Today => self.today_page = visible,
            PageId::Widgets => self.widgets_page = visible,
            _ => {}
        }
    }

    pub fn apply_workspace_preset(&mut self, preset: WorkspacePreset) {
        let wanted = preset.pages();
        for p in PageId::ALL {
            self.set_page_visible(p, wanted.contains(&p));
        }
    }

    pub fn active_workspace_preset(&self) -> Option<WorkspacePreset> {
        for preset in WorkspacePreset::ALL {
            let wanted = preset.pages();
            if PageId::ALL
                .iter()
                .all(|p| self.is_page_visible(*p) == wanted.contains(p))
            {
                return Some(preset);
            }
        }
        None
    }

    pub fn visible_pages(&self) -> Vec<PageId> {
        let mut vis = Vec::new();
        for p in self.ordered_all_pages() {
            if self.is_page_visible(p) {
                vis.push(p);
            }
        }
        if vis.is_empty() {
            vis.push(PageId::Music);
        }
        vis
    }

    pub fn set_page_order(&mut self, pages: &[PageId]) {
        let mut packed = 0u32;
        for (i, &p) in pages.iter().take(8).enumerate() {
            packed |= (p as u32) << (i * 4);
        }
        self.page_order = packed;
    }

    pub fn clipboard_limit(&self) -> usize {
        match self.clipboard_max {
            0 => 5,
            1 => 15,
            2 => 30,
            _ => 50,
        }
    }

    pub fn lyrics_offset_secs(&self) -> f32 {
        LYRICS_OFFSETS
            .get(self.lyrics_earlier as usize)
            .map(|x| x.2)
            .unwrap_or(0.0)
    }

    pub fn dock_style(&self) -> DockStyle {
        DockStyle::from_u32(self.notch_style)
    }

    pub fn ai_provider(&self) -> AiProvider {
        AiProvider::from_u32(self.ai_provider)
    }

    pub fn effective_ai_model(&self) -> String {
        let m = self.ai_model.trim();
        if m.is_empty() {
            self.ai_provider().default_model().to_string()
        } else {
            m.to_string()
        }
    }

    pub fn effective_ai_endpoint(&self) -> String {
        let p = self.ai_provider();
        if p == AiProvider::Custom {
            let u = self.ai_base_url.trim();
            if u.is_empty() {
                p.default_endpoint().to_string()
            } else {
                u.to_string()
            }
        } else {
            p.default_endpoint().to_string()
        }
    }

    pub fn text_scale_factor(&self) -> f32 {
        match self.text_scale {
            1 => 1.09,
            2 => 1.16,
            _ => 1.00,
        }
    }

    /// Unified 4-way fullscreen & maximized window behavior backed by `hide_fullscreen` + `auto_peek`:
    /// `0` = Stay normal, `1` = Slim bar (auto-peek), `2` = Hide in fullscreen, `3` = Auto/both (default).
    pub fn fullscreen_mode(&self) -> u32 {
        match (self.hide_fullscreen, self.auto_peek) {
            (false, false) => 0,
            (false, true) => 1,
            (true, false) => 2,
            (true, true) => 3,
        }
    }

    pub fn set_fullscreen_mode(&mut self, mode: u32) {
        match mode {
            0 => {
                self.hide_fullscreen = false;
                self.auto_peek = false;
            }
            1 => {
                self.hide_fullscreen = false;
                self.auto_peek = true;
            }
            2 => {
                self.hide_fullscreen = true;
                self.auto_peek = false;
            }
            _ => {
                self.hide_fullscreen = true;
                self.auto_peek = true;
            }
        }
    }

    /// Auto-scale formula by screen width: <2400 -> 1.0x, 2400..3000 -> 1.15x, >=3000 -> 1.30x.
    pub fn scale_factor(&self) -> f32 {
        if self.notch_size_pct == 0 {
            let sw = crate::sys::primary_screen_width();
            if sw >= 3000.0 {
                1.30
            } else if sw >= 2400.0 {
                1.15
            } else {
                1.0
            }
        } else {
            (self.notch_size_pct as f32 / 100.0).clamp(0.8, 2.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_order_and_visibility_preserve_all_eight_pages() {
        let mut s = Settings::default();
        assert_eq!(s.ordered_all_pages().len(), 8);
        let mut pages = s.ordered_all_pages();
        pages.swap(0, 1);
        s.set_page_order(&pages);
        assert_eq!(s.ordered_all_pages()[0], PageId::Pomodoro);
        assert_eq!(s.clipboard_limit(), 50);
    }

    #[test]
    fn workspace_presets_apply_and_detect_accurately() {
        let mut s = Settings::default();

        s.apply_workspace_preset(WorkspacePreset::Essential);
        assert_eq!(s.active_workspace_preset(), Some(WorkspacePreset::Essential));
        assert_eq!(
            s.visible_pages(),
            vec![PageId::Music, PageId::Shelf, PageId::Today]
        );

        s.apply_workspace_preset(WorkspacePreset::Productivity);
        assert_eq!(
            s.active_workspace_preset(),
            Some(WorkspacePreset::Productivity)
        );
        assert_eq!(
            s.visible_pages(),
            vec![
                PageId::Music,
                PageId::Pomodoro,
                PageId::Shelf,
                PageId::Todo,
                PageId::Today,
            ]
        );

        s.apply_workspace_preset(WorkspacePreset::Complete);
        assert_eq!(s.active_workspace_preset(), Some(WorkspacePreset::Complete));
        assert_eq!(s.visible_pages().len(), 8);

        // Custom mix returns None
        s.set_page_visible(PageId::Water, false);
        assert_eq!(s.active_workspace_preset(), None);
    }

    #[test]
    fn onboarding_and_first_tip_migration_safety() {
        // Brand-new default starts with onboarding_done = false, first_tip_shown = false, Productivity preset
        let def = Settings::default();
        assert!(!def.onboarding_done);
        assert!(!def.first_tip_shown);
        assert_eq!(def.active_workspace_preset(), Some(WorkspacePreset::Productivity));

        // Existing settings.txt without onboarding_done / first_tip_shown migrates safely to true
        let legacy = Settings::load_from_str("schema_version=1\ntheme=0\nmascot_skin=1\n");
        assert!(legacy.onboarding_done);
        assert!(legacy.first_tip_shown);
        assert_eq!(legacy.mascot_skin, 1);

        // Explicit 0 values are respected
        let fresh = Settings::load_from_str(
            "schema_version=1\nonboarding_done=0\nfirst_tip_shown=0\n",
        );
        assert!(!fresh.onboarding_done);
        assert!(!fresh.first_tip_shown);

        // Explicit 1 values are respected
        let done = Settings::load_from_str(
            "schema_version=1\nonboarding_done=1\nfirst_tip_shown=1\n",
        );
        assert!(done.onboarding_done);
        assert!(done.first_tip_shown);
    }

    #[test]
    fn text_scale_persists_and_clamps() {
        let mut s = Settings::default();
        assert_eq!(s.text_scale, 0);
        assert!((s.text_scale_factor() - 1.00).abs() < 1e-4);

        s.text_scale = 1;
        assert!((s.text_scale_factor() - 1.09).abs() < 1e-4);

        s.text_scale = 2;
        assert!((s.text_scale_factor() - 1.16).abs() < 1e-4);

        let parsed_ok = Settings::load_from_str("text_scale=2\n");
        assert_eq!(parsed_ok.text_scale, 2);

        let parsed_clamped = Settings::load_from_str("text_scale=99\n");
        assert_eq!(parsed_clamped.text_scale, 2);
    }

    #[test]
    fn fullscreen_three_way_mode_mapping() {
        let mut s = Settings::default();
        // Default enables both hide_fullscreen and auto_peek -> mode 3 (Auto/both)
        assert!(s.hide_fullscreen && s.auto_peek);
        assert_eq!(s.fullscreen_mode(), 3);

        s.set_fullscreen_mode(0);
        assert!(!s.hide_fullscreen && !s.auto_peek);
        assert_eq!(s.fullscreen_mode(), 0);

        s.set_fullscreen_mode(1);
        assert!(!s.hide_fullscreen && s.auto_peek);
        assert_eq!(s.fullscreen_mode(), 1);

        s.set_fullscreen_mode(2);
        assert!(s.hide_fullscreen && !s.auto_peek);
        assert_eq!(s.fullscreen_mode(), 2);

        s.set_fullscreen_mode(3);
        assert!(s.hide_fullscreen && s.auto_peek);
        assert_eq!(s.fullscreen_mode(), 3);
    }

    #[test]
    fn dock_style_persists_all_four_modes_and_clamps() {
        assert_eq!(Settings::load_from_str("notch_style=0\n").dock_style(), DockStyle::TopEdge);
        assert_eq!(Settings::load_from_str("notch_style=1\n").dock_style(), DockStyle::Floating);
        assert_eq!(Settings::load_from_str("notch_style=2\n").dock_style(), DockStyle::LeftEdge);
        assert_eq!(Settings::load_from_str("notch_style=3\n").dock_style(), DockStyle::RightEdge);
        assert_eq!(Settings::load_from_str("notch_style=99\n").dock_style(), DockStyle::RightEdge);
        assert!(DockStyle::LeftEdge.is_side());
        assert!(DockStyle::RightEdge.is_side());
        assert!(!DockStyle::TopEdge.is_side());
        assert!(!DockStyle::Floating.is_side());
        assert!(DockStyle::TopEdge.is_attached_edge());
        assert!(!DockStyle::Floating.is_attached_edge());
    }

    #[test]
    fn ai_provider_persists_all_six_and_defaults_cleanly() {
        let def = Settings::default();
        assert_eq!(def.ai_provider(), AiProvider::Gemini);
        assert_eq!(def.effective_ai_model(), "gemini-2.0-flash");
        assert!(AiProvider::Gemini.requires_api_key());
        assert!(!AiProvider::Custom.requires_api_key());

        let parsed = Settings::load_from_str(
            "ai_provider=5\nai_model=qwen2.5:7b\nai_base_url=http://localhost:11434/v1/chat/completions\nfocus=120\nshort_break=45\n",
        );
        assert_eq!(parsed.ai_provider(), AiProvider::Custom);
        assert_eq!(parsed.effective_ai_model(), "qwen2.5:7b");
        assert_eq!(
            parsed.effective_ai_endpoint(),
            "http://localhost:11434/v1/chat/completions"
        );
        assert_eq!(parsed.focus, 120);
        assert_eq!(parsed.short_break, 45);

        let clamped = Settings::load_from_str("ai_provider=99\nfocus=500\nshort_break=0\n");
        assert_eq!(clamped.ai_provider(), AiProvider::Custom);
        assert_eq!(clamped.focus, 180);
        assert_eq!(clamped.short_break, 1);
    }
}
