use crate::clock::LocalDateTime;

/// Astronomical prayer time calculation method parameters.
#[derive(Debug, Clone, Copy)]
pub struct PrayerMethod {
    pub name: &'static str,
    pub region_hint: &'static str,
    pub fajr_angle: f64,
    pub isha_angle: f64,
    pub isha_minutes: f64, // if > 0, fixed minutes after Maghrib
    pub asr_factor: f64,   // 1.0 = Shafi'i, 2.0 = Hanafi
    pub sun_dep: f64,      // 0.833 deg standard (4.5 for Tehran Maghrib)
    pub ihtiyat_min: f64,  // safety buffer minutes (2.0 for Kemenag/JAKIM/MUIS)
}

pub const PRAYER_METHODS: [PrayerMethod; 15] = [
    PrayerMethod { name: "Kemenag RI", region_hint: "Indonesia", fajr_angle: 20.0, isha_angle: 18.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 2.0 },
    PrayerMethod { name: "JAKIM", region_hint: "Malaysia", fajr_angle: 20.0, isha_angle: 18.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 2.0 },
    PrayerMethod { name: "MUIS", region_hint: "Singapore, Brunei", fajr_angle: 20.0, isha_angle: 18.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 2.0 },
    PrayerMethod { name: "Umm al-Qura", region_hint: "Saudi Arabia", fajr_angle: 18.5, isha_angle: 0.0, isha_minutes: 90.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Gulf", region_hint: "Qatar, Kuwait, Bahrain, Oman", fajr_angle: 19.5, isha_angle: 0.0, isha_minutes: 90.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Dubai", region_hint: "United Arab Emirates", fajr_angle: 18.2, isha_angle: 18.2, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Egyptian", region_hint: "Egypt, Middle East", fajr_angle: 19.5, isha_angle: 17.5, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Diyanet", region_hint: "Turkiye", fajr_angle: 18.0, isha_angle: 17.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Karachi · Hanafi", region_hint: "Pakistan, India, Bangladesh", fajr_angle: 18.0, isha_angle: 18.0, isha_minutes: 0.0, asr_factor: 2.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Karachi · Shafi'i", region_hint: "South Asia, Shafi'i Asr", fajr_angle: 18.0, isha_angle: 18.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "ISNA", region_hint: "North America", fajr_angle: 15.0, isha_angle: 15.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Muslim World League", region_hint: "Europe, other countries", fajr_angle: 18.0, isha_angle: 17.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "UOIF France", region_hint: "France", fajr_angle: 12.0, isha_angle: 12.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Russia", region_hint: "Russia, Central Asia", fajr_angle: 16.0, isha_angle: 15.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 0.833, ihtiyat_min: 0.0 },
    PrayerMethod { name: "Tehran", region_hint: "Iran", fajr_angle: 17.7, isha_angle: 14.0, isha_minutes: 0.0, asr_factor: 1.0, sun_dep: 4.5, ihtiyat_min: 0.0 },
];

#[derive(Debug, Clone, Copy)]
pub struct PrayerCity {
    pub name: &'static str,
    pub region: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub tz_hours: f64,
}

