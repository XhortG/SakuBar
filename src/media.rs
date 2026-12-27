//! Native Windows GSMTC (GlobalSystemMediaTransportControls) live media session bridge
//! + LRCLIB synced lyrics lookup.
//!
//! Talks directly to `combase.dll` WinRT ABI (`RoInitialize` + `RoGetActivationFactory`)
//! with zero external crates, zero PowerShell for media polling, and ~100 KB RAM footprint.
//! Detects YouTube Music (Chrome/Edge/Brave/PWA), Spotify, VLC, Windows Media Player,
//! and any Windows SMTC-compliant player.

use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Debug, Clone, PartialEq)]
pub struct LiveMediaSnapshot {
    pub has_session: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub is_playing: bool,
    pub position_sec: f32,
    pub duration_sec: f32,
    /// Raw GSMTC timeline position before LastUpdatedTime extrapolation.
    pub timeline_raw_pos_sec: f32,
    /// WinRT DateTime (100-ns UTC FILETIME ticks) from ITimelineProperties::LastUpdatedTime.
    pub timeline_updated_ft: i64,
}

impl Default for LiveMediaSnapshot {
    fn default() -> Self {
        Self {
            has_session: false,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            source_app: String::new(),
            is_playing: false,
            position_sec: 0.0,
            duration_sec: 0.0,
            timeline_raw_pos_sec: 0.0,
            timeline_updated_ft: 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MediaControlCmd {
    TogglePlayPause,
    Next,
    Previous,
    SeekSec(f32),
    Shutdown,
}

#[derive(Debug, Clone)]
pub struct LyricsResult {
    pub track_key: String,
    pub lines: Vec<(f32, String)>,
    pub is_synced: bool,
}

#[derive(Debug, Clone)]
pub struct AlbumArt {
    pub track_key: String,
    pub width: usize,
    pub height: usize,
    /// Unpremultiplied 32-bit RGBA pixels (`width * height * 4`).
    pub rgba: Vec<u8>,
    pub accent: [u8; 3],
    pub accent2: [u8; 3],
}

pub struct MediaBridge {
    pub rx: Receiver<LiveMediaSnapshot>,
    pub art_rx: Receiver<AlbumArt>,
    pub cmd_tx: Sender<MediaControlCmd>,
}

impl MediaBridge {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let (art_tx, art_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        #[cfg(target_os = "windows")]
        {
            let _ = std::thread::Builder::new()
                .name("gsmtc-media".into())
                .stack_size(256 * 1024)
                .spawn(move || win_gsmtc::run_worker(tx, art_tx, cmd_rx));
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (tx, art_tx, cmd_rx);
        }
        Self { rx, art_rx, cmd_tx }
    }

    pub fn send(&self, cmd: MediaControlCmd) {
        let _ = self.cmd_tx.send(cmd);
    }
}

impl Drop for MediaBridge {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(MediaControlCmd::Shutdown);
    }
}

/// Cleans YouTube Music / video suffixes from track titles before querying LRCLIB.
pub fn clean_query_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for suffix in [
        "(Official Music Video)",
        "(Official Video)",
        "(Official Audio)",
        "(Official Lyric Video)",
        "(Lyric Video)",
        "(Lyrics)",
        "(Audio)",
        "(HD)",
        "[Official Music Video]",
        "[Official Video]",
        "[Official Audio]",
        "[Lyrics]",
        "[MV]",
        "Official Music Video",
        "Official Video",
    ] {
        let low = s.to_ascii_lowercase();
        let pat = suffix.to_ascii_lowercase();
        if let Some(idx) = low.find(&pat) {
            s.replace_range(idx..idx + pat.len(), "");
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cleans YouTube auto-generated `" - Topic"` / `"VEVO"` noise from artist names.
pub fn clean_query_artist(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(stripped) = s.strip_suffix(" - Topic") {
        s = stripped.trim();
    } else if let Some(stripped) = s.strip_suffix(" - topic") {
        s = stripped.trim();
    }
    if let Some(stripped) = s.strip_suffix("VEVO") {
        if !stripped.trim().is_empty() {
            s = stripped.trim();
        }
    }
    s.to_string()
}

/// Returns the visual column width of a character (2 for CJK/Japanese/Korean/Fullwidth, 1 otherwise).
#[inline]
pub fn char_visual_width(c: char) -> usize {
    let u = c as u32;
    if (0x1100..=0x115F).contains(&u)
        || (0x2E80..=0x303E).contains(&u)
        || (0x3040..=0x33FF).contains(&u) // Hiragana, Katakana, Bopomofo, CJK Compatibility
        || (0x3400..=0x4DBF).contains(&u) // CJK Extension A
        || (0x4E00..=0x9FFF).contains(&u) // CJK Unified Ideographs (Kanji / Hanzi)
        || (0xA960..=0xA97F).contains(&u)
        || (0xAC00..=0xD7AF).contains(&u) // Hangul Syllables
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE10..=0xFE6F).contains(&u)
        || (0xFF00..=0xFF60).contains(&u) // Fullwidth forms
        || (0xFFE0..=0xFFE6).contains(&u)
    {
        2
    } else {
        1
    }
}

/// Visual column width of a string (properly accounting for wide Japanese/CJK/Korean glyphs).
pub fn visual_width_units(s: &str) -> usize {
    s.chars().map(char_visual_width).sum()
}

/// Truncates `s` cleanly to at most `max_cols` visual columns (preserving UTF-8 & CJK widths).
pub fn truncate_visual(s: &str, max_cols: usize) -> String {
    if visual_width_units(s) <= max_cols {
        return s.to_string();
    }
    let mut out = String::new();
    let mut cols = 0usize;
    let limit = max_cols.saturating_sub(1);
    for ch in s.chars() {
        let w = char_visual_width(ch);
        if cols + w > limit {
            break;
        }
        out.push(ch);
        cols += w;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push('…');
    out
}

fn has_native_script(s: &str) -> bool {
    s.chars().any(|c| {
        let u = c as u32;
        (0x3040..=0x30FF).contains(&u) // Hiragana / Katakana
            || (0x4E00..=0x9FFF).contains(&u) // CJK Kanji / Hanzi
            || (0xAC00..=0xD7AF).contains(&u) // Korean Hangul
            || (0x0600..=0x06FF).contains(&u) // Arabic
            || (0x0E00..=0x0E7F).contains(&u) // Thai
            || (0x0400..=0x04FF).contains(&u) // Cyrillic
    })
}

/// Fetches duration-matched, original-language synced `[mm:ss.xx]` lyrics from LRCLIB
/// (`https://lrclib.net/api/get` + `/api/search?`)
/// using zero-subprocess native `winhttp.dll` with strict UTF-8 decoding.
pub fn spawn_lrclib_lookup(
    track_key: String,
    title: String,
    artist: String,
    album: String,
    duration_sec: f32,
    tx: Sender<LyricsResult>,
) {
    let _ = std::thread::Builder::new()
        .name("lrclib".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let clean_t = clean_query_title(&title);
            let track_q = if clean_t.is_empty() {
                title.trim()
            } else {
                &clean_t
            };
            let clean_a = clean_query_artist(&artist);
            let album_q = album.trim();
            let dur = duration_sec.max(0.0) as f64;
            let track_has_native = has_native_script(track_q) || has_native_script(&clean_a);

            let t_enc = crate::http::url_encode(track_q);
            let a_enc = crate::http::url_encode(&clean_a);
            let al_enc = crate::http::url_encode(album_q);

            // 1. Exact duration-matched lookup via /api/get when duration is known
            let mut exact_synced: Option<String> = None;
            if dur >= 15.0 && !track_q.is_empty() && !clean_a.is_empty() {
                let dur_int = dur.round() as i64;
                let mut uri = format!(
                    "https://lrclib.net/api/get?track_name={}&artist_name={}&duration={}",
                    t_enc, a_enc, dur_int
                );
                if !album_q.is_empty() {
                    uri.push_str("&album_name=");
                    uri.push_str(&al_enc);
                }
                if let Ok(body) = crate::http::http_get(&uri, &[], 6000) {
                    if let Some(synced) = crate::http::json_extract_string(&body, "syncedLyrics") {
                        if !synced.trim().is_empty() {
                            if has_native_script(&synced) || !track_has_native {
                                let (lines, is_synced) = parse_lrc_detailed(&synced);
                                if !lines.is_empty() {
                                    let _ = tx.send(LyricsResult {
                                        track_key,
                                        lines,
                                        is_synced,
                                    });
                                    return;
                                }
                            }
                            exact_synced = Some(synced);
                        }
                    }
                }
            }

            // 2. Search LRCLIB and rank synced candidates by duration match + native script preference
            let mut objects: Vec<String> = Vec::new();
            if !track_q.is_empty() && !clean_a.is_empty() {
                let uri = format!(
                    "https://lrclib.net/api/search?track_name={}&artist_name={}",
                    t_enc, a_enc
                );
                if let Ok(body) = crate::http::http_get(&uri, &[], 7000) {
                    objects = crate::http::json_array_objects(&body)
                        .into_iter()
                        .map(|s| s.to_string())
                        .collect();
                }
            }
            if objects.is_empty() && !track_q.is_empty() {
                let combined = format!("{} {}", track_q, clean_a);
                let q_enc = crate::http::url_encode(combined.trim());
                let uri = format!("https://lrclib.net/api/search?q={}", q_enc);
                if let Ok(body) = crate::http::http_get(&uri, &[], 7000) {
                    objects = crate::http::json_array_objects(&body)
                        .into_iter()
                        .map(|s| s.to_string())
                        .collect();
                }
            }

            let mut best_synced = exact_synced;
            let mut best_score = if best_synced.is_some() { 0.0_f64 } else { 1e9_f64 };
            for obj in &objects {
                if let Some(lrc) = crate::http::json_extract_string(obj, "syncedLyrics") {
                    if lrc.trim().is_empty() {
                        continue;
                    }
                    let diff = if dur >= 15.0 {
                        crate::http::json_extract_f64(obj, "duration")
                            .map(|d| (d - dur).abs())
                            .unwrap_or(5.0)
                    } else {
                        5.0
                    };
                    let native_bonus = if track_has_native && has_native_script(&lrc) {
                        -8.0
                    } else {
                        0.0
                    };
                    let score = diff + native_bonus;
                    if score < best_score {
                        best_score = score;
                        best_synced = Some(lrc);
                    }
                }
            }

            if let Some(raw) = best_synced {
                let (lines, is_synced) = parse_lrc_detailed(&raw);
                if !lines.is_empty() {
                    let _ = tx.send(LyricsResult {
                        track_key,
                        lines,
                        is_synced,
                    });
                    return;
                }
            }

            for obj in &objects {
                if let Some(plain) = crate::http::json_extract_string(obj, "plainLyrics") {
                    let (lines, is_synced) = parse_lrc_detailed(&plain);
                    if !lines.is_empty() {
                        let _ = tx.send(LyricsResult {
                            track_key,
                            lines,
                            is_synced,
                        });
                        return;
                    }
                }
            }

            let _ = tx.send(LyricsResult {
                track_key,
                lines: Vec::new(),
                is_synced: false,
            });
        });
}

/// Parses an LRC timestamp tag supporting `[mm:ss]`, `[mm:ss.xx]`, `[mm:ss.xxx]`, and `[mm:ss:xx]`.
fn parse_lrc_timestamp(tag: &str) -> Option<f32> {
    let mut parts = tag.split(':');
    let m_str = parts.next()?.trim();
    let s_str = parts.next()?.trim();
    let frac_opt = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let m: f32 = m_str.parse().ok()?;
    if !m.is_finite() || m < 0.0 {
        return None;
    }
    let s: f32 = if let Some(frac_str) = frac_opt {
        let sec_whole: f32 = s_str.parse().ok()?;
        let f_trim = frac_str.trim();
        if f_trim.is_empty() || !f_trim.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let frac_val: f32 = f_trim.parse().ok()?;
        let denom = 10_f32.powi(f_trim.len() as i32);
        sec_whole + frac_val / denom
    } else {
        s_str.parse().ok()?
    };
    if !s.is_finite() || s < 0.0 {
        return None;
    }
    Some(m * 60.0 + s)
}

/// Parses standard LRC `[mm:ss.xx] line` synced lyrics (including `[mm:ss:xx]`,
/// `[offset:±ms]` metadata, multi-timestamp lines, and empty instrumental break cues),
/// returning `(lines, is_synced)`.
pub fn parse_lrc_detailed(raw: &str) -> (Vec<(f32, String)>, bool) {
    let mut timed: Vec<(f32, String)> = Vec::new();
    let mut plain: Vec<String> = Vec::new();
    let mut offset_sec: f32 = 0.0;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Check LRC [offset:±ms] header tag (positive = earlier, negative = later)
        if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some((k, v)) = inner.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                if key == "offset" {
                    if let Ok(ms) = v.trim().parse::<f32>() {
                        offset_sec = (ms / 1000.0).clamp(-30.0, 30.0);
                    }
                    continue;
                }
                if matches!(key.as_str(), "ar" | "ti" | "al" | "au" | "by" | "length" | "re" | "ve")
                {
                    continue;
                }
            }
        }

        // Parse one or more leading [mm:ss.xx] or [mm:ss:xx] timestamps on the same line
        let mut cursor = trimmed;
        let mut stamps: Vec<f32> = Vec::new();
        while let Some(rest) = cursor.strip_prefix('[') {
            let Some((tag, after)) = rest.split_once(']') else {
                break;
            };
            if let Some(secs) = parse_lrc_timestamp(tag) {
                stamps.push(secs);
                cursor = after.trim_start();
                continue;
            }
            break;
        }

        if !stamps.is_empty() {
            // Retain empty text cues too so instrumental breaks clear the previous sung line
            let text = cursor.trim();
            for ts in stamps {
                timed.push((ts, text.to_string()));
            }
        } else {
            plain.push(trimmed.to_string());
        }
    }

