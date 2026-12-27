//! Zero-subprocess native Windows HTTPS client via `winhttp.dll` + lightweight JSON & `.ics` parsers.
//! - Zero external crates, <80ms latency, 0 MB PowerShell RAM spikes
//! - Explicit connect/send/receive timeouts + TLS (`WINHTTP_FLAG_SECURE`)
//! - Native UTF-8 decoding for LRCLIB lyrics, AI providers, and Google Calendar `.ics`

use std::fmt::Write as _;

/// Percent-encodes a UTF-8 string for URL query parameters.
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                let _ = write!(&mut out, "%{:02X}", b);
            }
        }
    }
    out
}

/// Escapes a Rust string as a JSON string literal (without outer quotes).
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(&mut out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// Parses a JSON string literal starting right after the opening `"` at `json[i..]`.
fn parse_json_str(json: &str, mut i: usize) -> Option<(String, usize)> {
    let bytes = json.as_bytes();
    let mut out = String::new();
    let len = bytes.len();
    while i < len {
        match bytes[i] {
            b'"' => return Some((out, i + 1)),
            b'\\' => {
                i += 1;
                if i >= len {
                    return None;
                }
                match bytes[i] {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'u' if i + 4 < len => {
                        let hex = json.get(i + 1..i + 5)?;
                        let code = u16::from_str_radix(hex, 16).ok()?;
                        i += 4;
                        if (0xD800..=0xDBFF).contains(&code)
                            && i + 6 < len
                            && bytes[i + 1] == b'\\'
                            && bytes[i + 2] == b'u'
                        {
                            if let Some(low_hex) = json.get(i + 3..i + 7) {
                                if let Ok(low) = u16::from_str_radix(low_hex, 16) {
                                    if (0xDC00..=0xDFFF).contains(&low) {
                                        let cp = 0x10000
                                            + (((code as u32 - 0xD800) << 10)
                                                | (low as u32 - 0xDC00));
                                        if let Some(ch) = char::from_u32(cp) {
                                            out.push(ch);
                                        }
                                        i += 6;
                                        i += 1;
                                        continue;
                                    }
                                }
                            }
                        }
                        if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                    }
                    other => out.push(other as char),
                }
                i += 1;
            }
            b if b < 0x80 => {
                out.push(b as char);
                i += 1;
            }
            _ => {
                // O(1) UTF-8 scalar decode without re-validating the remainder of the buffer
                let ch = json.get(i..)?.chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    None
}

/// Finds `"key":` in a JSON fragment (skipping string interiors) and returns the index of its value.
fn find_json_value_start(json: &str, key: &str) -> Option<usize> {
    let bytes = json.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        if bytes[i] == b'"' {
            if let Some((s, next)) = parse_json_str(json, i + 1) {
                let mut j = next;
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < len && bytes[j] == b':' {
                    j += 1;
                    while j < len && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if s == key {
                        return Some(j);
                    }
                }
                i = next;
                continue;
            }
        }
        i += 1;
    }
    None
}

/// Extracts the first string value for `"key"` in `json` (returns `None` if null or missing).
pub fn json_extract_string(json: &str, key: &str) -> Option<String> {
    let start = find_json_value_start(json, key)?;
    let bytes = json.as_bytes();
    if start < bytes.len() && bytes[start] == b'"' {
        parse_json_str(json, start + 1).map(|(s, _)| s)
    } else {
        None
    }
}

/// Extracts `choices[0].message.content` from OpenAI-compatible chat completion JSON responses
/// (OpenAI, OpenRouter, Groq, DeepSeek, Ollama, LM Studio).
pub fn json_extract_openai_content(json: &str) -> Option<String> {
    if let Some(choices_start) = find_json_value_start(json, "choices") {
        let choices_slice = &json[choices_start..];
        if let Some(msg_start) = find_json_value_start(choices_slice, "message") {
            let msg_slice = &choices_slice[msg_start..];
            if let Some(content) = json_extract_string(msg_slice, "content") {
                return Some(content);
            }
        }
        if let Some(text) = json_extract_string(choices_slice, "text") {
            return Some(text);
        }
    }
    json_extract_string(json, "content")
}

/// Extracts a human-readable `"error": { "message": "..." }` string from API error JSON.
pub fn json_extract_api_error(json: &str) -> Option<String> {
    let err_start = find_json_value_start(json, "error")?;
    let err_slice = &json[err_start..];
    if err_slice.starts_with('"') {
        return parse_json_str(err_slice, 1).map(|(s, _)| s);
    }
    json_extract_string(err_slice, "message")
}

/// Extracts a numeric `f64` value for `"key"` in `json`.
pub fn json_extract_f64(json: &str, key: &str) -> Option<f64> {
    let start = find_json_value_start(json, key)?;
    let rest = &json[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+' && c != 'e' && c != 'E')
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    rest[..end].parse::<f64>().ok()
}

/// Splits a top-level JSON array of objects `[ {...}, {...} ]` into individual object slices.
pub fn json_array_objects(json: &str) -> Vec<&str> {
    let bytes = json.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0;
    let mut depth = 0i32;
    let mut obj_start: Option<usize> = None;
    let mut in_str = false;

    while i < len {
        let b = bytes[i];
        if in_str {
            if b == b'\\' {
                i += 2;
                continue;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'{' => {
                    if depth == 0 {
                        obj_start = Some(i);
                    }
                    depth += 1;
                }
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(st) = obj_start.take() {
                            out.push(&json[st..=i]);
                        }
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    out
}

/// A parsed calendar event from a `.ics` (iCalendar) feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcsEvent {
    /// Local calendar date key `YYYYMMDD` (matching `LocalDateTime::day_key()`).
    pub date_key: u32,
    /// Optional `HH:MM` start time (empty for all-day events).
    pub start_hhmm: String,
    pub summary: String,
}

fn parse_ascii_u32(s: &str, range: std::ops::Range<usize>) -> Option<u32> {
    let sub = s.get(range)?;
    if !sub.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    sub.parse::<u32>().ok()
}

fn unescape_ics_text(val: &str) -> String {
    let mut out = String::with_capacity(val.len());
    let mut chars = val.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('n') | Some('N') => out.push(' '),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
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

/// Parses standard RFC 5545 `.ics` feeds (`BEGIN:VEVENT`, `DTSTART`, `SUMMARY`),
/// supporting line unfolding, `VALARM` isolation, UTC `Z` conversion to local time,
/// recent/upcoming window filtering (`>= today - 7d`), and single-pass unescaping.
pub fn parse_ics(raw: &str) -> Vec<IcsEvent> {
    let now = crate::clock::now_local();
    let today_days = crate::clock::days_from_civil(now.year, now.month, now.day);
    let utc_offset_min = crate::clock::local_utc_offset_minutes();
    parse_ics_with_context(raw, today_days, utc_offset_min)
}

pub fn parse_ics_with_context(raw: &str, today_days: i64, utc_offset_min: i32) -> Vec<IcsEvent> {
    // Unfold RFC 5545 folded lines (CRLF/LF followed by space or tab)
    let mut lines: Vec<String> = Vec::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(cont) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(cont);
                continue;
            }
        }
        lines.push(line.to_string());
    }

    let mut events = Vec::new();
    let mut in_event = false;
    let mut valarm_depth: u32 = 0;
    let mut date_key: Option<u32> = None;
    let mut start_hhmm = String::new();
    let mut summary = String::new();

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            valarm_depth = 0;
            date_key = None;
            start_hhmm.clear();
            summary.clear();
            continue;
        }
        if trimmed.eq_ignore_ascii_case("END:VEVENT") {
            if in_event {
                if let Some(dk) = date_key {
                    let clean_sum = summary.trim();
                    if !clean_sum.is_empty() {
                        events.push(IcsEvent {
                            date_key: dk,
                            start_hhmm: start_hhmm.clone(),
                            summary: clean_sum.chars().take(90).collect(),
                        });
                    }
                }
            }
            in_event = false;
            valarm_depth = 0;
            continue;
        }
        if !in_event {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("BEGIN:VALARM") {
            valarm_depth = valarm_depth.saturating_add(1);
            continue;
        }
        if trimmed.eq_ignore_ascii_case("END:VALARM") {
            valarm_depth = valarm_depth.saturating_sub(1);
            continue;
        }
        if valarm_depth > 0 {
            continue;
        }
        if let Some((key_part, val_part)) = line.split_once(':') {
            let key_name = key_part
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_uppercase();
            let val = val_part.trim();
            if key_name == "DTSTART" {
                // Formats: 20261226T093000Z, 20261226T093000, or 20261226
                if let (Some(year), Some(month), Some(day)) = (
                    parse_ascii_u32(val, 0..4),
                    parse_ascii_u32(val, 4..6),
                    parse_ascii_u32(val, 6..8),
                ) {
                    if (1900..=2999).contains(&year)
                        && (1..=12).contains(&month)
                        && day >= 1
                        && day <= crate::clock::days_in_month(year as i32, month)
                    {
                        let mut dk = year * 10000 + month * 100 + day;
                        let mut hhmm = String::new();
                        if let Some((_, tpart)) = val.split_once(['T', 't']) {
                            if let (Some(hh), Some(mm)) = (
                                parse_ascii_u32(tpart, 0..2),
                                parse_ascii_u32(tpart, 2..4),
                            ) {
                                if hh <= 23 && mm <= 59 {
                                    if tpart.ends_with('Z') || tpart.ends_with('z') {
                                        let base_days = crate::clock::days_from_civil(
                                            year as i32,
                                            month,
                                            day,
                                        );
                                        let total_min = (hh as i64) * 60
                                            + (mm as i64)
                                            + (utc_offset_min as i64);
                                        let day_shift = total_min.div_euclid(1440);
                                        let local_min = total_min.rem_euclid(1440) as u32;
                                        dk = crate::clock::day_key_from_days(base_days + day_shift);
                                        hhmm = format!("{:02}:{:02}", local_min / 60, local_min % 60);
                                    } else {
                                        hhmm = format!("{:02}:{:02}", hh, mm);
                                    }
                                }
                            }
                        }
                        date_key = Some(dk);
                        start_hhmm = hhmm;
                    }
                }
            } else if key_name == "SUMMARY" {
                summary = unescape_ics_text(val);
            }
        }
    }

    let cutoff_dk = crate::clock::day_key_from_days(today_days - 7);
    events.retain(|e| e.date_key >= cutoff_dk);
    events.sort_by(|a, b| a.date_key.cmp(&b.date_key).then(a.start_hhmm.cmp(&b.start_hhmm)));
    events.truncate(200);
    events
}

fn parse_url(url: &str) -> Result<(bool, String, u16, String), String> {
    // Strip any #fragment before parsing (fragments are client-side only)
    let without_frag = url.split('#').next().unwrap_or(url).trim();
    let (is_https, rest) = if let Some(r) = without_frag.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = without_frag.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("Only http:// and https:// URLs are supported.".to_string());
    };
    let default_port = if is_https { 443 } else { 80 };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(idx) => {
            let (auth, tail) = rest.split_at(idx);
            if tail.starts_with('?') {
                (auth, format!("/{}", tail))
            } else {
                (auth, tail.to_string())
            }
        }
        None => (rest, "/".to_string()),
    };
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let close = after_open
            .find(']')
            .ok_or_else(|| "Malformed IPv6 host in URL.".to_string())?;
        let inner = &after_open[..close];
        if inner.is_empty() {
            return Err("Empty IPv6 host in URL.".to_string());
        }
        let remainder = &after_open[close + 1..];
        let port = if remainder.is_empty() {
            default_port
        } else if let Some(p_str) = remainder.strip_prefix(':') {
            p_str
                .parse::<u16>()
                .map_err(|_| "Invalid port in URL.".to_string())?
        } else {
            return Err("Malformed IPv6 authority in URL.".to_string());
        };
        // WinHttpConnect expects square brackets around IPv6 literals with port passed separately
        (format!("[{}]", inner), port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let p = p_str
            .parse::<u16>()
            .map_err(|_| "Invalid port in URL.".to_string())?;
        (h.to_string(), p)
    } else {
        (authority.to_string(), default_port)
    };
    if host.is_empty() {
        return Err("Empty hostname in URL.".to_string());
    }
    Ok((is_https, host, port, path))
}

#[cfg(target_os = "windows")]
mod winhttp {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type HINTERNET = *mut c_void;
    type HMODULE = *mut c_void;

    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
    const WINHTTP_ADDREQ_FLAG_REPLACE: u32 = 0x8000_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> HMODULE;
        fn GetProcAddress(h_module: HMODULE, lp_proc_name: *const u8) -> *const c_void;
    }

    type FnWinHttpOpen = unsafe extern "system" fn(
        *const u16,
        u32,
        *const u16,
        *const u16,
        u32,
    ) -> HINTERNET;
    type FnWinHttpSetTimeouts =
        unsafe extern "system" fn(HINTERNET, i32, i32, i32, i32) -> i32;
    type FnWinHttpConnect =
        unsafe extern "system" fn(HINTERNET, *const u16, u16, u32) -> HINTERNET;
    type FnWinHttpOpenRequest = unsafe extern "system" fn(
        HINTERNET,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        *const *const u16,
        u32,
    ) -> HINTERNET;
    type FnWinHttpAddRequestHeaders =
        unsafe extern "system" fn(HINTERNET, *const u16, u32, u32) -> i32;
    type FnWinHttpSendRequest = unsafe extern "system" fn(
        HINTERNET,
        *const u16,
        u32,
        *const c_void,
        u32,
        u32,
        usize,
    ) -> i32;
    type FnWinHttpReceiveResponse =
        unsafe extern "system" fn(HINTERNET, *mut c_void) -> i32;
    type FnWinHttpQueryHeaders = unsafe extern "system" fn(
        HINTERNET,
        u32,
        *const u16,
        *mut c_void,
        *mut u32,
        *mut u32,
    ) -> i32;
    type FnWinHttpQueryDataAvailable =
        unsafe extern "system" fn(HINTERNET, *mut u32) -> i32;
    type FnWinHttpReadData =
        unsafe extern "system" fn(HINTERNET, *mut u8, u32, *mut u32) -> i32;
    type FnWinHttpCloseHandle = unsafe extern "system" fn(HINTERNET) -> i32;

    struct WinHttpApi {
        open: FnWinHttpOpen,
        set_timeouts: FnWinHttpSetTimeouts,
        connect: FnWinHttpConnect,
        open_req: FnWinHttpOpenRequest,
        add_headers: FnWinHttpAddRequestHeaders,
        send_req: FnWinHttpSendRequest,
        recv_resp: FnWinHttpReceiveResponse,
        query_headers: FnWinHttpQueryHeaders,
        query_avail: FnWinHttpQueryDataAvailable,
        read_data: FnWinHttpReadData,
        close: FnWinHttpCloseHandle,
    }

    struct HandleGuard<'a>(HINTERNET, &'a WinHttpApi);
    impl Drop for HandleGuard<'_> {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    (self.1.close)(self.0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn load_api() -> Option<WinHttpApi> {
        let name = to_wide("winhttp.dll");
        let h = LoadLibraryW(name.as_ptr());
        if h.is_null() {
            return None;
        }
        macro_rules! sym {
            ($n:literal) => {{
                let p = GetProcAddress(h, concat!($n, "\0").as_ptr());
                if p.is_null() {
                    return None;
                }
                std::mem::transmute(p)
            }};
        }
        Some(WinHttpApi {
            open: sym!("WinHttpOpen"),
            set_timeouts: sym!("WinHttpSetTimeouts"),
            connect: sym!("WinHttpConnect"),
            open_req: sym!("WinHttpOpenRequest"),
            add_headers: sym!("WinHttpAddRequestHeaders"),
            send_req: sym!("WinHttpSendRequest"),
            recv_resp: sym!("WinHttpReceiveResponse"),
            query_headers: sym!("WinHttpQueryHeaders"),
            query_avail: sym!("WinHttpQueryDataAvailable"),
            read_data: sym!("WinHttpReadData"),
            close: sym!("WinHttpCloseHandle"),
        })
    }

    pub fn request(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        timeout_ms: u32,
        max_bytes: usize,
    ) -> Result<(u32, Vec<u8>), String> {
        let (is_https, host, port, path) = super::parse_url(url)?;
        unsafe {
            let api = load_api().ok_or_else(|| "winhttp.dll unavailable.".to_string())?;
            let ua = to_wide(concat!("SakuBar/", env!("CARGO_PKG_VERSION")));
            let mut h_sess = (api.open)(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            );
            if h_sess.is_null() {
                h_sess = (api.open)(
                    ua.as_ptr(),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    null(),
                    null(),
                    0,
                );
            }
            if h_sess.is_null() {
                return Err("WinHttpOpen failed.".to_string());
            }
            let _g_sess = HandleGuard(h_sess, &api);
            let t = timeout_ms.clamp(1000, 30_000) as i32;
            (api.set_timeouts)(h_sess, t, t, t, t);

            let host_w = to_wide(&host);
            let h_conn = (api.connect)(h_sess, host_w.as_ptr(), port, 0);
            if h_conn.is_null() {
                return Err("WinHttpConnect failed.".to_string());
            }
            let _g_conn = HandleGuard(h_conn, &api);

            let meth_w = to_wide(method);
            let path_w = to_wide(&path);
            let flags = if is_https { WINHTTP_FLAG_SECURE } else { 0 };
            let h_req = (api.open_req)(
                h_conn,
                meth_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            );
            if h_req.is_null() {
                return Err("WinHttpOpenRequest failed.".to_string());
            }
            let _g_req = HandleGuard(h_req, &api);

            for &(k, v) in headers {
                let clean_k: String = k
                    .chars()
                    .filter(|&c| c != '\r' && c != '\n' && c != ':')
                    .collect();
                let clean_v: String = v.chars().filter(|&c| c != '\r' && c != '\n').collect();
                if clean_k.is_empty() {
                    continue;
                }
                let hdr_w = to_wide(&format!("{}: {}\r\n", clean_k, clean_v));
                let len = hdr_w.len().saturating_sub(1) as u32;
                (api.add_headers)(
                    h_req,
                    hdr_w.as_ptr(),
                    len,
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                );
            }

            let (body_ptr, body_len) = match body {
                Some(b) if !b.is_empty() => (b.as_ptr() as *const c_void, b.len() as u32),
                _ => (null(), 0),
            };
            if (api.send_req)(h_req, null(), 0, body_ptr, body_len, body_len, 0) == 0 {
                return Err("Could not send network request.".to_string());
            }
            if (api.recv_resp)(h_req, null_mut()) == 0 {
                return Err("No response from server.".to_string());
            }

            let mut status: u32 = 0;
            let mut status_sz: u32 = std::mem::size_of::<u32>() as u32;
            let mut idx: u32 = 0;
            let _ = (api.query_headers)(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                &mut status as *mut u32 as *mut c_void,
                &mut status_sz,
                &mut idx,
            );

            let mut out = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let mut avail: u32 = 0;
                if (api.query_avail)(h_req, &mut avail) == 0 {
                    return Err("Connection interrupted while querying response data.".to_string());
                }
                if avail == 0 {
                    break;
                }
                let to_read = (avail as usize).min(buf.len()).min(max_bytes.saturating_sub(out.len()));
                if to_read == 0 {
                    break;
                }
                let mut read_n: u32 = 0;
                if (api.read_data)(h_req, buf.as_mut_ptr(), to_read as u32, &mut read_n) == 0 {
                    return Err("Connection interrupted while reading response body.".to_string());
                }
                if read_n == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..read_n as usize]);
                if out.len() >= max_bytes {
                    break;
                }
            }
            Ok((status, out))
        }
    }
}