/// Complete 84 Indonesian cities across all 38 provinces,
/// with Jakarta at index 17 matching default `prayer_city = 17`.
pub const PRAYER_CITIES: [PrayerCity; 84] = [
    PrayerCity { name: "Banda Aceh", region: "Aceh", lat: 5.5483, lon: 95.3238, tz_hours: 7.0 },
    PrayerCity { name: "Lhokseumawe", region: "Aceh", lat: 5.1801, lon: 97.1507, tz_hours: 7.0 },
    PrayerCity { name: "Medan", region: "Sumatera Utara", lat: 3.5952, lon: 98.6722, tz_hours: 7.0 },
    PrayerCity { name: "Pematangsiantar", region: "Sumatera Utara", lat: 2.9595, lon: 99.0687, tz_hours: 7.0 },
    PrayerCity { name: "Padang", region: "Sumatera Barat", lat: -0.9471, lon: 100.4172, tz_hours: 7.0 },
    PrayerCity { name: "Bukittinggi", region: "Sumatera Barat", lat: -0.3056, lon: 100.3692, tz_hours: 7.0 },
    PrayerCity { name: "Pekanbaru", region: "Riau", lat: 0.5071, lon: 101.4478, tz_hours: 7.0 },
    PrayerCity { name: "Dumai", region: "Riau", lat: 1.6671, lon: 101.4432, tz_hours: 7.0 },
    PrayerCity { name: "Tanjung Pinang", region: "Kepulauan Riau", lat: 0.9168, lon: 104.4433, tz_hours: 7.0 },
    PrayerCity { name: "Batam", region: "Kepulauan Riau", lat: 1.0456, lon: 104.0305, tz_hours: 7.0 },
    PrayerCity { name: "Jambi", region: "Jambi", lat: -1.6101, lon: 103.6131, tz_hours: 7.0 },
    PrayerCity { name: "Palembang", region: "Sumatera Selatan", lat: -2.9761, lon: 104.7754, tz_hours: 7.0 },
    PrayerCity { name: "Lubuklinggau", region: "Sumatera Selatan", lat: -3.2967, lon: 102.8617, tz_hours: 7.0 },
    PrayerCity { name: "Pangkal Pinang", region: "Bangka Belitung", lat: -2.1316, lon: 106.1169, tz_hours: 7.0 },
    PrayerCity { name: "Bengkulu", region: "Bengkulu", lat: -3.7928, lon: 102.2608, tz_hours: 7.0 },
    PrayerCity { name: "Bandar Lampung", region: "Lampung", lat: -5.4292, lon: 105.2610, tz_hours: 7.0 },
    PrayerCity { name: "Metro", region: "Lampung", lat: -5.1131, lon: 105.3067, tz_hours: 7.0 },
    PrayerCity { name: "Jakarta", region: "DKI Jakarta", lat: -6.2088, lon: 106.8456, tz_hours: 7.0 },
    PrayerCity { name: "Serang", region: "Banten", lat: -6.1104, lon: 106.1640, tz_hours: 7.0 },
    PrayerCity { name: "Tangerang", region: "Banten", lat: -6.1783, lon: 106.6319, tz_hours: 7.0 },
    PrayerCity { name: "Cilegon", region: "Banten", lat: -6.0025, lon: 106.0112, tz_hours: 7.0 },
    PrayerCity { name: "Bandung", region: "Jawa Barat", lat: -6.9175, lon: 107.6191, tz_hours: 7.0 },
    PrayerCity { name: "Bekasi", region: "Jawa Barat", lat: -6.2383, lon: 106.9756, tz_hours: 7.0 },
    PrayerCity { name: "Bogor", region: "Jawa Barat", lat: -6.5971, lon: 106.8060, tz_hours: 7.0 },
    PrayerCity { name: "Depok", region: "Jawa Barat", lat: -6.4025, lon: 106.7942, tz_hours: 7.0 },
    PrayerCity { name: "Cirebon", region: "Jawa Barat", lat: -6.7063, lon: 108.5570, tz_hours: 7.0 },
    PrayerCity { name: "Tasikmalaya", region: "Jawa Barat", lat: -7.3274, lon: 108.2207, tz_hours: 7.0 },
    PrayerCity { name: "Sukabumi", region: "Jawa Barat", lat: -6.9277, lon: 106.9300, tz_hours: 7.0 },
    PrayerCity { name: "Karawang", region: "Jawa Barat", lat: -6.3227, lon: 107.3376, tz_hours: 7.0 },
    PrayerCity { name: "Semarang", region: "Jawa Tengah", lat: -6.9667, lon: 110.4167, tz_hours: 7.0 },
    PrayerCity { name: "Surakarta", region: "Jawa Tengah", lat: -7.5755, lon: 110.8243, tz_hours: 7.0 },
    PrayerCity { name: "Magelang", region: "Jawa Tengah", lat: -7.4797, lon: 110.2177, tz_hours: 7.0 },
    PrayerCity { name: "Pekalongan", region: "Jawa Tengah", lat: -6.8898, lon: 109.6746, tz_hours: 7.0 },
    PrayerCity { name: "Tegal", region: "Jawa Tengah", lat: -6.8797, lon: 109.1256, tz_hours: 7.0 },
    PrayerCity { name: "Purwokerto", region: "Jawa Tengah", lat: -7.4243, lon: 109.2302, tz_hours: 7.0 },
    PrayerCity { name: "Salatiga", region: "Jawa Tengah", lat: -7.3305, lon: 110.5084, tz_hours: 7.0 },
    PrayerCity { name: "Kudus", region: "Jawa Tengah", lat: -6.8048, lon: 110.8405, tz_hours: 7.0 },
    PrayerCity { name: "Yogyakarta", region: "DI Yogyakarta", lat: -7.7956, lon: 110.3695, tz_hours: 7.0 },
    PrayerCity { name: "Surabaya", region: "Jawa Timur", lat: -7.2575, lon: 112.7521, tz_hours: 7.0 },
    PrayerCity { name: "Malang", region: "Jawa Timur", lat: -7.9666, lon: 112.6326, tz_hours: 7.0 },
    PrayerCity { name: "Kediri", region: "Jawa Timur", lat: -7.8480, lon: 112.0178, tz_hours: 7.0 },
    PrayerCity { name: "Madiun", region: "Jawa Timur", lat: -7.6298, lon: 111.5239, tz_hours: 7.0 },
    PrayerCity { name: "Jember", region: "Jawa Timur", lat: -8.1845, lon: 113.6681, tz_hours: 7.0 },
    PrayerCity { name: "Banyuwangi", region: "Jawa Timur", lat: -8.2192, lon: 114.3691, tz_hours: 7.0 },
    PrayerCity { name: "Sidoarjo", region: "Jawa Timur", lat: -7.4478, lon: 112.7183, tz_hours: 7.0 },
    PrayerCity { name: "Probolinggo", region: "Jawa Timur", lat: -7.7543, lon: 113.2159, tz_hours: 7.0 },
    PrayerCity { name: "Blitar", region: "Jawa Timur", lat: -8.0954, lon: 112.1609, tz_hours: 7.0 },
    PrayerCity { name: "Denpasar", region: "Bali", lat: -8.6705, lon: 115.2126, tz_hours: 8.0 },
    PrayerCity { name: "Mataram", region: "Nusa Tenggara Barat", lat: -8.5833, lon: 116.1167, tz_hours: 8.0 },
    PrayerCity { name: "Bima", region: "Nusa Tenggara Barat", lat: -8.4601, lon: 118.7267, tz_hours: 8.0 },
    PrayerCity { name: "Kupang", region: "Nusa Tenggara Timur", lat: -10.1772, lon: 123.6070, tz_hours: 8.0 },
    PrayerCity { name: "Maumere", region: "Nusa Tenggara Timur", lat: -8.6199, lon: 122.2111, tz_hours: 8.0 },
    PrayerCity { name: "Pontianak", region: "Kalimantan Barat", lat: -0.0263, lon: 109.3425, tz_hours: 7.0 },
    PrayerCity { name: "Singkawang", region: "Kalimantan Barat", lat: 0.9061, lon: 108.9872, tz_hours: 7.0 },
    PrayerCity { name: "Palangka Raya", region: "Kalimantan Tengah", lat: -2.2136, lon: 113.9108, tz_hours: 7.0 },
    PrayerCity { name: "Sampit", region: "Kalimantan Tengah", lat: -2.5313, lon: 112.9496, tz_hours: 7.0 },
    PrayerCity { name: "Banjarmasin", region: "Kalimantan Selatan", lat: -3.3194, lon: 114.5908, tz_hours: 8.0 },
    PrayerCity { name: "Banjarbaru", region: "Kalimantan Selatan", lat: -3.4572, lon: 114.8103, tz_hours: 8.0 },
    PrayerCity { name: "Samarinda", region: "Kalimantan Timur", lat: -0.5022, lon: 117.1536, tz_hours: 8.0 },
    PrayerCity { name: "Balikpapan", region: "Kalimantan Timur", lat: -1.2379, lon: 116.8529, tz_hours: 8.0 },
    PrayerCity { name: "Bontang", region: "Kalimantan Timur", lat: 0.1333, lon: 117.5000, tz_hours: 8.0 },
    PrayerCity { name: "Tanjung Selor", region: "Kalimantan Utara", lat: 2.8375, lon: 117.3653, tz_hours: 8.0 },
    PrayerCity { name: "Tarakan", region: "Kalimantan Utara", lat: 3.3274, lon: 117.5785, tz_hours: 8.0 },
    PrayerCity { name: "Manado", region: "Sulawesi Utara", lat: 1.4748, lon: 124.8421, tz_hours: 8.0 },
    PrayerCity { name: "Bitung", region: "Sulawesi Utara", lat: 1.4451, lon: 125.1825, tz_hours: 8.0 },
    PrayerCity { name: "Gorontalo", region: "Gorontalo", lat: 0.5435, lon: 123.0568, tz_hours: 8.0 },
    PrayerCity { name: "Palu", region: "Sulawesi Tengah", lat: -0.8917, lon: 119.8707, tz_hours: 8.0 },
    PrayerCity { name: "Mamuju", region: "Sulawesi Barat", lat: -2.6748, lon: 118.8885, tz_hours: 8.0 },
    PrayerCity { name: "Makassar", region: "Sulawesi Selatan", lat: -5.1477, lon: 119.4327, tz_hours: 8.0 },
    PrayerCity { name: "Parepare", region: "Sulawesi Selatan", lat: -4.0135, lon: 119.6255, tz_hours: 8.0 },
    PrayerCity { name: "Palopo", region: "Sulawesi Selatan", lat: -2.9925, lon: 120.1969, tz_hours: 8.0 },
    PrayerCity { name: "Kendari", region: "Sulawesi Tenggara", lat: -3.9985, lon: 122.5129, tz_hours: 8.0 },
    PrayerCity { name: "Baubau", region: "Sulawesi Tenggara", lat: -5.4667, lon: 122.6333, tz_hours: 8.0 },
    PrayerCity { name: "Ambon", region: "Maluku", lat: -3.6954, lon: 128.1814, tz_hours: 9.0 },
    PrayerCity { name: "Tual", region: "Maluku", lat: -5.6318, lon: 132.7486, tz_hours: 9.0 },
    PrayerCity { name: "Sofifi", region: "Maluku Utara", lat: 0.7373, lon: 127.5588, tz_hours: 9.0 },
    PrayerCity { name: "Ternate", region: "Maluku Utara", lat: 0.7893, lon: 127.3871, tz_hours: 9.0 },
    PrayerCity { name: "Jayapura", region: "Papua", lat: -2.5916, lon: 140.6690, tz_hours: 9.0 },
    PrayerCity { name: "Manokwari", region: "Papua Barat", lat: -0.8615, lon: 134.0620, tz_hours: 9.0 },
    PrayerCity { name: "Sorong", region: "Papua Barat Daya", lat: -0.8762, lon: 131.2558, tz_hours: 9.0 },
    PrayerCity { name: "Nabire", region: "Papua Tengah", lat: -3.3667, lon: 135.4833, tz_hours: 9.0 },
    PrayerCity { name: "Timika", region: "Papua Tengah", lat: -4.5468, lon: 136.8874, tz_hours: 9.0 },
    PrayerCity { name: "Wamena", region: "Papua Pegunungan", lat: -4.0958, lon: 138.9488, tz_hours: 9.0 },
    PrayerCity { name: "Merauke", region: "Papua Selatan", lat: -8.4932, lon: 140.4018, tz_hours: 9.0 },
];

