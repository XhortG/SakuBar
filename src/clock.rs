use std::time::{SystemTime, UNIX_EPOCH};

/// Civil date and wall-clock time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u32,  // 1..=12
    pub day: u32,    // 1..=31
    pub weekday: u32, // 0=Sun..=6=Sat
    pub hour: u32,   // 0..=23
    pub minute: u32, // 0..=59
    pub second: u32, // 0..=59
}

impl LocalDateTime {
    pub fn minutes_of_day(&self) -> u32 {
        self.hour * 60 + self.minute
    }

    pub fn day_key(&self) -> u32 {
        (self.year as u32) * 10000 + self.month * 100 + self.day
    }

    pub fn weekday_short(&self) -> &'static str {
        const NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        NAMES[(self.weekday as usize) % 7]
    }

    pub fn month_name(&self) -> &'static str {
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        MONTHS[((self.month.saturating_sub(1)) as usize) % 12]
    }

    pub fn month_short(&self) -> &'static str {
        &self.month_name()[..3]
    }
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct SystemTimeWin {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct SystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[cfg(target_os = "windows")]
extern "system" {
    fn GetLocalTime(st: *mut SystemTimeWin);
    fn GetSystemTime(st: *mut SystemTimeWin);
    fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
    fn GetKeyState(vkey: i32) -> i16;
}

pub fn now_local() -> LocalDateTime {
    #[cfg(target_os = "windows")]
    unsafe {
        let mut st = SystemTimeWin {
            year: 2026,
            month: 1,
            day_of_week: 0,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        GetLocalTime(&mut st);
        LocalDateTime {
            year: st.year as i32,
            month: st.month as u32,
            day: st.day as u32,
            weekday: st.day_of_week as u32,
            hour: st.hour as u32,
            minute: st.minute as u32,
            second: st.second as u32,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix_to_datetime(unix_seconds())
    }
}

pub fn now_utc() -> LocalDateTime {
    #[cfg(target_os = "windows")]
    unsafe {
        let mut st = SystemTimeWin {
            year: 2026,
            month: 1,
            day_of_week: 0,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        GetSystemTime(&mut st);
        LocalDateTime {
            year: st.year as i32,
            month: st.month as u32,
            day: st.day as u32,
            weekday: st.day_of_week as u32,
            hour: st.hour as u32,
            minute: st.minute as u32,
            second: st.second as u32,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix_to_datetime(unix_seconds())
    }
}

pub fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Convert Unix epoch seconds to UTC civil date/time (Howard Hinnant algorithm).
pub fn unix_to_datetime(secs: i64) -> LocalDateTime {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400) as u32;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let weekday = ((days + 4).rem_euclid(7)) as u32;
    let (year, month, day) = civil_from_days(days);
    LocalDateTime {
        year,
        month,
        day,
        weekday,
        hour,
        minute,
        second,
    }
}

pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i64 - 719468
}

pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let next_m = if month == 12 { 1 } else { month + 1 };
    let next_y = if month == 12 { year + 1 } else { year };
    (days_from_civil(next_y, next_m, 1) - days_from_civil(year, month, 1)) as u32
}

/// Converts a `YYYYMMDD` day key into civil days since 1970-01-01, validating the date.
pub fn days_from_day_key(day_key: u32) -> Option<i64> {
    let year = (day_key / 10000) as i32;
    let month = (day_key / 100) % 100;
    let day = day_key % 100;
    if !(1900..=2999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if day > days_in_month(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/// Converts civil days since 1970-01-01 back into a `YYYYMMDD` day key.
pub fn day_key_from_days(z: i64) -> u32 {
    let (y, m, d) = civil_from_days(z);
    (y.max(0) as u32) * 10000 + m * 100 + d
}

/// Returns the local timezone offset relative to UTC in minutes (e.g. `+420` for UTC+7, `-300` for UTC-5).
pub fn local_utc_offset_minutes() -> i32 {
    let loc = now_local();
    let utc = now_utc();
    let loc_sec = days_from_civil(loc.year, loc.month, loc.day) * 86400
        + (loc.hour as i64) * 3600
        + (loc.minute as i64) * 60
        + (loc.second as i64);
    let utc_sec = days_from_civil(utc.year, utc.month, utc.day) * 86400
        + (utc.hour as i64) * 3600
        + (utc.minute as i64) * 60
        + (utc.second as i64);
    let diff_min = ((loc_sec - utc_sec) as f64 / 60.0).round() as i64;
    diff_min.clamp(-14 * 60, 14 * 60) as i32
}

/// System battery snapshot (real Windows power API with safe desktop fallback).
#[derive(Debug, Clone, Copy)]
pub struct BatteryStatus {
    pub has_battery: bool,
    pub percent: u8,
    pub charging: bool,
    pub minutes_left: Option<u32>,
}

pub fn read_battery_status() -> BatteryStatus {
    #[cfg(target_os = "windows")]
    unsafe {
        let mut st = SystemPowerStatus {
            ac_line_status: 1,
            battery_flag: 128,
            battery_life_percent: 255,
            system_status_flag: 0,
            battery_life_time: u32::MAX,
            battery_full_life_time: u32::MAX,
        };
        if GetSystemPowerStatus(&mut st) != 0 {
            let no_bat = (st.battery_flag & 128) != 0 || st.battery_life_percent == 255;
            if !no_bat {
                let pct = st.battery_life_percent.min(100);
                let charging = st.ac_line_status == 1 || (st.battery_flag & 8) != 0;
                let mins = if st.battery_life_time != u32::MAX && !charging {
                    Some(st.battery_life_time / 60)
                } else {
                    None
                };
                return BatteryStatus {
                    has_battery: true,
                    percent: pct,
                    charging,
                    minutes_left: mins,
                };
            }
        }
    }
    BatteryStatus {
        has_battery: false,
        percent: 84,
        charging: true,
        minutes_left: None,
    }
}

pub fn is_caps_lock_on() -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        (GetKeyState(0x14) & 1) != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// 19 World Clock cities with standard UTC offsets in minutes (DST applied dynamically).
pub struct WorldCity {
    pub name: &'static str,
    pub utc_offset_min: i32,
}

pub const WORLD_CITIES: [WorldCity; 19] = [
    WorldCity { name: "Jakarta", utc_offset_min: 7 * 60 },
    WorldCity { name: "Makassar", utc_offset_min: 8 * 60 },
    WorldCity { name: "Jayapura", utc_offset_min: 9 * 60 },
    WorldCity { name: "Singapore", utc_offset_min: 8 * 60 },
    WorldCity { name: "Kuala Lumpur", utc_offset_min: 8 * 60 },
    WorldCity { name: "Tokyo", utc_offset_min: 9 * 60 },
    WorldCity { name: "Seoul", utc_offset_min: 9 * 60 },
    WorldCity { name: "Beijing", utc_offset_min: 8 * 60 },
    WorldCity { name: "Mumbai", utc_offset_min: 5 * 60 + 30 },
    WorldCity { name: "Dubai", utc_offset_min: 4 * 60 },
    WorldCity { name: "Mecca", utc_offset_min: 3 * 60 },
    WorldCity { name: "Istanbul", utc_offset_min: 3 * 60 },
    WorldCity { name: "Cairo", utc_offset_min: 2 * 60 },
    WorldCity { name: "London", utc_offset_min: 0 },
    WorldCity { name: "Paris", utc_offset_min: 1 * 60 },
    WorldCity { name: "Berlin", utc_offset_min: 1 * 60 },
    WorldCity { name: "New York", utc_offset_min: -5 * 60 },
    WorldCity { name: "Los Angeles", utc_offset_min: -8 * 60 },
    WorldCity { name: "Sydney", utc_offset_min: 10 * 60 },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DstRule {
    None,
    EuUk,
    Us,
    Egypt,
    Australia,
}

fn dst_rule_for_city(name: &str) -> DstRule {
    match name {
        "London" | "Paris" | "Berlin" => DstRule::EuUk,
        "New York" | "Los Angeles" => DstRule::Us,
        "Cairo" => DstRule::Egypt,
        "Sydney" => DstRule::Australia,
        _ => DstRule::None,
    }
}

fn weekday_of(year: i32, month: u32, day: u32) -> u32 {
    ((days_from_civil(year, month, day) + 4).rem_euclid(7)) as u32
}

/// Returns the day-of-month (`1..=31`) of the `n`-th occurrence (`1`-based) of `target_wd` (0=Sun..6=Sat).
fn nth_weekday_of_month(year: i32, month: u32, target_wd: u32, n: u32) -> u32 {
    let first_wd = weekday_of(year, month, 1);
    let offset = (target_wd + 7 - first_wd) % 7;
    1 + offset + (n.saturating_sub(1)) * 7
}

/// Returns the day-of-month (`1..=31`) of the last occurrence of `target_wd` (0=Sun..6=Sat).
fn last_weekday_of_month(year: i32, month: u32, target_wd: u32) -> u32 {
    let dim = days_in_month(year, month);
    let last_wd = weekday_of(year, month, dim);
    let back = (last_wd + 7 - target_wd) % 7;
    dim - back
}

fn dst_offset_minutes(rule: DstRule, std_offset_min: i32, utc_secs: i64) -> i32 {
    let utc_dt = unix_to_datetime(utc_secs);
    let y = utc_dt.year;
    match rule {
        DstRule::None => 0,
        DstRule::EuUk => {
            // Last Sunday of March 01:00 UTC -> Last Sunday of October 01:00 UTC
            let start_day = last_weekday_of_month(y, 3, 0);
            let end_day = last_weekday_of_month(y, 10, 0);
            let start_utc = days_from_civil(y, 3, start_day) * 86400 + 3600;
            let end_utc = days_from_civil(y, 10, end_day) * 86400 + 3600;
            if utc_secs >= start_utc && utc_secs < end_utc {
                60
            } else {
                0
            }
        }
        DstRule::Us => {
            // 2nd Sunday of March 02:00 local standard -> 1st Sunday of November 02:00 local DST (01:00 std)
            let start_day = nth_weekday_of_month(y, 3, 0, 2);
            let end_day = nth_weekday_of_month(y, 11, 0, 1);
            let std_sec = (std_offset_min as i64) * 60;
            let start_utc = days_from_civil(y, 3, start_day) * 86400 + 2 * 3600 - std_sec;
            let end_utc = days_from_civil(y, 11, end_day) * 86400 + 1 * 3600 - std_sec;
            if utc_secs >= start_utc && utc_secs < end_utc {
                60
            } else {
                0
            }
        }
        DstRule::Egypt => {
            // Last Friday of April 00:00 EET (UTC+2) -> end of last Thursday of October 24:00 EEST (UTC+3)
            let start_day = last_weekday_of_month(y, 4, 5);
            let end_day = last_weekday_of_month(y, 10, 4);
            let std_sec = (std_offset_min as i64) * 60;
            let start_utc = days_from_civil(y, 4, start_day) * 86400 - std_sec;
            let end_utc = days_from_civil(y, 10, end_day) * 86400 + 24 * 3600 - (std_sec + 3600);
            if utc_secs >= start_utc && utc_secs < end_utc {
                60
            } else {
                0
            }
        }
        DstRule::Australia => {
            // Southern Hemisphere: 1st Sunday of October 02:00 AEST -> 1st Sunday of April 03:00 AEDT
            let end_day = nth_weekday_of_month(y, 4, 0, 1);
            let start_day = nth_weekday_of_month(y, 10, 0, 1);
            let std_sec = (std_offset_min as i64) * 60;
            let end_utc = days_from_civil(y, 4, end_day) * 86400 + 3 * 3600 - (std_sec + 3600);
            let start_utc = days_from_civil(y, 10, start_day) * 86400 + 2 * 3600 - std_sec;
            if utc_secs < end_utc || utc_secs >= start_utc {
                60
            } else {
                0
            }
        }
    }
}

pub fn city_time_at(city_idx: usize, utc_secs: i64) -> (&'static str, LocalDateTime) {
    let city = &WORLD_CITIES[city_idx % WORLD_CITIES.len()];
    let dst_min = dst_offset_minutes(dst_rule_for_city(city.name), city.utc_offset_min, utc_secs);
    let total_offset_min = city.utc_offset_min + dst_min;
    let shifted = utc_secs + (total_offset_min as i64) * 60;
    (city.name, unix_to_datetime(shifted))
}

pub fn city_time(city_idx: usize) -> (&'static str, LocalDateTime) {
    city_time_at(city_idx, unix_seconds())
}

/// Moon phase calculation using synodic month age cutoffs.
#[derive(Debug, Clone, Copy)]
pub struct MoonInfo {
    pub age_days: f64,
    pub phase_name: &'static str,
    pub lit_percent: u32,
    pub days_to_full: u32,
}

pub fn compute_moon_phase() -> MoonInfo {
    const SYNODIC_MONTH: f64 = 29.53058867;
    // Known reference new moon: 2000-01-06 18:14 UTC (Unix 947182440)
    const REF_NEW_MOON: f64 = 947_182_440.0;
    let now = unix_seconds() as f64;
    let days_since = (now - REF_NEW_MOON) / 86400.0;
    let age = days_since.rem_euclid(SYNODIC_MONTH);

    // Eight-phase age thresholds across the 29.53-day synodic cycle
    let phase_name = if age < 1.845 {
        "New Moon"
    } else if age < 5.535 {
        "Waxing Crescent"
    } else if age < 9.225 {
        "First Quarter"
    } else if age < 12.92 {
        "Waxing Gibbous"
    } else if age < 16.61 {
        "Full Moon"
    } else if age < 20.30 {
        "Waning Gibbous"
    } else if age < 23.99 {
        "Last Quarter"
    } else if age < 27.68 {
        "Waning Crescent"
    } else {
        "New Moon"
    };

    let angle = (age / SYNODIC_MONTH) * std::f64::consts::TAU;
    let lit = ((1.0 - angle.cos()) * 50.0).round().clamp(0.0, 100.0) as u32;
    let full_age = SYNODIC_MONTH * 0.5;
    let diff = if age <= full_age {
        full_age - age
    } else {
        SYNODIC_MONTH - age + full_age
    };
    let days_to_full = diff.round() as u32;

    MoonInfo {
        age_days: age,
        phase_name,
        lit_percent: lit,
        days_to_full,
    }
}

/// Six selectable countdown events for the Widgets page.
pub const COUNTDOWN_EVENTS: [&str; 6] = [
    "New Year",
    "Ramadan",
    "Eid al-Fitr",
    "Eid al-Adha",
    "Independence Day",
    "Christmas",
];

/// Converts a Hijri date (`h_year`, `h_month` 1..=12, `h_day` 1..=30) to civil days since
/// 1970-01-01 using the standard civil tabular Islamic calendar (30-year cycle).
fn hijri_to_days(h_year: i64, h_month: i64, h_day: i64) -> i64 {
    let jdn = (11 * h_year + 3).div_euclid(30)
        + 354 * h_year
        + 30 * h_month
        - (h_month - 1).div_euclid(2)
        + h_day
        + 1_948_440
        - 385;
    jdn - 2_440_588
}

/// Returns days from `today_days` until the next occurrence of Hijri `(h_month, h_day)`.
fn next_hijri_event_days(today_days: i64, h_month: i64, h_day: i64) -> i64 {
    let today_jdn = today_days + 2_440_588;
    let approx_hy = ((today_jdn - 1_948_440) * 30).div_euclid(10_631) + 1;
    for hy in (approx_hy - 2).max(1)..=(approx_hy + 3) {
        let target = hijri_to_days(hy, h_month, h_day);
        if target >= today_days {
            return target - today_days;
        }
    }
    0
}

pub fn compute_countdown(event_idx: usize, today: LocalDateTime) -> (&'static str, i64, bool) {
    let idx = event_idx % COUNTDOWN_EVENTS.len();
    let name = COUNTDOWN_EVENTS[idx];
    let today_days = days_from_civil(today.year, today.month, today.day);

    let next_fixed = |m: u32, d: u32| -> i64 {
        let mut target = days_from_civil(today.year, m, d);
        if target < today_days {
            target = days_from_civil(today.year + 1, m, d);
        }
        target - today_days
    };

    match idx {
        0 => (name, next_fixed(1, 1), false),
        1 => (name, next_hijri_event_days(today_days, 9, 1), true),  // 1 Ramadan
        2 => (name, next_hijri_event_days(today_days, 10, 1), true), // 1 Shawwal (Eid al-Fitr)
        3 => (name, next_hijri_event_days(today_days, 12, 10), true), // 10 Dhu al-Hijjah (Eid al-Adha)
        4 => (name, next_fixed(8, 17), false),
        _ => (name, next_fixed(12, 25), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_roundtrip_and_month_lengths() {
        let d = days_from_civil(2024, 2, 29);
        assert_eq!(civil_from_days(d), (2024, 2, 29));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(day_key_from_days(days_from_day_key(20261227).unwrap()), 20261227);
        assert!(days_from_day_key(20260230).is_none());
    }

    #[test]
    fn countdown_and_moon_phase_are_bounded() {
        let today = LocalDateTime {
            year: 2026,
            month: 11,
            day: 27,
            weekday: 5,
            hour: 5,
            minute: 0,
            second: 0,
        };
        for i in 0..COUNTDOWN_EVENTS.len() {
            let (name, days, _) = compute_countdown(i, today);
            assert!(!name.is_empty());
            assert!(days >= 0);
        }
        let moon = compute_moon_phase();
        assert!(moon.lit_percent <= 100);
        assert!(!moon.phase_name.is_empty());
    }

    #[test]
    fn hijri_countdown_works_accurately_in_2026_and_2030() {
        // 2026-02-18 is 1 Ramadan 1447 -> 0 days remaining
        let ramadan_2026 = LocalDateTime {
            year: 2026,
            month: 2,
            day: 18,
            weekday: 3,
            hour: 12,
            minute: 0,
            second: 0,
        };
        assert_eq!(compute_countdown(1, ramadan_2026).1, 0);

        // In mid-2030 (well past 2028), all Hijri events must remain active (>0 and <356 days)
        let mid_2030 = LocalDateTime {
            year: 2030,
            month: 6,
            day: 15,
            weekday: 6,
            hour: 12,
            minute: 0,
            second: 0,
        };
        let (_, d_ramadan, approx_r) = compute_countdown(1, mid_2030);
        let (_, d_fitr, approx_f) = compute_countdown(2, mid_2030);
        let (_, d_adha, approx_a) = compute_countdown(3, mid_2030);
        assert!(approx_r && approx_f && approx_a);
        assert!(d_ramadan > 150 && d_ramadan < 220, "Ramadan 1452 from 2030-06-15: {}", d_ramadan);
        assert!(d_fitr > d_ramadan && d_fitr <= d_ramadan + 31, "Eid al-Fitr follows Ramadan by ~30d: {}", d_fitr);
        assert!(d_adha > d_fitr && d_adha < 356, "Eid al-Adha follows Eid al-Fitr: {}", d_adha);
    }

    #[test]
    fn world_clock_applies_dst_for_dst_cities() {
        // 2026-01-15 12:00 UTC (Northern winter, Southern summer)
        let jan_utc = days_from_civil(2026, 1, 15) * 86400 + 12 * 3600;
        // 2026-07-15 12:00 UTC (Northern summer, Southern winter)
        let jul_utc = days_from_civil(2026, 7, 15) * 86400 + 12 * 3600;

        // London (idx 13): UTC+0 in Jan, UTC+1 in Jul
        assert_eq!(city_time_at(13, jan_utc).1.hour, 12);
        assert_eq!(city_time_at(13, jul_utc).1.hour, 13);

        // Paris (idx 14) & Berlin (idx 15): UTC+1 in Jan, UTC+2 in Jul
        assert_eq!(city_time_at(14, jan_utc).1.hour, 13);
        assert_eq!(city_time_at(14, jul_utc).1.hour, 14);
        assert_eq!(city_time_at(15, jul_utc).1.hour, 14);

        // Cairo (idx 12): UTC+2 in Jan, UTC+3 in Jul
        assert_eq!(city_time_at(12, jan_utc).1.hour, 14);
        assert_eq!(city_time_at(12, jul_utc).1.hour, 15);

        // New York (idx 16): UTC-5 in Jan (07:00), UTC-4 in Jul (08:00)
        assert_eq!(city_time_at(16, jan_utc).1.hour, 7);
        assert_eq!(city_time_at(16, jul_utc).1.hour, 8);

        // Los Angeles (idx 17): UTC-8 in Jan (04:00), UTC-7 in Jul (05:00)
        assert_eq!(city_time_at(17, jan_utc).1.hour, 4);
        assert_eq!(city_time_at(17, jul_utc).1.hour, 5);

        // Sydney (idx 18): Southern Hemisphere -> UTC+11 in Jan (23:00), UTC+10 in Jul (22:00)
        assert_eq!(city_time_at(18, jan_utc).1.hour, 23);
        assert_eq!(city_time_at(18, jul_utc).1.hour, 22);

        // Jakarta (idx 0) & Tokyo (idx 5): no DST
        assert_eq!(city_time_at(0, jan_utc).1.hour, 19);
        assert_eq!(city_time_at(0, jul_utc).1.hour, 19);
        assert_eq!(city_time_at(5, jan_utc).1.hour, 21);
        assert_eq!(city_time_at(5, jul_utc).1.hour, 21);
    }
}