/// Performs a native UTF-8 HTTPS/HTTP GET via `winhttp.dll` (zero PowerShell subprocesses).
pub fn http_get(url: &str, headers: &[(&str, &str)], timeout_ms: u32) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let (status, bytes) = winhttp::request("GET", url, headers, None, timeout_ms, 2 * 1024 * 1024)?;
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {}", status));
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (url, headers, timeout_ms);
        Err("WinHTTP requires Windows.".to_string())
    }
}

/// Performs a native UTF-8 HTTPS/HTTP POST with a JSON body via `winhttp.dll`.
pub fn http_post_json(
    url: &str,
    headers: &[(&str, &str)],
    json_body: &str,
    timeout_ms: u32,
) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let mut all_hdrs: Vec<(&str, &str)> = Vec::with_capacity(headers.len() + 1);
        all_hdrs.push(("Content-Type", "application/json; charset=utf-8"));
        all_hdrs.extend_from_slice(headers);
        let (status, bytes) = winhttp::request(
            "POST",
            url,
            &all_hdrs,
            Some(json_body.as_bytes()),
            timeout_ms,
            1024 * 1024,
        )?;
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {}", status));
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (url, headers, json_body, timeout_ms);
        Err("WinHTTP requires Windows.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ics_events_with_folding_and_escaping() {
        let sample = concat!(
            "BEGIN:VCALENDAR\r\n",
            "BEGIN:VEVENT\r\n",
            "DTSTART;TZID=Asia/Jakarta:20261226T093000\r\n",
            "SUMMARY:Design Review\\, Sprint\r\n",
            "  Planning\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "DTSTART;VALUE=DATE:20261227\r\n",
            "SUMMARY:Release Day\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
        );
        let today = crate::clock::days_from_civil(2026, 12, 27);
        let events = parse_ics_with_context(sample, today, 420);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].date_key, 20261226);
        assert_eq!(events[0].start_hhmm, "09:30");
        assert_eq!(events[0].summary, "Design Review, Sprint Planning");
        assert_eq!(events[1].date_key, 20261227);
        assert_eq!(events[1].start_hhmm, "");
        assert_eq!(events[1].summary, "Release Day");
    }

    #[test]
    fn parse_ics_handles_utf8_utc_valarm_cutoff_and_single_pass_unescape() {
        // 1. Non-ASCII multi-byte UTF-8 in DTSTART must never panic
        let malformed = concat!(
            "BEGIN:VCALENDAR\r\n",
            "BEGIN:VEVENT\r\n",
            "DTSTART:日本語テストT東京\r\n",
            "SUMMARY:Bad date\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "DTSTART:20261225T200000Z\r\n",
            "SUMMARY:C:\\\\notes\\, item\\; line\\nbreak\r\n",
            "BEGIN:VALARM\r\n",
            "ACTION:DISPLAY\r\n",
            "SUMMARY:Alarm Should Be Ignored\r\n",
            "END:VALARM\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
        );
        let today = crate::clock::days_from_civil(2026, 12, 27);
        let evts = parse_ics_with_context(malformed, today, 420); // UTC+7
        assert_eq!(evts.len(), 1);
        assert_eq!(evts[0].date_key, 20261226, "20:00Z + 7h crosses into Dec 26");
        assert_eq!(evts[0].start_hhmm, "03:00");
        assert_eq!(evts[0].summary, "C:\\notes, item; line break");

        // 2. >200 historical events older than 7 days must not evict upcoming events
        let mut feed = String::from("BEGIN:VCALENDAR\r\n");
        for i in 0..250 {
            let dk = crate::clock::day_key_from_days(today - 300 + i);
            feed.push_str(&format!(
                "BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:{}\r\nSUMMARY:Old {}\r\nEND:VEVENT\r\n",
                dk, i
            ));
        }
        let upcoming_dk = crate::clock::day_key_from_days(today + 2);
        feed.push_str(&format!(
            "BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:{}\r\nSUMMARY:Upcoming Launch\r\nEND:VEVENT\r\n",
            upcoming_dk
        ));
        feed.push_str("END:VCALENDAR\r\n");

        let filtered = parse_ics_with_context(&feed, today, 0);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].date_key, upcoming_dk);
        assert_eq!(filtered[0].summary, "Upcoming Launch");
    }

    #[test]
    fn parses_urls_with_query_fragment_and_ipv6() {
        let (https, host, port, path) = parse_url("https://example.com?a=1&b=2#sec").unwrap();
        assert!(https);
        assert_eq!(host, "example.com");
        assert_eq!(port, 443);
        assert_eq!(path, "/?a=1&b=2");

        let (https2, host2, port2, path2) = parse_url("http://[::1]:8080/cal.ics#top").unwrap();
        assert!(!https2);
        assert_eq!(host2, "[::1]");
        assert_eq!(port2, 8080);
        assert_eq!(path2, "/cal.ics");

        let (_, host3, port3, path3) = parse_url("https://[::1]?k=v").unwrap();
        assert_eq!(host3, "[::1]");
        assert_eq!(port3, 443);
        assert_eq!(path3, "/?k=v");
    }

    #[test]
    fn extracts_json_utf8_and_array_objects() {
        let sample = r#"[{"id":1,"duration":214.5,"syncedLyrics":"[00:10.00] 夜に駆ける\n[00:14.00] 君と"},{"id":2,"duration":180,"syncedLyrics":null}]"#;
        let objs = json_array_objects(sample);
        assert_eq!(objs.len(), 2);
        assert_eq!(json_extract_f64(objs[0], "duration"), Some(214.5));
        let lrc = json_extract_string(objs[0], "syncedLyrics").expect("jp lyrics");
        assert!(lrc.contains("夜に駆ける"));
        assert!(json_extract_string(objs[1], "syncedLyrics").is_none());
    }

    #[test]
    fn extracts_openai_chat_completion_and_api_error() {
        let ok_resp = r#"{"id":"chatcmpl-1","choices":[{"index":0,"message":{"role":"assistant","content":"Halo! Ini jawaban singkat."},"finish_reason":"stop"}]}"#;
        assert_eq!(
            json_extract_openai_content(ok_resp).as_deref(),
            Some("Halo! Ini jawaban singkat.")
        );

        let err_resp = r#"{"error":{"message":"Incorrect API key provided","type":"invalid_request_error"}}"#;
        assert_eq!(
            json_extract_api_error(err_resp).as_deref(),
            Some("Incorrect API key provided")
        );
    }
}