pub const PRAYER_NAMES: [&str; 5] = ["Subuh", "Dzuhur", "Ashar", "Maghrib", "Isya"];

#[derive(Debug, Clone, Copy)]
pub struct PrayerSchedule {
    pub minutes: [u32; 5], // minutes from midnight (0..1440)
    pub next_index: usize,
    pub next_is_tomorrow: bool,
    pub minutes_until_next: u32,
}

fn julian_day(year: i32, month: u32, day: u32) -> f64 {
    let mut y = year;
    let mut m = month as i32;
    if m <= 2 {
        y -= 1;
        m += 12;
    }
    let a = (y as f64 / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();
    (365.25 * (y + 4716) as f64).floor() + (30.6001 * (m + 1) as f64).floor() + day as f64 + b
        - 1524.5
}

fn hour_angle_opt(lat_deg: f64, decl_rad: f64, altitude_deg: f64) -> Option<f64> {
    let lat = lat_deg.to_radians();
    let alt = altitude_deg.to_radians();
    let denom = lat.cos() * decl_rad.cos();
    if denom.abs() < 1e-12 {
        return None;
    }
    let cos_h = (alt.sin() - lat.sin() * decl_rad.sin()) / denom;
    if !cos_h.is_finite() || cos_h.abs() > 1.0 {
        return None;
    }
    Some(cos_h.acos().to_degrees() / 15.0)
}

pub fn compute_prayer_schedule(
    dt: LocalDateTime,
    city_idx: usize,
    method_idx: usize,
    adj_stored: [u32; 5],
) -> PrayerSchedule {
    let city = PRAYER_CITIES[city_idx % PRAYER_CITIES.len()];
    compute_prayer_schedule_coords(dt, city.lat, city.lon, city.tz_hours, method_idx, adj_stored)
}

/// Worldwide solar-astronomy prayer calculator for any latitude, longitude, and UTC offset.
/// Applies the 1/7th-of-night high-latitude fallback when solar depression angles cannot be reached.
pub fn compute_prayer_schedule_coords(
    dt: LocalDateTime,
    lat: f64,
    lon: f64,
    tz_hours: f64,
    method_idx: usize,
    adj_stored: [u32; 5],
) -> PrayerSchedule {
    let method = PRAYER_METHODS[method_idx % PRAYER_METHODS.len()];

    let jd = julian_day(dt.year, dt.month, dt.day) + 0.5 - tz_hours / 24.0;
    let d = jd - 2451545.0;

    let g = (357.529 + 0.98560028 * d).rem_euclid(360.0).to_radians();
    let q = (280.459 + 0.98564736 * d).rem_euclid(360.0);
    let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin())
        .rem_euclid(360.0)
        .to_radians();
    let e = (23.439 - 0.00000036 * d).to_radians();

    let ra = (e.cos() * l.sin()).atan2(l.cos()).to_degrees().rem_euclid(360.0) / 15.0;
    let decl = (e.sin() * l.sin()).asin();
    let mut eqt = q / 15.0 - ra;
    if eqt > 12.0 {
        eqt -= 24.0;
    } else if eqt < -12.0 {
        eqt += 24.0;
    }

    let dhuhr_h = 12.0 + tz_hours - lon / 15.0 - eqt;

    // Sunrise / sunset and total night duration for high-latitude fallback rules
    let sun_ha = hour_angle_opt(lat, decl, -0.833).unwrap_or_else(|| {
        if lat.to_radians().sin() * decl.sin() >= 0.0 {
            11.5 // Polar summer (midnight sun)
        } else {
            0.5 // Polar winter
        }
    });
    let sunrise_h = dhuhr_h - sun_ha;
    let sunset_h = dhuhr_h + sun_ha;
    let night_h = (24.0 - 2.0 * sun_ha).clamp(0.5, 23.0);

    // High-latitude 1/7th-of-night fallback whenever twilight depression is unreachable
    let fajr_h = match hour_angle_opt(lat, decl, -method.fajr_angle) {
        Some(ha) => dhuhr_h - ha,
        None => sunrise_h - night_h / 7.0,
    };

    let asr_alt = (1.0 / (method.asr_factor + (lat.to_radians() - decl).abs().tan()))
        .atan()
        .to_degrees();
    let asr_h = dhuhr_h + hour_angle_opt(lat, decl, asr_alt).unwrap_or(sun_ha * 0.5);

    let maghrib_h = match hour_angle_opt(lat, decl, -method.sun_dep) {
        Some(ha) => dhuhr_h + ha,
        None => sunset_h,
    };

    let isha_h = if method.isha_minutes > 0.0 {
        maghrib_h + method.isha_minutes / 60.0
    } else {
        match hour_angle_opt(lat, decl, -method.isha_angle) {
            Some(ha) => dhuhr_h + ha,
            None => sunset_h + night_h / 7.0,
        }
    }
    .max(maghrib_h + 0.1);

    let raw_hours = [fajr_h, dhuhr_h, asr_h, maghrib_h, isha_h];
    let mut raw_min = [0i32; 5];
    let mut minutes = [0u32; 5];
    for i in 0..5 {
        let user_offset = (adj_stored[i] as i32 - 10) as f64;
        let total_min = (raw_hours[i] * 60.0 + method.ihtiyat_min + user_offset).round() as i32;
        raw_min[i] = total_min;
        minutes[i] = total_min.rem_euclid(1440) as u32;
    }

    // Compare against unwrapped `raw_min` so post-midnight Isya or pre-midnight Fajr
    // never breaks chronological next-prayer selection.
    let now_min = dt.minutes_of_day() as i32;
    let mut next_index = 0;
    let mut next_is_tomorrow = true;
    let mut minutes_until_next = (raw_min[0] + 1440 - now_min).max(0) as u32;

    for (i, &m) in raw_min.iter().enumerate() {
        if m > now_min {
            next_index = i;
            next_is_tomorrow = false;
            minutes_until_next = (m - now_min) as u32;
            break;
        }
    }

    PrayerSchedule {
        minutes,
        next_index,
        next_is_tomorrow,
        minutes_until_next,
    }
}