    if !timed.is_empty() {
        if offset_sec.abs() > 0.001 {
            for (ts, _) in &mut timed {
                *ts = (*ts - offset_sec).max(0.0);
            }
        }
        timed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        return (timed, true);
    }

    let fallback = plain
        .into_iter()
        .enumerate()
        .map(|(i, s)| (i as f32 * 4.5, s))
        .collect();
    (fallback, false)
}

/// Parses standard LRC `[mm:ss.xx] line` synced lyrics (falling back to timed plain lines).
pub fn parse_lrc(raw: &str) -> Vec<(f32, String)> {
    parse_lrc_detailed(raw).0
}

/// Maps Windows AppUserModelId (e.g. Chrome/Edge/YouTube Music/Spotify) to a clean friendly name.
pub fn friendly_source_name(aumid: &str) -> String {
    let low = aumid.to_ascii_lowercase();
    if low.contains("youtube") || low.contains("ytmusic") {
        "YouTube Music".to_string()
    } else if low.contains("spotify") {
        "Spotify".to_string()
    } else if low.contains("chrome") {
        "Chrome".to_string()
    } else if low.contains("msedge") || low.contains("edge") {
        "Edge".to_string()
    } else if low.contains("brave") {
        "Brave".to_string()
    } else if low.contains("firefox") {
        "Firefox".to_string()
    } else if low.contains("opera") {
        "Opera".to_string()
    } else if low.contains("vlc") {
        "VLC".to_string()
    } else if low.contains("apple") || low.contains("itunes") {
        "Apple Music".to_string()
    } else if low.contains("zunemusic") || low.contains("mediaplayer") {
        "Media Player".to_string()
    } else {
        let base = aumid
            .rsplit(['\\', '!', '.'])
            .find(|s| !s.is_empty() && !s.eq_ignore_ascii_case("exe") && !s.eq_ignore_ascii_case("app"))
            .unwrap_or("Media");
        base.chars().take(18).collect()
    }
}

