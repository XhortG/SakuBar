//! Ultra-lightweight rotating local file logger + sanitized panic hook.
//! - Zero external crates (< 8 KB RAM overhead)
//! - Writes to `%LOCALAPPDATA%\SakuBar\logs\app.log` with 512 KB rotation (keeps `.1`)
//! - Never logs secrets (API keys, clipboard text, OCR text, or user prompts)

use std::cell::Cell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::clock::now_local;
use crate::settings::Settings;

const MAX_LOG_BYTES: u64 = 512 * 1024;

static LOG_LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    static IN_LOG: Cell<bool> = const { Cell::new(false) };
}

struct ReentrancyGuard;

impl Drop for ReentrancyGuard {
    fn drop(&mut self) {
        IN_LOG.with(|flag| flag.set(false));
    }
}

fn log_file_path() -> PathBuf {
    let dir = Settings::data_dir().join("logs");
    let _ = fs::create_dir_all(&dir);
    dir.join("app.log")
}

fn rotate_if_needed(path: &PathBuf) {
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() >= MAX_LOG_BYTES {
            let backup = path.with_extension("log.1");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(path, &backup);
        }
    }
}

pub fn log_line(level: &str, msg: &str) {
    // Prevent recursive deadlock if a panic hook fires while this thread already holds LOG_LOCK
    let already_in = IN_LOG.with(|flag| flag.replace(true));
    if already_in {
        return;
    }
    let _reentrancy = ReentrancyGuard;

    let _guard = if std::thread::panicking() {
        match LOG_LOCK.try_lock() {
            Ok(g) => g,
            Err(_) => return,
        }
    } else {
        match LOG_LOCK.lock() {
            Ok(g) => g,
            Err(_) => return,
        }
    };
    let path = log_file_path();
    rotate_if_needed(&path);
    let dt = now_local();
    let line = format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] [{}] {}\n",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, level, msg
    );
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn info(msg: &str) {
    log_line("INFO", msg);
}

pub fn warn(msg: &str) {
    log_line("WARN", msg);
}

pub fn error(msg: &str) {
    log_line("ERROR", msg);
}

/// Installs a panic hook that records the panic location & message to `app.log` before exit.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        // Truncate payload so no accidental large buffer is dumped
        let safe_payload: String = payload.chars().take(240).collect();
        error(&format!("PANIC at {}: {}", loc, safe_payload));
    }));
}
