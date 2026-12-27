#![windows_subsystem = "windows"]
#![allow(dead_code, float_literal_f32_fallback)]

mod ask;
mod clock;
mod http;
mod logger;
mod mascot;
mod media;
mod prayer;
mod raster;
mod settings;
mod state;
mod sys;
mod ui;
#[cfg(target_os = "windows")]
mod win32_host;

use std::path::PathBuf;

use crate::settings::PageId;
use crate::state::{LaunchOptions, SettingsSection};

fn parse_skin_arg(raw: &str) -> Option<u32> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "0" | "kibo" => Some(0),
        "1" | "mochi" => Some(1),
        "2" | "lumi" => Some(2),
        "3" | "kuro" => Some(3),
        _ => None,
    }
}

fn parse_style_arg(raw: &str) -> Option<u32> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "0" | "top" | "top-edge" | "classic" => Some(0),
        "1" | "floating" | "pill" => Some(1),
        "2" | "left" | "left-edge" => Some(2),
        "3" | "right" | "right-edge" => Some(3),
        _ => None,
    }
}

fn parse_args() -> LaunchOptions {
    let mut opts = LaunchOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--screenshot" {
            if let Some(p) = args.next() {
                if !p.starts_with("--") {
                    opts.screenshot_path = Some(PathBuf::from(p));
                }
            }
        } else if let Some(p) = arg.strip_prefix("--screenshot=") {
            if !p.is_empty() {
                opts.screenshot_path = Some(PathBuf::from(p));
            }
        } else if arg == "--settings" {
            opts.open_settings = true;
        } else if arg == "--settings-tab" {
            if let Some(v) = args.next() {
                if let Some(sec) = SettingsSection::from_name(&v) {
                    opts.preview_settings_tab = Some(sec);
                    opts.open_settings = true;
                }
            }
        } else if let Some(v) = arg.strip_prefix("--settings-tab=") {
            if let Some(sec) = SettingsSection::from_name(v) {
                opts.preview_settings_tab = Some(sec);
                opts.open_settings = true;
            }
        } else if arg == "--welcome" {
            opts.preview_welcome = true;
        } else if arg == "--page" {
            if let Some(v) = args.next() {
                opts.preview_page = PageId::from_name(&v);
            }
        } else if let Some(v) = arg.strip_prefix("--page=") {
            opts.preview_page = PageId::from_name(v);
        } else if arg == "--skin" {
            if let Some(v) = args.next() {
                opts.preview_skin = parse_skin_arg(&v);
            }
        } else if let Some(v) = arg.strip_prefix("--skin=") {
            opts.preview_skin = parse_skin_arg(v);
        } else if arg == "--collapsed" {
            opts.preview_collapsed = true;
        } else if arg == "--minimal" {
            opts.preview_minimal = true;
        } else if arg == "--style" {
            if let Some(v) = args.next() {
                opts.preview_style = parse_style_arg(&v);
            }
        } else if let Some(v) = arg.strip_prefix("--style=") {
            opts.preview_style = parse_style_arg(v);
        } else if arg == "--ask" {
            opts.preview_ask = true;
        } else if arg == "--pomo-custom" {
            opts.preview_pomo_custom = true;
        } else if arg == "--ai-provider" {
            if let Some(v) = args.next() {
                if let Ok(n) = v.trim().parse::<u32>() {
                    opts.preview_ai_provider = Some(n.min(5));
                }
            }
        } else if arg == "--all-pages" {
            opts.preview_all_pages = true;
        } else if arg == "--empty" {
            opts.preview_empty = true;
        } else if arg == "--text-scale" {
            if let Some(v) = args.next() {
                if let Ok(n) = v.trim().parse::<u32>() {
                    opts.preview_text_scale = Some(n.min(2));
                }
            }
        } else if let Some(v) = arg.strip_prefix("--text-scale=") {
            if let Ok(n) = v.trim().parse::<u32>() {
                opts.preview_text_scale = Some(n.min(2));
            }
        }
    }
    opts
}

fn main() {
    logger::install_panic_hook();
    sys::init_process_job();
    let opts = parse_args();
    if opts.screenshot_path.is_none() {
        logger::info(&format!(
            "SakuBar v{} starting",
            env!("CARGO_PKG_VERSION")
        ));
    }
    #[cfg(target_os = "windows")]
    {
        win32_host::run(opts);
    }
}