/// Extracts a vibrant primary & secondary accent pair from an RGBA album cover.
pub fn extract_album_accents(rgba: &[u8]) -> ([u8; 3], [u8; 3]) {
    let mut r_sum = 0.0_f64;
    let mut g_sum = 0.0_f64;
    let mut b_sum = 0.0_f64;
    let mut w_sum = 0.0_f64;

    for px in rgba.chunks_exact(4).step_by(4) {
        let (r, g, b, a) = (px[0] as f64, px[1] as f64, px[2] as f64, px[3] as f64);
        if a < 128.0 {
            continue;
        }
        let maxc = r.max(g).max(b);
        let minc = r.min(g).min(b);
        if maxc < 38.0 || minc > 235.0 {
            continue;
        }
        let sat = if maxc > 0.0 { (maxc - minc) / maxc } else { 0.0 };
        let weight = 0.15 + sat * sat * 3.0;
        r_sum += r * weight;
        g_sum += g * weight;
        b_sum += b * weight;
        w_sum += weight;
    }

    if w_sum < 1.0 {
        return ([82, 162, 255], [116, 86, 240]);
    }
    let mut r = (r_sum / w_sum) as f32;
    let mut g = (g_sum / w_sum) as f32;
    let mut b = (b_sum / w_sum) as f32;
    // Lift brightness slightly so dark covers still read clearly on the dark notch
    let peak = r.max(g).max(b).max(1.0);
    if peak < 155.0 {
        let boost = 155.0 / peak;
        r = (r * boost).min(245.0);
        g = (g * boost).min(245.0);
        b = (b * boost).min(245.0);
    }
    let primary = [r as u8, g as u8, b as u8];
    let secondary = [
        (r * 0.62).clamp(24.0, 210.0) as u8,
        (g * 0.56).clamp(24.0, 210.0) as u8,
        (b * 0.72 + 22.0).clamp(32.0, 225.0) as u8,
    ];
    (primary, secondary)
}

#[cfg(target_os = "windows")]
mod win_gsmtc {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::time::Duration;

    type HRESULT = i32;
    type HSTRING = *mut c_void;
    type HMODULE = *mut c_void;

    const RO_INIT_MULTITHREADED: i32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // WinRT IGlobalSystemMediaTransportControlsSessionManagerStatics IID
    const IID_GSMTC_MANAGER_STATICS: GUID = GUID {
        data1: 0x2050_C4EE,
        data2: 0x11A0,
        data3: 0x57DE,
        data4: [0xAE, 0xD7, 0xC9, 0x7C, 0x70, 0x33, 0x82, 0x45],
    };