pub fn format_hhmm(min: u32) -> String {
    format!("{:02}:{:02}", (min / 60) % 24, min % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_jakarta_and_worldwide_prayer_times_in_chronological_order() {
        let dt = LocalDateTime {
            year: 2026,
            month: 11,
            day: 27,
            weekday: 5,
            hour: 5,
            minute: 0,
            second: 0,
        };
        let jkt = compute_prayer_schedule(dt, 17, 0, [10; 5]);
        assert!(jkt.minutes[0] < jkt.minutes[1]);
        assert!(jkt.minutes[1] < jkt.minutes[2]);
        assert!(jkt.minutes[2] < jkt.minutes[3]);
        assert!(jkt.minutes[3] < jkt.minutes[4]);

        let london = compute_prayer_schedule_coords(dt, 51.5074, -0.1278, 0.0, 11, [10; 5]);
        assert!(london.minutes[0] < london.minutes[4]);
    }

    #[test]
    fn high_latitude_summer_keeps_order_and_never_skips_isha() {
        // London summer solstice at 22:00 BST (MWL method=11): 1/7th-night fallback keeps all 5 in order
        let summer_22 = LocalDateTime {
            year: 2026,
            month: 6,
            day: 21,
            weekday: 0,
            hour: 22,
            minute: 0,
            second: 0,
        };
        let london = compute_prayer_schedule_coords(summer_22, 51.51, -0.13, 1.0, 11, [10; 5]);
        assert!(london.minutes[0] < london.minutes[1]);
        assert!(london.minutes[1] < london.minutes[2]);
        assert!(london.minutes[2] < london.minutes[3]);
        assert!(london.minutes[3] < london.minutes[4]);
        assert_eq!(london.next_index, 4, "Isya must not be skipped at 22:00 in London summer");
        assert!(!london.next_is_tomorrow);
        assert!(london.minutes_until_next > 0 && london.minutes_until_next < 180);

        // Paris summer solstice at 22:00 CEST (MWL method=11): even when Isya crosses midnight
        // unwrapped comparison selects Isya (index 4) instead of skipping to Subuh.
        let paris = compute_prayer_schedule_coords(summer_22, 48.86, 2.35, 2.0, 11, [10; 5]);
        assert_eq!(paris.next_index, 4, "Isya must remain next prayer at 22:00 in Paris summer");
        assert!(!paris.next_is_tomorrow);
        assert!(paris.minutes_until_next > 0 && paris.minutes_until_next < 240);

        // Afternoon at 14:00 must select Ashar (index 2), never locked to Subuh
        let summer_14 = LocalDateTime { hour: 14, ..summer_22 };
        let paris_14 = compute_prayer_schedule_coords(summer_14, 48.86, 2.35, 2.0, 11, [10; 5]);
        assert_eq!(paris_14.next_index, 2);
    }
}