    // WinRT IAsyncInfo IID
    const IID_IASYNC_INFO: GUID = GUID {
        data1: 0x0000_0036,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    const IID_ISTREAM: GUID = GUID {
        data1: 0x0000_000C,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    const CLSID_WIC_IMAGING_FACTORY: GUID = GUID {
        data1: 0xCACA_F262,
        data2: 0x9370,
        data3: 0x4615,
        data4: [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A],
    };

    const IID_IWIC_IMAGING_FACTORY: GUID = GUID {
        data1: 0xEC5E_C8A9,
        data2: 0xC395,
        data3: 0x4314,
        data4: [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70],
    };

    const GUID_WIC_PIXEL_FORMAT_32BPP_RGBA: GUID = GUID {
        data1: 0xF5C7_AD2D,
        data2: 0x6A8D,
        data3: 0x43DD,
        data4: [0xA7, 0xA8, 0xA2, 0x99, 0x35, 0x26, 0x1A, 0xE9],
    };

    #[repr(C)]
    struct WicRect {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    type FnCreateStreamOverRas =
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
    type FnCoCreateInstance = unsafe extern "system" fn(
        *const GUID,
        *mut c_void,
        u32,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> HMODULE;
        fn GetProcAddress(h_module: HMODULE, lp_proc_name: *const u8) -> *const c_void;
        fn GetSystemTimeAsFileTime(lp_system_time_as_file_time: *mut u64);
    }

    type FnRoInitialize = unsafe extern "system" fn(i32) -> HRESULT;
    type FnRoUninitialize = unsafe extern "system" fn();
    type FnRoGetActivationFactory =
        unsafe extern "system" fn(HSTRING, *const GUID, *mut *mut c_void) -> HRESULT;
    type FnCoIncrementMTAUsage = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    type FnWindowsCreateString =
        unsafe extern "system" fn(*const u16, u32, *mut HSTRING) -> HRESULT;
    type FnWindowsDeleteString = unsafe extern "system" fn(HSTRING) -> HRESULT;
    type FnWindowsGetStringRawBuffer =
        unsafe extern "system" fn(HSTRING, *mut u32) -> *const u16;

    const CO_E_NOTINITIALIZED: HRESULT = -0x7ffb_fe10_i32; // 0x800401F0

    struct CombaseApi {
        ro_init: FnRoInitialize,
        ro_uninit: FnRoUninitialize,
        ro_get_factory: FnRoGetActivationFactory,
        co_inc_mta: Option<FnCoIncrementMTAUsage>,
        win_create_str: FnWindowsCreateString,
        win_delete_str: FnWindowsDeleteString,
        win_get_raw_buf: FnWindowsGetStringRawBuffer,
        create_stream_over_ras: Option<FnCreateStreamOverRas>,
        co_create_instance: Option<FnCoCreateInstance>,
    }

    impl CombaseApi {
        unsafe fn load() -> Option<Self> {
            let name: Vec<u16> = "combase.dll\0".encode_utf16().collect();
            let hmod = LoadLibraryW(name.as_ptr());
            if hmod.is_null() {
                return None;
            }
            let p_init = GetProcAddress(hmod, b"RoInitialize\0".as_ptr());
            let p_uninit = GetProcAddress(hmod, b"RoUninitialize\0".as_ptr());
            let p_factory = GetProcAddress(hmod, b"RoGetActivationFactory\0".as_ptr());
            let p_mta = GetProcAddress(hmod, b"CoIncrementMTAUsage\0".as_ptr());
            let p_cstr = GetProcAddress(hmod, b"WindowsCreateString\0".as_ptr());
            let p_dstr = GetProcAddress(hmod, b"WindowsDeleteString\0".as_ptr());
            let p_rbuf = GetProcAddress(hmod, b"WindowsGetStringRawBuffer\0".as_ptr());
            let shcore_name: Vec<u16> = "shcore.dll\0".encode_utf16().collect();
            let h_shcore = LoadLibraryW(shcore_name.as_ptr());
            let p_ras_stream = if h_shcore.is_null() {
                std::ptr::null()
            } else {
                GetProcAddress(h_shcore, b"CreateStreamOverRandomAccessStream\0".as_ptr())
            };
            let ole32_name: Vec<u16> = "ole32.dll\0".encode_utf16().collect();
            let h_ole32 = LoadLibraryW(ole32_name.as_ptr());
            let p_cocreate = if h_ole32.is_null() {
                std::ptr::null()
            } else {
                GetProcAddress(h_ole32, b"CoCreateInstance\0".as_ptr())
            };
            if p_init.is_null()
                || p_uninit.is_null()
                || p_factory.is_null()
                || p_cstr.is_null()
                || p_dstr.is_null()
                || p_rbuf.is_null()
            {
                return None;
            }
            Some(Self {
                ro_init: std::mem::transmute(p_init),
                ro_uninit: std::mem::transmute(p_uninit),
                ro_get_factory: std::mem::transmute(p_factory),
                co_inc_mta: if p_mta.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(p_mta))
                },
                win_create_str: std::mem::transmute(p_cstr),
                win_delete_str: std::mem::transmute(p_dstr),
                win_get_raw_buf: std::mem::transmute(p_rbuf),
                create_stream_over_ras: if p_ras_stream.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(p_ras_stream))
                },
                co_create_instance: if p_cocreate.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(p_cocreate))
                },
            })
        }

        unsafe fn make_hstring(&self, s: &str) -> Option<HSTRING> {
            let wide: Vec<u16> = s.encode_utf16().collect();
            let mut hs: HSTRING = null_mut();
            let hr = (self.win_create_str)(wide.as_ptr(), wide.len() as u32, &mut hs);
            if hr >= 0 && !hs.is_null() {
                Some(hs)
            } else {
                None
            }
        }

        unsafe fn hstring_to_string(&self, hs: HSTRING) -> String {
            if hs.is_null() {
                return String::new();
            }
            let mut len: u32 = 0;
            let ptr = (self.win_get_raw_buf)(hs, &mut len);
            let out = if !ptr.is_null() && len > 0 {
                let slice = std::slice::from_raw_parts(ptr, len as usize);
                String::from_utf16_lossy(slice)
            } else {
                String::new()
            };
            (self.win_delete_str)(hs);
            out
        }
    }

    /// Minimal RAII COM pointer that automatically calls `IUnknown::Release` on drop.
    struct ComPtr(*mut c_void);

    impl ComPtr {
        #[inline]
        fn raw(&self) -> *mut c_void {
            self.0
        }

        #[inline]
        unsafe fn vtable_slot(&self, index: usize) -> *const c_void {
            let vt = *(self.0 as *const *const *const c_void);
            *vt.add(index)
        }

        unsafe fn query_interface(&self, iid: &GUID) -> Option<ComPtr> {
            type FnQi =
                unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
            let f: FnQi = std::mem::transmute(self.vtable_slot(0));
            let mut out: *mut c_void = null_mut();
            let hr = f(self.0, iid, &mut out);
            if hr >= 0 && !out.is_null() {
                Some(ComPtr(out))
            } else {
                None
            }
        }
    }

    impl Drop for ComPtr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    type FnRelease = unsafe extern "system" fn(*mut c_void) -> u32;
                    let f: FnRelease = std::mem::transmute(self.vtable_slot(2));
                    f(self.0);
                }
            }
        }
    }

    /// Polls `IAsyncInfo::get_Status` until completed (or timeout), then returns `true` if Completed.
    unsafe fn wait_async(op: &ComPtr, timeout_ms: u32) -> bool {
        let Some(info) = op.query_interface(&IID_IASYNC_INFO) else {
            return false;
        };
        type FnGetStatus = unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT;
        let get_status: FnGetStatus = std::mem::transmute(info.vtable_slot(7));
        let mut waited = 0u32;
        loop {
            let mut status: i32 = 0;
            let hr = get_status(info.raw(), &mut status);
            if hr < 0 {
                return false;
            }
            if status == 1 {
                return true; // AsyncStatus::Completed
            }
            if status != 0 || waited >= timeout_ms {
                return false; // Canceled / Error / Timeout
            }
            std::thread::sleep(Duration::from_millis(8));
            waited += 8;
        }
    }

    unsafe fn get_async_ptr_result(op: &ComPtr) -> Option<ComPtr> {
        if !wait_async(op, 1500) {
            return None;
        }
        type FnGetResults = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let f: FnGetResults = std::mem::transmute(op.vtable_slot(8));
        let mut out: *mut c_void = null_mut();
        let hr = f(op.raw(), &mut out);
        if hr >= 0 && !out.is_null() {
            Some(ComPtr(out))
        } else {
            None
        }
    }

    unsafe fn request_session_manager(api: &CombaseApi) -> Option<ComPtr> {
        let cls = api.make_hstring(
            "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager",
        )?;
        let mut factory_raw: *mut c_void = null_mut();
        let mut hr = (api.ro_get_factory)(cls, &IID_GSMTC_MANAGER_STATICS, &mut factory_raw);
        // Retry via CoIncrementMTAUsage if WinRT returns CO_E_NOTINITIALIZED
        if hr == CO_E_NOTINITIALIZED {
            if let Some(co_inc_mta) = api.co_inc_mta {
                let mut cookie: *mut c_void = null_mut();
                let _ = co_inc_mta(&mut cookie);
                hr = (api.ro_get_factory)(cls, &IID_GSMTC_MANAGER_STATICS, &mut factory_raw);
            }
        }
        (api.win_delete_str)(cls);
        if hr < 0 || factory_raw.is_null() {
            return None;
        }
        let factory = ComPtr(factory_raw);
        // Slot 6: RequestAsync(out *IAsyncOperation<SessionManager>)
        type FnReqAsync = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let req: FnReqAsync = std::mem::transmute(factory.vtable_slot(6));
        let mut op_raw: *mut c_void = null_mut();
        let hr = req(factory.raw(), &mut op_raw);
        if hr < 0 || op_raw.is_null() {
            return None;
        }
        let op = ComPtr(op_raw);
        get_async_ptr_result(&op)
    }

    unsafe fn session_playback_status(session: &ComPtr) -> i32 {
        // Slot 9: GetPlaybackInfo(out *PlaybackInfo)
        type FnGetPb = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let get_pb: FnGetPb = std::mem::transmute(session.vtable_slot(9));
        let mut pb_raw: *mut c_void = null_mut();
        if get_pb(session.raw(), &mut pb_raw) < 0 || pb_raw.is_null() {
            return 0;
        }
        let pb = ComPtr(pb_raw);
        // Slot 7: get_PlaybackStatus(out i32) -> 4=Playing, 5=Paused
        type FnStatus = unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT;
        let f: FnStatus = std::mem::transmute(pb.vtable_slot(7));
        let mut status = 0i32;
        if f(pb.raw(), &mut status) >= 0 {
            status
        } else {
            0
        }
    }

    /// Picks the best active media session: prefers any session currently Playing (4)
    /// across ALL open apps (so YouTube Music in Chrome/Edge always wins over a paused player!),
    /// otherwise falls back to Windows' GetCurrentSession().
    unsafe fn pick_best_session(mgr: &ComPtr) -> Option<ComPtr> {
        // Slot 7: GetSessions(out *IVectorView<Session>)
        type FnGetSessions = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let get_sessions: FnGetSessions = std::mem::transmute(mgr.vtable_slot(7));
        let mut vec_raw: *mut c_void = null_mut();
        let mut first_valid: Option<ComPtr> = None;

        if get_sessions(mgr.raw(), &mut vec_raw) >= 0 && !vec_raw.is_null() {
            let vec = ComPtr(vec_raw);
            // IVectorView: slot 6 = GetAt(u32, out *T), slot 7 = get_Size(out u32)
            type FnSize = unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT;
            type FnGetAt =
                unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
            let get_size: FnSize = std::mem::transmute(vec.vtable_slot(7));
            let get_at: FnGetAt = std::mem::transmute(vec.vtable_slot(6));
            let mut count = 0u32;
            if get_size(vec.raw(), &mut count) >= 0 {
                for i in 0..count.min(16) {
                    let mut s_raw: *mut c_void = null_mut();
                    if get_at(vec.raw(), i, &mut s_raw) >= 0 && !s_raw.is_null() {
                        let sess = ComPtr(s_raw);
                        let st = session_playback_status(&sess);
                        if st == 4 {
                            // Playing! Return immediately
                            return Some(sess);
                        }
                        if first_valid.is_none() && (st == 5 || st == 1 || st == 2) {
                            first_valid = Some(sess);
                        }
                    }
                }
            }
        }

        // Slot 6: GetCurrentSession(out *Session)
        type FnGetCur = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let get_cur: FnGetCur = std::mem::transmute(mgr.vtable_slot(6));
        let mut cur_raw: *mut c_void = null_mut();
        if get_cur(mgr.raw(), &mut cur_raw) >= 0 && !cur_raw.is_null() {
            return Some(ComPtr(cur_raw));
        }
        first_valid
    }

    /// Decodes a WinRT `IRandomAccessStreamReference` album cover directly to a crisp
    /// center-cropped `112x112` 32bpp RGBA image using Windows Imaging Component (WIC)
    /// — supports JPEG, PNG, BMP, GIF, and WebP with zero external crates.
    unsafe fn decode_thumbnail_art(
        api: &CombaseApi,
        thumb_ref: &ComPtr,
        track_key: String,
    ) -> Option<AlbumArt> {
        let create_stream = api.create_stream_over_ras?;
        let co_create = api.co_create_instance?;

        // IRandomAccessStreamReference::OpenReadAsync (vtable slot 6)
        type FnOpenReadAsync = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let open_read: FnOpenReadAsync = std::mem::transmute(thumb_ref.vtable_slot(6));
        let mut op_raw: *mut c_void = null_mut();
        if open_read(thumb_ref.raw(), &mut op_raw) < 0 || op_raw.is_null() {
            return None;
        }
        let op = ComPtr(op_raw);
        let ras = get_async_ptr_result(&op)?;

        // Bridge WinRT IRandomAccessStreamWithContentType -> COM IStream*
        let mut istream_raw: *mut c_void = null_mut();
        if create_stream(ras.raw(), &IID_ISTREAM, &mut istream_raw) < 0 || istream_raw.is_null() {
            return None;
        }
        let istream = ComPtr(istream_raw);

        // Create IWICImagingFactory (CLSCTX_INPROC_SERVER = 1)
        let mut wic_raw: *mut c_void = null_mut();
        if co_create(
            &CLSID_WIC_IMAGING_FACTORY,
            null_mut(),
            1,
            &IID_IWIC_IMAGING_FACTORY,
            &mut wic_raw,
        ) < 0
            || wic_raw.is_null()
        {
            return None;
        }
        let wic = ComPtr(wic_raw);

        // IWICImagingFactory::CreateDecoderFromStream (slot 4)
        type FnCreateDec = unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const GUID,
            u32,
            *mut *mut c_void,
        ) -> HRESULT;
        let create_dec: FnCreateDec = std::mem::transmute(wic.vtable_slot(4));
        let mut dec_raw: *mut c_void = null_mut();
        if create_dec(wic.raw(), istream.raw(), std::ptr::null(), 0, &mut dec_raw) < 0
            || dec_raw.is_null()
        {
            return None;
        }
        let dec = ComPtr(dec_raw);

        // IWICBitmapDecoder::GetFrame(0) (slot 13)
        type FnGetFrame = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
        let get_frame: FnGetFrame = std::mem::transmute(dec.vtable_slot(13));
        let mut frame_raw: *mut c_void = null_mut();
        if get_frame(dec.raw(), 0, &mut frame_raw) < 0 || frame_raw.is_null() {
            return None;
        }
        let frame = ComPtr(frame_raw);

        // IWICBitmapSource::GetSize (slot 3)
        type FnGetSize = unsafe extern "system" fn(*mut c_void, *mut u32, *mut u32) -> HRESULT;
        let get_size: FnGetSize = std::mem::transmute(frame.vtable_slot(3));
        let (mut src_w, mut src_h) = (0u32, 0u32);
        if get_size(frame.raw(), &mut src_w, &mut src_h) < 0 || src_w == 0 || src_h == 0 {
            return None;
        }

        // Aspect-fill scale so shorter side = 112px, then center-crop 112x112 (eliminates 16:9 YouTube stretch!)
        const TARGET: u32 = 112;
        let scale = (TARGET as f64) / (src_w.min(src_h) as f64);
        let scaled_w = ((src_w as f64) * scale).round().clamp(TARGET as f64, 1024.0) as u32;
        let scaled_h = ((src_h as f64) * scale).round().clamp(TARGET as f64, 1024.0) as u32;

        // IWICImagingFactory::CreateBitmapScaler (slot 11)
        type FnCreateObj = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let create_scaler: FnCreateObj = std::mem::transmute(wic.vtable_slot(11));
        let mut scaler_raw: *mut c_void = null_mut();
        if create_scaler(wic.raw(), &mut scaler_raw) < 0 || scaler_raw.is_null() {
            return None;
        }
        let scaler = ComPtr(scaler_raw);

        // IWICBitmapScaler::Initialize (slot 8), mode 3 = WICBitmapInterpolationModeFant
        type FnInitScaler =
            unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32) -> HRESULT;
        let init_scaler: FnInitScaler = std::mem::transmute(scaler.vtable_slot(8));
        if init_scaler(scaler.raw(), frame.raw(), scaled_w, scaled_h, 3) < 0 {
            return None;
        }

        // IWICImagingFactory::CreateFormatConverter (slot 10)
        let create_conv: FnCreateObj = std::mem::transmute(wic.vtable_slot(10));
        let mut conv_raw: *mut c_void = null_mut();
        if create_conv(wic.raw(), &mut conv_raw) < 0 || conv_raw.is_null() {
            return None;
        }
        let conv = ComPtr(conv_raw);

        // IWICFormatConverter::Initialize (slot 8) -> 32bpp RGBA
        type FnInitConv = unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const GUID,
            u32,
            *mut c_void,
            f64,
            u32,
        ) -> HRESULT;
        let init_conv: FnInitConv = std::mem::transmute(conv.vtable_slot(8));
        if init_conv(
            conv.raw(),
            scaler.raw(),
            &GUID_WIC_PIXEL_FORMAT_32BPP_RGBA,
            0,
            null_mut(),
            0.0,
            0,
        ) < 0
        {
            return None;
        }

        // IWICBitmapSource::CopyPixels (slot 7) with centered 112x112 crop rect
        type FnCopyPixels =
            unsafe extern "system" fn(*mut c_void, *const WicRect, u32, u32, *mut u8) -> HRESULT;
        let copy_px: FnCopyPixels = std::mem::transmute(conv.vtable_slot(7));
        let crop = WicRect {
            x: ((scaled_w - TARGET) / 2) as i32,
            y: ((scaled_h - TARGET) / 2) as i32,
            width: TARGET as i32,
            height: TARGET as i32,
        };
        let stride = TARGET * 4;
        let mut rgba = vec![0u8; (stride * TARGET) as usize];
        if copy_px(
            conv.raw(),
            &crop,
            stride,
            rgba.len() as u32,
            rgba.as_mut_ptr(),
        ) < 0
        {
            return None;
        }
        let (accent, accent2) = extract_album_accents(&rgba);
        Some(AlbumArt {
            track_key,
            width: TARGET as usize,
            height: TARGET as usize,
            rgba,
            accent,
            accent2,
        })
    }

    fn hash_rgba_fnv1a(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        if h == 0 { 1 } else { h }
    }

    #[derive(Default)]
    struct ArtTrackState {
        last_key: String,
        last_hash: u64,
        prev_track_hash: u64,
        /// Extra polls after a track change so late browser thumbnail updates replace stale covers.
        recheck_polls: u8,
    }

    impl ArtTrackState {
        fn reset(&mut self) {
            self.last_key.clear();
            self.last_hash = 0;
            self.prev_track_hash = 0;
            self.recheck_polls = 0;
        }
    }

    unsafe fn read_session_snapshot(
        api: &CombaseApi,
        session: &ComPtr,
        art_state: &mut ArtTrackState,
        art_tx: &Sender<AlbumArt>,
    ) -> LiveMediaSnapshot {
        let mut snap = LiveMediaSnapshot {
            has_session: true,
            ..Default::default()
        };

        // Slot 6: get_SourceAppUserModelId(out HSTRING)
        type FnGetStr = unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT;
        let get_aumid: FnGetStr = std::mem::transmute(session.vtable_slot(6));
        let mut aumid_hs: HSTRING = null_mut();
        if get_aumid(session.raw(), &mut aumid_hs) >= 0 {
            let raw_aumid = api.hstring_to_string(aumid_hs);
            snap.source_app = friendly_source_name(&raw_aumid);
        }

        // Playback status (4 = Playing)
        let pb_status = session_playback_status(session);
        snap.is_playing = pb_status == 4;

        // Slot 7: TryGetMediaPropertiesAsync(out *IAsyncOperation<MediaProperties>)
        let mut thumb_ref: Option<ComPtr> = None;
        type FnTryProps = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let try_props: FnTryProps = std::mem::transmute(session.vtable_slot(7));
        let mut op_raw: *mut c_void = null_mut();
        if try_props(session.raw(), &mut op_raw) >= 0 && !op_raw.is_null() {
            let op = ComPtr(op_raw);
            if let Some(props) = get_async_ptr_result(&op) {
                // MediaProperties: 6=Title, 7=Subtitle, 8=AlbumArtist, 9=Artist, 10=AlbumTitle, 15=Thumbnail
                let get_title: FnGetStr = std::mem::transmute(props.vtable_slot(6));
                let get_artist: FnGetStr = std::mem::transmute(props.vtable_slot(9));
                let get_album: FnGetStr = std::mem::transmute(props.vtable_slot(10));
                let mut hs: HSTRING = null_mut();
                if get_title(props.raw(), &mut hs) >= 0 {
                    snap.title = api.hstring_to_string(hs);
                }
                hs = null_mut();
                if get_artist(props.raw(), &mut hs) >= 0 {
                    snap.artist = api.hstring_to_string(hs);
                }
                hs = null_mut();
                if get_album(props.raw(), &mut hs) >= 0 {
                    snap.album = api.hstring_to_string(hs);
                }
                // Slot 15: get_Thumbnail(out *IRandomAccessStreamReference)
                type FnGetThumb =
                    unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
                let get_thumb: FnGetThumb = std::mem::transmute(props.vtable_slot(15));
                let mut th_raw: *mut c_void = null_mut();
                if get_thumb(props.raw(), &mut th_raw) >= 0 && !th_raw.is_null() {
                    thumb_ref = Some(ComPtr(th_raw));
                }
            }
        }

        // Slot 8: GetTimelineProperties(out *TimelineProperties)
        type FnGetTl = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let get_tl: FnGetTl = std::mem::transmute(session.vtable_slot(8));
        let mut tl_raw: *mut c_void = null_mut();
        if get_tl(session.raw(), &mut tl_raw) >= 0 && !tl_raw.is_null() {
            let tl = ComPtr(tl_raw);
            // TimelineProperties:
            //   6 = StartTime (100-ns ticks)
            //   7 = EndTime (100-ns ticks)
            //  10 = Position (100-ns ticks at LastUpdatedTime)
            //  11 = LastUpdatedTime (WinRT DateTime = UTC FILETIME 100-ns ticks)
            type FnGetI64 = unsafe extern "system" fn(*mut c_void, *mut i64) -> HRESULT;
            let get_start: FnGetI64 = std::mem::transmute(tl.vtable_slot(6));
            let get_end: FnGetI64 = std::mem::transmute(tl.vtable_slot(7));
            let get_pos: FnGetI64 = std::mem::transmute(tl.vtable_slot(10));
            let get_upd: FnGetI64 = std::mem::transmute(tl.vtable_slot(11));
            let (mut s, mut e, mut p, mut upd) = (0i64, 0i64, 0i64, 0i64);
            let _ = get_start(tl.raw(), &mut s);
            let _ = get_end(tl.raw(), &mut e);
            let _ = get_pos(tl.raw(), &mut p);
            let _ = get_upd(tl.raw(), &mut upd);
            let dur = ((e - s).max(0) as f64) / 10_000_000.0;
            let raw_pos = ((p - s).max(0) as f64) / 10_000_000.0;

            // Critical fix for Chrome/Edge/YouTube Music:
            // Browsers only push Position updates on play/pause/seek, so while Playing we
            // extrapolate from LastUpdatedTime using GetSystemTimeAsFileTime (same 100-ns epoch).
            let mut effective_pos = raw_pos;
            if snap.is_playing && upd > 0 {
                let mut now_ft_u64: u64 = 0;
                GetSystemTimeAsFileTime(&mut now_ft_u64);
                let now_ft = now_ft_u64 as i64;
                if now_ft > upd {
                    let elapsed = ((now_ft - upd) as f64) / 10_000_000.0;
                    if elapsed >= 0.0 && elapsed <= dur.max(3600.0) + 15.0 {
                        effective_pos = raw_pos + elapsed;
                    }
                }
            }
            if dur > 0.0 {
                effective_pos = effective_pos.clamp(0.0, dur);
            }

            snap.duration_sec = dur as f32;
            snap.timeline_raw_pos_sec = raw_pos as f32;
            snap.timeline_updated_ft = upd;
            snap.position_sec = effective_pos as f32;
        }

        // Clean YouTube Music browser titles & auto-generated Topic artist suffixes
        if let Some(clean) = snap.title.strip_suffix(" - YouTube Music") {
            snap.title = clean.to_string();
            snap.source_app = "YouTube Music".to_string();
        } else if let Some(clean) = snap.title.strip_suffix(" - YouTube") {
            snap.title = clean.to_string();
            if snap.source_app == "Chrome" || snap.source_app == "Edge" {
                snap.source_app = "YouTube".to_string();
            }
        }
        if let Some(clean_artist) = snap.artist.strip_suffix(" - Topic") {
            snap.artist = clean_artist.trim().to_string();
        }

        // Track cover artwork per track key: always update `last_key` on track change (even when
        // thumbnail is absent so revisiting a prior track re-decodes cleanly), and hash decoded
        // bytes during a short post-change settle window so late browser covers replace stale ones.
        let key = format!("{}|{}", snap.title.trim(), snap.artist.trim());
        if snap.title.trim().is_empty() {
            art_state.reset();
        } else {
            let key_changed = key != art_state.last_key;
            if key_changed {
                art_state.prev_track_hash = art_state.last_hash;
                art_state.last_key = key.clone();
                art_state.last_hash = 0;
                art_state.recheck_polls = 6;
            }
            if key_changed || art_state.recheck_polls > 0 {
                if art_state.recheck_polls > 0 {
                    art_state.recheck_polls -= 1;
                }
                if let Some(ref thumb) = thumb_ref {
                    if let Some(art) = decode_thumbnail_art(api, thumb, key) {
                        let h = hash_rgba_fnv1a(&art.rgba);
                        if h != art_state.last_hash {
                            art_state.last_hash = h;
                            let _ = art_tx.send(art);
                            // If this cover differs from the previous track's cover, stop rechecking early
                            if art_state.prev_track_hash != 0 && h != art_state.prev_track_hash {
                                art_state.recheck_polls = 0;
                            }
                        }
                    }
                }
            }
        }

        snap
    }

    unsafe fn dispatch_control(mgr: &ComPtr, cmd: MediaControlCmd) {
        let Some(session) = pick_best_session(mgr) else {
            // Fallback to OS hardware media key if no active SMTC session
            match cmd {
                MediaControlCmd::TogglePlayPause => {
                    crate::sys::send_media_key(crate::sys::MediaAction::PlayPause)
                }
                MediaControlCmd::Next => crate::sys::send_media_key(crate::sys::MediaAction::Next),
                MediaControlCmd::Previous => {
                    crate::sys::send_media_key(crate::sys::MediaAction::Prev)
                }
                _ => {}
            }
            return;
        };
        type FnSimpleAsync = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        type FnSeekAsync = unsafe extern "system" fn(*mut c_void, i64, *mut *mut c_void) -> HRESULT;
        let mut op_raw: *mut c_void = null_mut();
        match cmd {
            MediaControlCmd::TogglePlayPause => {
                // Slot 20: TryTogglePlayPauseAsync
                let f: FnSimpleAsync = std::mem::transmute(session.vtable_slot(20));
                if f(session.raw(), &mut op_raw) >= 0 && !op_raw.is_null() {
                    let op = ComPtr(op_raw);
                    let _ = wait_async(&op, 400);
                }
            }
            MediaControlCmd::Next => {
                // Slot 16: TrySkipNextAsync
                let f: FnSimpleAsync = std::mem::transmute(session.vtable_slot(16));
                if f(session.raw(), &mut op_raw) >= 0 && !op_raw.is_null() {
                    let op = ComPtr(op_raw);
                    let _ = wait_async(&op, 400);
                }
            }
            MediaControlCmd::Previous => {
                // Slot 17: TrySkipPreviousAsync
                let f: FnSimpleAsync = std::mem::transmute(session.vtable_slot(17));
                if f(session.raw(), &mut op_raw) >= 0 && !op_raw.is_null() {
                    let op = ComPtr(op_raw);
                    let _ = wait_async(&op, 400);
                }
            }
            MediaControlCmd::SeekSec(sec) => {
                // Add StartTime offset from GetTimelineProperties for DVR/HLS/live streams
                let mut start_ticks: i64 = 0;
                type FnGetTl = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
                let get_tl: FnGetTl = std::mem::transmute(session.vtable_slot(8));
                let mut tl_raw: *mut c_void = null_mut();
                if get_tl(session.raw(), &mut tl_raw) >= 0 && !tl_raw.is_null() {
                    let tl = ComPtr(tl_raw);
                    type FnGetI64 = unsafe extern "system" fn(*mut c_void, *mut i64) -> HRESULT;
                    let get_start: FnGetI64 = std::mem::transmute(tl.vtable_slot(6));
                    let _ = get_start(tl.raw(), &mut start_ticks);
                }
                // Slot 24: TryChangePlaybackPositionAsync(i64 ticks)
                let ticks = start_ticks
                    .saturating_add((sec.max(0.0) as f64 * 10_000_000.0) as i64);
                let f: FnSeekAsync = std::mem::transmute(session.vtable_slot(24));
                if f(session.raw(), ticks, &mut op_raw) >= 0 && !op_raw.is_null() {
                    let op = ComPtr(op_raw);
                    let _ = wait_async(&op, 400);
                }
            }
            MediaControlCmd::Shutdown => {}
        }
    }

    pub fn run_worker(
        tx: Sender<LiveMediaSnapshot>,
        art_tx: Sender<AlbumArt>,
        cmd_rx: Receiver<MediaControlCmd>,
    ) {
        unsafe {
            let Some(api) = CombaseApi::load() else {
                return;
            };
            let hr_init = (api.ro_init)(RO_INIT_MULTITHREADED);
            let did_init = hr_init >= 0;

            let mut mgr = request_session_manager(&api);
            let mut last_sent: Option<LiveMediaSnapshot> = None;
            let mut art_state = ArtTrackState::default();

            loop {
                if mgr.is_none() {
                    mgr = request_session_manager(&api);
                }
                if let Some(ref m) = mgr {
                    let snap = if let Some(sess) = pick_best_session(m) {
                        read_session_snapshot(&api, &sess, &mut art_state, &art_tx)
                    } else {
                        art_state.reset();
                        LiveMediaSnapshot::default()
                    };
                    if last_sent.as_ref() != Some(&snap) {
                        last_sent = Some(snap.clone());
                        if tx.send(snap).is_err() {
                            break;
                        }
                    }
                }

                // Wait up to 350ms or wake immediately on a Play/Next/Prev/Seek command
                match cmd_rx.recv_timeout(Duration::from_millis(350)) {
                    Ok(MediaControlCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                        break;
                    }
                    Ok(cmd) => {
                        if let Some(ref m) = mgr {
                            dispatch_control(m, cmd);
                        }
                        // Brief pause so player updates its state before immediate re-poll
                        std::thread::sleep(Duration::from_millis(120));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }

            drop(mgr);
            if did_init {
                (api.ro_uninit)();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synced_lrc_timestamps() {
        let raw = "[00:08.50] Line two\n[00:02.00] Line one\n[01:05.25] Line three\n";
        let (lines, synced) = parse_lrc_detailed(raw);
        assert!(synced);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].1, "Line one");
        assert!((lines[0].0 - 2.0).abs() < 0.01);
        assert_eq!(lines[1].1, "Line two");
        assert!((lines[2].0 - 65.25).abs() < 0.01);
    }

    #[test]
    fn parses_lrc_offset_and_multi_timestamps() {
        let raw = "[ar:Artist]\n[offset:500]\n[00:10.00][00:40.00] Chorus line\n";
        let (lines, synced) = parse_lrc_detailed(raw);
        assert!(synced);
        assert_eq!(lines.len(), 2);
        assert!((lines[0].0 - 9.5).abs() < 0.01);
        assert!((lines[1].0 - 39.5).abs() < 0.01);
        assert_eq!(lines[0].1, "Chorus line");
    }

    #[test]
    fn cleans_youtube_music_title_and_topic_artist() {
        assert_eq!(
            clean_query_title("Hati-Hati di Jalan (Official Music Video)"),
            "Hati-Hati di Jalan"
        );
        assert_eq!(clean_query_artist("Tulus - Topic"), "Tulus");
    }

    #[test]
    fn maps_youtube_music_and_browsers_cleanly() {
        assert_eq!(friendly_source_name("com.github.th-ch.youtube-music"), "YouTube Music");
        assert_eq!(friendly_source_name("Chrome"), "Chrome");
        assert_eq!(friendly_source_name("Spotify.exe"), "Spotify");
    }

    #[test]
    fn extracts_vibrant_accents_from_album_art() {
        let mut rgba = Vec::with_capacity(64 * 4);
        for _ in 0..64 {
            rgba.extend_from_slice(&[220, 50, 90, 255]);
        }
        let (p, s) = extract_album_accents(&rgba);
        assert!(p[0] > 180 && p[0] > p[1]);
        assert!(s[0] < p[0]);
    }

    #[test]
    fn parses_lrc_colon_subseconds_and_retains_instrumental_breaks() {
        let raw = "[00:05:25] Intro line\n[00:12.00]\n[01:02:50] After solo\n";
        let (lines, synced) = parse_lrc_detailed(raw);
        assert!(synced);
        assert_eq!(lines.len(), 3);
        assert!((lines[0].0 - 5.25).abs() < 0.01);
        assert_eq!(lines[0].1, "Intro line");
        assert!((lines[1].0 - 12.0).abs() < 0.01);
        assert_eq!(lines[1].1, "", "Empty instrumental break cue must be retained");
        assert!((lines[2].0 - 62.5).abs() < 0.01);
        assert_eq!(lines[2].1, "After solo");
    }

    #[test]
    fn measures_and_truncates_japanese_and_cjk_widths() {
        assert_eq!(visual_width_units("アイドル"), 8);
        assert_eq!(visual_width_units("YOASOBI"), 7);
        let cut = truncate_visual("夜に駆ける YOASOBI ライブ版", 12);
        assert!(cut.ends_with('…'));
        assert!(visual_width_units(&cut) <= 12);
    }
}
