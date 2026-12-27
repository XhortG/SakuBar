use std::cell::{Cell, RefCell};

use egui::{
    Align, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Layout, Painter, Pos2,
    Rect, Rounding, Sense, Shape, Stroke, Ui, Vec2,
};

use crate::clock::{
    city_time, compute_countdown, compute_moon_phase, days_in_month, COUNTDOWN_EVENTS, WORLD_CITIES,
};
use crate::mascot::{self, MascotSkin};
use crate::media::truncate_visual;
use crate::prayer::{format_hhmm, PRAYER_CITIES, PRAYER_METHODS, PRAYER_NAMES};
use crate::settings::{
    AiProvider, DockStyle, PageId, WidgetKind, WorkspacePreset, LYRICS_OFFSETS, NOTCH_SIZES,
    THEME_LABELS,
};
use crate::state::{
    AppState, DailyToolTab, NotchMode, PomodoroPhase, SettingsSection, ShelfFile, ShelfTab,
};
use crate::sys;

#[derive(Default)]
struct ScriptFontCache {
    base_loaded: bool,
    jp: bool,
    kr: bool,
    cn: bool,
    thai: bool,
    arabic: bool,
    loaded_files: Vec<(&'static str, String)>,
}

thread_local! {
    static SCRIPT_FONTS: RefCell<ScriptFontCache> = RefCell::new(ScriptFontCache::default());
}

fn scan_scripts(text: &str, need_jp: &mut bool, need_kr: &mut bool, need_cn: &mut bool, need_thai: &mut bool, need_arabic: &mut bool) {
    for c in text.chars() {
        let u = c as u32;
        if u < 0x0590 {
            continue;
        }
        if (0x3040..=0x30FF).contains(&u) || (0x31F0..=0x31FF).contains(&u) {
            *need_jp = true;
        } else if (0xAC00..=0xD7AF).contains(&u) || (0x1100..=0x11FF).contains(&u) {
            *need_kr = true;
        } else if (0x4E00..=0x9FFF).contains(&u) || (0x3400..=0x4DBF).contains(&u) {
            *need_cn = true;
        } else if (0x0E00..=0x0E7F).contains(&u) {
            *need_thai = true;
        } else if (0x0600..=0x06FF).contains(&u) || (0x0590..=0x05FF).contains(&u) {
            *need_arabic = true;
        }
    }
}

fn find_windows_font_path(candidates: &[&str]) -> Option<String> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    let fonts_dir = std::path::PathBuf::from(windir).join("Fonts");
    for name in candidates {
        let p = fonts_dir.join(name);
        if p.exists() {
            return Some(p.to_string_lossy().to_string());
        }
    }
    None
}

/// Loads crisp native Windows UI typography (Segoe UI + Cascadia Mono / Consolas) once at startup,
/// plus lazily loads CJK/Japanese/Korean/Thai/Arabic fallback fonts only when those scripts appear
/// in live lyrics, track titles, or translations — without keeping duplicate buffers in RAM.
fn ensure_script_fonts(ctx: &egui::Context, state: &AppState) {
    let (mut jp, mut kr, mut cn, mut thai, mut arabic) = (false, false, false, false, false);
    if state.has_live_media() {
        scan_scripts(&state.live_media.title, &mut jp, &mut kr, &mut cn, &mut thai, &mut arabic);
        scan_scripts(&state.live_media.artist, &mut jp, &mut kr, &mut cn, &mut thai, &mut arabic);
        for (_, line) in state.live_lyrics.iter().take(60) {
            scan_scripts(line, &mut jp, &mut kr, &mut cn, &mut thai, &mut arabic);
        }
    }
    if let Some(ref r) = state.ask_result {
        scan_scripts(&r.headline, &mut jp, &mut kr, &mut cn, &mut thai, &mut arabic);
    }

    SCRIPT_FONTS.with(|cell| {
        let mut cache = cell.borrow_mut();
        let mut changed = false;

        if !cache.base_loaded {
            cache.base_loaded = true;
            if let Some(p) = find_windows_font_path(&["segoeui.ttf", "calibri.ttf", "arial.ttf"]) {
                cache.loaded_files.push(("win_ui_prop", p));
                changed = true;
            }
            if let Some(p) = find_windows_font_path(&["seguisb.ttf", "segoeuib.ttf", "segoeui.ttf"]) {
                cache.loaded_files.push(("win_ui_semi", p));
                changed = true;
            }
            if let Some(p) = find_windows_font_path(&["CascadiaMono.ttf", "consola.ttf", "lucon.ttf"]) {
                cache.loaded_files.push(("win_ui_mono", p));
                changed = true;
            }
        }

        if (jp || (cn && !cache.cn && !cache.jp)) && !cache.jp {
            cache.jp = true;
            if let Some(p) = find_windows_font_path(&["YuGothM.ttc", "YuGothR.ttc", "msgothic.ttc"]) {
                cache.loaded_files.push(("sys_jp", p));
                changed = true;
            }
        }
        if cn && !jp && !cache.cn {
            cache.cn = true;
            if let Some(p) = find_windows_font_path(&["msyhl.ttc", "msyh.ttc", "YuGothM.ttc"]) {
                cache.loaded_files.push(("sys_cn", p));
                changed = true;
            }
        }
        if kr && !cache.kr {
            cache.kr = true;
            if let Some(p) = find_windows_font_path(&["malgunsl.ttf", "malgun.ttf"]) {
                cache.loaded_files.push(("sys_kr", p));
                changed = true;
            }
        }
        if thai && !cache.thai {
            cache.thai = true;
            if let Some(p) = find_windows_font_path(&["LeelawUI.ttf", "tahoma.ttf"]) {
                cache.loaded_files.push(("sys_thai", p));
                changed = true;
            }
        }
        if arabic && !cache.arabic {
            cache.arabic = true;
            if let Some(p) = find_windows_font_path(&["segoeui.ttf", "tahoma.ttf"]) {
                cache.loaded_files.push(("sys_arabic", p));
                changed = true;
            }
        }

        if changed {
            let mut defs = FontDefinitions::default();
            let mut has_semi = false;
            for (name, path) in &cache.loaded_files {
                if let Ok(bytes) = std::fs::read(path) {
                    if !bytes.is_empty() {
                        defs.font_data.insert((*name).to_string(), FontData::from_owned(bytes));
                        if *name == "win_ui_prop" {
                            if let Some(fam) = defs.families.get_mut(&FontFamily::Proportional) {
                                fam.insert(0, (*name).to_string());
                            }
                        } else if *name == "win_ui_semi" {
                            has_semi = true;
                        } else if *name == "win_ui_mono" {
                            if let Some(fam) = defs.families.get_mut(&FontFamily::Monospace) {
                                fam.insert(0, (*name).to_string());
                            }
                        } else if let Some(fam) = defs.families.get_mut(&FontFamily::Proportional) {
                            fam.push((*name).to_string());
                        }
                    }
                }
            }
            let mut semi_fam = defs
                .families
                .get(&FontFamily::Proportional)
                .cloned()
                .unwrap_or_default();
            if has_semi {
                semi_fam.insert(0, "win_ui_semi".to_string());
            }
            defs.families
                .insert(FontFamily::Name("semibold".into()), semi_fam);
            ctx.set_fonts(defs);
            ctx.request_repaint();
            sys::trim_memory();
        }
    });
    let active = ctx.fonts(|f| {
        f.families()
            .iter()
            .any(|fam| matches!(fam, FontFamily::Name(n) if n.as_ref() == "semibold"))
    });
    SEMIBOLD_ACTIVE.with(|c| c.set(active));
}

thread_local! {
    static SEMIBOLD_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static CURRENT_TEXT_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

#[inline]
fn font_semibold(size: f32) -> FontId {
    if SEMIBOLD_ACTIVE.with(|c| c.get()) {
        FontId::new(size, FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(size)
    }
}

#[inline]
fn scaled_sz(base: f32) -> f32 {
    let scale = CURRENT_TEXT_SCALE.with(|c| c.get());
    (base * scale).min(base + 2.2)
}

#[inline]
fn fsz(base: f32, state: &AppState) -> f32 {
    let scale = state.settings.text_scale_factor();
    (base * scale).min(base + 2.2)
}

const NOTCH_SOLID: Color32 = Color32::from_rgb(12, 16, 24);
const CARD_BG: Color32 = Color32::from_rgb(21, 26, 37);
const CARD_ELEVATED: Color32 = Color32::from_rgb(29, 35, 50);
const CARD_BORDER: Color32 = Color32::from_rgb(42, 52, 71);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 247, 252);
const TEXT_MUTED: Color32 = Color32::from_rgb(168, 181, 204);
const TEXT_SUBTLE: Color32 = Color32::from_rgb(143, 157, 183);
const ACCENT_BLUE: Color32 = Color32::from_rgb(74, 216, 255);
const ACCENT_CYAN: Color32 = Color32::from_rgb(74, 216, 255);
const ACCENT_CORAL: Color32 = Color32::from_rgb(248, 118, 92);
const ACCENT_GREEN: Color32 = Color32::from_rgb(62, 217, 142);
const ACCENT_GOLD: Color32 = Color32::from_rgb(248, 196, 82);

thread_local! {
    static VISUALS_APPLIED: RefCell<bool> = const { RefCell::new(false) };
}

fn ensure_neo_bento_visuals(ctx: &egui::Context) {
    VISUALS_APPLIED.with(|cell| {
        if *cell.borrow() {
            return;
        }
        *cell.borrow_mut() = true;
        ctx.style_mut(|style| {
            let v = &mut style.visuals;
            v.dark_mode = true;
            v.override_text_color = Some(TEXT_PRIMARY);
            v.extreme_bg_color = Color32::from_rgb(14, 18, 28);
            v.faint_bg_color = Color32::from_rgb(24, 30, 44);
            v.code_bg_color = Color32::from_rgb(16, 21, 32);
            v.panel_fill = Color32::TRANSPARENT;
            v.window_fill = NOTCH_SOLID;
            v.selection.bg_fill = premul_rgba(74, 216, 255, 64);
            v.selection.stroke = Stroke::new(1.0, ACCENT_CYAN);

            v.widgets.noninteractive.bg_fill = CARD_BG;
            v.widgets.noninteractive.weak_bg_fill = CARD_BG;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, premul_rgba(154, 176, 212, 34));
            v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MUTED);
            v.widgets.noninteractive.rounding = Rounding::same(6.5);

            v.widgets.inactive.bg_fill = Color32::from_rgb(26, 32, 46);
            v.widgets.inactive.weak_bg_fill = Color32::from_rgb(26, 32, 46);
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, premul_rgba(154, 176, 212, 36));
            v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
            v.widgets.inactive.rounding = Rounding::same(6.5);

            v.widgets.hovered.bg_fill = Color32::from_rgb(33, 41, 58);
            v.widgets.hovered.weak_bg_fill = Color32::from_rgb(33, 41, 58);
            v.widgets.hovered.bg_stroke = Stroke::new(1.0, premul_rgba(74, 216, 255, 118));
            v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
            v.widgets.hovered.rounding = Rounding::same(6.5);

            v.widgets.active.bg_fill = Color32::from_rgb(38, 48, 68);
            v.widgets.active.weak_bg_fill = Color32::from_rgb(38, 48, 68);
            v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT_CYAN);
            v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
            v.widgets.active.rounding = Rounding::same(6.5);
        });
    });
}

/// Linearly premultiplied RGBA helper guaranteeing `r, g, b <= a` for Win32 `UpdateLayeredWindow(AC_SRC_ALPHA)`
/// and `raster.rs::blend_premul`. Avoids egui 0.29's sRGB-gamma premultiplication chalky-gray banding.
#[inline]
fn premul_rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let aa = a as u32;
    let pr = ((r as u32 * aa + 127) / 255) as u8;
    let pg = ((g as u32 * aa + 127) / 255) as u8;
    let pb = ((b as u32 * aa + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(pr, pg, pb, a)
}

/// Draws a smooth vertical linear gradient rectangle using a 2-triangle mesh (zero banding).
fn draw_vertical_gradient(painter: &Painter, rect: Rect, top_col: Color32, bot_col: Color32) {
    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.left_top(), uv: Pos2::ZERO, color: top_col });
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.right_top(), uv: Pos2::ZERO, color: top_col });
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.right_bottom(), uv: Pos2::ZERO, color: bot_col });
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.left_bottom(), uv: Pos2::ZERO, color: bot_col });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

fn theme_palette(state: &AppState) -> (Color32, Color32, Color32, bool) {
    let tint = (state.settings.glass_tint as f32 / 100.0 * 8.0) as u8;
    match state.settings.theme {
        1 => (
            // OLED Pitch Black: pure #000000 body that disappears into black monitor bezels
            Color32::from_rgb(0, 0, 0),
            Color32::from_rgb(11, 13, 19),
            premul_rgba(148, 172, 208, 34),
            false,
        ),
        2 => (
            // Slate Mica: refined Windows 11 dark neutral slate
            if state.settings.glass {
                premul_rgba(18 + tint / 3, 22 + tint / 3, 32 + tint / 2, 248)
            } else {
                Color32::from_rgb(18, 22, 32)
            },
            Color32::from_rgb(27, 33, 46),
            premul_rgba(164, 188, 224, 46),
            true,
        ),
        _ => (
            // Frosted Obsidian (default) — Neo-Bento deep obsidian charcoal shell (#0C1018)
            if state.settings.glass {
                premul_rgba(12 + tint / 6, 16 + tint / 6, 24 + tint / 5, 250)
            } else {
                NOTCH_SOLID
            },
            CARD_BG,
            if state.settings.glass {
                premul_rgba(148, 172, 208, 52)
            } else {
                CARD_BORDER
            },
            true,
        ),
    }
}

pub fn render_app(ctx: &egui::Context, state: &mut AppState) {
    CURRENT_TEXT_SCALE.with(|c| c.set(state.settings.text_scale_factor()));
    // Load native Windows typography (Segoe UI, Semibold, Cascadia Mono + on-demand CJK/RTL scripts)
    ensure_script_fonts(ctx, state);
    ensure_neo_bento_visuals(ctx);

    // Sync live GSMTC album artwork texture only when a new track cover arrives
    if state.album_art_dirty {
        state.album_art_dirty = false;
        if let Some(ref art) = state.album_art {
            let img = egui::ColorImage::from_rgba_unmultiplied([art.width, art.height], &art.rgba);
            state.album_art_tex = Some(ctx.load_texture(
                "live_album_art",
                img,
                egui::TextureOptions::LINEAR,
            ));
        } else {
            state.album_art_tex = None;
        }
    }

    // Keyboard navigation: Esc closes modals or collapses notch; Left/Right switches pages
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if state.settings_open {
            state.settings_open = false;
            sys::trim_memory();
        } else if state.mode == NotchMode::Ask {
            state.mode = NotchMode::Expanded;
            state.trigger_bounce();
        } else if state.mode == NotchMode::Expanded && !state.text_input_focused {
            state.mode = if state.settings.minimal_notch {
                NotchMode::Minimal
            } else {
                NotchMode::Collapsed
            };
            state.trigger_bounce();
        }
    } else if !state.settings_open && state.mode == NotchMode::Expanded && !state.text_input_focused {
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            state.cycle_page(-1);
        } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            state.cycle_page(1);
        }
    }

    // Drag-and-drop files straight onto the compact notch
    let dropped = ctx.input(|i| i.raw.dropped_files.clone());
    let hovered_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
    state.shelf_drag_hover = hovered_files;
    if hovered_files {
        state.settings_open = false;
        state.mode = NotchMode::Expanded;
        state.active_page = PageId::Shelf;
    }
    if !dropped.is_empty() {
        for f in dropped {
            let path_str = f
                .path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| f.name.clone());
            let name = f
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    if f.name.is_empty() {
                        "Dropped file".to_string()
                    } else {
                        f.name.clone()
                    }
                });
            let size_label = f
                .path
                .as_ref()
                .and_then(|p| std::fs::metadata(p).ok())
                .map(|m| format_file_size(m.len()))
                .unwrap_or_else(|| "File".to_string());
            state.shelf_files.push(ShelfFile {
                name,
                path: path_str,
                size_label,
            });
        }
        state.save_shelf();
        state.settings_open = false;
        state.mode = NotchMode::Expanded;
        state.active_page = PageId::Shelf;
        state.shelf_tab = ShelfTab::Files;
        state.trigger_bounce();
    }

    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
        .show(ctx, |ui| {
            let full_rect = ui.max_rect();
            let dock_style = state.settings.dock_style();
            let idle_hud = !state.settings_open
                && state.hud.is_some()
                && matches!(state.mode, NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek);
            let shell_style = if state.settings_open || state.mode == NotchMode::Peek || idle_hud {
                DockStyle::Floating
            } else {
                dock_style
            };
            // In live mode, `full_rect` is a fixed transparent canvas; anchor the animated
            // spring box to the active edge (Top / Left / Right) for zero DWM resize jitter!
            let anim_w = state.spring_w.value.clamp(10.0, full_rect.width());
            let anim_h = state.spring_h.value.clamp(10.0, full_rect.height());
            let anim_rect = if state.screenshot_path.is_some() {
                full_rect
            } else if state.settings_open {
                let anim_left = full_rect.center().x - anim_w * 0.5;
                Rect::from_min_size(Pos2::new(anim_left, full_rect.top()), Vec2::new(anim_w, anim_h))
            } else {
                match dock_style {
                    DockStyle::TopEdge | DockStyle::Floating => {
                        let anim_left = full_rect.center().x - anim_w * 0.5;
                        Rect::from_min_size(Pos2::new(anim_left, full_rect.top()), Vec2::new(anim_w, anim_h))
                    }
                    DockStyle::LeftEdge => {
                        let anim_top = full_rect.center().y - anim_h * 0.5;
                        Rect::from_min_size(Pos2::new(full_rect.left(), anim_top), Vec2::new(anim_w, anim_h))
                    }
                    DockStyle::RightEdge => {
                        let anim_top = full_rect.center().y - anim_h * 0.5;
                        Rect::from_min_size(Pos2::new(full_rect.right() - anim_w, anim_top), Vec2::new(anim_w, anim_h))
                    }
                }
            };

            let notch_rect = if state.settings_open || idle_hud {
                anim_rect.shrink(6.0)
            } else if state.mode == NotchMode::Peek {
                if dock_style.is_side() {
                    anim_rect.shrink2(Vec2::new(1.0, 2.0))
                } else {
                    anim_rect.shrink2(Vec2::new(2.0, 1.0))
                }
            } else {
                match shell_style {
                    DockStyle::TopEdge => {
                        // Reserve 12px left/right for seamless concave shoulder curves + 8px bottom for feathered shadow
                        Rect::from_min_max(
                            Pos2::new(anim_rect.left() + 12.0, anim_rect.top()),
                            Pos2::new(anim_rect.right() - 12.0, (anim_rect.bottom() - 8.0).max(anim_rect.top() + 8.0)),
                        )
                    }
                    DockStyle::Floating => {
                        // Floating mode: 6px margin all around for soft layered outer shadow
                        anim_rect.shrink(6.0)
                    }
                    DockStyle::LeftEdge => {
                        // Reserve 12px top/bottom for seamless concave shoulder curves + 8px right for feathered shadow
                        Rect::from_min_max(
                            Pos2::new(anim_rect.left(), anim_rect.top() + 12.0),
                            Pos2::new((anim_rect.right() - 8.0).max(anim_rect.left() + 8.0), anim_rect.bottom() - 12.0),
                        )
                    }
                    DockStyle::RightEdge => {
                        // Reserve 12px top/bottom for seamless concave shoulder curves + 8px left for feathered shadow
                        Rect::from_min_max(
                            Pos2::new(anim_rect.left() + 8.0, anim_rect.top() + 12.0),
                            Pos2::new(anim_rect.right(), anim_rect.bottom() - 12.0),
                        )
                    }
                }
            };
            state.last_notch_rect = notch_rect;

            draw_notch_shell(ui.painter(), notch_rect, state);

            // Allow dragging Quick Ask strictly along the non-interactive 9px top rim margin;
            // the panel also places an exact drag handle in its empty header gap so buttons never collide.
            if !state.settings_open && state.mode == NotchMode::Ask {
                let drag_rect = Rect::from_min_max(
                    notch_rect.min,
                    Pos2::new(notch_rect.max.x, (notch_rect.min.y + 9.0).min(notch_rect.max.y)),
                );
                let drag_resp = ui.interact(drag_rect, ui.id().with("notch_drag"), Sense::drag());
                if drag_resp.drag_started() {
                    state.want_drag = true;
                }
            }

            if state.settings_open {
                let pad_rect = notch_rect.shrink2(Vec2::new(12.0, 10.0));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(pad_rect), |ui| {
                    render_inline_settings(ui, state);
                });
                return;
            }

            // If collapsed/minimal/peek and a HUD overlay is active, render clean foreground inside the Floating shell
            if let Some(hud) = state.hud.clone() {
                if idle_hud {
                    draw_hud_pill(ui.painter(), notch_rect, &hud, state, false);
                    return;
                }
            }

            let has_expanded_hud = state.mode == NotchMode::Expanded && state.hud.is_some();
            let inner_pad = if matches!(state.mode, NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek) {
                if dock_style.is_side() {
                    Vec2::new(2.0, 8.0)
                } else {
                    Vec2::new(10.0, 2.0)
                }
            } else if state.mode == NotchMode::Expanded {
                // Architectural full-bleed Neo-Bento shell: hairlines meet the 1px outer shell rim cleanly!
                Vec2::new(1.0, 1.0)
            } else {
                Vec2::new(12.0, 10.0)
            };
            let mut content_rect = notch_rect.shrink2(inner_pad);
            if has_expanded_hud {
                // Dedicated non-overlapping bottom slot for HUD toast so it NEVER covers page content or dots
                content_rect.max.y = (content_rect.max.y - 42.0).max(content_rect.min.y + 40.0);
            }

            // During expand/collapse transitions, lay out Expanded/Ask panels at their
            // stable target dimensions anchored to the active edge and cross-fade smoothly
            // so widgets never squish or jump mid-flight!
            let (tgt_w, tgt_h) = state.target_notch_size();
            let (pad_w, pad_h) = match shell_style {
                DockStyle::TopEdge => (24.0, 8.0),
                DockStyle::Floating => (12.0, 12.0),
                DockStyle::LeftEdge | DockStyle::RightEdge => (8.0, 24.0),
            };
            let tgt_shell_w = (tgt_w - pad_w).max(120.0);
            let tgt_shell_h = (tgt_h - pad_h).max(32.0);
            let layout_rect = if matches!(state.mode, NotchMode::Expanded | NotchMode::Ask)
                && state.spring_moving()
            {
                let origin = match dock_style {
                    DockStyle::LeftEdge => {
                        Pos2::new(notch_rect.left(), notch_rect.center().y - tgt_shell_h * 0.5)
                    }
                    DockStyle::RightEdge => {
                        Pos2::new(notch_rect.right() - tgt_shell_w, notch_rect.center().y - tgt_shell_h * 0.5)
                    }
                    DockStyle::TopEdge | DockStyle::Floating => {
                        Pos2::new(notch_rect.center().x - tgt_shell_w * 0.5, notch_rect.top())
                    }
                };
                let mut r = Rect::from_min_size(origin, Vec2::new(tgt_shell_w, tgt_shell_h))
                    .shrink2(inner_pad);
                if has_expanded_hud {
                    r.max.y = (r.max.y - 42.0).max(r.min.y + 40.0);
                }
                r
            } else {
                content_rect
            };

            let clip_box = notch_rect.shrink(1.5);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(layout_rect), |ui| {
                ui.set_clip_rect(clip_box);
                // Silky Dynamic-Island style opacity fade-in as the shell opens (prevents harsh pop-in)
                if matches!(state.mode, NotchMode::Expanded | NotchMode::Ask) {
                    let open_t = if dock_style.is_side() {
                        ((notch_rect.width() - 56.0) / (tgt_shell_w - 56.0).max(1.0)).clamp(0.0, 1.0)
                    } else {
                        ((notch_rect.height() - 42.0) / (tgt_shell_h - 42.0).max(1.0)).clamp(0.0, 1.0)
                    };
                    let mut alpha = open_t * open_t;
                    if state.settings.motion_blur {
                        let speed = state.spring_w.velocity.abs() + state.spring_h.velocity.abs();
                        if speed > 160.0 {
                            alpha *= (1.0 - ((speed - 160.0) / 1100.0)).clamp(0.76, 1.0);
                        }
                    }
                    if alpha < 0.995 {
                        ui.multiply_opacity(alpha);
                    }
                }
                match state.mode {
                    NotchMode::Peek => render_peek_content(ui, state, notch_rect),
                    NotchMode::Minimal => {
                        if dock_style.is_side() {
                            render_side_minimal_pill(ui, state, notch_rect);
                        } else {
                            render_minimal_pill(ui, state, notch_rect);
                        }
                    }
                    NotchMode::Collapsed => {
                        if dock_style.is_side() {
                            render_side_collapsed_pill(ui, state, notch_rect);
                        } else {
                            render_collapsed_pill(ui, state, notch_rect);
                        }
                    }
                    NotchMode::Ask => render_ask_panel(ui, state),
                    NotchMode::Expanded => {
                        if state.show_welcome_setup {
                            render_welcome_setup(ui, state);
                        } else {
                            render_expanded_notch(ui, state);
                        }
                    }
                }
            });

            // Dedicated non-overlapping HUD toast slot along bottom edge when Expanded
            if let Some(hud) = state.hud.clone() {
                if state.mode == NotchMode::Expanded && notch_rect.height() > 100.0 {
                    let banner = Rect::from_min_max(
                        Pos2::new(notch_rect.left() + 12.0, (notch_rect.bottom() - 44.0).max(content_rect.max.y + 4.0)),
                        Pos2::new(notch_rect.right() - 12.0, notch_rect.bottom() - 8.0),
                    );
                    if banner.height() >= 22.0 {
                        draw_hud_pill(ui.painter(), banner, &hud, state, true);
                    }
                }
            }
        });
}

/// Projects any point strictly inside a rounded rectangle contour so radial glows and
/// gradients NEVER poke out of the rounded corners (100% eliminates square corner bleed!).
#[inline]
fn clamp_to_rounded_rect(p: Pos2, r: Rect, rnd: Rounding) -> Pos2 {
    let x = p.x.clamp(r.left(), r.right());
    let y = p.y.clamp(r.top(), r.bottom());
    let max_r = (r.width().min(r.height()) * 0.5).max(0.0);
    let nw = rnd.nw.min(max_r);
    let ne = rnd.ne.min(max_r);
    let sw = rnd.sw.min(max_r);
    let se = rnd.se.min(max_r);

    let project = |cx: f32, cy: f32, rad: f32| -> Pos2 {
        let dx = x - cx;
        let dy = y - cy;
        let d2 = dx * dx + dy * dy;
        if d2 > rad * rad && d2 > 1e-6 {
            let inv = rad / d2.sqrt();
            Pos2::new(cx + dx * inv, cy + dy * inv)
        } else {
            Pos2::new(x, y)
        }
    };

    if nw > 0.5 && x < r.left() + nw && y < r.top() + nw {
        project(r.left() + nw, r.top() + nw, nw)
    } else if ne > 0.5 && x > r.right() - ne && y < r.top() + ne {
        project(r.right() - ne, r.top() + ne, ne)
    } else if sw > 0.5 && x < r.left() + sw && y > r.bottom() - sw {
        project(r.left() + sw, r.bottom() - sw, sw)
    } else if se > 0.5 && x > r.right() - se && y > r.bottom() - se {
        project(r.right() - se, r.bottom() - se, se)
    } else {
        Pos2::new(x, y)
    }
}

/// Blazing-fast 2-ring smooth radial ambient glow clamped strictly inside `(bound, rounding)`:
/// 1x pixel overdraw instead of 16x (16x faster on CPU!) and mathematically ZERO corner leakage!
fn draw_rounded_radial_glow(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    rgb: [u8; 3],
    center_alpha: u8,
    bound: Rect,
    rounding: Rounding,
) {
    if radius <= 2.0 || center_alpha == 0 {
        return;
    }
    const SEGS: usize = 28;
    let c_pt = clamp_to_rounded_rect(center, bound, rounding);
    let col_c = premul_rgba(rgb[0], rgb[1], rgb[2], center_alpha);
    let col_m = premul_rgba(rgb[0], rgb[1], rgb[2], ((center_alpha as f32) * 0.42).round() as u8);
    let col_o = premul_rgba(rgb[0], rgb[1], rgb[2], 0);

    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: c_pt,
        uv: Pos2::ZERO,
        color: col_c,
    });
    for i in 0..SEGS {
        let a = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
        let (ca, sa) = (a.cos(), a.sin());
        let mid_p = clamp_to_rounded_rect(
            Pos2::new(center.x + ca * radius * 0.48, center.y + sa * radius * 0.48),
            bound,
            rounding,
        );
        let out_p = clamp_to_rounded_rect(
            Pos2::new(center.x + ca * radius, center.y + sa * radius),
            bound,
            rounding,
        );
        mesh.vertices.push(egui::epaint::Vertex {
            pos: mid_p,
            uv: Pos2::ZERO,
            color: col_m,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: out_p,
            uv: Pos2::ZERO,
            color: col_o,
        });
    }
    for i in 0..SEGS {
        let next = (i + 1) % SEGS;
        let m0 = (1 + i * 2) as u32;
        let o0 = (2 + i * 2) as u32;
        let m1 = (1 + next * 2) as u32;
        let o1 = (2 + next * 2) as u32;
        // Center fan to mid ring
        mesh.indices.extend_from_slice(&[0, m0, m1]);
        // Mid ring quad to outer ring
        mesh.indices.extend_from_slice(&[m0, o0, o1, m0, o1, m1]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Draws a delicate top vertical glass sheen strictly clipped to the `nw`/`ne` rounded arcs
/// so NOT A SINGLE PIXEL ever pokes out behind the top-left or top-right rounded corners!
fn draw_rounded_top_sheen(
    painter: &Painter,
    rect: Rect,
    rounding: Rounding,
    band_h: f32,
    top_col: Color32,
    bot_col: Color32,
) {
    let h = band_h.min(rect.height() * 0.5);
    if h <= 2.0 || rect.width() <= 8.0 {
        return;
    }
    const STRIPS: usize = 8;
    let max_r = (rect.width().min(rect.height()) * 0.5).max(0.0);
    let nw = rounding.nw.min(max_r);
    let ne = rounding.ne.min(max_r);

    let x_bounds = |y_off: f32| -> (f32, f32) {
        let xl = if nw > 0.5 && y_off < nw {
            let dy = nw - y_off;
            rect.left() + nw - (nw * nw - dy * dy).max(0.0).sqrt()
        } else {
            rect.left()
        };
        let xr = if ne > 0.5 && y_off < ne {
            let dy = ne - y_off;
            rect.right() - ne + (ne * ne - dy * dy).max(0.0).sqrt()
        } else {
            rect.right()
        };
        (xl, xr.max(xl))
    };

    let lerp_col = |t: f32| -> Color32 {
        let lerp_u8 = |a: u8, b: u8| -> u8 { (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8 };
        Color32::from_rgba_premultiplied(
            lerp_u8(top_col.r(), bot_col.r()),
            lerp_u8(top_col.g(), bot_col.g()),
            lerp_u8(top_col.b(), bot_col.b()),
            lerp_u8(top_col.a(), bot_col.a()),
        )
    };

    let mut mesh = egui::epaint::Mesh::default();
    for s in 0..=STRIPS {
        let t = s as f32 / STRIPS as f32;
        let y_off = t * h;
        let (xl, xr) = x_bounds(y_off);
        let c = lerp_col(t);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(xl, rect.top() + y_off),
            uv: Pos2::ZERO,
            color: c,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(xr, rect.top() + y_off),
            uv: Pos2::ZERO,
            color: c,
        });
    }
    for s in 0..STRIPS {
        let base = (s * 2) as u32;
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }
    painter.add(Shape::mesh(mesh));
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn scale_premul(c: Color32, factor: f32) -> Color32 {
    let f = factor.clamp(0.0, 1.0);
    let a = (c.a() as f32 * f).round().clamp(0.0, 255.0) as u8;
    let r = (c.r() as f32 * f).round().clamp(0.0, a as f32) as u8;
    let g = (c.g() as f32 * f).round().clamp(0.0, a as f32) as u8;
    let b = (c.b() as f32 * f).round().clamp(0.0, a as f32) as u8;
    Color32::from_rgba_premultiplied(r, g, b, a)
}

/// Builds ONE unified, strictly star-shaped macOS-style concave shoulder contour for
/// `TopEdge`, `LeftEdge`, or `RightEdge`. Walking order guarantees `(-dy, dx)` is always
/// the exact outward normal, with `tip_fade` smoothly easing 0 -> 1 away from the screen edge
/// so borders and shadows melt seamlessly into the bezel with ZERO double lines or clipped horns.
fn build_attached_notch_contour(
    rect: Rect,
    style: DockStyle,
    radius: f32,
    ear_r: f32,
) -> (Pos2, Vec<Pos2>, Vec<f32>) {
    use std::f32::consts::{FRAC_PI_2, PI};
    const EAR_STEPS: usize = 16;
    const CORNER_STEPS: usize = 14;

    let (l, r_x, t, b) = (rect.left(), rect.right(), rect.top(), rect.bottom());
    let mut pts = Vec::with_capacity((EAR_STEPS + CORNER_STEPS) * 2 + 8);
    let mut fades = Vec::with_capacity((EAR_STEPS + CORNER_STEPS) * 2 + 8);

    let push_pt = |pts: &mut Vec<Pos2>, fades: &mut Vec<f32>, p: Pos2, fade: f32| {
        if let Some(&last) = pts.last() {
            if (p.x - last.x).abs() < 0.02 && (p.y - last.y).abs() < 0.02 {
                return;
            }
        }
        pts.push(p);
        fades.push(fade);
    };

    match style {
        DockStyle::TopEdge | DockStyle::Floating => {
            let er = ear_r.min((b - t) * 0.42).min(11.0).max(4.0);
            let cr = radius.min((r_x - l) * 0.5).min((b - t - er * 0.4).max(2.0));
            let anchor = Pos2::new((l + r_x) * 0.5, t);
            // 1. Left concave shoulder: (L - er, T) -> (L, T + er)
            let c1 = Pos2::new(l - er, t + er);
            for i in 0..=EAR_STEPS {
                let u = i as f32 / EAR_STEPS as f32;
                let a = -FRAC_PI_2 + u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c1.x + a.cos() * er, c1.y + a.sin() * er), smoothstep(0.10, 0.78, u));
            }
            // 2. Bottom-left convex corner: (L, B - cr) -> (L + cr, B)
            let c2 = Pos2::new(l + cr, b - cr);
            for i in 0..=CORNER_STEPS {
                let u = i as f32 / CORNER_STEPS as f32;
                let a = PI - u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c2.x + a.cos() * cr, c2.y + a.sin() * cr), 1.0);
            }
            // 3. Bottom-right convex corner: (R - cr, B) -> (R, B - cr)
            let c3 = Pos2::new(r_x - cr, b - cr);
            for i in 0..=CORNER_STEPS {
                let u = i as f32 / CORNER_STEPS as f32;
                let a = FRAC_PI_2 - u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c3.x + a.cos() * cr, c3.y + a.sin() * cr), 1.0);
            }
            // 4. Right concave shoulder: (R, T + er) -> (R + er, T)
            let c4 = Pos2::new(r_x + er, t + er);
            for i in 0..=EAR_STEPS {
                let u = i as f32 / EAR_STEPS as f32;
                let a = PI + u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c4.x + a.cos() * er, c4.y + a.sin() * er), smoothstep(0.10, 0.78, 1.0 - u));
            }
            (anchor, pts, fades)
        }
        DockStyle::LeftEdge => {
            let er = ear_r.min((r_x - l) * 0.42).min(11.0).max(4.0);
            let cr = radius.min((b - t) * 0.5).min((r_x - l - er * 0.4).max(2.0));
            let anchor = Pos2::new(l, (t + b) * 0.5);
            // 1. Bottom concave shoulder: (L, B + er) -> (L + er, B)
            let c1 = Pos2::new(l + er, b + er);
            for i in 0..=EAR_STEPS {
                let u = i as f32 / EAR_STEPS as f32;
                let a = PI + u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c1.x + a.cos() * er, c1.y + a.sin() * er), smoothstep(0.10, 0.78, u));
            }
            // 2. Bottom-right convex corner: (R - cr, B) -> (R, B - cr)
            let c2 = Pos2::new(r_x - cr, b - cr);
            for i in 0..=CORNER_STEPS {
                let u = i as f32 / CORNER_STEPS as f32;
                let a = FRAC_PI_2 - u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c2.x + a.cos() * cr, c2.y + a.sin() * cr), 1.0);
            }
            // 3. Top-right convex corner: (R, T + cr) -> (R - cr, T)
            let c3 = Pos2::new(r_x - cr, t + cr);
            for i in 0..=CORNER_STEPS {
                let u = i as f32 / CORNER_STEPS as f32;
                let a = -u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c3.x + a.cos() * cr, c3.y + a.sin() * cr), 1.0);
            }
            // 4. Top concave shoulder: (L + er, T) -> (L, T - er)
            let c4 = Pos2::new(l + er, t - er);
            for i in 0..=EAR_STEPS {
                let u = i as f32 / EAR_STEPS as f32;
                let a = FRAC_PI_2 + u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c4.x + a.cos() * er, c4.y + a.sin() * er), smoothstep(0.10, 0.78, 1.0 - u));
            }
            (anchor, pts, fades)
        }
        DockStyle::RightEdge => {
            let er = ear_r.min((r_x - l) * 0.42).min(11.0).max(4.0);
            let cr = radius.min((b - t) * 0.5).min((r_x - l - er * 0.4).max(2.0));
            let anchor = Pos2::new(r_x, (t + b) * 0.5);
            // 1. Top concave shoulder: (R, T - er) -> (R - er, T)
            let c1 = Pos2::new(r_x - er, t - er);
            for i in 0..=EAR_STEPS {
                let u = i as f32 / EAR_STEPS as f32;
                let a = u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c1.x + a.cos() * er, c1.y + a.sin() * er), smoothstep(0.10, 0.78, u));
            }
            // 2. Top-left convex corner: (L + cr, T) -> (L, T + cr)
            let c2 = Pos2::new(l + cr, t + cr);
            for i in 0..=CORNER_STEPS {
                let u = i as f32 / CORNER_STEPS as f32;
                let a = -FRAC_PI_2 - u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c2.x + a.cos() * cr, c2.y + a.sin() * cr), 1.0);
            }
            // 3. Bottom-left convex corner: (L, B - cr) -> (L + cr, B)
            let c3 = Pos2::new(l + cr, b - cr);
            for i in 0..=CORNER_STEPS {
                let u = i as f32 / CORNER_STEPS as f32;
                let a = PI - u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c3.x + a.cos() * cr, c3.y + a.sin() * cr), 1.0);
            }
            // 4. Bottom concave shoulder: (R - er, B) -> (R, B + er)
            let c4 = Pos2::new(r_x - er, b + er);
            for i in 0..=EAR_STEPS {
                let u = i as f32 / EAR_STEPS as f32;
                let a = -FRAC_PI_2 + u * FRAC_PI_2;
                push_pt(&mut pts, &mut fades, Pos2::new(c4.x + a.cos() * er, c4.y + a.sin() * er), smoothstep(0.10, 0.78, 1.0 - u));
            }
            (anchor, pts, fades)
        }
    }
}

/// Fills the entire attached-edge notch body + both concave shoulders as ONE single triangle fan
/// with zero internal seams and zero alpha double-blending.
fn draw_attached_notch_fill(painter: &Painter, anchor: Pos2, pts: &[Pos2], fill: Color32) {
    if pts.len() < 3 {
        return;
    }
    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: anchor,
        uv: Pos2::ZERO,
        color: fill,
    });
    for &p in pts {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p,
            uv: Pos2::ZERO,
            color: fill,
        });
    }
    for i in 0..(pts.len() - 1) {
        mesh.indices.push(0);
        mesh.indices.push((i + 1) as u32);
        mesh.indices.push((i + 2) as u32);
    }
    painter.add(Shape::mesh(mesh));
}

/// Draws a smooth, miter-averaged ribbon along `pts` offset along the outward normal `(-dy, dx)`
/// with per-vertex alpha tapering (`tip_fade`) so both feathered drop shadows and 1px outer rims
/// fade invisibly at the screen-edge tangent tips.
fn draw_contour_ribbon(
    painter: &Painter,
    pts: &[Pos2],
    tip_fade: &[f32],
    inner_off: f32,
    outer_off: f32,
    inner_col: Color32,
    outer_col: Color32,
) {
    let n = pts.len();
    if n < 2 || tip_fade.len() != n {
        return;
    }
    let seg_normal = |a: Pos2, b: Pos2| -> Vec2 {
        let d = b - a;
        let len = d.length();
        if len > 1e-5 {
            Vec2::new(-d.y / len, d.x / len)
        } else {
            Vec2::ZERO
        }
    };

    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.reserve(n * 2);
    for i in 0..n {
        let n_prev = if i > 0 { seg_normal(pts[i - 1], pts[i]) } else { Vec2::ZERO };
        let n_next = if i + 1 < n { seg_normal(pts[i], pts[i + 1]) } else { Vec2::ZERO };
        let mut norm = n_prev + n_next;
        let nlen = norm.length();
        if nlen > 1e-5 {
            norm /= nlen;
        } else if n_prev.length_sq() > 1e-5 {
            norm = n_prev;
        } else {
            norm = n_next;
        }
        let fade = tip_fade[i];
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pts[i] + norm * inner_off,
            uv: Pos2::ZERO,
            color: scale_premul(inner_col, fade),
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pts[i] + norm * outer_off,
            uv: Pos2::ZERO,
            color: scale_premul(outer_col, fade),
        });
    }
    for i in 0..(n - 1) {
        let base = (i * 2) as u32;
        mesh.indices.extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Smooth 3-ring closed contour drop shadow fading `alpha 56 -> 20 -> 0` around Floating /
/// Settings / idle HUD pills (matches the silky feathered drop shadow on attached edges).
fn draw_floating_feathered_shadow(painter: &Painter, rect: Rect, radius: f32) {
    use std::f32::consts::{FRAC_PI_2, PI};
    const CORNER_STEPS: usize = 12;

    let s_rect = rect.translate(Vec2::new(0.0, 0.3));
    let r = radius
        .min(s_rect.width() * 0.5)
        .min(s_rect.height() * 0.5)
        .max(1.0);
    let (l, rx, t, b) = (s_rect.left(), s_rect.right(), s_rect.top(), s_rect.bottom());

    let mut ring: Vec<(Pos2, Vec2)> = Vec::with_capacity((CORNER_STEPS + 1) * 4);
    let corners = [
        (Pos2::new(l + r, t + r), -FRAC_PI_2, -PI),
        (Pos2::new(l + r, b - r), PI, FRAC_PI_2),
        (Pos2::new(rx - r, b - r), FRAC_PI_2, 0.0),
        (Pos2::new(rx - r, t + r), 0.0, -FRAC_PI_2),
    ];
    for (c, a0, a1) in corners {
        for i in 0..=CORNER_STEPS {
            let u = i as f32 / CORNER_STEPS as f32;
            let a = a0 + (a1 - a0) * u;
            let n = Vec2::new(a.cos(), a.sin());
            let p = Pos2::new(c.x + n.x * r, c.y + n.y * r);
            if let Some(&(last_p, _)) = ring.last() {
                if (p.x - last_p.x).abs() < 0.02 && (p.y - last_p.y).abs() < 0.02 {
                    continue;
                }
            }
            ring.push((p, n));
        }
    }
    if ring.len() > 1 {
        let first_p = ring[0].0;
        if let Some(&(last_p, _)) = ring.last() {
            if (first_p.x - last_p.x).abs() < 0.02 && (first_p.y - last_p.y).abs() < 0.02 {
                ring.pop();
            }
        }
    }
    let n = ring.len();
    if n < 3 {
        return;
    }

    let col0 = premul_rgba(0, 0, 0, 56);
    let col1 = premul_rgba(0, 0, 0, 20);
    let col2 = premul_rgba(0, 0, 0, 0);

    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.reserve(n * 3);
    for &(p, norm) in &ring {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p + norm * -0.2,
            uv: Pos2::ZERO,
            color: col0,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p + norm * 2.0,
            uv: Pos2::ZERO,
            color: col1,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p + norm * 5.5,
            uv: Pos2::ZERO,
            color: col2,
        });
    }
    for i in 0..n {
        let next = (i + 1) % n;
        let a0 = (i * 3) as u32;
        let a1 = a0 + 1;
        let a2 = a0 + 2;
        let b0 = (next * 3) as u32;
        let b1 = b0 + 1;
        let b2 = b0 + 2;
        mesh.indices.extend_from_slice(&[a0, a1, b1, a0, b1, b0]);
        mesh.indices.extend_from_slice(&[a1, a2, b2, a1, b2, b1]);
    }
    painter.add(Shape::mesh(mesh));
}

fn draw_notch_shell(painter: &Painter, rect: Rect, state: &AppState) {
    let dock_style = state.settings.dock_style();
    let idle_hud = !state.settings_open
        && state.hud.is_some()
        && matches!(state.mode, NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek);
    let shell_style = if state.settings_open || state.mode == NotchMode::Peek || idle_hud {
        DockStyle::Floating
    } else {
        dock_style
    };
    let is_attached = shell_style.is_attached_edge();
    let is_side = shell_style.is_side();

    let radius = if state.settings_open {
        14.0
    } else if idle_hud {
        12.5
    } else {
        match state.mode {
            NotchMode::Peek => 3.0,
            NotchMode::Collapsed | NotchMode::Minimal => {
                if is_attached {
                    let thickness = if is_side { rect.width() } else { rect.height() };
                    (thickness * 0.44).min(15.0)
                } else {
                    (rect.height() * 0.5).min(17.0)
                }
            }
            _ => 13.5,
        }
    };
    let rounding = match shell_style {
        DockStyle::TopEdge => Rounding {
            nw: 0.0,
            ne: 0.0,
            sw: radius,
            se: radius,
        },
        DockStyle::LeftEdge => Rounding {
            nw: 0.0,
            ne: radius,
            sw: 0.0,
            se: radius,
        },
        DockStyle::RightEdge => Rounding {
            nw: radius,
            ne: 0.0,
            sw: radius,
            se: 0.0,
        },
        DockStyle::Floating => Rounding::same(radius),
    };

    let (fill, _, border_col, allow_glow) = theme_palette(state);

    // Sleek glowing strip core when in Smart Auto-Peek mode (skipped when an idle HUD toast is active)
    if state.mode == NotchMode::Peek && !idle_hud {
        painter.rect_filled(rect, rounding, fill);
        let (acc1, _) = state.blended_track_accent();
        let inner = if dock_style.is_side() {
            rect.shrink2(Vec2::new(1.8, 10.0))
        } else {
            rect.shrink2(Vec2::new(10.0, 1.8))
        };
        if inner.width() > 1.0 && inner.height() > 1.0 {
            painter.rect_filled(inner, Rounding::same(2.0), premul_rgba(acc1[0], acc1[1], acc1[2], 190));
        }
        painter.rect_stroke(rect, rounding, Stroke::new(0.8_f32, premul_rgba(255, 255, 255, 34)));
        return;
    }

    if is_attached {
        let ear_r = if matches!(state.mode, NotchMode::Collapsed | NotchMode::Minimal) {
            let thickness = if is_side { rect.width() } else { rect.height() };
            (thickness * 0.28).clamp(6.5, 9.0)
        } else {
            10.0
        };
        let (anchor, contour, tip_fade) = build_attached_notch_contour(rect, shell_style, radius, ear_r);

        // 1. Silky feathered outer drop shadow strictly following the unified concave-to-rounded contour
        draw_contour_ribbon(
            painter,
            &contour,
            &tip_fade,
            -0.2,
            5.8,
            premul_rgba(0, 0, 0, 56),
            premul_rgba(0, 0, 0, 0),
        );

        // 2. Single-pass seamless fill (body + both concave ears, ZERO internal seam!)
        draw_attached_notch_fill(painter, anchor, &contour, fill);

        // 3. Subtle Ambient Shell Depth clamped strictly inside body rounding (zero corner/ear bleed)
        if state.settings.glass && allow_glow && rect.height() > 28.0 && rect.width() > 36.0 {
            let inner_rect = rect.shrink(1.0);
            let inner_rounding = Rounding {
                nw: (rounding.nw - 1.0).max(0.0),
                ne: (rounding.ne - 1.0).max(0.0),
                sw: (rounding.sw - 1.0).max(0.0),
                se: (rounding.se - 1.0).max(0.0),
            };
            let (acc1, acc2) = state.blended_track_accent();
            let glow_alpha = if state.is_playing {
                (9.0 + state.audio_peak * 6.0).min(15.0) as u8
            } else {
                7
            };
            let glow_center = if rect.height() > 60.0 && rect.width() > 120.0 {
                Pos2::new(rect.left() + 62.0, rect.top() + 72.0)
            } else {
                rect.center()
            };
            draw_rounded_radial_glow(
                painter,
                glow_center,
                rect.height().max(rect.width()).max(80.0) * 0.72,
                acc1,
                glow_alpha,
                inner_rect,
                inner_rounding,
            );
            if rect.height() > 70.0 && rect.width() > 180.0 {
                draw_rounded_radial_glow(
                    painter,
                    Pos2::new(rect.right() - 74.0, rect.bottom() - 34.0),
                    rect.height() * 0.72,
                    acc2,
                    (glow_alpha as f32 * 0.55) as u8,
                    inner_rect,
                    inner_rounding,
                );
            }
        }

        // 4. Single continuous tapered 1px outer rim border (ZERO attached-edge line, ZERO double-seam!)
        draw_contour_ribbon(
            painter,
            &contour,
            &tip_fade,
            -0.85,
            0.15,
            border_col,
            border_col,
        );
        return;
    }

    // Floating pill / Settings / idle HUD shell: smooth closed feathered shadow + fill + glow + crisp 4-sided rim
    draw_floating_feathered_shadow(painter, rect, radius);

    painter.rect_filled(rect, rounding, fill);

    if state.settings.glass && allow_glow && rect.height() > 28.0 {
        let inner_rect = rect.shrink(1.0);
        let inner_rounding = Rounding {
            nw: (rounding.nw - 1.0).max(0.0),
            ne: (rounding.ne - 1.0).max(0.0),
            sw: (rounding.sw - 1.0).max(0.0),
            se: (rounding.se - 1.0).max(0.0),
        };
        if !state.settings_open {
            let (acc1, acc2) = state.blended_track_accent();
            let glow_alpha = if state.is_playing {
                (9.0 + state.audio_peak * 6.0).min(15.0) as u8
            } else {
                7
            };
            let glow_center = if rect.height() > 60.0 {
                Pos2::new(rect.left() + 62.0, rect.top() + 72.0)
            } else {
                Pos2::new(rect.left() + 44.0, rect.center().y)
            };
            draw_rounded_radial_glow(
                painter,
                glow_center,
                rect.height().max(90.0) * 0.92,
                acc1,
                glow_alpha,
                inner_rect,
                inner_rounding,
            );
            if rect.height() > 70.0 {
                draw_rounded_radial_glow(
                    painter,
                    Pos2::new(rect.right() - 74.0, rect.bottom() - 34.0),
                    rect.height() * 0.72,
                    acc2,
                    (glow_alpha as f32 * 0.55) as u8,
                    inner_rect,
                    inner_rounding,
                );
            }
        }

        // Ultra-subtle rounded-corner top glass sheen (follows exact nw/ne arcs — ZERO corner bleed!)
        if rect.height() > 50.0 {
            draw_rounded_top_sheen(
                painter,
                inner_rect,
                inner_rounding,
                16.0,
                premul_rgba(200, 220, 255, 7),
                premul_rgba(200, 220, 255, 0),
            );
        }
    }

    // 5. Razor-sharp 1px cool-slate outer rim + delicate inner top catch-light
    painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, border_col));
    if rect.height() > 28.0 {
        let inset = rect.shrink(1.0);
        let y_top = inset.top() + 0.5;
        let x_pad = radius * 0.85;
        if inset.right() - x_pad > inset.left() + x_pad {
            painter.line_segment(
                [
                    Pos2::new(inset.left() + x_pad, y_top),
                    Pos2::new(inset.right() - x_pad, y_top),
                ],
                Stroke::new(1.0_f32, premul_rgba(210, 228, 255, 16)),
            );
        }
    }
}

/// Cohesive Neo-Bento elevated matte-slate card slab (`#151A25`) matching active dark theme preset.
fn bento_card_frame(state: &AppState, accent_tint: Option<[u8; 3]>) -> egui::Frame {
    let fill = match state.settings.theme {
        1 => Color32::from_rgb(11, 13, 19), // OLED Pitch Black card
        2 => Color32::from_rgb(26, 31, 44), // Slate Mica card
        _ => CARD_BG,                       // Frosted Obsidian elevated matte-slate slab (#151A25)
    };
    let border = if let Some(rgb) = accent_tint {
        premul_rgba(rgb[0], rgb[1], rgb[2], 66)
    } else {
        premul_rgba(154, 176, 212, 42)
    };
    egui::Frame::none()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(10.5))
        .inner_margin(egui::Margin::symmetric(11.0, 9.5))
}

fn bento_card_fill(state: &AppState) -> Color32 {
    match state.settings.theme {
        1 => Color32::from_rgb(11, 13, 19),
        2 => Color32::from_rgb(26, 31, 44),
        _ => CARD_BG,
    }
}

/// Sleek Neo-Bento capsule button (replaces clunky default `small_button` / `selectable_label`).
fn bento_pill_btn(
    ui: &mut Ui,
    label: &str,
    active: bool,
    accent: Color32,
    min_h: f32,
) -> egui::Response {
    let fill = if active {
        premul_rgba(accent.r(), accent.g(), accent.b(), 36)
    } else {
        Color32::from_rgb(28, 34, 48)
    };
    let stroke = if active {
        Stroke::new(1.0_f32, premul_rgba(accent.r(), accent.g(), accent.b(), 125))
    } else {
        Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 34))
    };
    let txt_col = if active { TEXT_PRIMARY } else { TEXT_MUTED };
    let resp = ui.add(
        egui::Button::new(egui::RichText::new(label).size(scaled_sz(9.4)).color(txt_col))
            .fill(fill)
            .stroke(stroke)
            .rounding(Rounding::same(6.5))
            .min_size(Vec2::new(26.0, min_h)),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Compact ghost action pill button used across Shelf, Todo, Today, Ask, and Translate headers.
fn bento_small_btn(ui: &mut Ui, label: &str, accent: Option<Color32>) -> egui::Response {
    let (fill, stroke, txt_col) = if let Some(c) = accent {
        (
            premul_rgba(c.r(), c.g(), c.b(), 28),
            Stroke::new(0.85_f32, premul_rgba(c.r(), c.g(), c.b(), 96)),
            c,
        )
    } else {
        (
            Color32::from_rgb(28, 34, 48),
            Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 36)),
            Color32::from_rgb(186, 198, 220),
        )
    };
    let resp = ui.add(
        egui::Button::new(egui::RichText::new(label).size(scaled_sz(9.2)).color(txt_col))
            .fill(fill)
            .stroke(stroke)
            .rounding(Rounding::same(6.0))
            .min_size(Vec2::new(24.0, 18.0)),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Sleek rounded Neo-Bento checkbox with crisp vector checkmark.
fn bento_checkbox(ui: &mut Ui, checked: &mut bool, accent: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let clicked = resp.clicked();
    if clicked {
        *checked = !*checked;
    }
    let p = ui.painter();
    let box_r = rect.shrink(0.5);
    if *checked {
        p.rect_filled(box_r, Rounding::same(4.5), accent);
        let c = box_r.center();
        let st = Stroke::new(1.55_f32, Color32::from_rgb(10, 14, 22));
        p.line_segment([Pos2::new(c.x - 3.2, c.y + 0.1), Pos2::new(c.x - 0.8, c.y + 2.5)], st);
        p.line_segment([Pos2::new(c.x - 0.8, c.y + 2.5), Pos2::new(c.x + 3.4, c.y - 2.3)], st);
    } else {
        let fill = if resp.hovered() {
            Color32::from_rgb(34, 42, 60)
        } else {
            Color32::from_rgb(24, 30, 44)
        };
        let border = if resp.hovered() {
            premul_rgba(accent.r(), accent.g(), accent.b(), 145)
        } else {
            premul_rgba(154, 176, 212, 64)
        };
        p.rect_filled(box_r, Rounding::same(4.5), fill);
        p.rect_stroke(box_r, Rounding::same(4.5), Stroke::new(1.0_f32, border));
    }
    clicked
}

/// Razor-thin glowing Neo-Bento progress bar (used in Widgets & Water for cohesive visual language).
fn bento_thin_bar(ui: &mut Ui, progress: f32, accent: Color32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.max(40.0), 8.0), Sense::hover());
    let cy = rect.center().y;
    let th = 4.0_f32;
    let bg = Rect::from_min_max(
        Pos2::new(rect.left(), cy - th * 0.5),
        Pos2::new(rect.right(), cy + th * 0.5),
    );
    let p = ui.painter();
    p.rect_filled(bg, th * 0.5, premul_rgba(148, 168, 206, 30));
    let frac = progress.clamp(0.0, 1.0);
    if frac > 0.005 {
        let fw = (bg.width() * frac).max(th);
        let fg = Rect::from_min_max(bg.min, Pos2::new((bg.left() + fw).min(bg.right()), bg.max.y));
        let glow = Rect::from_min_max(
            Pos2::new(fg.left(), cy - th * 0.95),
            Pos2::new(fg.right(), cy + th * 0.95),
        );
        p.rect_filled(glow, th, premul_rgba(accent.r(), accent.g(), accent.b(), 34));
        p.rect_filled(fg, th * 0.5, accent);
    }
}

/// Dedicated `42x42` dark-glass Companion Pod (`#1D2332`, `9.5px` radius) with global eye-tracking,
/// petting (`♥`), clicking (hop + wink / 3x rapid dizzy), and right-click skin cycling.
fn render_companion_pod(ui: &mut Ui, state: &mut AppState) {
    if !state.settings.show_mascot {
        return;
    }
    let skin = state.mascot_skin();
    let mctx = state.mascot_context();
    let mood = state.mascot.current_mood(&mctx);
    let sig = skin.signature_rgb();

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let (pod_rect, resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
        state.last_mascot_center = pod_rect.center();

        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                state.mascot.on_hover_move(pos);
            }
        } else {
            state.mascot.clear_hover_pet();
        }
        if resp.clicked() {
            state.mascot.on_click();
            state.trigger_bounce();
        }
        if resp.secondary_clicked() {
            state.cycle_mascot_skin();
        }

        let p = ui.painter();
        let pod_bg = match state.settings.theme {
            1 => Color32::from_rgb(16, 19, 27),
            2 => Color32::from_rgb(33, 40, 56),
            _ => CARD_ELEVATED, // #1D2332 dark-glass Companion Pod
        };
        let border_col = if resp.hovered() {
            premul_rgba(sig[0], sig[1], sig[2], 150)
        } else {
            premul_rgba(156, 178, 214, 46)
        };
        p.rect_filled(pod_rect, Rounding::same(9.5), pod_bg);

        // Mood-reactive smooth borderless radial aura inside the pod (zero hard circle disk edge!)
        let tint_rgb = match mood {
            mascot::MascotMood::Focus => [248, 118, 92],
            mascot::MascotMood::Purring => [251, 113, 148],
            mascot::MascotMood::Celebrating => [248, 196, 82],
            mascot::MascotMood::Music => sig,
            _ => sig,
        };
        draw_rounded_radial_glow(
            p,
            pod_rect.center(),
            20.0,
            tint_rgb,
            if resp.hovered() { 34 } else { 20 },
            pod_rect.shrink(0.5),
            Rounding::same(9.0),
        );
        p.rect_stroke(pod_rect, Rounding::same(9.5), Stroke::new(1.0_f32, border_col));

        // Render live living mascot cleanly centered inside the 42x42 pod
        let (m_center, m_radius) = if skin == MascotSkin::Kibo {
            (Pos2::new(pod_rect.center().x, pod_rect.center().y + 2.0), 13.0)
        } else {
            (pod_rect.center(), 13.8)
        };
        mascot::render_mascot(p, m_center, m_radius, skin, &state.mascot, &mctx, true);

        let (tag_rect, _) = ui.allocate_exact_size(Vec2::new(42.0, 8.5), Sense::hover());
        let tag_col = if resp.hovered() {
            Color32::from_rgb(sig[0], sig[1], sig[2])
        } else {
            TEXT_SUBTLE
        };
        ui.painter().text(
            tag_rect.center(),
            Align2::CENTER_CENTER,
            skin.upper_tag(),
            FontId::monospace(7.6),
            tag_col,
        );

        resp.on_hover_text(format!(
            "{} · Pet to cheer up · Click to bounce · Right-click to switch companion",
            skin.name()
        ));
    });
}

/// Crisp custom thin-stroke (`1.35px`) geometric vector icons for the Neo-Bento far-left icon rail.
fn draw_page_rail_icon(p: &Painter, c: Pos2, page: PageId, col: Color32) {
    let st = Stroke::new(1.35_f32, col);
    match page {
        PageId::Music => {
            // Clean beamed eighth notes
            p.circle_filled(Pos2::new(c.x - 3.3, c.y + 3.4), 1.85, col);
            p.circle_filled(Pos2::new(c.x + 2.7, c.y + 2.4), 1.85, col);
            p.line_segment([Pos2::new(c.x - 1.6, c.y + 3.2), Pos2::new(c.x - 1.6, c.y - 3.9)], st);
            p.line_segment([Pos2::new(c.x + 4.4, c.y + 2.2), Pos2::new(c.x + 4.4, c.y - 4.9)], st);
            p.line_segment([Pos2::new(c.x - 1.6, c.y - 3.9), Pos2::new(c.x + 4.4, c.y - 4.9)], Stroke::new(1.7_f32, col));
        }
        PageId::Pomodoro => {
            // Stopwatch with top crown & diagonal side nub
            p.circle_stroke(Pos2::new(c.x, c.y + 0.9), 4.8, st);
            p.line_segment([Pos2::new(c.x - 1.7, c.y - 5.4), Pos2::new(c.x + 1.7, c.y - 5.4)], st);
            p.line_segment([Pos2::new(c.x, c.y - 5.4), Pos2::new(c.x, c.y - 3.9)], st);
            p.line_segment([Pos2::new(c.x + 3.4, c.y - 3.0), Pos2::new(c.x + 4.6, c.y - 4.1)], st);
            p.line_segment([Pos2::new(c.x, c.y + 0.9), Pos2::new(c.x, c.y - 1.8)], st);
            p.line_segment([Pos2::new(c.x, c.y + 0.9), Pos2::new(c.x + 2.0, c.y + 1.9)], st);
        }
        PageId::Water => {
            // Smooth geometric teardrop curve
            let mut pts = Vec::with_capacity(13);
            pts.push(Pos2::new(c.x, c.y - 5.5));
            pts.push(Pos2::new(c.x + 2.8, c.y - 1.0));
            for i in 0..=8 {
                let a = 0.05 + (i as f32 / 8.0) * (std::f32::consts::PI - 0.10);
                pts.push(Pos2::new(c.x + a.cos() * 4.0, c.y + 1.4 + a.sin() * 3.9));
            }
            pts.push(Pos2::new(c.x - 2.8, c.y - 1.0));
            pts.push(Pos2::new(c.x, c.y - 5.5));
            p.add(Shape::line(pts, st));
        }
        PageId::Shelf => {
            // Clean rounded folder with crisp top-left tab
            let pts = vec![
                Pos2::new(c.x - 5.0, c.y - 2.6),
                Pos2::new(c.x - 5.0, c.y - 4.0),
                Pos2::new(c.x - 1.2, c.y - 4.0),
                Pos2::new(c.x + 0.2, c.y - 2.5),
                Pos2::new(c.x + 5.0, c.y - 2.5),
                Pos2::new(c.x + 5.0, c.y + 4.2),
                Pos2::new(c.x - 5.0, c.y + 4.2),
                Pos2::new(c.x - 5.0, c.y - 2.6),
            ];
            p.add(Shape::line(pts, st));
        }
        PageId::Todo => {
            // Crisp 2-row mini checklist (check + bar, box + bar — matching Neo-Bento mockup)
            p.line_segment([Pos2::new(c.x - 5.0, c.y - 2.4), Pos2::new(c.x - 3.6, c.y - 1.1)], st);
            p.line_segment([Pos2::new(c.x - 3.6, c.y - 1.1), Pos2::new(c.x - 1.6, c.y - 3.5)], st);
            p.line_segment([Pos2::new(c.x + 0.4, c.y - 2.3), Pos2::new(c.x + 5.0, c.y - 2.3)], st);
            let box_r = Rect::from_center_size(Pos2::new(c.x - 3.4, c.y + 2.5), Vec2::splat(3.2));
            p.rect_stroke(box_r, 0.8, Stroke::new(1.2_f32, col));
            p.line_segment([Pos2::new(c.x + 0.4, c.y + 2.5), Pos2::new(c.x + 5.0, c.y + 2.5)], st);
        }
        PageId::Prayer => {
            // Sleek twin-arc crescent moon
            let mut pts = Vec::with_capacity(20);
            for i in 0..=10 {
                let a = 0.62 + (i as f32 / 10.0) * 4.35;
                pts.push(Pos2::new(c.x + a.cos() * 4.8, c.y + a.sin() * 4.8));
            }
            for i in (0..=8).rev() {
                let a = 1.05 + (i as f32 / 8.0) * 3.45;
                pts.push(Pos2::new(c.x + 2.1 + a.cos() * 3.6, c.y - 0.5 + a.sin() * 3.6));
            }
            if let Some(&first) = pts.first() {
                pts.push(first);
            }
            p.add(Shape::line(pts, st));
        }
        PageId::Today => {
            // Crisp sun-horizon icon (Today overview)
            let hy = c.y + 2.5;
            p.line_segment([Pos2::new(c.x - 5.2, hy), Pos2::new(c.x + 5.2, hy)], st);
            let mut sun = Vec::with_capacity(9);
            for i in 0..=8 {
                let a = std::f32::consts::PI + (i as f32 / 8.0) * std::f32::consts::PI;
                sun.push(Pos2::new(c.x + a.cos() * 3.0, hy + a.sin() * 3.0));
            }
            p.add(Shape::line(sun, st));
            // 3 crisp sun rays (up, upper-left, upper-right)
            p.line_segment([Pos2::new(c.x, hy - 4.5), Pos2::new(c.x, hy - 6.3)], st);
            p.line_segment([Pos2::new(c.x - 3.2, hy - 3.2), Pos2::new(c.x - 4.4, hy - 4.4)], st);
            p.line_segment([Pos2::new(c.x + 3.2, hy - 3.2), Pos2::new(c.x + 4.4, hy - 4.4)], st);
        }
        PageId::Widgets => {
            // 2x2 modular bento grid icon
            for &(dx, dy) in &[(-2.6_f32, -2.6_f32), (2.6, -2.6), (-2.6, 2.6), (2.6, 2.6)] {
                p.rect_stroke(
                    Rect::from_center_size(Pos2::new(c.x + dx, c.y + dy), Vec2::splat(3.5)),
                    1.0,
                    st,
                );
            }
        }
    }
}

/// Crisp cog wheel icon for the rail footer & Settings chrome.
fn draw_gear_icon(p: &Painter, c: Pos2, col: Color32) {
    let st = Stroke::new(1.3_f32, col);
    p.circle_stroke(c, 2.5, st);
    p.circle_stroke(c, 4.3, Stroke::new(1.1_f32, premul_rgba(col.r(), col.g(), col.b(), 150)));
    for i in 0..8 {
        let a = (i as f32 / 8.0) * std::f32::consts::TAU;
        p.line_segment(
            [
                Pos2::new(c.x + a.cos() * 4.1, c.y + a.sin() * 4.1),
                Pos2::new(c.x + a.cos() * 5.7, c.y + a.sin() * 5.7),
            ],
            Stroke::new(1.4_f32, col),
        );
    }
}

fn draw_status_ring(painter: &Painter, center: Pos2, radius: f32, progress: f32, rgb: [u8; 3]) {
    let bg = Stroke::new(2.2_f32, premul_rgba(255, 255, 255, 34));
    painter.circle_stroke(center, radius, bg);

    let steps = 24;
    let frac = progress.clamp(0.0, 1.0);
    let end_step = ((steps as f32) * frac).round() as usize;
    if end_step > 0 {
        let mut pts = Vec::with_capacity(end_step + 1);
        for i in 0..=end_step {
            let a = -std::f32::consts::FRAC_PI_2
                + (i as f32 / steps as f32) * std::f32::consts::TAU;
            pts.push(Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius));
        }
        painter.add(Shape::line(
            pts,
            Stroke::new(2.3_f32, Color32::from_rgb(rgb[0], rgb[1], rgb[2])),
        ));
    }
}

/// Real WASAPI-reactive audio equalizer bars (gracefully animates softly when silent or in preview).
fn draw_audio_bars(
    painter: &Painter,
    origin: Pos2,
    height: f32,
    time: f32,
    playing: bool,
    peak: f32,
    color: Color32,
) {
    let freqs = [5.4f32, 8.2, 6.5, 9.4];
    let phases = [0.0f32, 1.3, 2.7, 0.8];
    let band_weights = [0.88f32, 1.15, 1.02, 0.78];
    for i in 0..4 {
        let amp = if playing {
            let wave = (time * freqs[i] + phases[i]).sin() * 0.5 + 0.5;
            if peak > 0.008 {
                let driven = (peak * 1.45 * band_weights[i]).clamp(0.0, 1.0);
                (0.20 + driven * (0.55 + 0.45 * wave)).clamp(0.20, 1.0)
            } else {
                0.26 + 0.68 * wave
            }
        } else {
            0.22
        };
        let bh = (height * amp).max(3.0);
        let x = origin.x + i as f32 * 4.2;
        let r = Rect::from_min_max(
            Pos2::new(x, origin.y + (height - bh) * 0.5),
            Pos2::new(x + 2.4, origin.y + (height + bh) * 0.5),
        );
        painter.rect_filled(r, 1.2, color);
    }
}

/// Clean vector icon buttons for header chrome (zero gray box clutter, crisp circular hover highlight).
#[derive(Clone, Copy)]
enum HeaderIcon {
    Ocr,
    Ask,
    Settings,
    Collapse,
    CollapseLeft,
    CollapseRight,
    Tray,
}

#[inline]
fn header_icon_btn_width(label: Option<&str>) -> f32 {
    if let Some(txt) = label {
        let scale = CURRENT_TEXT_SCALE.with(|c| c.get());
        (22.0 + txt.chars().count() as f32 * 5.3 * scale).max(38.0)
    } else {
        20.0
    }
}

fn header_icon_button(
    ui: &mut Ui,
    icon: HeaderIcon,
    label: Option<&str>,
    tint: Color32,
    opacity: f32,
    tooltip: &str,
) -> bool {
    let w = header_icon_btn_width(label);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::click());
    let hovered = resp.hovered();
    let alpha = if hovered { 1.0 } else { opacity.clamp(0.32, 1.0) };
    let col = premul_rgba(tint.r(), tint.g(), tint.b(), (alpha * 255.0) as u8);
    let p = ui.painter();
    if hovered {
        p.rect_filled(rect, Rounding::same(6.5), premul_rgba(255, 255, 255, 22));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let c = if label.is_some() {
        Pos2::new(rect.left() + 9.5, rect.center().y)
    } else {
        rect.center()
    };
    let st = Stroke::new(1.3_f32, col);
    match icon {
        HeaderIcon::Ocr => {
            // Viewfinder brackets + subtle inner rounded square
            let d = 4.9;
            let l = 2.2;
            p.line_segment([Pos2::new(c.x - d, c.y - d + l), Pos2::new(c.x - d, c.y - d)], st);
            p.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x - d + l, c.y - d)], st);
            p.line_segment([Pos2::new(c.x + d - l, c.y - d), Pos2::new(c.x + d, c.y - d)], st);
            p.line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x + d, c.y - d + l)], st);
            p.line_segment([Pos2::new(c.x - d, c.y + d - l), Pos2::new(c.x - d, c.y + d)], st);
            p.line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x - d + l, c.y + d)], st);
            p.line_segment([Pos2::new(c.x + d - l, c.y + d), Pos2::new(c.x + d, c.y + d)], st);
            p.line_segment([Pos2::new(c.x + d, c.y + d), Pos2::new(c.x + d, c.y + d - l)], st);
            p.rect_stroke(Rect::from_center_size(c, Vec2::splat(3.5)), 0.8, Stroke::new(1.1_f32, col));
        }
        HeaderIcon::Ask => {
            // Crisp 4-point AI sparkle star + tiny upper-left glint
            let sc = Pos2::new(c.x + 0.7, c.y + 0.5);
            let r = 4.6;
            let k = 1.3;
            let pts = vec![
                Pos2::new(sc.x, sc.y - r),
                Pos2::new(sc.x + k, sc.y - k),
                Pos2::new(sc.x + r, sc.y),
                Pos2::new(sc.x + k, sc.y + k),
                Pos2::new(sc.x, sc.y + r),
                Pos2::new(sc.x - k, sc.y + k),
                Pos2::new(sc.x - r, sc.y),
                Pos2::new(sc.x - k, sc.y - k),
                Pos2::new(sc.x, sc.y - r),
            ];
            p.add(Shape::line(pts, Stroke::new(1.15_f32, col)));
            let mc = Pos2::new(c.x - 3.8, c.y - 3.3);
            p.line_segment([Pos2::new(mc.x, mc.y - 1.6), Pos2::new(mc.x, mc.y + 1.6)], Stroke::new(1.0_f32, col));
            p.line_segment([Pos2::new(mc.x - 1.6, mc.y), Pos2::new(mc.x + 1.6, mc.y)], Stroke::new(1.0_f32, col));
        }
        HeaderIcon::Settings => {
            draw_gear_icon(p, c, col);
        }
        HeaderIcon::Collapse => {
            // Clean downward chevron `v`
            p.line_segment([Pos2::new(c.x - 3.8, c.y - 1.5), Pos2::new(c.x, c.y + 2.2)], st);
            p.line_segment([Pos2::new(c.x, c.y + 2.2), Pos2::new(c.x + 3.8, c.y - 1.5)], st);
        }
        HeaderIcon::CollapseLeft => {
            // Clean leftward chevron `<` for Left Edge dock
            p.line_segment([Pos2::new(c.x + 1.8, c.y - 3.8), Pos2::new(c.x - 2.0, c.y)], st);
            p.line_segment([Pos2::new(c.x - 2.0, c.y), Pos2::new(c.x + 1.8, c.y + 3.8)], st);
        }
        HeaderIcon::CollapseRight => {
            // Clean rightward chevron `>` for Right Edge dock
            p.line_segment([Pos2::new(c.x - 1.8, c.y - 3.8), Pos2::new(c.x + 2.0, c.y)], st);
            p.line_segment([Pos2::new(c.x + 2.0, c.y), Pos2::new(c.x - 1.8, c.y + 3.8)], st);
        }
        HeaderIcon::Tray => {
            // Sleek rounded inbox/tray icon
            let tr = Rect::from_center_size(c, Vec2::new(10.0, 7.8));
            p.rect_stroke(tr, 2.0, st);
            let dip = vec![
                Pos2::new(tr.left(), c.y - 0.3),
                Pos2::new(c.x - 2.0, c.y - 0.3),
                Pos2::new(c.x - 1.1, c.y + 1.2),
                Pos2::new(c.x + 1.1, c.y + 1.2),
                Pos2::new(c.x + 2.0, c.y - 0.3),
                Pos2::new(tr.right(), c.y - 0.3),
            ];
            p.add(Shape::line(dip, Stroke::new(1.15_f32, col)));
        }
    }
    if let Some(txt) = label {
        p.text(
            Pos2::new(rect.left() + 18.0, rect.center().y),
            Align2::LEFT_CENTER,
            txt,
            FontId::proportional(scaled_sz(9.1)),
            col,
        );
    }
    resp.on_hover_text(tooltip).clicked()
}

/// Custom vector icon buttons used across all pages (replacing raw boxy egui buttons/glyphs).
#[derive(Clone, Copy)]
enum VecIcon {
    Prev,
    Play,
    Pause,
    Next,
    Lyrics,
    Refresh,
    Minus,
    Plus,
    Clock,
    CopyFile,
    CopyPath,
    RevealFolder,
    OpenExt,
    CloseX,
    Swap,
    ChevronUp,
    ChevronDown,
    ChevronRight,
}

fn vec_icon_btn(
    ui: &mut Ui,
    icon: VecIcon,
    size: f32,
    tint: Color32,
    active_accent: Option<Color32>,
    tooltip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    let c = rect.center();
    let r = size * 0.5;
    if let Some(acc) = active_accent {
        // Lush 3-ring neon cyan bloom halo around primary Play/Pause circle
        p.circle_filled(c, r + if hovered { 7.0 } else { 5.8 }, premul_rgba(acc.r(), acc.g(), acc.b(), if hovered { 26 } else { 18 }));
        p.circle_filled(c, r + if hovered { 4.2 } else { 3.2 }, premul_rgba(acc.r(), acc.g(), acc.b(), if hovered { 54 } else { 40 }));
        p.circle_filled(c, r + if hovered { 1.8 } else { 1.3 }, premul_rgba(acc.r(), acc.g(), acc.b(), if hovered { 92 } else { 72 }));
        p.circle_filled(c, r - 0.2, acc);
    } else if hovered {
        p.rect_filled(rect, Rounding::same(size * 0.36), premul_rgba(255, 255, 255, 20));
    }

    let fg = if active_accent.is_some() {
        Color32::from_rgb(10, 12, 18)
    } else if hovered {
        TEXT_PRIMARY
    } else {
        tint
    };
    let st = Stroke::new(1.35_f32, fg);
    let s = (size * 0.24).max(3.2);
    match icon {
        VecIcon::Prev => {
            p.line_segment([Pos2::new(c.x - s, c.y - s), Pos2::new(c.x - s, c.y + s)], Stroke::new(1.6, fg));
            let tri = vec![
                Pos2::new(c.x - s * 0.6, c.y),
                Pos2::new(c.x + s * 0.9, c.y - s),
                Pos2::new(c.x + s * 0.9, c.y + s),
            ];
            p.add(Shape::convex_polygon(tri, fg, Stroke::NONE));
        }
        VecIcon::Next => {
            p.line_segment([Pos2::new(c.x + s, c.y - s), Pos2::new(c.x + s, c.y + s)], Stroke::new(1.6, fg));
            let tri = vec![
                Pos2::new(c.x + s * 0.6, c.y),
                Pos2::new(c.x - s * 0.9, c.y - s),
                Pos2::new(c.x - s * 0.9, c.y + s),
            ];
            p.add(Shape::convex_polygon(tri, fg, Stroke::NONE));
        }
        VecIcon::Play => {
            let tri = vec![
                Pos2::new(c.x - s * 0.65, c.y - s),
                Pos2::new(c.x + s * 1.05, c.y),
                Pos2::new(c.x - s * 0.65, c.y + s),
            ];
            p.add(Shape::convex_polygon(tri, fg, Stroke::NONE));
        }
        VecIcon::Pause => {
            let bw = (s * 0.48).max(1.8);
            p.rect_filled(Rect::from_min_max(Pos2::new(c.x - s * 0.85, c.y - s), Pos2::new(c.x - s * 0.85 + bw, c.y + s)), 0.8, fg);
            p.rect_filled(Rect::from_min_max(Pos2::new(c.x + s * 0.85 - bw, c.y - s), Pos2::new(c.x + s * 0.85, c.y + s)), 0.8, fg);
        }
        VecIcon::Lyrics => {
            // Sleek 5-bar symmetric vertical waveform icon (matching Neo-Bento target mockup)
            let heights = [s * 0.42, s * 0.82, s * 1.24, s * 0.82, s * 0.42];
            let spacing = (s * 0.56).max(2.3);
            let bar_st = Stroke::new(1.35_f32, fg);
            for (idx, &hh) in heights.iter().enumerate() {
                let x = c.x + (idx as f32 - 2.0) * spacing;
                p.line_segment([Pos2::new(x, c.y - hh), Pos2::new(x, c.y + hh)], bar_st);
            }
        }
        VecIcon::Refresh => {
            let mut pts = Vec::with_capacity(11);
            for i in 0..=10 {
                let a = -0.5 + (i as f32 / 10.0) * (std::f32::consts::TAU * 0.78);
                pts.push(Pos2::new(c.x + a.cos() * s, c.y + a.sin() * s));
            }
            p.add(Shape::line(pts, st));
            p.line_segment([Pos2::new(c.x + s * 0.9, c.y - s * 0.55), Pos2::new(c.x + s * 0.25, c.y - s * 0.4)], st);
        }
        VecIcon::Minus => {
            p.line_segment([Pos2::new(c.x - s * 0.85, c.y), Pos2::new(c.x + s * 0.85, c.y)], st);
        }
        VecIcon::Plus => {
            p.line_segment([Pos2::new(c.x - s * 0.85, c.y), Pos2::new(c.x + s * 0.85, c.y)], st);
            p.line_segment([Pos2::new(c.x, c.y - s * 0.85), Pos2::new(c.x, c.y + s * 0.85)], st);
        }
        VecIcon::Clock => {
            p.circle_stroke(c, s * 0.92, Stroke::new(1.25_f32, fg));
            p.line_segment([c, Pos2::new(c.x, c.y - s * 0.55)], Stroke::new(1.25_f32, fg));
            p.line_segment([c, Pos2::new(c.x + s * 0.48, c.y + s * 0.25)], Stroke::new(1.25_f32, fg));
        }
        VecIcon::CopyFile => {
            // Overlapping document sheets (Copy actual file CF_HDROP)
            let r1 = Rect::from_center_size(Pos2::new(c.x - 1.2, c.y - 1.2), Vec2::new(s * 1.35, s * 1.65));
            let r2 = Rect::from_center_size(Pos2::new(c.x + 1.4, c.y + 1.4), Vec2::new(s * 1.35, s * 1.65));
            p.rect_stroke(r1, 1.5, Stroke::new(1.15, fg));
            p.rect_filled(r2, 1.5, premul_rgba(fg.r(), fg.g(), fg.b(), 55));
            p.rect_stroke(r2, 1.5, Stroke::new(1.2, fg));
        }
        VecIcon::CopyPath => {
            // Link chain / path glyph
            p.line_segment([Pos2::new(c.x - s * 0.8, c.y + s * 0.8), Pos2::new(c.x + s * 0.8, c.y - s * 0.8)], st);
            p.circle_stroke(Pos2::new(c.x - s * 0.55, c.y + s * 0.55), 1.8, Stroke::new(1.1, fg));
            p.circle_stroke(Pos2::new(c.x + s * 0.55, c.y - s * 0.55), 1.8, Stroke::new(1.1, fg));
        }
        VecIcon::RevealFolder => {
            // Crisp folder outline
            let fr = Rect::from_center_size(Pos2::new(c.x, c.y + 0.8), Vec2::new(s * 2.1, s * 1.5));
            p.rect_stroke(fr, 1.6, Stroke::new(1.2, fg));
            p.line_segment([Pos2::new(fr.left() + 0.5, fr.top()), Pos2::new(fr.left() + s * 0.9, fr.top() - 1.8)], Stroke::new(1.2, fg));
        }
        VecIcon::OpenExt => {
            // Outward arrow
            p.line_segment([Pos2::new(c.x - s * 0.7, c.y + s * 0.7), Pos2::new(c.x + s * 0.8, c.y - s * 0.8)], st);
            p.line_segment([Pos2::new(c.x + s * 0.1, c.y - s * 0.8), Pos2::new(c.x + s * 0.8, c.y - s * 0.8)], st);
            p.line_segment([Pos2::new(c.x + s * 0.8, c.y - s * 0.1), Pos2::new(c.x + s * 0.8, c.y - s * 0.8)], st);
        }
        VecIcon::CloseX => {
            let k = s * 0.75;
            p.line_segment([Pos2::new(c.x - k, c.y - k), Pos2::new(c.x + k, c.y + k)], st);
            p.line_segment([Pos2::new(c.x + k, c.y - k), Pos2::new(c.x - k, c.y + k)], st);
        }
        VecIcon::Swap => {
            p.line_segment([Pos2::new(c.x - s, c.y - s * 0.45), Pos2::new(c.x + s, c.y - s * 0.45)], st);
            p.line_segment([Pos2::new(c.x + s * 0.45, c.y - s * 0.95), Pos2::new(c.x + s, c.y - s * 0.45)], st);
            p.line_segment([Pos2::new(c.x - s, c.y + s * 0.45), Pos2::new(c.x + s, c.y + s * 0.45)], st);
            p.line_segment([Pos2::new(c.x - s * 0.45, c.y + s * 0.95), Pos2::new(c.x - s, c.y + s * 0.45)], st);
        }
        VecIcon::ChevronUp => {
            p.line_segment([Pos2::new(c.x - s * 0.85, c.y + s * 0.35), Pos2::new(c.x, c.y - s * 0.45)], st);
            p.line_segment([Pos2::new(c.x, c.y - s * 0.45), Pos2::new(c.x + s * 0.85, c.y + s * 0.35)], st);
        }
        VecIcon::ChevronDown => {
            p.line_segment([Pos2::new(c.x - s * 0.85, c.y - s * 0.35), Pos2::new(c.x, c.y + s * 0.45)], st);
            p.line_segment([Pos2::new(c.x, c.y + s * 0.45), Pos2::new(c.x + s * 0.85, c.y - s * 0.35)], st);
        }
        VecIcon::ChevronRight => {
            p.line_segment([Pos2::new(c.x - s * 0.35, c.y - s * 0.75), Pos2::new(c.x + s * 0.45, c.y)], st);
            p.line_segment([Pos2::new(c.x + s * 0.45, c.y), Pos2::new(c.x - s * 0.35, c.y + s * 0.75)], st);
        }
    }
    resp.on_hover_text(tooltip).clicked()
}

/// Smooth animated iOS / Windows 11 pill toggle switch replacing raw egui checkboxes.
fn pill_toggle(ui: &mut Ui, on: &mut bool, label: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let desired = Vec2::new(32.0, 17.0);
        let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
        if resp.clicked() {
            *on = !*on;
            changed = true;
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.14);
        let p = ui.painter();
        let bg = Color32::from_rgb(
            (38.0 + (ACCENT_BLUE.r() as f32 - 38.0) * t) as u8,
            (44.0 + (ACCENT_BLUE.g() as f32 - 44.0) * t) as u8,
            (58.0 + (ACCENT_BLUE.b() as f32 - 58.0) * t) as u8,
        );
        let r = rect.height() * 0.5;
        p.rect_filled(rect, Rounding::same(r), bg);
        p.rect_stroke(
            rect,
            Rounding::same(r),
            Stroke::new(0.8_f32, if *on { premul_rgba(140, 210, 255, 90) } else { premul_rgba(255, 255, 255, 24) }),
        );
        let knob_x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
        let knob_r = r - 2.3;
        p.circle_filled(Pos2::new(knob_x, rect.center().y), knob_r, Color32::WHITE);

        let lbl_resp = ui.add(
            egui::Label::new(egui::RichText::new(label).size(scaled_sz(10.8)).color(TEXT_PRIMARY)).sense(Sense::click()),
        );
        if lbl_resp.clicked() {
            *on = !*on;
            changed = true;
        }
    });
    changed
}

/// Clean segmented pill selector replacing plain radio/selectable text groups.
fn segmented_pills<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::none()
        .fill(Color32::from_rgb(15, 18, 26))
        .stroke(Stroke::new(1.0_f32, premul_rgba(255, 255, 255, 18)))
        .rounding(Rounding::same(9.0))
        .inner_margin(egui::Margin::same(3.0))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                for &(item_val, label) in items {
                    let active = *value == item_val;
                    let fill = if active {
                        premul_rgba(ACCENT_BLUE.r(), ACCENT_BLUE.g(), ACCENT_BLUE.b(), 52)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if active {
                        Stroke::new(1.0_f32, premul_rgba(ACCENT_BLUE.r(), ACCENT_BLUE.g(), ACCENT_BLUE.b(), 140))
                    } else {
                        Stroke::NONE
                    };
                    let txt_col = if active { TEXT_PRIMARY } else { TEXT_MUTED };
                    let btn = egui::Button::new(egui::RichText::new(label).size(scaled_sz(10.0)).color(txt_col))
                        .fill(fill)
                        .stroke(stroke)
                        .rounding(Rounding::same(6.5))
                        .min_size(Vec2::new(28.0, 20.0));
                    if ui.add(btn).clicked() && !active {
                        *value = item_val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Subtle vector section icon for the 5-tab Settings left navigation rail.
fn draw_settings_section_icon(p: &Painter, c: Pos2, sec: SettingsSection, col: Color32) {
    let st = Stroke::new(1.3_f32, col);
    match sec {
        SettingsSection::Workspace => {
            let r = Rect::from_center_size(c, Vec2::new(9.2, 7.6));
            p.rect_stroke(r, 1.6, st);
            p.line_segment([Pos2::new(r.left() + 3.0, r.top()), Pos2::new(r.left() + 3.0, r.bottom())], st);
        }
        SettingsSection::Appearance => {
            p.circle_stroke(c, 4.4, st);
            p.circle_filled(Pos2::new(c.x - 1.5, c.y - 1.0), 1.05, col);
            p.circle_filled(Pos2::new(c.x + 1.5, c.y - 1.0), 1.05, col);
            p.line_segment([Pos2::new(c.x - 1.4, c.y + 1.6), Pos2::new(c.x + 1.4, c.y + 1.6)], Stroke::new(1.1_f32, col));
        }
        SettingsSection::DailyTools => {
            for &(dx, dy) in &[(-2.3_f32, -2.3_f32), (2.3, -2.3), (-2.3, 2.3), (2.3, 2.3)] {
                p.rect_stroke(Rect::from_center_size(Pos2::new(c.x + dx, c.y + dy), Vec2::splat(3.2)), 0.9, st);
            }
        }
        SettingsSection::AiShortcuts => {
            let r = 4.6_f32;
            let k = 1.35_f32;
            let pts = vec![
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + k, c.y - k),
                Pos2::new(c.x + r, c.y),
                Pos2::new(c.x + k, c.y + k),
                Pos2::new(c.x, c.y + r),
                Pos2::new(c.x - k, c.y + k),
                Pos2::new(c.x - r, c.y),
                Pos2::new(c.x - k, c.y - k),
                Pos2::new(c.x, c.y - r),
            ];
            p.add(Shape::line(pts, Stroke::new(1.2_f32, col)));
        }
        SettingsSection::System => {
            draw_gear_icon(p, c, col);
        }
    }
}

fn settings_nav_item(ui: &mut Ui, sec: SettingsSection, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(132.0, 30.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, Rounding::same(7.5), premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 32));
        p.rect_stroke(rect, Rounding::same(7.5), Stroke::new(0.8_f32, premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 60)));
        let bar = Rect::from_min_max(Pos2::new(rect.left() + 1.5, rect.top() + 5.5), Pos2::new(rect.left() + 3.8, rect.bottom() - 5.5));
        p.rect_filled(bar, 1.2, ACCENT_CYAN);
    } else if resp.hovered() {
        p.rect_filled(rect, Rounding::same(7.5), premul_rgba(255, 255, 255, 14));
    }
    let icon_col = if selected { ACCENT_CYAN } else { TEXT_MUTED };
    draw_settings_section_icon(p, Pos2::new(rect.left() + 15.0, rect.center().y), sec, icon_col);
    p.text(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        sec.label(),
        if selected { font_semibold(scaled_sz(10.8)) } else { FontId::proportional(scaled_sz(10.8)) },
        if selected { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    resp.clicked()
}

/// Handles quick zero-click gestures on collapsed/minimal pills:
/// - Scroll wheel -> adjust Windows master volume + show Volume HUD
/// - Middle click -> instant Play/Pause without opening notch
fn handle_pill_gestures(ui: &Ui, state: &mut AppState, resp: &egui::Response) {
    if resp.hovered() {
        let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
        if scroll_y.abs() > 1.0 {
            let delta = if scroll_y > 0.0 { 0.04 } else { -0.04 };
            state.scroll_adjust_volume(delta);
        }
    }
    if resp.middle_clicked() {
        state.media_toggle_play_pause();
    }
}

fn render_peek_content(ui: &mut Ui, state: &mut AppState, notch_rect: Rect) {
    let resp = ui.interact(notch_rect, ui.id().with("peek_hit"), Sense::click());
    if resp.clicked() || (!state.settings.open_click && resp.hovered()) {
        state.mode = NotchMode::Expanded;
        state.trigger_bounce();
    }
}

fn render_minimal_pill(ui: &mut Ui, state: &mut AppState, notch_rect: Rect) {
    let resp = ui.interact(notch_rect, ui.id().with("min_hit"), Sense::click());
    handle_pill_gestures(ui, state, &resp);
    let cy = notch_rect.center().y;
    let mut mascot_handled = false;
    if state.settings.show_mascot {
        let mc = Pos2::new(notch_rect.left() + 17.0, cy);
        state.last_mascot_center = mc;
        let mctx = state.mascot_context();
        mascot::render_mascot(ui.painter(), mc, 8.2, state.mascot_skin(), &state.mascot, &mctx, false);
        let mascot_hit = Rect::from_center_size(mc, Vec2::splat(26.0));
        let m_resp = ui.interact(mascot_hit, ui.id().with("min_mascot_hit"), Sense::click());
        handle_pill_gestures(ui, state, &m_resp);
        if m_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                state.mascot.on_hover_move(pos);
            }
        } else {
            state.mascot.clear_hover_pet();
        }
        if m_resp.secondary_clicked() {
            state.cycle_mascot_skin();
            mascot_handled = true;
        } else if m_resp.clicked() {
            state.mode = NotchMode::Expanded;
            state.trigger_bounce();
            mascot_handled = true;
        }
    }
    if state.settings.show_clock {
        ui.painter().text(
            Pos2::new(notch_rect.center().x, cy),
            Align2::CENTER_CENTER,
            format!("{:02}:{:02}", state.now.hour, state.now.minute),
            FontId::monospace(fsz(11.5, state)),
            TEXT_PRIMARY,
        );
    }
    if let Some((prog, rgb, _)) = state.status_ring_progress() {
        draw_status_ring(ui.painter(), Pos2::new(notch_rect.right() - 16.0, cy), 6.5, prog, rgb);
    }
    if !mascot_handled {
        if state.settings.show_mascot && resp.secondary_clicked() {
            state.cycle_mascot_skin();
        } else if resp.clicked() {
            state.mode = NotchMode::Expanded;
            state.trigger_bounce();
        }
    }
}

/// Slim vertical edge capsule (~44-46px wide) for Left Edge and Right Edge Minimal idle mode.
fn render_side_minimal_pill(ui: &mut Ui, state: &mut AppState, notch_rect: Rect) {
    let resp = ui.interact(notch_rect, ui.id().with("side_min_hit"), Sense::click());
    handle_pill_gestures(ui, state, &resp);
    let cx = notch_rect.center().x;

    // Top: live companion mascot
    let mut mascot_handled = false;
    if state.settings.show_mascot {
        let mc = Pos2::new(cx, notch_rect.top() + 21.0);
        state.last_mascot_center = mc;
        let mctx = state.mascot_context();
        mascot::render_mascot(ui.painter(), mc, 8.4, state.mascot_skin(), &state.mascot, &mctx, false);
        let mascot_hit = Rect::from_center_size(mc, Vec2::splat(26.0));
        let m_resp = ui.interact(mascot_hit, ui.id().with("side_min_mascot_hit"), Sense::click());
        handle_pill_gestures(ui, state, &m_resp);
        if m_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                state.mascot.on_hover_move(pos);
            }
        } else {
            state.mascot.clear_hover_pet();
        }
        if m_resp.secondary_clicked() {
            state.cycle_mascot_skin();
            mascot_handled = true;
        } else if m_resp.clicked() {
            state.mode = NotchMode::Expanded;
            state.trigger_bounce();
            mascot_handled = true;
        }
    }

    // Center: stacked editorial monospace clock (HH over MM) + subtle activity indicator
    let cy = notch_rect.center().y;
    if state.settings.show_clock {
        let clock_y = if state.is_playing || state.pomo_running { cy + 5.0 } else { cy };
        ui.painter().text(
            Pos2::new(cx, clock_y - 7.5),
            Align2::CENTER_CENTER,
            format!("{:02}", state.now.hour),
            FontId::monospace(fsz(12.0, state)),
            TEXT_PRIMARY,
        );
        ui.painter().text(
            Pos2::new(cx, clock_y + 7.5),
            Align2::CENTER_CENTER,
            format!("{:02}", state.now.minute),
            FontId::monospace(fsz(12.0, state)),
            Color32::from_rgb(152, 184, 224),
        );
    }
    if state.is_playing {
        let (acc, _) = state.blended_track_accent();
        let col = Color32::from_rgb(acc[0], acc[1], acc[2]);
        draw_audio_bars(ui.painter(), Pos2::new(cx - 7.5, notch_rect.top() + 36.0), 10.0, state.anim_time, true, state.audio_peak, col);
    } else if state.pomo_running {
        ui.painter().circle_filled(Pos2::new(cx, notch_rect.top() + 41.0), 3.0, ACCENT_CORAL);
    }

    // Bottom: live status ring (CPU / Battery / Water / Tasks)
    if let Some((prog, rgb, _)) = state.status_ring_progress() {
        draw_status_ring(ui.painter(), Pos2::new(cx, notch_rect.bottom() - 20.0), 6.8, prog, rgb);
    }
    if !mascot_handled && resp.clicked() {
        state.mode = NotchMode::Expanded;
        state.trigger_bounce();
    }
}

/// Sleek vertical edge capsule (~46px wide) for Left Edge and Right Edge Collapsed idle mode:
/// displays Companion Mascot + Audio Equalizer / Focus Timer + Stacked Clock + Status Ring.
fn render_side_collapsed_pill(ui: &mut Ui, state: &mut AppState, notch_rect: Rect) {
    let resp = ui.interact(notch_rect, ui.id().with("side_col_hit"), Sense::click());
    handle_pill_gestures(ui, state, &resp);
    let cx = notch_rect.center().x;

    // 1. Top: Companion Mascot (right-click to switch companion, hover to pet, scroll for volume)
    let mut mascot_handled = false;
    if state.settings.show_mascot {
        let mc = Pos2::new(cx, notch_rect.top() + 23.0);
        state.last_mascot_center = mc;
        let mctx = state.mascot_context();
        mascot::render_mascot(ui.painter(), mc, 9.0, state.mascot_skin(), &state.mascot, &mctx, false);
        let mascot_hit = Rect::from_center_size(mc, Vec2::splat(26.0));
        let m_resp = ui.interact(mascot_hit, ui.id().with("side_mascot_hit"), Sense::click());
        handle_pill_gestures(ui, state, &m_resp);
        if m_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                state.mascot.on_hover_move(pos);
            }
        } else {
            state.mascot.clear_hover_pet();
        }
        if m_resp.secondary_clicked() {
            state.cycle_mascot_skin();
            mascot_handled = true;
        } else if m_resp.clicked() {
            state.mode = NotchMode::Expanded;
            state.trigger_bounce();
            mascot_handled = true;
        }
    }

    // 2. Upper-middle: Live Music equalizer/art OR Focus timer OR calm hairline divider
    let has_art = state.is_playing && state.has_live_media() && state.album_art_tex.is_some();
    let mid_top_y = notch_rect.top() + 46.0;
    if state.is_playing {
        let (acc, _) = state.blended_track_accent();
        let col = Color32::from_rgb(acc[0], acc[1], acc[2]);
        let mut eq_y = if has_art { mid_top_y } else { mid_top_y + 10.0 };
        if has_art {
            if let Some(ref tex) = state.album_art_tex {
                let thumb_r = Rect::from_center_size(Pos2::new(cx, mid_top_y + 9.0), Vec2::splat(20.0));
                ui.painter().image(
                    tex.id(),
                    thumb_r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                ui.painter().rect_stroke(
                    thumb_r,
                    Rounding::same(5.0),
                    Stroke::new(1.0, premul_rgba(255, 255, 255, 48)),
                );
                eq_y += 24.0;
            }
        }
        draw_audio_bars(
            ui.painter(),
            Pos2::new(cx - 7.5, eq_y),
            12.0,
            state.anim_time,
            true,
            state.audio_peak,
            col,
        );
    } else if state.pomo_running {
        let rem = state.pomo_remaining_sec.ceil() as u32;
        ui.painter().circle_filled(Pos2::new(cx, mid_top_y + 8.0), 2.8, ACCENT_CORAL);
        ui.painter().text(
            Pos2::new(cx, mid_top_y + 22.0),
            Align2::CENTER_CENTER,
            format!("{:02}:{:02}", rem / 60, rem % 60),
            FontId::monospace(9.4),
            ACCENT_CORAL,
        );
    } else {
        ui.painter().line_segment(
            [Pos2::new(cx - 9.0, mid_top_y + 6.0), Pos2::new(cx + 9.0, mid_top_y + 6.0)],
            Stroke::new(1.0_f32, premul_rgba(148, 174, 212, 34)),
        );
    }

    // 3. Lower-middle: Crisp stacked monospace clock (HH over MM) with balanced breathing room
    if state.settings.show_clock {
        let clock_cy = if has_art {
            notch_rect.bottom() - 62.0
        } else if state.is_playing || state.pomo_running {
            notch_rect.center().y + 18.0
        } else {
            notch_rect.center().y + 3.0
        };
        ui.painter().text(
            Pos2::new(cx, clock_cy - 11.0),
            Align2::CENTER_CENTER,
            format!("{:02}", state.now.hour),
            FontId::monospace(fsz(12.6, state)),
            TEXT_PRIMARY,
        );
        // Subtle twin cyan micro-dots centered cleanly between hours and minutes
        let dot_a = if state.now.second % 2 == 0 { 165 } else { 72 };
        ui.painter().circle_filled(Pos2::new(cx - 3.2, clock_cy - 0.5), 1.1, premul_rgba(74, 216, 255, dot_a));
        ui.painter().circle_filled(Pos2::new(cx + 3.2, clock_cy - 0.5), 1.1, premul_rgba(74, 216, 255, dot_a));
        ui.painter().text(
            Pos2::new(cx, clock_cy + 10.5),
            Align2::CENTER_CENTER,
            format!("{:02}", state.now.minute),
            FontId::monospace(fsz(12.6, state)),
            Color32::from_rgb(160, 190, 226),
        );
    }

    // 4. Bottom: Live status ring (CPU / Battery / Water / Tasks)
    if let Some((prog, rgb, _)) = state.status_ring_progress() {
        let ring_y = notch_rect.bottom() - 22.0;
        ui.painter().line_segment(
            [Pos2::new(cx - 9.0, ring_y - 16.0), Pos2::new(cx + 9.0, ring_y - 16.0)],
            Stroke::new(1.0_f32, premul_rgba(148, 174, 212, 26)),
        );
        draw_status_ring(ui.painter(), Pos2::new(cx, ring_y), 7.2, prog, rgb);
    }

    if !mascot_handled && resp.clicked() {
        state.mode = NotchMode::Expanded;
        state.trigger_bounce();
    }
}

fn render_collapsed_pill(ui: &mut Ui, state: &mut AppState, notch_rect: Rect) {
    let show_peek_btns = state.settings.open_click
        && state.pill_hover_sec >= 0.35
        && (state.is_playing || state.has_live_media());
    let hit_right = if show_peek_btns {
        (notch_rect.right() - 134.0).max(notch_rect.left() + 40.0)
    } else {
        notch_rect.right()
    };
    let hit_rect = Rect::from_min_max(notch_rect.min, Pos2::new(hit_right, notch_rect.max.y));
    let resp = ui.interact(hit_rect, ui.id().with("col_hit"), Sense::click());
    handle_pill_gestures(ui, state, &resp);

    let cy = notch_rect.center().y;

    let mut left_x = notch_rect.left() + 14.0;
    let mut mascot_handled = false;
    if state.settings.show_mascot {
        let mc = Pos2::new(left_x + 4.5, cy);
        state.last_mascot_center = mc;
        let mctx = state.mascot_context();
        mascot::render_mascot(ui.painter(), mc, 8.6, state.mascot_skin(), &state.mascot, &mctx, false);
        let mascot_hit = Rect::from_center_size(mc, Vec2::splat(26.0));
        let m_resp = ui.interact(mascot_hit, ui.id().with("col_mascot_hit"), Sense::click());
        handle_pill_gestures(ui, state, &m_resp);
        if m_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                state.mascot.on_hover_move(pos);
            }
        } else {
            state.mascot.clear_hover_pet();
        }
        if m_resp.secondary_clicked() {
            state.cycle_mascot_skin();
            mascot_handled = true;
        } else if m_resp.clicked() {
            state.mode = NotchMode::Expanded;
            state.trigger_bounce();
            mascot_handled = true;
        }
        left_x += 22.0;
    }

    let mut reserved_right = 14.0_f32;
    if state.status_ring_progress().is_some() {
        reserved_right += 20.0;
    }
    if state.settings.show_clock {
        reserved_right += 42.0 * state.settings.text_scale_factor();
    }
    if show_peek_btns {
        reserved_right += 68.0;
    }

    if state.is_playing {
        let (acc, _) = state.blended_track_accent();
        let col = Color32::from_rgb(acc[0], acc[1], acc[2]);
        if state.has_live_media() {
            if let Some(ref tex) = state.album_art_tex {
                let thumb_r = Rect::from_center_size(Pos2::new(left_x + 8.0, cy), Vec2::splat(18.0));
                ui.painter().image(
                    tex.id(),
                    thumb_r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                ui.painter().rect_stroke(
                    thumb_r,
                    Rounding::same(4.0),
                    Stroke::new(1.0, premul_rgba(255, 255, 255, 45)),
                );
                left_x += 22.0;
            }
        }
        draw_audio_bars(
            ui.painter(),
            Pos2::new(left_x, cy - 6.0),
            12.0,
            state.anim_time,
            true,
            state.audio_peak,
            col,
        );
        left_x += 22.0;
        let snippet = if state.settings.lyrics {
            state.current_lyric_line()
        } else {
            state.active_track_title().to_string()
        };
        let text_rect = Rect::from_min_max(
            Pos2::new(left_x, notch_rect.top() + 3.0),
            Pos2::new((notch_rect.right() - reserved_right).max(left_x + 30.0), notch_rect.bottom() - 3.0),
        );
        let lyr_sz = fsz(11.0, state);
        let max_cols = ((text_rect.width() / (lyr_sz * 0.55)) as usize).clamp(12, 54);
        let clipped = truncate_visual(&snippet, max_cols);
        let ease = 1.0 - (1.0 - state.lyric_line_anim.clamp(0.0, 1.0)).powi(3);
        let slide_y = if state.settings.lyrics { (1.0 - ease) * 6.0 } else { 0.0 };
        let alpha = if state.settings.lyrics {
            (95.0 + 160.0 * ease) as u8
        } else {
            245
        };
        ui.painter().with_clip_rect(text_rect).text(
            Pos2::new(left_x, cy + slide_y),
            Align2::LEFT_CENTER,
            clipped,
            FontId::proportional(lyr_sz),
            premul_rgba(228, 234, 248, alpha),
        );
    } else if state.first_tip_timer > 0.0 {
        let text_rect = Rect::from_min_max(
            Pos2::new(left_x, notch_rect.top() + 3.0),
            Pos2::new((notch_rect.right() - reserved_right).max(left_x + 24.0), notch_rect.bottom() - 3.0),
        );
        let tip_full = format!(
            "Hover {} to open · Right-click companion",
            state.settings.dock_style().edge_phrase()
        );
        let tip_sz = fsz(9.6, state);
        let max_cols = ((text_rect.width() / (tip_sz * 0.54)) as usize).clamp(10, 48);
        let tip = truncate_visual(&tip_full, max_cols);
        ui.painter().with_clip_rect(text_rect).text(
            Pos2::new(left_x, cy),
            Align2::LEFT_CENTER,
            tip,
            FontId::proportional(tip_sz),
            ACCENT_CYAN,
        );
    } else if state.pomo_running {
        let text_rect = Rect::from_min_max(
            Pos2::new(left_x, notch_rect.top() + 3.0),
            Pos2::new((notch_rect.right() - reserved_right).max(left_x + 24.0), notch_rect.bottom() - 3.0),
        );
        let rem = state.pomo_remaining_sec.ceil() as u32;
        ui.painter().with_clip_rect(text_rect).text(
            Pos2::new(left_x, cy),
            Align2::LEFT_CENTER,
            format!("{} {:02}:{:02}", state.pomo_phase.label(), rem / 60, rem % 60),
            FontId::proportional(fsz(11.0, state)),
            ACCENT_CORAL,
        );
    }

    let mut right_x = notch_rect.right() - 14.0;
    if let Some((prog, rgb, _)) = state.status_ring_progress() {
        draw_status_ring(ui.painter(), Pos2::new(right_x - 6.0, cy), 7.0, prog, rgb);
        right_x -= 20.0;
    }
    if state.settings.show_clock {
        let clk_sz = fsz(11.0, state);
        ui.painter().text(
            Pos2::new(right_x, cy),
            Align2::RIGHT_CENTER,
            format!("{:02}:{:02}", state.now.hour, state.now.minute),
            FontId::monospace(clk_sz),
            Color32::from_rgb(220, 228, 244),
        );
        right_x -= 38.0 * state.settings.text_scale_factor();
    }

    // Hover Peek Quick Media Controls (vector Prev / Play-Pause / Next) when open_click mode is active
    if show_peek_btns {
        let (acc, _) = state.blended_track_accent();
        let accent = Color32::from_rgb(acc[0], acc[1], acc[2]);
        let controls_rect = Rect::from_min_max(
            Pos2::new(right_x - 66.0, cy - 11.0),
            Pos2::new(right_x - 4.0, cy + 11.0),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(controls_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                if vec_icon_btn(ui, VecIcon::Prev, 18.0, TEXT_MUTED, None, "Previous") {
                    state.media_previous();
                }
                let p_icon = if state.is_playing { VecIcon::Pause } else { VecIcon::Play };
                if vec_icon_btn(ui, p_icon, 19.0, TEXT_PRIMARY, Some(accent), "Play / Pause") {
                    state.media_toggle_play_pause();
                }
                if vec_icon_btn(ui, VecIcon::Next, 18.0, TEXT_MUTED, None, "Next") {
                    state.media_next();
                }
            });
        });
    }

    if !mascot_handled && resp.clicked() {
        state.mode = NotchMode::Expanded;
        state.trigger_bounce();
    }
}

/// 1-Step Inline Neo-Bento Welcome Setup inside the uniform `616x196` dock shell:
/// Top 1-line intro + Left card (`CHOOSE WORKSPACE`) + Right card (`PICK YOUR COMPANION` + `Start SakuBar`).
fn render_welcome_setup(ui: &mut Ui, state: &mut AppState) {
    let full = ui.max_rect();
    let stage = full.shrink2(Vec2::new(10.0, 7.0));
    let intro_h = 15.0_f32;
    let intro_r = Rect::from_min_max(stage.min, Pos2::new(stage.max.x, stage.top() + intro_h));
    let edge_phrase = state.settings.dock_style().edge_phrase();
    let intro_copy = format!(
        "SakuBar lives at the {} of your screen — hover the {} anytime to open.",
        edge_phrase, edge_phrase
    );
    ui.painter().text(
        intro_r.center(),
        Align2::CENTER_CENTER,
        intro_copy,
        FontId::proportional(fsz(9.6, state)),
        TEXT_MUTED,
    );

    let cards_rect = Rect::from_min_max(
        Pos2::new(stage.left(), intro_r.bottom() + 5.0),
        stage.max,
    );
    let gap = 9.0_f32;
    let lw = (cards_rect.width() * 0.495).max(260.0);
    let left_r = Rect::from_min_max(cards_rect.min, Pos2::new(cards_rect.left() + lw, cards_rect.max.y));
    let right_r = Rect::from_min_max(Pos2::new(left_r.right() + gap, cards_rect.top()), cards_rect.max);

    let active_preset = state.active_workspace_preset();

    // LEFT BENTO CARD: CHOOSE WORKSPACE
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let inner_w = (left_r.width() - 22.0).max(220.0);
            let inner_h = (left_r.height() - 19.0).max(114.0);
            ui.set_min_size(Vec2::new(inner_w, inner_h));
            ui.spacing_mut().item_spacing.y = 3.5;
            ui.label(egui::RichText::new("CHOOSE WORKSPACE").size(8.4).color(TEXT_SUBTLE));

            let mut chosen_preset: Option<WorkspacePreset> = None;
            let row_h = ((inner_h - 21.0) / 3.0).clamp(29.0, 34.0);
            for preset in WorkspacePreset::ALL {
                let selected = active_preset == Some(preset);
                let (tile_r, resp) = ui.allocate_exact_size(Vec2::new(inner_w, row_h), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let p = ui.painter();
                let fill = if selected {
                    Color32::from_rgb(24, 36, 52)
                } else if resp.hovered() {
                    CARD_ELEVATED
                } else {
                    Color32::from_rgb(26, 32, 46)
                };
                let border = if selected {
                    Stroke::new(1.15_f32, ACCENT_CYAN)
                } else if resp.hovered() {
                    Stroke::new(0.9_f32, premul_rgba(154, 176, 212, 80))
                } else {
                    Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 32))
                };
                p.rect_filled(tile_r, Rounding::same(7.5), fill);
                p.rect_stroke(tile_r, Rounding::same(7.5), border);

                p.text(
                    Pos2::new(tile_r.left() + 10.0, tile_r.center().y - 5.5),
                    Align2::LEFT_CENTER,
                    preset.label(),
                    font_semibold(fsz(10.3, state)),
                    if selected { TEXT_PRIMARY } else { Color32::from_rgb(218, 226, 242) },
                );
                p.text(
                    Pos2::new(tile_r.left() + 10.0, tile_r.center().y + 6.5),
                    Align2::LEFT_CENTER,
                    preset.summary(),
                    FontId::proportional(fsz(8.5, state)),
                    if selected { Color32::from_rgb(172, 210, 238) } else { TEXT_MUTED },
                );

                // Clean radio indicator on the right
                let rc = Pos2::new(tile_r.right() - 13.0, tile_r.center().y);
                if selected {
                    p.circle_filled(rc, 5.0, premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 44));
                    p.circle_filled(rc, 3.0, ACCENT_CYAN);
                } else {
                    p.circle_stroke(rc, 4.0, Stroke::new(1.0_f32, premul_rgba(154, 176, 212, 62)));
                }
                if resp.clicked() {
                    chosen_preset = Some(preset);
                }
            }
            if let Some(p) = chosen_preset {
                state.apply_workspace_preset(p);
            }
        });
    });

    // RIGHT BENTO CARD: PICK YOUR COMPANION + START CTA
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let inner_w = (right_r.width() - 22.0).max(220.0);
            let inner_h = (right_r.height() - 19.0).max(114.0);
            ui.set_min_size(Vec2::new(inner_w, inner_h));
            ui.spacing_mut().item_spacing.y = 3.5;
            ui.label(egui::RichText::new("PICK YOUR COMPANION").size(8.4).color(TEXT_SUBTLE));

            let mut mctx = state.mascot_context();
            mctx.is_playing = false;
            let cur_skin = state.mascot_skin();
            let mut picked_skin: Option<MascotSkin> = None;
            let card_gap = 6.0_f32;
            let tile_w = ((inner_w - card_gap * 3.0) / 4.0).clamp(52.0, 68.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = card_gap;
                for skin in MascotSkin::ALL {
                    let active = skin == cur_skin;
                    let sig = skin.signature_rgb();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tile_w, 58.0), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if let Some(pos) = ui.ctx().pointer_hover_pos() {
                            state.mascot.on_hover_move(pos);
                        }
                    }
                    let p = ui.painter();
                    let fill = if active {
                        Color32::from_rgb(24, 36, 52)
                    } else if resp.hovered() {
                        CARD_ELEVATED
                    } else {
                        Color32::from_rgb(26, 32, 46)
                    };
                    let border = if active {
                        Stroke::new(1.3_f32, ACCENT_CYAN)
                    } else if resp.hovered() {
                        Stroke::new(0.9_f32, premul_rgba(154, 176, 212, 82))
                    } else {
                        Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 32))
                    };
                    p.rect_filled(rect, Rounding::same(8.5), fill);
                    if active {
                        draw_rounded_radial_glow(
                            p,
                            Pos2::new(rect.center().x, rect.top() + 22.0),
                            26.0,
                            sig,
                            28,
                            rect.shrink(1.0),
                            Rounding::same(8.0),
                        );
                    }
                    p.rect_stroke(rect, Rounding::same(8.5), border);

                    let pc = Pos2::new(
                        rect.center().x,
                        rect.top() + if skin == MascotSkin::Kibo { 23.5 } else { 21.5 },
                    );
                    let mut card_mctx = mctx;
                    card_mctx.pod_center = pc;
                    if active {
                        state.last_mascot_center = pc;
                    }
                    let card_mascot = state.mascot.preview_gaze_from(
                        pc,
                        card_mctx.global_cursor.or_else(|| ui.ctx().pointer_hover_pos()),
                    );
                    mascot::render_mascot(
                        p,
                        pc,
                        if skin == MascotSkin::Kibo { 11.4 } else { 12.2 },
                        skin,
                        &card_mascot,
                        &card_mctx,
                        active,
                    );
                    p.text(
                        Pos2::new(rect.center().x, rect.bottom() - 9.5),
                        Align2::CENTER_CENTER,
                        skin.name(),
                        if active { font_semibold(fsz(9.4, state)) } else { FontId::proportional(fsz(9.2, state)) },
                        if active { TEXT_PRIMARY } else { TEXT_MUTED },
                    );
                    if resp.clicked() {
                        picked_skin = Some(skin);
                    }
                }
            });
            if let Some(s) = picked_skin {
                state.set_mascot_skin(s.as_u32());
            }

            let (hint_r, _) = ui.allocate_exact_size(Vec2::new(inner_w, 12.0), Sense::hover());
            ui.painter().text(
                hint_r.center(),
                Align2::CENTER_CENTER,
                "Ctrl+Alt+Space Ask  ·  Ctrl+Alt+T Scan Text",
                FontId::monospace(fsz(8.4, state)),
                TEXT_MUTED,
            );
            ui.add_space(1.0);
            let (cta_r, cta_resp) = ui.allocate_exact_size(Vec2::new(inner_w, 25.0), Sense::click());
            if cta_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let cp = ui.painter();
            let glow_a = if cta_resp.hovered() { 44 } else { 26 };
            cp.rect_filled(
                cta_r.expand(2.0),
                Rounding::same(10.0),
                premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), glow_a),
            );
            cp.rect_filled(
                cta_r,
                Rounding::same(8.0),
                if cta_resp.hovered() { Color32::from_rgb(102, 226, 255) } else { ACCENT_CYAN },
            );
            cp.text(
                cta_r.center(),
                Align2::CENTER_CENTER,
                "Start SakuBar",
                font_semibold(fsz(10.8, state)),
                Color32::from_rgb(12, 16, 24),
            );
            if cta_resp.clicked() {
                state.finish_welcome_setup();
            }
        });
    });
}

/// Original **Neo-Bento Command Dock** layout:
/// - Far-left `38px` vertical icon rail (cyan-tinted active glass square + `2.2px` vertical bar + bottom Settings gear)
/// - Crisp full-bleed `1px` vertical & horizontal architectural hairlines
/// - Upper-right modular Bento Stage with smooth horizontal slide & opacity morphing
/// - Bottom `28px` Integrated Live Activity Strip (`13:52  ·  Sat 26`, green ring + `CPU 14%`, 4 monochrome silver icons with `|` separator)
fn render_expanded_notch(ui: &mut Ui, state: &mut AppState) {
    let full = ui.max_rect();
    let dock_style = state.settings.dock_style();
    let rail_on_right = dock_style == DockStyle::RightEdge;
    let rail_w = 38.0_f32;
    let strip_h = 28.0_f32;
    let accent = ACCENT_CYAN;
    let acc1 = [74u8, 216u8, 255u8];
    let hairline = Stroke::new(1.0_f32, premul_rgba(148, 172, 208, 30));

    let strip_y = (full.max.y - strip_h).max(full.top() + 72.0);
    let (rail_x, rail_upper, rail_footer, stage_outer, strip_rect) = if rail_on_right {
        let rx = full.right() - rail_w;
        (
            rx,
            Rect::from_min_max(Pos2::new(rx, full.top()), Pos2::new(full.right(), strip_y)),
            Rect::from_min_max(Pos2::new(rx, strip_y), full.max),
            Rect::from_min_max(full.min, Pos2::new(rx - 1.0, strip_y)),
            Rect::from_min_max(Pos2::new(full.left() + 10.0, strip_y + 1.0), Pos2::new(rx - 11.0, full.max.y)),
        )
    } else {
        let rx = full.left() + rail_w;
        (
            rx,
            Rect::from_min_max(full.min, Pos2::new(rx, strip_y)),
            Rect::from_min_max(Pos2::new(full.left(), strip_y), Pos2::new(rx, full.max.y)),
            Rect::from_min_max(Pos2::new(rx + 1.0, full.top()), Pos2::new(full.max.x, strip_y)),
            Rect::from_min_max(Pos2::new(rx + 11.0, strip_y + 1.0), Pos2::new(full.max.x - 10.0, full.max.y)),
        )
    };
    let base_body = stage_outer.shrink2(Vec2::new(10.0, 9.0));

    // 1. Crisp 1px full-height vertical hairline separating icon rail from stage & strip
    ui.painter().line_segment(
        [Pos2::new(rail_x, full.top()), Pos2::new(rail_x, full.bottom())],
        hairline,
    );
    // Crisp 1px horizontal hairline separating Bento Stage from Bottom Live Activity Strip
    let (h_left, h_right) = if rail_on_right {
        (full.left(), rail_x)
    } else {
        (rail_x, full.max.x)
    };
    ui.painter().line_segment(
        [Pos2::new(h_left, strip_y), Pos2::new(h_right, strip_y)],
        hairline,
    );

    // 2. Vertical Icon Rail (`38px` wide, left by default or right when docked to Right Edge)
    let pages = state.settings.visible_pages();
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rail_upper), |ui| {
        let p = ui.painter();
        let count = pages.len().max(1);
        let pad_top = if count <= 6 { 8.0 } else { 5.0 };
        let pad_bot = if count <= 6 { 6.0 } else { 3.0 };
        let avail_h = (rail_upper.height() - pad_top - pad_bot).max(24.0);
        let slot_h = (avail_h / count as f32).clamp(16.0, 27.0);
        let btn_h = (slot_h - 1.5).clamp(15.5, 25.0);
        let total_h = slot_h * count as f32;
        let mut y = rail_upper.top() + pad_top + ((avail_h - total_h).max(0.0) * 0.5);

        for &page in &pages {
            let is_active = page == state.active_page;
            let btn_cx = if rail_on_right {
                rail_upper.center().x + 0.5
            } else {
                rail_upper.center().x - 0.5
            };
            let btn_r = Rect::from_center_size(
                Pos2::new(btn_cx, y + slot_h * 0.5),
                Vec2::new(26.0, btn_h),
            );
            let resp = ui.interact(btn_r, ui.id().with(("rail_pg", page as u32)), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if is_active {
                p.rect_filled(
                    btn_r,
                    Rounding::same(7.5),
                    premul_rgba(56, 189, 248, 34),
                );
                p.rect_stroke(
                    btn_r,
                    Rounding::same(7.5),
                    Stroke::new(0.8_f32, premul_rgba(74, 216, 255, 58)),
                );
                // Crisp 2.2px vertical cyan accent bar right beside the vertical hairline
                let bar_h = (btn_h * 0.68).clamp(10.0, 17.0);
                let (bx0, bx1) = if rail_on_right {
                    (rail_x + 0.8, rail_x + 3.0)
                } else {
                    (rail_x - 3.0, rail_x - 0.8)
                };
                let bar = Rect::from_min_max(
                    Pos2::new(bx0, btn_r.center().y - bar_h * 0.5),
                    Pos2::new(bx1, btn_r.center().y + bar_h * 0.5),
                );
                p.rect_filled(bar, 1.1, Color32::from_rgb(70, 216, 255));
            } else if resp.hovered() {
                p.rect_filled(btn_r, Rounding::same(7.5), premul_rgba(255, 255, 255, 16));
            }
            let icon_col = if is_active {
                Color32::from_rgb(70, 216, 255)
            } else if resp.hovered() {
                TEXT_PRIMARY
            } else {
                Color32::from_rgb(138, 150, 174)
            };
            draw_page_rail_icon(p, btn_r.center(), page, icon_col);
            let rail_tip = match page {
                PageId::Music => "Music & Lyrics",
                PageId::Pomodoro => "Focus Timer",
                PageId::Water => "Water Tracker",
                PageId::Shelf => "File Shelf & Clipboard",
                PageId::Todo => "Tasks & Calendar",
                PageId::Prayer => "Prayer Times",
                PageId::Today => "Today Overview",
                PageId::Widgets => "Widgets",
            };
            if resp.on_hover_text(rail_tip).clicked() {
                state.switch_page(page);
            }
            y += slot_h;
        }
    });

    // Settings gear anchored cleanly at the very bottom-left, aligned with Bottom Activity Strip
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rail_footer), |ui| {
        let p = ui.painter();
        let set_r = Rect::from_center_size(rail_footer.center(), Vec2::new(26.0, 22.0));
        let set_resp = ui.interact(set_r, ui.id().with("rail_settings"), Sense::click());
        if set_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            p.rect_filled(set_r, Rounding::same(7.0), premul_rgba(255, 255, 255, 18));
        }
        let scol = if set_resp.hovered() {
            TEXT_PRIMARY
        } else {
            Color32::from_rgb(154, 166, 190)
        };
        draw_gear_icon(p, set_r.center(), scol);
        if set_resp.on_hover_text("Settings").clicked() {
            state.settings_open = true;
        }
    });

    // 3. Main Bento Stage with smooth horizontal slide + alpha cross-fade
    let ease = 1.0 - (1.0 - state.page_anim.clamp(0.0, 1.0)).powi(3);
    let slide_x = (1.0 - ease) * 16.0 * state.page_slide_dir;
    let anim_body = base_body.translate(Vec2::new(slide_x, 0.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(anim_body), |ui| {
        ui.set_clip_rect(stage_outer.shrink(1.0));
        if ease < 0.999 {
            ui.multiply_opacity(0.25 + 0.75 * ease);
        }
        match state.active_page {
            PageId::Music => render_page_music(ui, state),
            PageId::Pomodoro => render_page_pomodoro(ui, state),
            PageId::Water => render_page_water(ui, state),
            PageId::Shelf => render_page_shelf(ui, state),
            PageId::Todo => render_page_todo(ui, state),
            PageId::Prayer => render_page_prayer(ui, state),
            PageId::Today => render_page_today(ui, state),
            PageId::Widgets => render_page_widgets(ui, state),
        }
    });

    // 4. Bottom Integrated Live Activity Strip (`28px` tall)
    let ptr = ui.ctx().pointer_hover_pos();
    let strip_hovered = state.screenshot_path.is_some()
        || ptr.map(|p| strip_rect.expand(6.0).contains(p)).unwrap_or(false);
    let target_alpha = if strip_hovered { 1.0_f32 } else { 0.56_f32 };
    state.header_hover_alpha += (target_alpha - state.header_hover_alpha) * 0.25;

    let right_actions_w = header_icon_btn_width(Some("Hide"))
        + 4.0
        + header_icon_btn_width(None)
        + header_icon_btn_width(Some("Ask"))
        + header_icon_btn_width(Some("Scan"))
        + 18.0;
    let compact_undo_strip = state.undo_banner.is_some() && strip_rect.width() < 420.0;

    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(strip_rect), |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if state.settings.show_clock {
                ui.label(
                    egui::RichText::new(format!(
                        "{:02}:{:02}  ·  {} {}",
                        state.now.hour,
                        state.now.minute,
                        state.now.weekday_short(),
                        state.now.day
                    ))
                    .font(FontId::monospace(fsz(10.0, state)))
                    .color(Color32::from_rgb(208, 218, 236)),
                );
            }

            if let Some((prog, rgb, label)) = state.status_ring_progress() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.5;
                    let (r, ring_resp) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                    draw_status_ring(ui.painter(), r.center(), 5.5, prog, rgb);
                    if !state.battery.has_battery && state.settings.status_ring == 0 {
                        ring_resp.on_hover_text(format!(
                            "CPU: {:.0}% · RAM: {:.1}/{:.1} GB ({}%)",
                            state.pc_telemetry.cpu_percent,
                            state.pc_telemetry.ram_used_gb,
                            state.pc_telemetry.ram_total_gb,
                            state.pc_telemetry.ram_percent
                        ));
                    }
                    if !compact_undo_strip {
                        ui.label(
                            egui::RichText::new(label)
                                .font(FontId::monospace(fsz(9.5, state)))
                                .color(TEXT_MUTED),
                        );
                    }
                });
            }

            // Compute exact remaining horizontal budget between left status items and right quick actions
            let left_used = (ui.cursor().left() - strip_rect.left()).max(0.0);
            let center_budget = (strip_rect.width() - left_used - right_actions_w).max(0.0);
            let scale = state.settings.text_scale_factor();

            // Priority middle status slot: 5-second Undo pill > One-time Post-Setup Tip > Live Activity chip
            if let Some((undo_msg, _, _)) = state.undo_banner.clone() {
                if center_budget >= 86.0 {
                    let msg_w = (center_budget - 56.0).clamp(24.0, 140.0);
                    egui::Frame::none()
                        .fill(premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 24))
                        .stroke(Stroke::new(0.8_f32, premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 88)))
                        .rounding(Rounding::same(6.5))
                        .inner_margin(egui::Margin::symmetric(6.0, 1.5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                ui.allocate_ui_with_layout(
                                    Vec2::new(msg_w, 16.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.set_max_width(msg_w);
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&undo_msg)
                                                    .size(fsz(8.8, state))
                                                    .color(TEXT_PRIMARY),
                                            )
                                            .truncate(),
                                        );
                                    },
                                );
                                if bento_small_btn(ui, "Undo", Some(ACCENT_CYAN)).clicked() {
                                    state.apply_undo();
                                }
                            });
                        });
                } else if center_budget >= 36.0 {
                    if bento_small_btn(ui, "Undo", Some(ACCENT_CYAN))
                        .on_hover_text(undo_msg)
                        .clicked()
                    {
                        state.apply_undo();
                    }
                }
            } else if state.first_tip_timer > 0.0 && center_budget >= 96.0 {
                let tip_txt = format!(
                    "Tip: Hover {} · Right-click companion",
                    dock_style.edge_phrase()
                );
                let txt_w = (center_budget - 34.0).clamp(58.0, 210.0);
                egui::Frame::none()
                    .fill(premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 22))
                    .stroke(Stroke::new(0.8_f32, premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 80)))
                    .rounding(Rounding::same(6.5))
                    .inner_margin(egui::Margin::symmetric(6.0, 1.5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.allocate_ui_with_layout(
                                Vec2::new(txt_w, 15.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_max_width(txt_w);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&tip_txt)
                                                .size(fsz(8.4, state))
                                                .color(ACCENT_CYAN),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                            if vec_icon_btn(ui, VecIcon::CloseX, 13.0, TEXT_MUTED, None, "Dismiss tip") {
                                state.dismiss_first_tip();
                            }
                        });
                    });
            } else if state.active_page != PageId::Music
                && state.is_playing
                && (state.has_live_media() || state.demo_music_preview)
                && center_budget >= 62.0
            {
                let max_cols = (((center_budget - 18.0) / (5.2 * scale)) as usize).clamp(5, 16);
                let chip_txt = truncate_visual(state.active_track_title(), max_cols);
                let btn = egui::Button::new(egui::RichText::new(chip_txt).size(fsz(9.0, state)).color(accent))
                    .fill(premul_rgba(acc1[0], acc1[1], acc1[2], 22))
                    .stroke(Stroke::new(0.75_f32, premul_rgba(acc1[0], acc1[1], acc1[2], 78)))
                    .rounding(Rounding::same(6.0))
                    .min_size(Vec2::new(28.0, 17.0));
                if ui.add(btn).on_hover_text("Now playing — click to open Music").clicked() {
                    state.switch_page(PageId::Music);
                }
            } else if state.active_page != PageId::Pomodoro && state.pomo_running && center_budget >= 48.0 {
                let rem = state.pomo_remaining_sec.ceil().max(0.0) as u32;
                let chip_txt = if center_budget >= 76.0 {
                    format!("Focus {:02}:{:02}", rem / 60, rem % 60)
                } else {
                    format!("{:02}:{:02}", rem / 60, rem % 60)
                };
                let btn = egui::Button::new(egui::RichText::new(chip_txt).size(fsz(9.0, state)).color(ACCENT_CORAL))
                    .fill(premul_rgba(ACCENT_CORAL.r(), ACCENT_CORAL.g(), ACCENT_CORAL.b(), 24))
                    .stroke(Stroke::new(0.75_f32, premul_rgba(ACCENT_CORAL.r(), ACCENT_CORAL.g(), ACCENT_CORAL.b(), 82)))
                    .rounding(Rounding::same(6.0))
                    .min_size(Vec2::new(30.0, 17.0));
                if ui.add(btn).on_hover_text("Focus timer active — click to open").clicked() {
                    state.switch_page(PageId::Pomodoro);
                }
            }

            // Right-side labeled monochrome silver quick actions: [Scan] [Ask] [v] | [Hide]
            // Remaining empty horizontal spacer between middle chip and right actions serves as the drag handle!
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let op = state.header_hover_alpha;
                let silver = Color32::from_rgb(174, 186, 210);
                if header_icon_button(
                    ui,
                    HeaderIcon::Tray,
                    Some("Hide"),
                    silver,
                    op,
                    "Hide to system tray (click tray icon to reopen or quit)",
                ) {
                    state.hidden_to_tray = true;
                    sys::trim_memory();
                }
                // Subtle vertical separator `|` right before Hide
                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(4.0, 14.0), Sense::hover());
                ui.painter().line_segment(
                    [
                        Pos2::new(sep_r.center().x, sep_r.top() + 1.0),
                        Pos2::new(sep_r.center().x, sep_r.bottom() - 1.0),
                    ],
                    Stroke::new(1.0_f32, premul_rgba(154, 176, 212, (42.0 * op) as u8)),
                );
                let (collapse_icon, collapse_tip) = match dock_style {
                    DockStyle::LeftEdge => (HeaderIcon::CollapseLeft, "Collapse to left edge"),
                    DockStyle::RightEdge => (HeaderIcon::CollapseRight, "Collapse to right edge"),
                    DockStyle::TopEdge | DockStyle::Floating => (HeaderIcon::Collapse, "Collapse to top bar"),
                };
                if header_icon_button(ui, collapse_icon, None, silver, op, collapse_tip) {
                    state.mode = if state.settings.minimal_notch {
                        NotchMode::Minimal
                    } else {
                        NotchMode::Collapsed
                    };
                    state.trigger_bounce();
                    sys::trim_memory();
                }
                if header_icon_button(
                    ui,
                    HeaderIcon::Ask,
                    Some("Ask"),
                    silver,
                    (op + 0.14).min(1.0),
                    "Quick Ask, AI, math & currency (Ctrl+Alt+Space)",
                ) {
                    state.mode = NotchMode::Ask;
                    state.ask_request_focus = true;
                    state.update_ask();
                    state.trigger_bounce();
                }
                if header_icon_button(
                    ui,
                    HeaderIcon::Ocr,
                    Some("Scan"),
                    silver,
                    (op + 0.14).min(1.0),
                    "Copy text from screen (Ctrl+Alt+T)",
                ) {
                    state.trigger_smart_ocr();
                }

                // Register drag strictly in the remaining empty spacer (ZERO overlap with chips or buttons!)
                let spacer = ui.available_rect_before_wrap();
                let drag_r = Rect::from_min_max(
                    Pos2::new(spacer.left() + 2.0, strip_rect.top()),
                    Pos2::new(spacer.right() - 2.0, strip_rect.bottom()),
                );
                if drag_r.width() >= 10.0 {
                    let drag_resp = ui.interact(drag_r, ui.id().with("bento_strip_drag"), Sense::drag());
                    if drag_resp.drag_started() {
                        state.want_drag = true;
                    }
                }
            });
        });
    });
}

// ============================================================================
// PAGE 0: MUSIC & SYNCED LYRICS
// ============================================================================
/// Custom sleek music progress seekbar (razor-thin 3px glowing cyan bar at rest -> 5px + crisp thumb on hover/drag).
fn sleek_seekbar(ui: &mut Ui, value: f32, max_val: f32, accent: Color32, width: f32) -> Option<f32> {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(50.0), 10.0), Sense::click_and_drag());
    let active = resp.hovered() || resp.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let frac = (value / max_val.max(0.001)).clamp(0.0, 1.0);
    let track_h = if active { 4.8_f32 } else { 3.0_f32 };
    let cy = rect.center().y;
    let bg = Rect::from_min_max(
        Pos2::new(rect.left(), cy - track_h * 0.5),
        Pos2::new(rect.right(), cy + track_h * 0.5),
    );
    let p = ui.painter();
    p.rect_filled(bg, track_h * 0.5, premul_rgba(148, 168, 206, 36));

    let fill_w = (bg.width() * frac).max(track_h);
    let fg = Rect::from_min_max(bg.min, Pos2::new((bg.left() + fill_w).min(bg.right()), bg.max.y));
    // Soft ambient cyan glow halo under active progress bar
    let glow_r = Rect::from_min_max(
        Pos2::new(fg.left(), cy - track_h * 1.15),
        Pos2::new(fg.right(), cy + track_h * 1.15),
    );
    p.rect_filled(glow_r, track_h * 1.15, premul_rgba(accent.r(), accent.g(), accent.b(), 44));
    p.rect_filled(fg, track_h * 0.5, accent);

    if active {
        let thumb_x = (bg.left() + bg.width() * frac).clamp(bg.left() + 3.0, bg.right() - 3.0);
        p.circle_filled(
            Pos2::new(thumb_x, cy),
            6.0,
            premul_rgba(accent.r(), accent.g(), accent.b(), 72),
        );
        p.circle_filled(Pos2::new(thumb_x, cy), 3.4, Color32::WHITE);
    }

    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let nf = ((pos.x - bg.left()) / bg.width().max(1.0)).clamp(0.0, 1.0);
            return Some(nf * max_val);
        }
    }
    None
}

/// Lush procedural cyan-teal-indigo-violet flowing Aurora wave artwork fallback (ZERO square corner bleed).
fn draw_aurora_cover(painter: &Painter, rect: Rect, acc1: [u8; 3], acc2: [u8; 3], card_bg: Color32, t: f32) {
    let r = 9.5_f32;
    let round = Rounding::same(r);
    let w = rect.width();
    let h = rect.height();
    let inner = rect.shrink(0.4);

    painter.rect_filled(rect, round, Color32::from_rgb(13, 19, 38));

    let cp = painter.with_clip_rect(inner);
    let mut base_mesh = egui::epaint::Mesh::default();
    base_mesh.vertices.push(egui::epaint::Vertex {
        pos: inner.left_top(),
        uv: Pos2::ZERO,
        color: Color32::from_rgb(20, 74, 108),
    });
    base_mesh.vertices.push(egui::epaint::Vertex {
        pos: inner.right_top(),
        uv: Pos2::ZERO,
        color: Color32::from_rgb(18, 28, 72),
    });
    base_mesh.vertices.push(egui::epaint::Vertex {
        pos: inner.right_bottom(),
        uv: Pos2::ZERO,
        color: Color32::from_rgb(92, 42, 168),
    });
    base_mesh.vertices.push(egui::epaint::Vertex {
        pos: inner.left_bottom(),
        uv: Pos2::ZERO,
        color: Color32::from_rgb(38, 22, 84),
    });
    base_mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    cp.add(Shape::mesh(base_mesh));

    // Luminous overlapping radial aurora nebulae (mint-cyan upper-left, electric aqua center, violet lower-right)
    let phase = (t * 0.45).sin();
    let c_tl = Pos2::new(rect.left() + w * (0.26 + 0.04 * phase), rect.top() + h * 0.28);
    let c_mid = Pos2::new(rect.left() + w * 0.56, rect.top() + h * (0.56 - 0.03 * phase));
    let c_br = Pos2::new(rect.left() + w * 0.78, rect.top() + h * 0.80);
    let c_bl = Pos2::new(rect.left() + w * 0.20, rect.top() + h * 0.82);
    for &(center, radius, rgb, max_a) in &[
        (c_tl, w * 0.72, [74, 240, 232], 148u8),
        (c_tl, w * 0.42, [168, 252, 248], 132u8),
        (c_mid, w * 0.62, acc1, 138u8),
        (c_br, w * 0.68, [142, 82, 248], 152u8),
        (c_bl, w * 0.56, acc2, 118u8),
    ] {
        let segs = 24usize;
        let mut mesh = egui::epaint::Mesh::default();
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center,
            uv: Pos2::ZERO,
            color: premul_rgba(rgb[0], rgb[1], rgb[2], max_a),
        });
        for i in 0..=segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius),
                uv: Pos2::ZERO,
                color: Color32::TRANSPARENT,
            });
        }
        for i in 0..segs {
            mesh.indices.extend_from_slice(&[0, (i + 1) as u32, (i + 2) as u32]);
        }
        cp.add(Shape::mesh(mesh));
    }

    // Sweeping luminous S-curve aurora veil ribbons across the cover
    let steps = 16usize;
    let mut wave_main = Vec::with_capacity(steps + 1);
    let mut wave_sub = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let x = rect.left() - 2.0 + (w + 4.0) * u;
        let s_curve = (u * std::f32::consts::PI * 1.45 - 0.55 + phase * 0.25).sin();
        let y1 = rect.top() + h * (0.48 + 0.20 * s_curve);
        let y2 = rect.top() + h * (0.64 + 0.16 * (u * std::f32::consts::PI * 1.35 + 0.35 - phase * 0.2).sin());
        wave_main.push(Pos2::new(x, y1));
        wave_sub.push(Pos2::new(x, y2));
    }
    cp.add(Shape::line(wave_main.clone(), Stroke::new(8.5_f32, premul_rgba(74, 232, 255, 62))));
    cp.add(Shape::line(wave_main.clone(), Stroke::new(3.8_f32, premul_rgba(148, 246, 255, 118))));
    cp.add(Shape::line(wave_main, Stroke::new(1.5_f32, premul_rgba(230, 252, 255, 200))));
    cp.add(Shape::line(wave_sub.clone(), Stroke::new(6.2_f32, premul_rgba(164, 108, 255, 70))));
    cp.add(Shape::line(wave_sub, Stroke::new(1.6_f32, premul_rgba(220, 196, 255, 165))));

    // Crisp outer-corner masks expanded 1.2px outward in `card_bg` so ALL 4 rounded corners have ZERO pixel bleed
    let pad = 1.2_f32;
    let mask_r = r - 0.35;
    let corners = [
        (
            Pos2::new(rect.left() - pad, rect.top() - pad),
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
            1.5 * std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.right() + pad, rect.top() - pad),
            Pos2::new(rect.right() - r, rect.top() + r),
            1.5 * std::f32::consts::PI,
            std::f32::consts::TAU,
        ),
        (
            Pos2::new(rect.right() + pad, rect.bottom() + pad),
            Pos2::new(rect.right() - r, rect.bottom() - r),
            0.0,
            0.5 * std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.left() - pad, rect.bottom() + pad),
            Pos2::new(rect.left() + r, rect.bottom() - r),
            0.5 * std::f32::consts::PI,
            std::f32::consts::PI,
        ),
    ];
    for (outer, arc_c, a0, a1) in corners {
        let mut mask = egui::epaint::Mesh::default();
        mask.vertices.push(egui::epaint::Vertex { pos: outer, uv: Pos2::ZERO, color: card_bg });
        let segs = 10usize;
        for i in 0..=segs {
            let a = a0 + (a1 - a0) * (i as f32 / segs as f32);
            mask.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(arc_c.x + a.cos() * mask_r, arc_c.y + a.sin() * mask_r),
                uv: Pos2::ZERO,
                color: card_bg,
            });
        }
        for i in 0..segs {
            mask.indices.extend_from_slice(&[0, (i + 1) as u32, (i + 2) as u32]);
        }
        painter.add(Shape::mesh(mask));
    }

    // Crisp outer glass bezel rim
    painter.rect_stroke(rect, round, Stroke::new(1.0_f32, premul_rgba(164, 212, 255, 68)));
}

/// Miniature circular 3-wave source glyph (matching Spotify / media source pill in target mockup).
fn draw_source_glyph(p: &Painter, c: Pos2, is_live: bool, accent: Color32) {
    let badge_col = if is_live {
        Color32::from_rgb(138, 152, 178)
    } else {
        premul_rgba(accent.r(), accent.g(), accent.b(), 200)
    };
    p.circle_filled(c, 4.4, badge_col);
    let wave_st = Stroke::new(0.85_f32, Color32::from_rgb(24, 30, 42));
    for &(dy, hw) in &[(-1.6_f32, 2.5_f32), (0.0, 2.1), (1.5, 1.5)] {
        p.line_segment(
            [Pos2::new(c.x - hw, c.y + dy + 0.3), Pos2::new(c.x + hw, c.y + dy - 0.15)],
            wave_st,
        );
    }
}

fn render_page_music(ui: &mut Ui, state: &mut AppState) {
    let (acc1, acc2) = state.blended_track_accent();
    let play_accent = if state.has_live_media() {
        Color32::from_rgb(
            ((acc1[0] as u16 + 74) / 2) as u8,
            ((acc1[1] as u16 + 216) / 2) as u8,
            ((acc1[2] as u16 + 255) / 2) as u8,
        )
    } else {
        ACCENT_CYAN // Signature #4AD8FF Neo-Bento cyan
    };
    let card_bg = bento_card_fill(state);
    let artist = state.active_track_artist().to_string();
    let source = state.active_track_source().to_string();
    let duration = state.active_track_duration();
    let is_live = state.has_live_media();
    let show_lyr = state.settings.lyrics && state.show_lyrics_panel;

    let avail = ui.available_rect_before_wrap();
    let gap = 9.0_f32;
    let (left_rect, right_rect) = if show_lyr {
        let lw = (avail.width() * 0.525).max(242.0);
        let lr = Rect::from_min_max(avail.min, Pos2::new(avail.left() + lw, avail.max.y));
        let rr = Rect::from_min_max(Pos2::new(lr.right() + gap, avail.top()), avail.max);
        (lr, Some(rr))
    } else {
        (avail, None)
    };

    // HONEST EMPTY STATE when no real media is playing and user has not opted into demo preview
    if !is_live && !state.demo_music_preview {
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_rect), |ui| {
            bento_card_frame(state, None).show(ui, |ui| {
                let min_w = (left_rect.width() - 22.0).max(180.0);
                let min_h = (left_rect.height() - 19.0).max(110.0);
                ui.set_min_size(Vec2::new(min_w, min_h));
                ui.spacing_mut().item_spacing.y = 4.0;

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("NOW PLAYING").size(8.5).color(TEXT_SUBTLE));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if bento_small_btn(ui, "Try demo", Some(ACCENT_CYAN))
                            .on_hover_text("Preview the player with a sample track")
                            .clicked()
                        {
                            state.start_demo_music_preview();
                        }
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.0;
                    if state.settings.show_mascot {
                        render_companion_pod(ui, state);
                        let (div_r, _) = ui.allocate_exact_size(Vec2::new(1.0, 46.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                Pos2::new(div_r.center().x, div_r.top() + 2.0),
                                Pos2::new(div_r.center().x, div_r.bottom() - 2.0),
                            ],
                            Stroke::new(1.0_f32, premul_rgba(154, 176, 212, 22)),
                        );
                    }
                    let (art_rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                    draw_aurora_cover(ui.painter(), art_rect, acc1, acc2, card_bg, state.anim_time);

                    let meta_w = ui.available_width().max(80.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(meta_w);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(
                            egui::RichText::new("No music playing")
                                .font(font_semibold(fsz(12.4, state)))
                                .color(TEXT_PRIMARY),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new("Play Spotify, YouTube, or any media app to control it here.")
                                    .size(fsz(9.4, state))
                                    .color(TEXT_MUTED),
                            )
                            .wrap(),
                        );
                    });
                });
            });
        });

        if let Some(rr) = right_rect {
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rr), |ui| {
                bento_card_frame(state, None).show(ui, |ui| {
                    let min_w = (rr.width() - 22.0).max(120.0);
                    let min_h = (rr.height() - 19.0).max(110.0);
                    ui.set_min_size(Vec2::new(min_w, min_h));
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.label(egui::RichText::new("SYNCED LYRICS").size(8.5).color(TEXT_SUBTLE));
                    let box_h = (ui.available_height() - 2.0).clamp(72.0, 96.0);
                    let (er, _) = ui.allocate_exact_size(Vec2::new(min_w, box_h), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(er, Rounding::same(8.5), Color32::from_rgb(26, 32, 46));
                    p.rect_stroke(er, Rounding::same(8.5), Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 26)));
                    p.text(
                        Pos2::new(er.center().x, er.center().y - 7.0),
                        Align2::CENTER_CENTER,
                        "Live lyrics appear automatically",
                        font_semibold(fsz(10.2, state)),
                        TEXT_MUTED,
                    );
                    p.text(
                        Pos2::new(er.center().x, er.center().y + 8.5),
                        Align2::CENTER_CENTER,
                        "while music plays on your PC",
                        FontId::proportional(fsz(9.0, state)),
                        TEXT_SUBTLE,
                    );
                });
            });
        }
        return;
    }

    // LEFT BENTO CARD: Companion Pod + Album Art + Metadata + Frameless Transport + Sleek Seekbar
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_rect), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (left_rect.width() - 22.0).max(180.0);
            let min_h = (left_rect.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 2.0;
            let inner_w = ui.available_width().max(min_w);

            // Top row: [42x42 Companion Pod] | [52x52 Aurora / Live Art] [Title / Artist / Compact 16.5px Source Capsule]
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if state.settings.show_mascot {
                    render_companion_pod(ui, state);
                    // Subtle vertical hairline between Companion Pod and Album Art (matching target mockup!)
                    let (div_r, _) = ui.allocate_exact_size(Vec2::new(1.0, 46.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            Pos2::new(div_r.center().x, div_r.top() + 2.0),
                            Pos2::new(div_r.center().x, div_r.bottom() - 2.0),
                        ],
                        Stroke::new(1.0_f32, premul_rgba(154, 176, 212, 22)),
                    );
                }

                let art_sz = Vec2::splat(52.0);
                let art_clicked = if is_live {
                    if let Some(ref tex) = state.album_art_tex {
                        let resp = ui.add(
                            egui::Image::new((tex.id(), art_sz))
                                .rounding(Rounding::same(9.5))
                                .sense(Sense::click()),
                        );
                        ui.painter().rect_stroke(
                            resp.rect,
                            Rounding::same(9.5),
                            Stroke::new(1.0_f32, premul_rgba(acc1[0], acc1[1], acc1[2], 105)),
                        );
                        resp.on_hover_text("Click to Play / Pause").clicked()
                    } else {
                        let (art_rect, resp) = ui.allocate_exact_size(art_sz, Sense::click());
                        draw_aurora_cover(ui.painter(), art_rect, acc1, acc2, card_bg, state.anim_time);
                        resp.on_hover_text("Click to Play / Pause").clicked()
                    }
                } else {
                    let (art_rect, resp) = ui.allocate_exact_size(art_sz, Sense::click());
                    draw_aurora_cover(ui.painter(), art_rect, acc1, acc2, card_bg, state.anim_time);
                    resp.on_hover_text("Click to Play / Pause").clicked()
                };
                if art_clicked {
                    state.media_toggle_play_pause();
                }

                let used_x = (if state.settings.show_mascot { 59.0 } else { 0.0 }) + 60.0;
                let meta_w = (inner_w - used_x).max(74.0);
                let title_sz = fsz(13.2, state);
                let artist_sz = fsz(10.2, state);
                let src_sz = fsz(8.6, state);
                ui.vertical(|ui| {
                    ui.set_max_width(meta_w);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(meta_w, (title_sz + 3.8).max(16.5)),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(state.active_track_title())
                                        .font(font_semibold(title_sz))
                                        .color(TEXT_PRIMARY),
                                )
                                .truncate(),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        Vec2::new(meta_w, (artist_sz + 3.4).max(13.5)),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&artist)
                                        .size(artist_sz)
                                        .color(TEXT_MUTED),
                                )
                                .truncate(),
                            );
                        },
                    );
                    ui.add_space(2.0);
                    // Sleek compact source capsule (`#232A3A`, circular source glyph + label)
                    let src_txt = truncate_visual(&source, 12);
                    let pill_w = (22.0 + src_txt.chars().count() as f32 * (src_sz * 0.58)).clamp(52.0, meta_w);
                    let (pill_r, pill_resp) = ui.allocate_exact_size(
                        Vec2::new(pill_w, (src_sz + 8.0).clamp(16.5, 19.0)),
                        if !is_live { Sense::click() } else { Sense::hover() },
                    );
                    if !is_live && pill_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let pp = ui.painter();
                    pp.rect_filled(pill_r, Rounding::same(pill_r.height() * 0.5), Color32::from_rgb(35, 42, 58));
                    pp.rect_stroke(pill_r, Rounding::same(pill_r.height() * 0.5), Stroke::new(0.8_f32, premul_rgba(156, 176, 212, 34)));
                    draw_source_glyph(pp, Pos2::new(pill_r.left() + 9.5, pill_r.center().y), is_live, play_accent);
                    pp.text(
                        Pos2::new(pill_r.left() + 17.5, pill_r.center().y),
                        Align2::LEFT_CENTER,
                        src_txt,
                        FontId::proportional(src_sz),
                        Color32::from_rgb(186, 198, 220),
                    );
                    if !is_live && pill_resp.on_hover_text("Sample preview — click to exit demo").clicked() {
                        state.stop_demo_music_preview();
                    }
                });
            });

            ui.add_space(2.0);
            // Middle row: Centered frameless bright-white `|<`, glowing `#4AD8FF` 29px Play/Pause, `>|` + far-right 5-bar waveform toggle
            ui.horizontal(|ui| {
                let transport_w = 97.0_f32;
                let side_pad = ((inner_w - transport_w) * 0.5).max(8.0);
                ui.add_space(side_pad);
                ui.spacing_mut().item_spacing.x = 13.0;
                let icon_white = Color32::from_rgb(238, 243, 252);
                if vec_icon_btn(ui, VecIcon::Prev, 21.0, icon_white, None, "Previous track") {
                    state.media_previous();
                }
                let play_icon = if state.is_playing { VecIcon::Pause } else { VecIcon::Play };
                if vec_icon_btn(ui, play_icon, 29.0, TEXT_PRIMARY, Some(play_accent), "Play / Pause") {
                    state.media_toggle_play_pause();
                }
                if vec_icon_btn(ui, VecIcon::Next, 21.0, icon_white, None, "Next track") {
                    state.media_next();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state.settings.lyrics {
                        let lyr_tint = if state.show_lyrics_panel {
                            Color32::from_rgb(152, 166, 192)
                        } else {
                            TEXT_SUBTLE
                        };
                        if vec_icon_btn(ui, VecIcon::Lyrics, 21.0, lyr_tint, None, "Toggle Synced Lyrics panel") {
                            state.show_lyrics_panel = !state.show_lyrics_panel;
                        }
                    }
                });
            });

            ui.add_space(0.5);
            // Bottom row: Full-width razor-thin 3px glowing cyan progress bar + monospace timestamps snugly underneath
            let cur_s = state.track_pos_sec.max(0.0) as u32;
            let tot_s = duration.max(1.0) as u32;
            ui.spacing_mut().item_spacing.y = 1.0;
            if let Some(new_pos) = sleek_seekbar(ui, state.track_pos_sec, duration, play_accent, inner_w) {
                state.media_seek(new_pos);
            }
            let (ts_rect, ts_resp) = ui.allocate_exact_size(Vec2::new(inner_w, 12.0), Sense::click());
            let left_lbl = format!("{}:{:02}", cur_s / 60, cur_s % 60);
            let right_lbl = if state.show_remaining_time {
                let rem_s = tot_s.saturating_sub(cur_s);
                format!("-{}:{:02}", rem_s / 60, rem_s % 60)
            } else {
                format!("{}:{:02}", tot_s / 60, tot_s % 60)
            };
            let tp = ui.painter();
            let ts_sz = fsz(8.8, state);
            tp.text(
                Pos2::new(ts_rect.left(), ts_rect.center().y),
                Align2::LEFT_CENTER,
                left_lbl,
                FontId::monospace(ts_sz),
                TEXT_SUBTLE,
            );
            tp.text(
                Pos2::new(ts_rect.right(), ts_rect.center().y),
                Align2::RIGHT_CENTER,
                right_lbl,
                FontId::monospace(ts_sz),
                TEXT_SUBTLE,
            );
            if ts_resp
                .on_hover_text("Click to toggle remaining time")
                .clicked()
            {
                state.show_remaining_time = !state.show_remaining_time;
            }
        });
    });

    // RIGHT BENTO CARD: ULTRA-CLEAN SYNCED LYRICS MODULE
    if let Some(rr) = right_rect {
        let lyr_card_bg = card_bg;
        let card_hovered = ui
            .ctx()
            .pointer_hover_pos()
            .map(|p| rr.contains(p))
            .unwrap_or(false);
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rr), |ui| {
            bento_card_frame(state, None).show(ui, |ui| {
                let min_w = (rr.width() - 22.0).max(120.0);
                let min_h = (rr.height() - 19.0).max(110.0);
                ui.set_min_size(Vec2::new(min_w, min_h));
                // Minimalist uppercase muted header (NO blue dot); sync controls appear cleanly on card hover
                ui.horizontal(|ui| {
                    let hdr = if is_live {
                        if state.live_lyrics_synced || state.lyrics_loading || state.live_lyrics.is_empty() {
                            "LIVE LYRICS"
                        } else {
                            "LYRICS"
                        }
                    } else {
                        "SYNCED LYRICS"
                    };
                    ui.label(
                        egui::RichText::new(hdr)
                            .size(8.5)
                            .color(Color32::from_rgb(127, 140, 166)),
                    );

                    if card_hovered || state.lyrics_fine_offset_sec.abs() > 0.05 {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            if is_live && vec_icon_btn(ui, VecIcon::Refresh, 15.0, TEXT_MUTED, None, "Re-fetch lyrics from LRCLIB") {
                                state.refresh_live_lyrics();
                            }
                            if vec_icon_btn(ui, VecIcon::Plus, 15.0, TEXT_MUTED, None, "Show lyrics 0.5s earlier") {
                                state.nudge_lyrics_offset(0.5);
                            }
                            let tot_off = state.total_lyrics_offset_secs();
                            let off_lbl = if tot_off.abs() < 0.05 {
                                "0.0s".to_string()
                            } else if tot_off > 0.0 {
                                format!("+{:.1}s", tot_off)
                            } else {
                                format!("{:.1}s", tot_off)
                            };
                            if ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(off_lbl).size(8.2).color(
                                            if state.lyrics_fine_offset_sec.abs() > 0.05 {
                                                play_accent
                                            } else {
                                                TEXT_MUTED
                                            },
                                        ),
                                    )
                                    .sense(Sense::click()),
                                )
                                .on_hover_text("Lyrics sync offset (click to reset fine-tune)")
                                .clicked()
                            {
                                state.lyrics_fine_offset_sec = 0.0;
                            }
                            if vec_icon_btn(ui, VecIcon::Minus, 15.0, TEXT_MUTED, None, "Show lyrics 0.5s later") {
                                state.nudge_lyrics_offset(-0.5);
                            }
                        });
                    }
                });

                ui.add_space(3.0);
                let view_w = ui.available_width().max(110.0);
                let view_h = ui.available_height().clamp(84.0, 118.0);
                let (view_rect, view_resp) =
                    ui.allocate_exact_size(Vec2::new(view_w, view_h), Sense::click());
                let cp = ui.painter().with_clip_rect(view_rect);

                if is_live && state.lyrics_loading {
                    let cy = view_rect.center().y - 6.0;
                    for k in 0..3 {
                        let phase = state.anim_time * 5.0 - k as f32 * 0.7;
                        let lift = (phase.sin() * 0.5 + 0.5) * 4.5;
                        let a = (110.0 + 145.0 * (phase.sin() * 0.5 + 0.5)) as u8;
                        cp.circle_filled(
                            Pos2::new(view_rect.left() + 14.0 + k as f32 * 10.0, cy - lift),
                            2.8,
                            premul_rgba(play_accent.r(), play_accent.g(), play_accent.b(), a),
                        );
                    }
                    cp.text(
                        Pos2::new(view_rect.left() + 4.0, view_rect.center().y + 12.0),
                        Align2::LEFT_CENTER,
                        "Syncing lyrics from LRCLIB...",
                        FontId::proportional(fsz(9.8, state)),
                        TEXT_MUTED,
                    );
                } else {
                    let (cur_i, _line_prog, len) = state.active_lyric_index_and_progress();
                    if len == 0 {
                        cp.text(
                            Pos2::new(view_rect.left() + 2.0, view_rect.center().y - 8.0),
                            Align2::LEFT_CENTER,
                            format!("Playing on {}", source),
                            FontId::proportional(fsz(10.8, state)),
                            TEXT_PRIMARY,
                        );
                        cp.text(
                            Pos2::new(view_rect.left() + 2.0, view_rect.center().y + 9.0),
                            Align2::LEFT_CENTER,
                            "No synced lyrics found for this track.",
                            FontId::proportional(fsz(9.5, state)),
                            TEXT_MUTED,
                        );
                    } else {
                        let line_h = ((view_h - 6.0) / 3.0).clamp(27.0, 31.0);
                        let center_y = view_rect.center().y;
                        let ease_in = 1.0 - (1.0 - state.lyric_line_anim.clamp(0.0, 1.0)).powi(3);
                        let hover_pos = view_resp.hover_pos();

                        if view_resp.hovered() {
                            let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
                            if scroll_y.abs() > 1.0 {
                                let step = if scroll_y > 0.0 { -1.0 } else { 1.0 };
                                let max_up = -(cur_i as f32);
                                let max_dn = ((len - 1).saturating_sub(cur_i)) as f32;
                                state.lyrics_peek_offset =
                                    (state.lyrics_peek_offset + step).clamp(max_up, max_dn);
                                state.lyrics_peek_timer = 3.5;
                            }
                        }

                        let mut hovered_line: Option<usize> = None;
                        let center_idx = (state.lyric_scroll_pos.round().max(0.0) as usize)
                            .min(len.saturating_sub(1));
                        let start = center_idx.saturating_sub(2);
                        let end = (center_idx + 3).min(len);
                        if let Some(hp) = hover_pos {
                            if view_rect.contains(hp) {
                                let mut best_d = line_h * 0.52;
                                for i in start..end {
                                    let rel = i as f32 - state.lyric_scroll_pos;
                                    let y = center_y + rel * line_h;
                                    let d = (hp.y - y).abs();
                                    if d < best_d {
                                        best_d = d;
                                        hovered_line = Some(i);
                                    }
                                }
                            }
                        }
                        if hovered_line.is_some() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }

                        // Single sleek frosted neutral-slate capsule (ZERO blue left bar, ZERO bottom wire!)
                        let pill_half_h = (line_h * 0.48).clamp(13.0, 14.5);
                        let active_pill = Rect::from_min_max(
                            Pos2::new(view_rect.left(), center_y - pill_half_h),
                            Pos2::new(view_rect.right(), center_y + pill_half_h),
                        );
                        cp.rect_filled(
                            active_pill,
                            Rounding::same(8.5),
                            premul_rgba(148, 168, 206, 36),
                        );
                        cp.rect_stroke(
                            active_pill,
                            Rounding::same(8.5),
                            Stroke::new(1.0_f32, premul_rgba(182, 202, 236, 68)),
                        );

                        let max_chars = ((view_rect.width() / (5.15 * state.settings.text_scale_factor())) as usize).clamp(16, 46);
                        for i in start..end {
                            let Some((ts, raw_line)) = state.active_lyric_at(i) else {
                                continue;
                            };
                            let rel = i as f32 - state.lyric_scroll_pos;
                            let dist = rel.abs();
                            let focus = (1.0 - dist.min(1.0)).powf(1.45);
                            let is_hov = hovered_line == Some(i);
                            let enter_shift = if i == cur_i { (1.0 - ease_in) * 2.5 } else { 0.0 };
                            let y = center_y + rel * line_h + enter_shift;

                            if is_hov && i != cur_i {
                                let hov_r = Rect::from_min_max(
                                    Pos2::new(view_rect.left(), y - 11.5),
                                    Pos2::new(view_rect.right(), y + 11.5),
                                );
                                cp.rect_filled(hov_r, Rounding::same(7.0), premul_rgba(255, 255, 255, 16));
                            }
                            let avail_chars = if is_hov { max_chars.saturating_sub(6).max(10) } else { max_chars };
                            let base_sz = 10.9 + 1.3 * focus + if is_hov && i != cur_i { 0.35 } else { 0.0 };
                            let size = fsz(base_sz, state).min(14.0);
                            let r = if is_hov { 246 } else { (132.0 + 113.0 * focus) as u8 };
                            let g = if is_hov { 250 } else { (145.0 + 103.0 * focus) as u8 };
                            let b = if is_hov { 255 } else { (170.0 + 85.0 * focus) as u8 };
                            let alpha = if is_hov {
                                248
                            } else if dist > 1.25 {
                                (42.0 * (2.0 - dist.min(2.0))).max(12.0) as u8
                            } else {
                                (168.0 + 87.0 * focus) as u8
                            };
                            let display_txt = truncate_visual(raw_line, avail_chars);
                            cp.text(
                                Pos2::new(view_rect.left() + 11.0, y),
                                Align2::LEFT_CENTER,
                                display_txt,
                                FontId::proportional(size),
                                premul_rgba(r, g, b, alpha),
                            );

                            if is_hov {
                                let ts_u = ts.max(0.0) as u32;
                                cp.text(
                                    Pos2::new(view_rect.right() - 7.0, y),
                                    Align2::RIGHT_CENTER,
                                    format!("{}:{:02}", ts_u / 60, ts_u % 60),
                                    FontId::monospace(8.4),
                                    play_accent,
                                );
                            }
                        }

                        // Subtle edge fade strictly at extreme top & bottom 8px so lines -1 and +1 stay crystal clear
                        let fade_top = Rect::from_min_max(
                            view_rect.min,
                            Pos2::new(view_rect.right(), view_rect.top() + 8.0),
                        );
                        let fade_bot = Rect::from_min_max(
                            Pos2::new(view_rect.left(), view_rect.bottom() - 8.0),
                            view_rect.max,
                        );
                        draw_vertical_gradient(
                            &cp,
                            fade_top,
                            premul_rgba(lyr_card_bg.r(), lyr_card_bg.g(), lyr_card_bg.b(), 200),
                            premul_rgba(lyr_card_bg.r(), lyr_card_bg.g(), lyr_card_bg.b(), 0),
                        );
                        draw_vertical_gradient(
                            &cp,
                            fade_bot,
                            premul_rgba(lyr_card_bg.r(), lyr_card_bg.g(), lyr_card_bg.b(), 0),
                            premul_rgba(lyr_card_bg.r(), lyr_card_bg.g(), lyr_card_bg.b(), 200),
                        );

                        if view_resp.clicked() {
                            if let Some(idx) = hovered_line {
                                state.seek_to_lyric_index(idx);
                            }
                        }
                        view_resp.on_hover_text("Click any lyric line to jump to that moment");
                    }
                }
            });
        });
    }
}

// ============================================================================
// PAGE 1: POMODORO FOCUS TIMER (CALM NEO-BENTO 616x196)
// ============================================================================
fn render_page_pomodoro(ui: &mut Ui, state: &mut AppState) {
    let phase_col = match state.pomo_phase {
        PomodoroPhase::Focus => ACCENT_CORAL,
        PomodoroPhase::ShortBreak => ACCENT_GREEN,
        PomodoroPhase::LongBreak => ACCENT_CYAN,
    };
    let phase_rgb = [phase_col.r(), phase_col.g(), phase_col.b()];
    let total_sec = match state.pomo_phase {
        PomodoroPhase::Focus => state.settings.focus as f32 * 60.0,
        PomodoroPhase::ShortBreak => state.settings.short_break as f32 * 60.0,
        PomodoroPhase::LongBreak => state.settings.long_break as f32 * 60.0,
    };
    let progress = (1.0 - state.pomo_remaining_sec / total_sec.max(1.0)).clamp(0.0, 1.0);
    let rem = state.pomo_remaining_sec.ceil().max(0.0) as u32;

    let avail = ui.available_rect_before_wrap();
    let gap = 9.0_f32;
    let lw = (avail.width() * 0.64).max(280.0);
    let left_r = Rect::from_min_max(avail.min, Pos2::new(avail.left() + lw, avail.max.y));
    let right_r = Rect::from_min_max(Pos2::new(left_r.right() + gap, avail.top()), avail.max);

    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (left_r.width() - 22.0).max(180.0);
            let min_h = (left_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("FOCUS TIMER").size(8.5).color(TEXT_SUBTLE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{} today", state.focus_sessions_today))
                            .font(FontId::monospace(fsz(8.6, state)))
                            .color(TEXT_MUTED),
                    );
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if state.settings.show_mascot {
                    render_companion_pod(ui, state);
                }
                let (dial_rect, _) = ui.allocate_exact_size(Vec2::splat(78.0), Sense::hover());
                let c = dial_rect.center();
                let p = ui.painter();
                p.circle_filled(c, 36.0, Color32::from_rgb(13, 17, 26));
                draw_status_ring(p, c, 33.5, progress, phase_rgb);
                p.text(
                    Pos2::new(c.x, c.y - 5.0),
                    Align2::CENTER_CENTER,
                    format!("{:02}:{:02}", rem / 60, rem % 60),
                    FontId::monospace(fsz(14.6, state)),
                    TEXT_PRIMARY,
                );
                p.text(
                    Pos2::new(c.x, c.y + 12.5),
                    Align2::CENTER_CENTER,
                    state.pomo_phase.label(),
                    FontId::proportional(fsz(8.6, state)),
                    phase_col,
                );

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.5;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for idx in 1..=4u32 {
                            let active = idx == state.pomo_session_in_round && state.pomo_phase == PomodoroPhase::Focus;
                            let done = idx < state.pomo_session_in_round;
                            let bg = if active {
                                phase_col
                            } else if done {
                                premul_rgba(62, 217, 142, 68)
                            } else {
                                Color32::from_rgb(28, 34, 48)
                            };
                            egui::Frame::none()
                                .fill(bg)
                                .rounding(Rounding::same(5.0))
                                .inner_margin(egui::Margin::symmetric(6.0, 1.5))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(idx.to_string())
                                            .font(font_semibold(9.2))
                                            .color(if active { Color32::from_rgb(12, 16, 24) } else { TEXT_PRIMARY }),
                                    );
                                });
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let start_lbl = if state.pomo_running {
                            "Pause"
                        } else if progress > 0.001 {
                            "Resume"
                        } else {
                            "Start"
                        };
                        let start_resp = ui.add(
                            egui::Button::new(
                                egui::RichText::new(start_lbl)
                                    .font(font_semibold(fsz(10.5, state)))
                                    .color(Color32::from_rgb(12, 16, 24)),
                            )
                            .fill(phase_col)
                            .rounding(Rounding::same(8.0))
                            .min_size(Vec2::new(66.0, 23.0)),
                        );
                        if start_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if start_resp.clicked() {
                            state.pomo_running = !state.pomo_running;
                            state.trigger_bounce();
                        }
                        if vec_icon_btn(ui, VecIcon::Refresh, 22.0, TEXT_MUTED, None, "Reset timer") {
                            state.reset_pomodoro_current();
                        }
                        if vec_icon_btn(ui, VecIcon::Next, 22.0, TEXT_MUTED, None, "Skip to next step") {
                            state.complete_pomodoro_phase();
                        }
                    });

                    let is_preset = matches!(
                        (state.settings.focus, state.settings.short_break),
                        (25, 5) | (50, 10) | (15, 3)
                    );
                    if state.pomo_custom_open {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            ui.label(egui::RichText::new("F").size(fsz(8.8, state)).color(TEXT_MUTED));
                            let fm = bento_pill_btn(ui, "-", false, phase_col, 18.0)
                                .on_hover_text("Focus -5m (Right-click -1m)");
                            if fm.clicked() {
                                state.adjust_focus_minutes(-5);
                            } else if fm.secondary_clicked() {
                                state.adjust_focus_minutes(-1);
                            }
                            ui.label(
                                egui::RichText::new(format!("{}m", state.settings.focus))
                                    .font(FontId::monospace(fsz(9.4, state)))
                                    .color(TEXT_PRIMARY),
                            );
                            let fp = bento_pill_btn(ui, "+", false, phase_col, 18.0)
                                .on_hover_text("Focus +5m (Right-click +1m)");
                            if fp.clicked() {
                                state.adjust_focus_minutes(5);
                            } else if fp.secondary_clicked() {
                                state.adjust_focus_minutes(1);
                            }

                            ui.add_space(2.0);
                            ui.label(egui::RichText::new("B").size(fsz(8.8, state)).color(TEXT_MUTED));
                            let bm = bento_pill_btn(ui, "-", false, ACCENT_GREEN, 18.0)
                                .on_hover_text("Break -1m (Right-click -5m)");
                            if bm.clicked() {
                                state.adjust_break_minutes(-1);
                            } else if bm.secondary_clicked() {
                                state.adjust_break_minutes(-5);
                            }
                            ui.label(
                                egui::RichText::new(format!("{}m", state.settings.short_break))
                                    .font(FontId::monospace(fsz(9.4, state)))
                                    .color(TEXT_PRIMARY),
                            );
                            let bp = bento_pill_btn(ui, "+", false, ACCENT_GREEN, 18.0)
                                .on_hover_text("Break +1m (Right-click +5m)");
                            if bp.clicked() {
                                state.adjust_break_minutes(1);
                            } else if bp.secondary_clicked() {
                                state.adjust_break_minutes(5);
                            }

                            if bento_pill_btn(ui, "Done", true, phase_col, 18.0).clicked() {
                                state.pomo_custom_open = false;
                            }
                        });
                        ui.label(
                            egui::RichText::new("Click ±5m / ±1m · Right-click fine step")
                                .size(fsz(8.0, state))
                                .color(TEXT_SUBTLE),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.5;
                            for &(f, b, lbl) in &[(25u32, 5u32, "25/5"), (50, 10, "50/10"), (15, 3, "15/3")] {
                                let active = state.settings.focus == f && state.settings.short_break == b;
                                if bento_pill_btn(ui, lbl, active, phase_col, 18.0)
                                    .on_hover_text(format!("{}m Focus / {}m Break", f, b))
                                    .clicked()
                                {
                                    state.settings.focus = f;
                                    state.settings.short_break = b;
                                    if !state.pomo_running {
                                        state.reset_pomodoro_current();
                                    }
                                    state.settings.save();
                                }
                            }
                            let custom_lbl = if is_preset {
                                "Custom".to_string()
                            } else {
                                format!("{}/{}", state.settings.focus, state.settings.short_break)
                            };
                            if bento_pill_btn(ui, &custom_lbl, !is_preset, phase_col, 18.0)
                                .on_hover_text("Customize Focus & Break minutes")
                                .clicked()
                            {
                                state.pomo_custom_open = true;
                            }
                        });
                        ui.label(egui::RichText::new("Focus / Break (min)").size(fsz(8.2, state)).color(TEXT_SUBTLE));
                    }
                });
            });
        });
    });

    // Right Bento Card: 7-DAY STREAK
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (right_r.width() - 22.0).max(110.0);
            let min_h = (right_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 3.0;
            let week_total: u32 = state.focus_last_7_days.iter().sum();
            ui.label(egui::RichText::new("7-DAY STREAK").size(8.5).color(TEXT_SUBTLE));
            ui.label(egui::RichText::new(format!("{} sessions", week_total)).font(font_semibold(fsz(11.5, state))).color(TEXT_PRIMARY));
            ui.add_space(3.0);
            let ch_w = ui.available_width().max(80.0);
            let ch_h = (ui.available_height() - 2.0).clamp(54.0, 78.0);
            let (cr, _) = ui.allocate_exact_size(Vec2::new(ch_w, ch_h), Sense::hover());
            let max_v = state.focus_last_7_days.iter().copied().max().unwrap_or(1).max(1) as f32;
            let bw = ((cr.width() - 24.0) / 7.0).max(6.0);
            for (i, &cnt) in state.focus_last_7_days.iter().enumerate() {
                let x = cr.left() + i as f32 * (bw + 4.0);
                let bg = Rect::from_min_max(Pos2::new(x, cr.top() + 2.0), Pos2::new(x + bw, cr.bottom() - 2.0));
                ui.painter().rect_filled(bg, 3.0, premul_rgba(148, 168, 206, 22));
                if cnt > 0 {
                    let h = (bg.height() * (cnt as f32 / max_v)).max(5.0);
                    let col = if i == 6 {
                        phase_col
                    } else {
                        premul_rgba(phase_rgb[0], phase_rgb[1], phase_rgb[2], 145)
                    };
                    ui.painter().rect_filled(
                        Rect::from_min_max(Pos2::new(bg.left(), bg.bottom() - h), bg.max),
                        3.0,
                        col,
                    );
                }
            }
        });
    });
}

// ============================================================================
// PAGE 2: WATER HYDRATION TRACKER (CALM NEO-BENTO 616x196)
// ============================================================================
fn render_page_water(ui: &mut Ui, state: &mut AppState) {
    let pct = (state.water.progress() * 100.0).round() as u32;
    let avail = ui.available_rect_before_wrap();
    let gap = 9.0_f32;
    let lw = (avail.width() * 0.56).max(260.0);
    let left_r = Rect::from_min_max(avail.min, Pos2::new(avail.left() + lw, avail.max.y));
    let right_r = Rect::from_min_max(Pos2::new(left_r.right() + gap, avail.top()), avail.max);

    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (left_r.width() - 22.0).max(180.0);
            let min_h = (left_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("HYDRATION").size(8.5).color(TEXT_SUBTLE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{}–{}", format_hhmm(state.water.start_min), format_hhmm(state.water.end_min)))
                            .font(FontId::monospace(fsz(8.4, state)))
                            .color(TEXT_SUBTLE),
                    );
                });
            });
            ui.add_space(1.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if state.settings.show_mascot {
                    render_companion_pod(ui, state);
                }
                let (ring_r, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                let c = ring_r.center();
                ui.painter().circle_filled(c, 21.5, Color32::from_rgb(13, 17, 26));
                draw_status_ring(ui.painter(), c, 19.5, state.water.progress(), [74, 216, 255]);
                ui.painter().text(c, Align2::CENTER_CENTER, format!("{}%", pct), FontId::monospace(fsz(9.8, state)), TEXT_PRIMARY);

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new(format!("{} / {} ml", state.water.taken_ml, state.water.goal_ml))
                            .font(font_semibold(fsz(12.2, state)))
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        egui::RichText::new(format!("Bottle left: {} ml", state.water.in_bottle_ml))
                            .size(fsz(9.5, state))
                            .color(ACCENT_CYAN),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.5;
                        for &(ml, lbl) in &[(1500, "1.5L"), (2000, "2L"), (2500, "2.5L"), (3000, "3L")] {
                            let active = state.water.goal_ml == ml;
                            if bento_pill_btn(ui, lbl, active, ACCENT_CYAN, 16.0).clicked() {
                                state.water.goal_ml = ml;
                                state.water.save();
                            }
                        }
                    });
                });
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let sip = state.water.sip_ml;
                let drink_resp = ui.add(
                    egui::Button::new(
                        egui::RichText::new(format!("+{} ml", sip))
                            .font(font_semibold(fsz(10.0, state)))
                            .color(Color32::from_rgb(12, 16, 24)),
                    )
                    .fill(ACCENT_CYAN)
                    .rounding(Rounding::same(7.5))
                    .min_size(Vec2::new(62.0, 22.0)),
                );
                if drink_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if drink_resp.clicked() {
                    state.drink_water(sip);
                }
                if bento_small_btn(ui, "Refill", None)
                    .on_hover_text("Refill your water bottle to full")
                    .clicked()
                {
                    state.refill_bottle();
                }
                if bento_small_btn(ui, "Later", None)
                    .on_hover_text("Remind me to drink water later")
                    .clicked()
                {
                    state.snooze_water();
                }
                let rst = if state.water.reset_armed { "Confirm?" } else { "Reset" };
                let rst_acc = if state.water.reset_armed { Some(ACCENT_CORAL) } else { None };
                if bento_small_btn(ui, rst, rst_acc).clicked() {
                    if state.water.reset_armed {
                        state.water.taken_ml = 0;
                        state.water.hours = [0; 24];
                        state.water.in_bottle_ml = state.water.bottle_ml;
                        state.water.reset_armed = false;
                        state.water.save();
                    } else {
                        state.water.reset_armed = true;
                    }
                }
            });
        });
    });

    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (right_r.width() - 22.0).max(120.0);
            let min_h = (right_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 3.0;
            let y_max = state.water.chart_y_max();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("HOURLY PACE").size(8.5).color(TEXT_SUBTLE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{} ml/h", y_max as u32)).font(FontId::monospace(fsz(8.4, state))).color(ACCENT_CYAN));
                });
            });
            ui.add_space(3.0);
            let ch_w = ui.available_width().max(110.0);
            let ch_h = (ui.available_height() - 2.0).clamp(68.0, 92.0);
            let (chart_r, _) = ui.allocate_exact_size(Vec2::new(ch_w, ch_h), Sense::hover());
            let p = ui.painter();
            let start_h = (state.water.start_min / 60).min(23) as usize;
            let end_h = ((state.water.end_min / 60).max(start_h as u32 + 1)).min(23) as usize;
            let count = (end_h - start_h + 1).max(1);
            let bar_w = ((chart_r.width() - (count.saturating_sub(1) as f32) * 3.0) / count as f32).max(4.0);
            for (idx, h) in (start_h..=end_h).enumerate() {
                let frac = (state.water.hours[h] as f32 / y_max).clamp(0.0, 1.0);
                let x = chart_r.left() + idx as f32 * (bar_w + 3.0);
                let bg_bar = Rect::from_min_max(
                    Pos2::new(x, chart_r.top() + 3.0),
                    Pos2::new(x + bar_w, chart_r.bottom() - 12.0),
                );
                p.rect_filled(bg_bar, 2.5, premul_rgba(148, 168, 206, 22));
                if frac > 0.01 {
                    let bh = (bg_bar.height() * frac).max(3.5);
                    p.rect_filled(
                        Rect::from_min_max(Pos2::new(bg_bar.left(), bg_bar.bottom() - bh), bg_bar.max),
                        2.5,
                        ACCENT_CYAN,
                    );
                }
                if idx == 0 || idx == count / 2 || idx == count - 1 {
                    p.text(
                        Pos2::new(bg_bar.center().x, chart_r.bottom() - 1.0),
                        Align2::CENTER_BOTTOM,
                        format!("{:02}", h),
                        FontId::monospace(7.8),
                        TEXT_SUBTLE,
                    );
                }
            }
        });
    });
}

// ============================================================================
// PAGE 3: FILE DROP & CLIPBOARD (2-CARD NEO-BENTO 616x196)
// ============================================================================
fn file_type_badge(name: &str) -> (&'static str, Color32) {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" => ("IMG", ACCENT_CYAN),
        "pdf" => ("PDF", ACCENT_CORAL),
        "zip" | "rar" | "7z" | "tar" | "gz" => ("ZIP", ACCENT_GOLD),
        "doc" | "docx" | "txt" | "md" | "rtf" | "xlsx" | "csv" | "pptx" => ("DOC", Color32::from_rgb(104, 178, 255)),
        "rs" | "py" | "js" | "ts" | "tsx" | "c" | "cpp" | "h" | "json" | "toml" | "html" | "css" => {
            ("CODE", ACCENT_GREEN)
        }
        "mp3" | "wav" | "flac" | "ogg" | "mp4" | "mkv" | "mov" | "avi" | "webm" => {
            ("MEDIA", Color32::from_rgb(186, 134, 255))
        }
        _ => ("FILE", TEXT_MUTED),
    }
}

fn render_page_shelf(ui: &mut Ui, state: &mut AppState) {
    let avail = ui.available_rect_before_wrap();
    let gap = 9.0_f32;
    let lw = (avail.width() * 0.54).max(248.0);
    let left_r = Rect::from_min_max(avail.min, Pos2::new(avail.left() + lw, avail.max.y));
    let right_r = Rect::from_min_max(Pos2::new(left_r.right() + gap, avail.top()), avail.max);

    // LEFT BENTO CARD: FILE DROP
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (left_r.width() - 22.0).max(180.0);
            let min_h = (left_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 4.0;

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("FILE DROP").size(8.5).color(TEXT_SUBTLE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if !state.shelf_files.is_empty() && bento_small_btn(ui, "Clear", None).clicked() {
                        state.shelf_files.clear();
                        state.shelf_thumbs.clear();
                        state.save_shelf();
                    }
                    if state.shelf_files.len() >= 2
                        && bento_small_btn(ui, "Copy All", Some(ACCENT_CYAN))
                            .on_hover_text("Copy all files to paste in chat or Explorer")
                            .clicked()
                    {
                        let paths: Vec<std::path::PathBuf> = state
                            .shelf_files
                            .iter()
                            .map(|f| std::path::PathBuf::from(&f.path))
                            .collect();
                        state.copy_shelf_files(&paths);
                    }
                    if bento_small_btn(ui, "+ Pin", Some(ACCENT_CYAN)).clicked() {
                        if state.shelf_files.len() < 100 {
                            state.want_pick_file = true;
                        }
                    }
                });
            });

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if state.settings.show_mascot {
                    render_companion_pod(ui, state);
                }
                let body_w = ui.available_width().max(120.0);
                let body_h = (ui.available_height() - 2.0).clamp(64.0, 92.0);
                ui.vertical(|ui| {
                    ui.set_min_width(body_w);
                    if state.shelf_files.is_empty() {
                        let (dz_r, _) = ui.allocate_exact_size(Vec2::new(body_w, body_h), Sense::hover());
                        let p = ui.painter();
                        let fill = if state.shelf_drag_hover {
                            premul_rgba(74, 216, 255, 28)
                        } else {
                            Color32::from_rgb(26, 32, 46)
                        };
                        let border = if state.shelf_drag_hover {
                            Stroke::new(1.1_f32, ACCENT_CYAN)
                        } else {
                            Stroke::new(0.9_f32, premul_rgba(154, 176, 212, 34))
                        };
                        p.rect_filled(dz_r, Rounding::same(8.5), fill);
                        p.rect_stroke(dz_r, Rounding::same(8.5), border);
                        p.text(
                            Pos2::new(dz_r.center().x, dz_r.center().y - 7.5),
                            Align2::CENTER_CENTER,
                            if state.shelf_drag_hover { "Release to drop files" } else { "Drop files here" },
                            font_semibold(fsz(11.0, state)),
                            TEXT_PRIMARY,
                        );
                        p.text(
                            Pos2::new(dz_r.center().x, dz_r.center().y + 8.5),
                            Align2::CENTER_CENTER,
                            "Copy & paste anywhere",
                            FontId::proportional(fsz(9.0, state)),
                            TEXT_MUTED,
                        );
                    } else {
                        for f in state.shelf_files.iter().take(24) {
                            if !state.shelf_thumbs.contains_key(&f.path) {
                                let pb = std::path::Path::new(&f.path);
                                let tex = sys::decode_png_thumbnail(pb, 24).map(|(w, h, rgba)| {
                                    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                                    ui.ctx().load_texture(
                                        format!("shelf_thumb_{}", f.path),
                                        img,
                                        egui::TextureOptions::LINEAR,
                                    )
                                });
                                state.shelf_thumbs.insert(f.path.clone(), tex);
                                break;
                            }
                        }

                        let mut remove_idx = None;
                        let mut copy_file_path = None;
                        let mut reveal_path = None;
                        let mut open_file = None;
                        let file_name_sz = fsz(9.6, state);
                        egui::ScrollArea::vertical().id_salt("shelf_files_scroll").max_height(body_h).show(ui, |ui| {
                            let row_inner_w = (ui.available_width() - 14.0).max(110.0);
                            for (idx, f) in state.shelf_files.iter().enumerate() {
                                let (badge_txt, badge_col) = file_type_badge(&f.name);
                                egui::Frame::none()
                                    .fill(Color32::from_rgb(26, 32, 46))
                                    .stroke(Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 30)))
                                    .rounding(Rounding::same(7.0))
                                    .inner_margin(egui::Margin::symmetric(6.0, 3.5))
                                    .show(ui, |ui| {
                                        ui.set_width(row_inner_w);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.5;
                                            if let Some(Some(tex)) = state.shelf_thumbs.get(&f.path) {
                                                ui.add(
                                                    egui::Image::new((tex.id(), Vec2::splat(18.0)))
                                                        .rounding(Rounding::same(4.0)),
                                                );
                                            } else {
                                                let (br, _) = ui.allocate_exact_size(Vec2::new(26.0, 16.0), Sense::hover());
                                                ui.painter().rect_filled(
                                                    br,
                                                    Rounding::same(4.0),
                                                    premul_rgba(badge_col.r(), badge_col.g(), badge_col.b(), 28),
                                                );
                                                ui.painter().text(
                                                    br.center(),
                                                    Align2::CENTER_CENTER,
                                                    badge_txt,
                                                    FontId::monospace(7.2),
                                                    badge_col,
                                                );
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = 2.0;
                                                if vec_icon_btn(ui, VecIcon::CloseX, 16.0, TEXT_MUTED, None, "Remove") {
                                                    remove_idx = Some(idx);
                                                }
                                                if vec_icon_btn(ui, VecIcon::OpenExt, 16.0, TEXT_MUTED, None, "Open") {
                                                    open_file = Some(f.path.clone());
                                                }
                                                if vec_icon_btn(ui, VecIcon::RevealFolder, 16.0, ACCENT_GOLD, None, "Show in Explorer") {
                                                    reveal_path = Some(f.path.clone());
                                                }
                                                if vec_icon_btn(ui, VecIcon::CopyFile, 16.0, ACCENT_CYAN, None, "Copy file") {
                                                    copy_file_path = Some(f.path.clone());
                                                }
                                                ui.add_space(3.0);
                                                let rem_w = ui.available_width().max(24.0);
                                                ui.allocate_ui_with_layout(
                                                    Vec2::new(rem_w, 18.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.set_max_width(rem_w);
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(&f.name)
                                                                    .font(font_semibold(file_name_sz))
                                                                    .color(TEXT_PRIMARY),
                                                            )
                                                            .truncate(),
                                                        );
                                                    },
                                                );
                                            });
                                        });
                                    });
                                ui.add_space(2.5);
                            }
                        });
                        if let Some(i) = remove_idx {
                            let removed = state.shelf_files.remove(i);
                            state.shelf_thumbs.remove(&removed.path);
                            state.save_shelf();
                        }
                        if let Some(p) = copy_file_path {
                            state.copy_shelf_files(&[std::path::PathBuf::from(p)]);
                        }
                        if let Some(p) = reveal_path {
                            sys::reveal_in_explorer(&p);
                        }
                        if let Some(p) = open_file {
                            sys::open_path(&p);
                        }
                    }
                });
            });
        });
    });

    // RIGHT BENTO CARD: DIRECTLY VISIBLE CLIPBOARD HISTORY
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (right_r.width() - 22.0).max(160.0);
            let min_h = (right_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 4.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(egui::RichText::new("CLIPBOARD").size(8.5).color(TEXT_SUBTLE));
                let clip_on = state.settings.clipboard;
                let toggle_lbl = if clip_on { "On" } else { "Paused" };
                if bento_small_btn(ui, toggle_lbl, if clip_on { Some(ACCENT_CYAN) } else { None })
                    .on_hover_text(if clip_on {
                        "Pause saving clipboard history"
                    } else {
                        "Resume saving clipboard history"
                    })
                    .clicked()
                {
                    state.settings.clipboard = !state.settings.clipboard;
                    state.settings.save();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if !state.clipboard_items.is_empty() && bento_small_btn(ui, "Clear", None).clicked() {
                        state.clear_clipboard();
                    }
                    if state.copied_toast_sec > 0.0 {
                        ui.label(egui::RichText::new("Copied!").font(font_semibold(9.0)).color(ACCENT_GREEN));
                    }
                });
            });

            let list_h = (ui.available_height() - 15.0).clamp(52.0, 80.0);
            if state.clipboard_items.is_empty() {
                let (er, _) = ui.allocate_exact_size(Vec2::new(min_w, list_h), Sense::hover());
                let p = ui.painter();
                p.rect_filled(er, Rounding::same(8.5), Color32::from_rgb(26, 32, 46));
                p.rect_stroke(er, Rounding::same(8.5), Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 26)));
                let empty_title = if state.settings.clipboard {
                    "Copied text appears here automatically"
                } else {
                    "Clipboard history is paused"
                };
                p.text(
                    Pos2::new(er.center().x, er.center().y - 6.5),
                    Align2::CENTER_CENTER,
                    empty_title,
                    font_semibold(fsz(9.6, state)),
                    TEXT_MUTED,
                );
                p.text(
                    Pos2::new(er.center().x, er.center().y + 7.5),
                    Align2::CENTER_CENTER,
                    if state.settings.clipboard {
                        "Click Copy on any snippet to reuse it"
                    } else {
                        "Click Paused above to resume tracking"
                    },
                    FontId::proportional(fsz(8.6, state)),
                    TEXT_SUBTLE,
                );
            } else {
                let mut to_copy = None;
                let mut delete_idx = None;
                let clip_sz = fsz(9.5, state);
                egui::ScrollArea::vertical().id_salt("shelf_clip_scroll").max_height(list_h).show(ui, |ui| {
                    let row_inner_w = (ui.available_width() - 16.0).max(110.0);
                    for (idx, item) in state.clipboard_items.iter().take(12).enumerate() {
                        let preview: String = item.replace(['\r', '\n'], " ").chars().take(96).collect();
                        egui::Frame::none()
                            .fill(Color32::from_rgb(26, 32, 46))
                            .stroke(Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 28)))
                            .rounding(Rounding::same(7.0))
                            .inner_margin(egui::Margin::symmetric(7.0, 3.0))
                            .show(ui, |ui| {
                                ui.set_width(row_inner_w);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if vec_icon_btn(ui, VecIcon::CloseX, 15.0, TEXT_MUTED, None, "Remove") {
                                        delete_idx = Some(idx);
                                    }
                                    if bento_small_btn(ui, "Copy", Some(ACCENT_CYAN)).clicked() {
                                        to_copy = Some(item.clone());
                                    }
                                    ui.add_space(3.0);
                                    let rem_w = ui.available_width().max(24.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(rem_w, 18.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.set_max_width(rem_w);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&preview)
                                                        .size(clip_sz)
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                });
                            });
                        ui.add_space(2.5);
                    }
                });
                if let Some(i) = delete_idx {
                    state.clipboard_items.remove(i);
                    state.save_clipboard();
                }
                if let Some(txt) = to_copy {
                    state.copy_to_clipboard(&txt);
                }
            }
            ui.label(
                egui::RichText::new("Stored locally only · Passwords ignored")
                    .size(fsz(7.9, state))
                    .color(TEXT_SUBTLE),
            );
        });
    });
}

// ============================================================================
// PAGE 4: TASKS & SCHEDULE (ALWAYS-BALANCED 2-CARD NEO-BENTO 616x196)
// ============================================================================
fn render_page_todo(ui: &mut Ui, state: &mut AppState) {
    let today_y = state.now.year;
    let today_m = state.now.month;
    let today_d = state.now.day;
    let ordered = state.settings.todo_ordered;

    let avail = ui.available_rect_before_wrap();
    let gap = 9.0_f32;
    let lw = (avail.width() * 0.56).max(264.0);
    let left_r = Rect::from_min_max(avail.min, Pos2::new(avail.left() + lw, avail.max.y));
    let right_r = Rect::from_min_max(Pos2::new(left_r.right() + gap, avail.top()), avail.max);

    // LEFT BENTO CARD: TASKS
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (left_r.width() - 22.0).max(180.0);
            let min_h = (left_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 3.5;

            ui.horizontal(|ui| {
                let done = state.todos.iter().filter(|t| t.done).count();
                ui.label(egui::RichText::new("TASKS").size(8.5).color(TEXT_SUBTLE));
                ui.label(
                    egui::RichText::new(format!("{}/{} done", done, state.todos.len()))
                        .font(FontId::monospace(fsz(8.4, state)))
                        .color(TEXT_MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if done > 0 && bento_small_btn(ui, "Clear done", None).clicked() {
                        state.todos.retain(|t| !t.done);
                        state.save_todos();
                    }
                });
            });

            // Clean Quick-Add row: Input + optional Clock toggle + cyan Add button
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let title_w = (ui.available_width() - 50.0).max(110.0);
                let resp = ui.add_sized(
                    Vec2::new(title_w, 21.0),
                    egui::TextEdit::singleline(&mut state.new_todo_title)
                        .font(FontId::proportional(scaled_sz(10.0)))
                        .hint_text("Add a task..."),
                );
                let clk_col = if state.todo_show_time_inputs { ACCENT_CYAN } else { TEXT_MUTED };
                if vec_icon_btn(ui, VecIcon::Clock, 21.0, clk_col, None, "Add optional start & end time") {
                    state.todo_show_time_inputs = !state.todo_show_time_inputs;
                }
                let add_clicked = vec_icon_btn(ui, VecIcon::Plus, 21.0, TEXT_PRIMARY, Some(ACCENT_CYAN), "Add task");
                if add_clicked || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    state.add_todo();
                }
            });

            if state.todo_show_time_inputs {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(egui::RichText::new("Time:").size(9.0).color(TEXT_SUBTLE));
                    ui.add_sized(
                        Vec2::new(56.0, 19.0),
                        egui::TextEdit::singleline(&mut state.new_todo_start).hint_text("09:00"),
                    );
                    ui.label(egui::RichText::new("to").size(9.0).color(TEXT_SUBTLE));
                    ui.add_sized(
                        Vec2::new(56.0, 19.0),
                        egui::TextEdit::singleline(&mut state.new_todo_end).hint_text("10:00"),
                    );
                });
            }

            let mut changed = false;
            let mut newly_done = false;
            let mut delete_id = None;
            let mut move_up_id = None;
            let mut move_down_id = None;
            let total_todos = state.todos.len();
            let scroll_h = (ui.available_height() - 1.0).clamp(46.0, 74.0);
            if state.todos.is_empty() {
                let (er, _) = ui.allocate_exact_size(Vec2::new(min_w, scroll_h), Sense::hover());
                let p = ui.painter();
                p.rect_filled(er, Rounding::same(8.0), Color32::from_rgb(26, 32, 46));
                p.rect_stroke(er, Rounding::same(8.0), Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 26)));
                p.text(
                    er.center(),
                    Align2::CENTER_CENTER,
                    "No tasks yet — type above and press Enter",
                    FontId::proportional(fsz(9.6, state)),
                    TEXT_MUTED,
                );
            } else {
                let todo_txt_sz = fsz(10.2, state);
                let todo_time_sz = fsz(8.4, state);
                egui::ScrollArea::vertical().id_salt("todo_list_scroll").max_height(scroll_h).show(ui, |ui| {
                    let row_w = (ui.available_width() - 4.0).max(140.0);
                    for (idx, item) in state.todos.iter_mut().enumerate() {
                        ui.allocate_ui_with_layout(
                            Vec2::new(row_w, 19.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                if ordered {
                                    let (br, _) = ui.allocate_exact_size(Vec2::new(15.0, 15.0), Sense::hover());
                                    ui.painter().rect_filled(
                                        br,
                                        Rounding::same(4.0),
                                        premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 30),
                                    );
                                    ui.painter().text(
                                        br.center(),
                                        Align2::CENTER_CENTER,
                                        format!("{}", idx + 1),
                                        FontId::monospace(8.5),
                                        ACCENT_CYAN,
                                    );
                                }
                                let was_done = item.done;
                                if bento_checkbox(ui, &mut item.done, ACCENT_CYAN) {
                                    changed = true;
                                    if !was_done && item.done {
                                        newly_done = true;
                                    }
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    if vec_icon_btn(ui, VecIcon::CloseX, 15.0, TEXT_MUTED, None, "Delete task") {
                                        delete_id = Some(item.id);
                                    }
                                    if ordered {
                                        if idx + 1 < total_todos
                                            && vec_icon_btn(ui, VecIcon::ChevronDown, 15.0, TEXT_MUTED, None, "Move down")
                                        {
                                            move_down_id = Some(item.id);
                                        }
                                        if idx > 0
                                            && vec_icon_btn(ui, VecIcon::ChevronUp, 15.0, TEXT_MUTED, None, "Move up")
                                        {
                                            move_up_id = Some(item.id);
                                        }
                                    }
                                    if !item.start_hhmm.is_empty() || !item.end_hhmm.is_empty() {
                                        let time_lbl = match (item.start_hhmm.is_empty(), item.end_hhmm.is_empty()) {
                                            (false, false) => format!("{}–{}", item.start_hhmm, item.end_hhmm),
                                            (false, true) => item.start_hhmm.clone(),
                                            (true, false) => format!("–{}", item.end_hhmm),
                                            (true, true) => String::new(),
                                        };
                                        ui.label(
                                            egui::RichText::new(time_lbl)
                                                .font(FontId::monospace(todo_time_sz))
                                                .color(TEXT_SUBTLE),
                                        );
                                    }
                                    ui.add_space(3.0);
                                    let rem_w = ui.available_width().max(24.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(rem_w, 19.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.set_max_width(rem_w);
                                            let mut text = egui::RichText::new(&item.title).size(todo_txt_sz);
                                            text = if item.done {
                                                text.strikethrough().color(TEXT_SUBTLE)
                                            } else {
                                                text.color(TEXT_PRIMARY)
                                            };
                                            ui.add(egui::Label::new(text).truncate());
                                        },
                                    );
                                });
                            },
                        );
                        ui.add_space(1.5);
                    }
                });
            }
            if let Some(id) = delete_id {
                state.delete_todo(id);
            }
            if changed {
                state.save_todos();
                if newly_done {
                    state.mascot.on_todo_done();
                }
            }
            if let Some(id) = move_up_id {
                state.move_todo_up(id);
            }
            if let Some(id) = move_down_id {
                state.move_todo_down(id);
            }
        });
    });

    // RIGHT BENTO CARD: ALWAYS-VISIBLE SCHEDULE / MINI CALENDAR
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (right_r.width() - 22.0).max(160.0);
            let min_h = (right_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 3.0;

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("SCHEDULE").size(8.5).color(TEXT_SUBTLE));
                ui.label(
                    egui::RichText::new(format!("{} {}", state.now.month_short(), today_y))
                        .font(font_semibold(fsz(9.5, state)))
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mode_lbl = if state.settings.calendar_week { "Week" } else { "Month" };
                    if bento_small_btn(ui, mode_lbl, None).on_hover_text("Switch Week / Month view").clicked() {
                        state.settings.calendar_week = !state.settings.calendar_week;
                        state.settings.save();
                    }
                });
            });

            if state.settings.calendar_week {
                let today_ord = crate::clock::days_from_civil(today_y, today_m, today_d);
                let wd = (today_ord + 4).rem_euclid(7);
                let offset_from_start = if state.settings.week_monday { (wd + 6) % 7 } else { wd };
                let week_start = today_ord - offset_from_start;
                let labels = if state.settings.week_monday {
                    ["M", "T", "W", "T", "F", "S", "S"]
                } else {
                    ["S", "M", "T", "W", "T", "F", "S"]
                };
                let cell_w = ((min_w - 18.0) / 7.0).clamp(22.0, 30.0);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    for i in 0..7i64 {
                        let ord = week_start + i;
                        let (y, m, d) = crate::clock::civil_from_days(ord);
                        let is_today = y == today_y && m == today_m && d == today_d;
                        let d_key = (y as u32) * 10000 + m * 100 + d;
                        let has_ics = state.ics_events.iter().any(|e| e.date_key == d_key);
                        let has_todo = is_today && state.todos.iter().any(|t| !t.done);
                        let bg = if is_today {
                            premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 34)
                        } else {
                            Color32::from_rgb(26, 32, 46)
                        };
                        let (cell, _) = ui.allocate_exact_size(Vec2::new(cell_w, 40.0), Sense::hover());
                        ui.painter().rect_filled(cell, Rounding::same(6.5), bg);
                        if is_today {
                            ui.painter().rect_stroke(cell, Rounding::same(6.5), Stroke::new(1.0, ACCENT_CYAN));
                        }
                        ui.painter().text(
                            Pos2::new(cell.center().x, cell.top() + 9.5),
                            Align2::CENTER_CENTER,
                            labels[i as usize],
                            FontId::proportional(8.0),
                            TEXT_SUBTLE,
                        );
                        ui.painter().text(
                            Pos2::new(cell.center().x, cell.center().y + 2.0),
                            Align2::CENTER_CENTER,
                            format!("{}", d),
                            FontId::monospace(fsz(9.6, state)),
                            if is_today { ACCENT_CYAN } else { TEXT_PRIMARY },
                        );
                        if has_ics || has_todo {
                            let dot_col = if has_ics { ACCENT_CYAN } else { ACCENT_GOLD };
                            ui.painter().circle_filled(Pos2::new(cell.center().x, cell.bottom() - 5.0), 2.0, dot_col);
                        }
                    }
                });
            } else {
                let headers = if state.settings.week_monday {
                    ["M", "T", "W", "T", "F", "S", "S"]
                } else {
                    ["S", "M", "T", "W", "T", "F", "S"]
                };
                let dim = days_in_month(today_y, today_m);
                let first_wd = (crate::clock::days_from_civil(today_y, today_m, 1) + 4).rem_euclid(7) as u32;
                let lead = if state.settings.week_monday { (first_wd + 6) % 7 } else { first_wd };
                let rows = ((lead + dim + 6) / 7).max(5) as usize;
                let cal_h = (ui.available_height() - 2.0).clamp(70.0, 94.0);
                let (cal_r, _) = ui.allocate_exact_size(Vec2::new(min_w, cal_h), Sense::hover());
                let p = ui.painter();
                let col_w = cal_r.width() / 7.0;
                let header_h = 13.0_f32;
                let row_h = ((cal_r.height() - header_h) / rows as f32).max(11.0);
                for (ci, h) in headers.iter().enumerate() {
                    p.text(
                        Pos2::new(cal_r.left() + (ci as f32 + 0.5) * col_w, cal_r.top() + header_h * 0.5),
                        Align2::CENTER_CENTER,
                        *h,
                        FontId::proportional(8.2),
                        TEXT_SUBTLE,
                    );
                }
                for d in 1..=dim {
                    let slot = (lead + d - 1) as usize;
                    let r_i = slot / 7;
                    let c_i = slot % 7;
                    let cx = cal_r.left() + (c_i as f32 + 0.5) * col_w;
                    let cy = cal_r.top() + header_h + (r_i as f32 + 0.5) * row_h;
                    let is_today = d == today_d;
                    let d_key = (today_y as u32) * 10000 + today_m * 100 + d;
                    let has_ics = state.ics_events.iter().any(|e| e.date_key == d_key);
                    if is_today {
                        let pill = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(20.0, (row_h - 1.0).clamp(11.0, 15.0)));
                        p.rect_filled(pill, Rounding::same(4.5), ACCENT_CYAN);
                    }
                    let txt_col = if is_today {
                        Color32::from_rgb(12, 16, 24)
                    } else if has_ics {
                        ACCENT_CYAN
                    } else {
                        TEXT_PRIMARY
                    };
                    p.text(
                        Pos2::new(cx, cy),
                        Align2::CENTER_CENTER,
                        d.to_string(),
                        if is_today || has_ics { font_semibold(fsz(8.8, state)) } else { FontId::proportional(fsz(8.8, state)) },
                        txt_col,
                    );
                }
            }
        });
    });
}

// ============================================================================
// PAGE 5: WORLDWIDE PRAYER TIMES (CALM NEO-BENTO 616x196)
// ============================================================================
fn render_page_prayer(ui: &mut Ui, state: &mut AppState) {
    let city = PRAYER_CITIES[state.settings.prayer_city as usize % PRAYER_CITIES.len()];
    let method = PRAYER_METHODS[state.settings.prayer_method as usize % PRAYER_METHODS.len()];
    let (next_name, next_time, in_str) = state.next_prayer_summary();
    let loc_label = if state.settings.prayer_location == 1 {
        format!(
            "{:.2}, {:.2} (UTC{:+.1})",
            state.settings.custom_lat_x100 as f32 / 100.0,
            state.settings.custom_lon_x100 as f32 / 100.0,
            state.settings.custom_tz_x10 as f32 / 10.0
        )
    } else {
        city.name.to_string()
    };

    let avail = ui.available_rect_before_wrap();
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(avail), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (avail.width() - 22.0).max(260.0);
            let min_h = (avail.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 4.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if state.settings.show_mascot {
                    render_companion_pod(ui, state);
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.5;
                    ui.label(egui::RichText::new("PRAYER TIMES").size(8.5).color(TEXT_SUBTLE));
                    ui.label(
                        egui::RichText::new(format!("Next: {} {} ({})", next_name, next_time, in_str))
                            .font(font_semibold(fsz(12.6, state)))
                            .color(ACCENT_GREEN),
                    );
                    ui.label(egui::RichText::new(format!("{} · {}", loc_label, method.name)).size(fsz(9.4, state)).color(TEXT_MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if bento_small_btn(ui, "Method", None).on_hover_text("Switch calculation method").clicked() {
                        state.settings.prayer_method = (state.settings.prayer_method + 1) % PRAYER_METHODS.len() as u32;
                        state.refresh_prayer();
                        state.settings.save();
                    }
                    if state.settings.prayer_location == 0
                        && bento_small_btn(ui, "City", Some(ACCENT_GREEN)).on_hover_text("Switch Indonesian city").clicked()
                    {
                        state.settings.prayer_city = (state.settings.prayer_city + 1) % PRAYER_CITIES.len() as u32;
                        state.refresh_prayer();
                        state.settings.save();
                    }
                });
            });

            ui.add_space(2.0);
            let now_min = state.now.minutes_of_day();
            let row_w = ui.available_width().max(260.0);
            let row_h = (ui.available_height() - 1.0).clamp(44.0, 56.0);
            let (row_r, _) = ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::hover());
            let gap = 7.0_f32;
            let cell_w = ((row_r.width() - gap * 4.0) / 5.0).max(48.0);
            for i in 0..5 {
                let pm = state.prayer_schedule.minutes[i];
                let is_next = i == state.prayer_schedule.next_index;
                let passed = !is_next && now_min > pm;
                let cell = Rect::from_min_size(
                    Pos2::new(row_r.left() + i as f32 * (cell_w + gap), row_r.top()),
                    Vec2::new(cell_w, row_r.height()),
                );
                let bg = if is_next {
                    premul_rgba(62, 217, 142, 30)
                } else {
                    Color32::from_rgb(26, 32, 46)
                };
                let stroke = if is_next {
                    Stroke::new(1.1_f32, ACCENT_GREEN)
                } else {
                    Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 30))
                };
                let name_col = if is_next {
                    ACCENT_GREEN
                } else if passed {
                    premul_rgba(142, 155, 181, 130)
                } else {
                    TEXT_MUTED
                };
                let time_col = if passed {
                    premul_rgba(244, 247, 252, 136)
                } else {
                    TEXT_PRIMARY
                };
                let p = ui.painter();
                p.rect_filled(cell, Rounding::same(8.5), bg);
                p.rect_stroke(cell, Rounding::same(8.5), stroke);
                p.text(
                    Pos2::new(cell.center().x, cell.center().y - 9.0),
                    Align2::CENTER_CENTER,
                    PRAYER_NAMES[i],
                    if is_next { font_semibold(fsz(9.4, state)) } else { FontId::proportional(fsz(9.2, state)) },
                    name_col,
                );
                p.text(
                    Pos2::new(cell.center().x, cell.center().y + 8.5),
                    Align2::CENTER_CENTER,
                    format_hhmm(pm),
                    FontId::monospace(fsz(12.2, state)),
                    time_col,
                );
            }
        });
    });
}

// ============================================================================
// PAGE 6: TODAY SUMMARY & UPCOMING (2-CARD NEO-BENTO 616x196)
// ============================================================================
fn render_page_today(ui: &mut Ui, state: &mut AppState) {
    let water_pct = (state.water.progress() * 100.0).round() as u32;
    let done_tasks = state.todos.iter().filter(|t| t.done).count();
    let total_tasks = state.todos.len();
    let (next_prayer, next_prayer_time, _) = state.next_prayer_summary();

    let avail = ui.available_rect_before_wrap();
    let gap = 9.0_f32;
    let lw = (avail.width() * 0.53).max(252.0);
    let left_r = Rect::from_min_max(avail.min, Pos2::new(avail.left() + lw, avail.max.y));
    let right_r = Rect::from_min_max(Pos2::new(left_r.right() + gap, avail.top()), avail.max);

    // LEFT BENTO CARD: TODAY SUMMARY (Companion Pod + 2x2 clickable metric tiles)
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (left_r.width() - 22.0).max(180.0);
            let min_h = (left_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 5.0;

            ui.label(egui::RichText::new("TODAY SUMMARY").size(8.5).color(TEXT_SUBTLE));
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                if state.settings.show_mascot {
                    render_companion_pod(ui, state);
                }
                let grid_w = ui.available_width().max(140.0);
                let grid_h = (ui.available_height() - 2.0).clamp(74.0, 94.0);
                let cell_gap = 6.0_f32;
                let cw = ((grid_w - cell_gap) * 0.5).max(66.0);
                let ch = ((grid_h - cell_gap) * 0.5).max(34.0);
                let metrics = [
                    ("Focus", format!("{} today", state.focus_sessions_today), ACCENT_CORAL, PageId::Pomodoro),
                    ("Water", format!("{}%", water_pct), ACCENT_CYAN, PageId::Water),
                    ("Tasks", format!("{}/{} done", done_tasks, total_tasks), ACCENT_GOLD, PageId::Todo),
                    (next_prayer, next_prayer_time.clone(), ACCENT_GREEN, PageId::Prayer),
                ];
                let mut jump_to: Option<PageId> = None;
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = cell_gap;
                    for row in 0..2 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = cell_gap;
                            for col_i in 0..2 {
                                let (title, val, dot_col, target) = &metrics[row * 2 + col_i];
                                let (tr, resp) = ui.allocate_exact_size(Vec2::new(cw, ch), Sense::click());
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let p = ui.painter();
                                let bg = if resp.hovered() {
                                    CARD_ELEVATED
                                } else {
                                    Color32::from_rgb(26, 32, 46)
                                };
                                let border = if resp.hovered() {
                                    Stroke::new(0.9_f32, premul_rgba(dot_col.r(), dot_col.g(), dot_col.b(), 125))
                                } else {
                                    Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 30))
                                };
                                p.rect_filled(tr, Rounding::same(7.5), bg);
                                p.rect_stroke(tr, Rounding::same(7.5), border);
                                p.circle_filled(Pos2::new(tr.left() + 9.0, tr.top() + 11.0), 2.8, *dot_col);
                                p.text(
                                    Pos2::new(tr.left() + 16.0, tr.top() + 11.0),
                                    Align2::LEFT_CENTER,
                                    *title,
                                    FontId::proportional(fsz(8.8, state)),
                                    TEXT_MUTED,
                                );
                                p.text(
                                    Pos2::new(tr.left() + 9.0, tr.bottom() - 11.5),
                                    Align2::LEFT_CENTER,
                                    val,
                                    font_semibold(fsz(10.8, state)),
                                    TEXT_PRIMARY,
                                );
                                if resp.on_hover_text(format!("Open {}", target.label())).clicked() {
                                    jump_to = Some(*target);
                                }
                            }
                        });
                    }
                });
                if let Some(pg) = jump_to {
                    state.switch_page(pg);
                }
            });
        });
    });

    // RIGHT BENTO CARD: UPCOMING EVENTS, TIMED TASKS & ALERTS
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_r), |ui| {
        bento_card_frame(state, None).show(ui, |ui| {
            let min_w = (right_r.width() - 22.0).max(160.0);
            let min_h = (right_r.height() - 19.0).max(110.0);
            ui.set_min_size(Vec2::new(min_w, min_h));
            ui.spacing_mut().item_spacing.y = 4.0;

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("UPCOMING").size(8.5).color(TEXT_SUBTLE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !state.notifications.is_empty() && bento_small_btn(ui, "Clear", None).clicked() {
                        state.notifications.clear();
                    }
                });
            });

            let today_key = state.now.day_key();
            let today_ics: Vec<_> = state
                .ics_events
                .iter()
                .filter(|e| e.date_key == today_key)
                .cloned()
                .collect();
            let timed_tasks: Vec<_> = state
                .todos
                .iter()
                .filter(|t| !t.done && !t.start_hhmm.is_empty())
                .cloned()
                .collect();

            let list_h = (ui.available_height() - 2.0).clamp(64.0, 94.0);
            if state.notifications.is_empty() && today_ics.is_empty() && timed_tasks.is_empty() {
                let (er, _) = ui.allocate_exact_size(Vec2::new(min_w, list_h), Sense::hover());
                let p = ui.painter();
                p.rect_filled(er, Rounding::same(8.5), Color32::from_rgb(26, 32, 46));
                p.rect_stroke(er, Rounding::same(8.5), Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 26)));
                p.text(
                    Pos2::new(er.center().x, er.center().y - 7.0),
                    Align2::CENTER_CENTER,
                    "All caught up",
                    font_semibold(fsz(10.6, state)),
                    TEXT_PRIMARY,
                );
                p.text(
                    Pos2::new(er.center().x, er.center().y + 8.0),
                    Align2::CENTER_CENTER,
                    "Tasks, events, and alerts appear here",
                    FontId::proportional(fsz(8.8, state)),
                    TEXT_SUBTLE,
                );
            } else {
                let mut dismiss_idx = None;
                let item_sz = fsz(9.8, state);
                let time_sz = fsz(8.4, state);
                let body_sz = fsz(9.0, state);
                egui::ScrollArea::vertical().id_salt("today_upcoming_scroll").max_height(list_h).show(ui, |ui| {
                    let row_inner_w = (ui.available_width() - 16.0).max(110.0);
                    for ev in &today_ics {
                        egui::Frame::none()
                            .fill(Color32::from_rgb(26, 32, 46))
                            .stroke(Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 28)))
                            .rounding(Rounding::same(7.0))
                            .inner_margin(egui::Margin::symmetric(7.0, 3.5))
                            .show(ui, |ui| {
                                ui.set_width(row_inner_w);
                                ui.horizontal(|ui| {
                                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                    ui.painter().circle_filled(dr.center(), 2.6, ACCENT_CYAN);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let t = if ev.start_hhmm.is_empty() { "All day" } else { &ev.start_hhmm };
                                        ui.label(egui::RichText::new(t).font(FontId::monospace(time_sz)).color(TEXT_SUBTLE));
                                        ui.add_space(4.0);
                                        let rem_w = ui.available_width().max(24.0);
                                        ui.allocate_ui_with_layout(Vec2::new(rem_w, 16.0), Layout::left_to_right(Align::Center), |ui| {
                                            ui.set_max_width(rem_w);
                                            ui.add(egui::Label::new(egui::RichText::new(&ev.summary).font(font_semibold(item_sz)).color(TEXT_PRIMARY)).truncate());
                                        });
                                    });
                                });
                            });
                        ui.add_space(2.5);
                    }
                    for task in &timed_tasks {
                        egui::Frame::none()
                            .fill(Color32::from_rgb(26, 32, 46))
                            .stroke(Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 28)))
                            .rounding(Rounding::same(7.0))
                            .inner_margin(egui::Margin::symmetric(7.0, 3.5))
                            .show(ui, |ui| {
                                ui.set_width(row_inner_w);
                                ui.horizontal(|ui| {
                                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                    ui.painter().circle_filled(dr.center(), 2.6, ACCENT_GOLD);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(egui::RichText::new(&task.start_hhmm).font(FontId::monospace(time_sz)).color(TEXT_SUBTLE));
                                        ui.add_space(4.0);
                                        let rem_w = ui.available_width().max(24.0);
                                        ui.allocate_ui_with_layout(Vec2::new(rem_w, 16.0), Layout::left_to_right(Align::Center), |ui| {
                                            ui.set_max_width(rem_w);
                                            ui.add(egui::Label::new(egui::RichText::new(&task.title).size(item_sz).color(TEXT_PRIMARY)).truncate());
                                        });
                                    });
                                });
                            });
                        ui.add_space(2.5);
                    }
                    for (idx, n) in state.notifications.iter().enumerate() {
                        let col = Color32::from_rgb(n.accent[0], n.accent[1], n.accent[2]);
                        egui::Frame::none()
                            .fill(Color32::from_rgb(26, 32, 46))
                            .stroke(Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 28)))
                            .rounding(Rounding::same(7.0))
                            .inner_margin(egui::Margin::symmetric(7.0, 3.5))
                            .show(ui, |ui| {
                                ui.set_width(row_inner_w);
                                ui.horizontal(|ui| {
                                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                    ui.painter().circle_filled(dr.center(), 2.6, col);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if vec_icon_btn(ui, VecIcon::CloseX, 14.0, TEXT_MUTED, None, "Dismiss") {
                                            dismiss_idx = Some(idx);
                                        }
                                        ui.label(egui::RichText::new(&n.time_label).font(FontId::monospace(time_sz)).color(TEXT_SUBTLE));
                                        ui.add_space(4.0);
                                        let rem_w = ui.available_width().max(24.0);
                                        ui.allocate_ui_with_layout(Vec2::new(rem_w, 16.0), Layout::left_to_right(Align::Center), |ui| {
                                            ui.set_max_width(rem_w);
                                            ui.add(egui::Label::new(egui::RichText::new(&n.title).font(font_semibold(item_sz)).color(TEXT_PRIMARY)).truncate());
                                        });
                                    });
                                });
                                if state.settings.notification_preview {
                                    ui.add(egui::Label::new(egui::RichText::new(&n.body).size(body_sz).color(TEXT_MUTED)).truncate());
                                }
                            });
                        ui.add_space(2.5);
                    }
                });
                if let Some(i) = dismiss_idx {
                    state.notifications.remove(i);
                }
            }
        });
    });
}

// ============================================================================
// PAGE 7: DUAL INTERACTIVE WIDGETS (CALM NEO-BENTO 616x196)
// ============================================================================
fn render_page_widgets(ui: &mut Ui, state: &mut AppState) {
    let left_kind = WidgetKind::from_u32(state.settings.widget_left);
    let right_kind = WidgetKind::from_u32(state.settings.widget_right);
    let avail = ui.available_rect_before_wrap();
    let gap = 9.0_f32;
    let lw = ((avail.width() - gap) * 0.5).max(180.0);
    let left_r = Rect::from_min_max(avail.min, Pos2::new(avail.left() + lw, avail.max.y));
    let right_r = Rect::from_min_max(Pos2::new(left_r.right() + gap, avail.top()), avail.max);

    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left_r), |ui| {
        render_widget_card(ui, left_kind, state, true, left_r);
    });
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right_r), |ui| {
        render_widget_card(ui, right_kind, state, false, right_r);
    });
}

fn render_widget_card(ui: &mut Ui, kind: WidgetKind, state: &mut AppState, is_left: bool, card_rect: Rect) {
    bento_card_frame(state, None).show(ui, |ui| {
        let min_w = (card_rect.width() - 22.0).max(160.0);
        let min_h = (card_rect.height() - 19.0).max(110.0);
        ui.set_min_size(Vec2::new(min_w, min_h));
        ui.spacing_mut().item_spacing.y = 4.0;

        ui.horizontal(|ui| {
            let title_lbl = if kind == WidgetKind::Battery && !state.battery.has_battery {
                "PC VITALS".to_string()
            } else {
                kind.label().to_uppercase()
            };
            ui.label(egui::RichText::new(title_lbl).size(8.5).color(TEXT_SUBTLE));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if bento_small_btn(ui, "Switch", None).on_hover_text("Change this widget").clicked() {
                    if is_left {
                        state.settings.widget_left = (state.settings.widget_left + 1) % 8;
                    } else {
                        state.settings.widget_right = (state.settings.widget_right + 1) % 8;
                    }
                    state.settings.save();
                }
            });
        });

        ui.add_space(4.0);
        let bar_w = ui.available_width().max(110.0);
        match kind {
            WidgetKind::ThisWeek => {
                let pending = state.todos.iter().filter(|t| !t.done).count();
                if ui
                    .add(
                        egui::Label::new(
                            egui::RichText::new(format!("{} tasks remaining", pending))
                                .font(font_semibold(fsz(13.2, state)))
                                .color(TEXT_PRIMARY),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_text("Open Tasks")
                    .clicked()
                {
                    state.switch_page(PageId::Todo);
                }
                ui.add_space(6.0);
                let (days, today_idx) = if state.settings.week_monday {
                    (["M", "T", "W", "T", "F", "S", "S"], (state.now.weekday + 6) % 7)
                } else {
                    (["S", "M", "T", "W", "T", "F", "S"], state.now.weekday % 7)
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.5;
                    for (i, d) in days.iter().enumerate() {
                        let is_today = i as u32 == today_idx;
                        egui::Frame::none()
                            .fill(if is_today { ACCENT_CYAN } else { Color32::from_rgb(26, 32, 46) })
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(6.5, 3.0))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(*d)
                                        .font(font_semibold(fsz(9.4, state)))
                                        .color(if is_today { Color32::from_rgb(12, 16, 24) } else { TEXT_MUTED }),
                                );
                            });
                    }
                });
            }
            WidgetKind::NextPrayer => {
                let (name, hhmm, in_str) = state.next_prayer_summary();
                let loc_label = if state.settings.prayer_location == 1 {
                    format!(
                        "{:.2}, {:.2} (UTC{:+.1})",
                        state.settings.custom_lat_x100 as f32 / 100.0,
                        state.settings.custom_lon_x100 as f32 / 100.0,
                        state.settings.custom_tz_x10 as f32 / 10.0
                    )
                } else {
                    PRAYER_CITIES[state.settings.prayer_city as usize % PRAYER_CITIES.len()]
                        .name
                        .to_string()
                };
                if ui
                    .add(
                        egui::Label::new(egui::RichText::new(name).font(font_semibold(fsz(12.2, state))).color(ACCENT_GREEN))
                            .sense(Sense::click()),
                    )
                    .on_hover_text("Open Prayer times")
                    .clicked()
                {
                    state.switch_page(PageId::Prayer);
                }
                ui.label(egui::RichText::new(hhmm).font(FontId::monospace(fsz(19.5, state))).color(TEXT_PRIMARY));
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("{} · {}", in_str, loc_label))
                            .size(fsz(9.6, state))
                            .color(TEXT_MUTED),
                    )
                    .truncate(),
                );
            }
            WidgetKind::Water => {
                let pct = (state.water.progress() * 100.0).round() as u32;
                let sip = state.water.sip_ml;
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(format!("{} ml", state.water.taken_ml))
                                    .font(font_semibold(fsz(15.0, state)))
                                    .color(ACCENT_CYAN),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_text("Open Water tracker")
                        .clicked()
                    {
                        state.switch_page(PageId::Water);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let lbl = format!("+{}ml", sip);
                        if bento_small_btn(ui, &lbl, Some(ACCENT_CYAN)).clicked() {
                            state.drink_water(sip);
                        }
                    });
                });
                ui.label(egui::RichText::new(format!("{}% of {} ml goal", pct, state.water.goal_ml)).size(fsz(9.8, state)).color(TEXT_MUTED));
                ui.add_space(4.0);
                bento_thin_bar(ui, state.water.progress(), ACCENT_CYAN, bar_w);
            }
            WidgetKind::FocusToday => {
                let best = state.focus_last_7_days.iter().copied().max().unwrap_or(1).max(1);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(format!("{} session(s)", state.focus_sessions_today))
                                    .font(font_semibold(fsz(14.0, state)))
                                    .color(ACCENT_CORAL),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_text("Open Focus Timer")
                        .clicked()
                    {
                        state.switch_page(PageId::Pomodoro);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let lbl = if state.pomo_running { "Pause" } else { "Start" };
                        if bento_small_btn(ui, lbl, Some(ACCENT_CORAL)).clicked() {
                            state.pomo_running = !state.pomo_running;
                            state.trigger_bounce();
                        }
                    });
                });
                ui.label(egui::RichText::new(format!("Best day: {} sessions", best)).size(fsz(9.8, state)).color(TEXT_MUTED));
            }
            WidgetKind::WorldClock => {
                let (c1, t1) = city_time(state.settings.widget_city1 as usize);
                let (c2, t2) = city_time(state.settings.widget_city2 as usize);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(c1).size(fsz(11.0, state)).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("{:02}:{:02}", t1.hour, t1.minute)).font(FontId::monospace(fsz(14.0, state))).color(TEXT_PRIMARY));
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(c2).size(fsz(11.0, state)).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("{:02}:{:02}", t2.hour, t2.minute)).font(FontId::monospace(fsz(14.0, state))).color(TEXT_PRIMARY));
                    });
                });
            }
            WidgetKind::Battery => {
                if state.battery.has_battery {
                    let col = if state.battery.charging {
                        ACCENT_GREEN
                    } else if state.battery.percent <= 20 {
                        ACCENT_CORAL
                    } else {
                        ACCENT_CYAN
                    };
                    ui.label(egui::RichText::new(format!("{}%", state.battery.percent)).font(FontId::monospace(fsz(19.5, state))).color(col));
                    let sub = if state.battery.charging {
                        if state.battery.percent >= 100 { "Fully charged" } else { "Charging" }
                    } else {
                        "On battery"
                    };
                    ui.label(egui::RichText::new(sub).size(fsz(10.0, state)).color(TEXT_MUTED));
                } else {
                    let cpu = state.pc_telemetry.cpu_percent.round() as u32;
                    let ram_pct = state.pc_telemetry.ram_percent;
                    let col = if cpu >= 80 || ram_pct >= 85 {
                        ACCENT_CORAL
                    } else if cpu >= 55 || ram_pct >= 70 {
                        ACCENT_GOLD
                    } else {
                        ACCENT_GREEN
                    };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("CPU {}%", cpu)).font(font_semibold(fsz(14.8, state))).color(col));
                        ui.label(
                            egui::RichText::new(format!(
                                "· {:.1}/{:.0} GB",
                                state.pc_telemetry.ram_used_gb,
                                state.pc_telemetry.ram_total_gb.max(1.0)
                            ))
                            .font(FontId::monospace(fsz(9.5, state)))
                            .color(TEXT_MUTED),
                        );
                    });
                    ui.add_space(4.0);
                    bento_thin_bar(ui, (ram_pct as f32 / 100.0).clamp(0.0, 1.0), ACCENT_CYAN, bar_w);
                    ui.add_space(2.0);
                    let up_h = state.pc_telemetry.uptime_mins / 60;
                    let up_m = state.pc_telemetry.uptime_mins % 60;
                    ui.label(egui::RichText::new(format!("Up {}h {:02}m · RAM {}%", up_h, up_m, ram_pct)).font(FontId::monospace(fsz(9.0, state))).color(TEXT_SUBTLE));
                }
            }
            WidgetKind::Moon => {
                let moon = compute_moon_phase();
                ui.label(egui::RichText::new(moon.phase_name).font(font_semibold(fsz(13.0, state))).color(TEXT_PRIMARY));
                ui.label(egui::RichText::new(format!("{}% lit · Full in {}d", moon.lit_percent, moon.days_to_full)).size(fsz(9.8, state)).color(ACCENT_GOLD));
            }
            WidgetKind::Countdown => {
                let (ev_name, days, approx) = compute_countdown(state.settings.widget_event as usize, state.now);
                ui.label(egui::RichText::new(ev_name).font(font_semibold(fsz(12.2, state))).color(TEXT_PRIMARY));
                ui.label(egui::RichText::new(format!("{} days", days)).font(FontId::monospace(fsz(18.5, state))).color(ACCENT_GOLD));
                if approx {
                    ui.label(egui::RichText::new("Estimated date").size(fsz(9.2, state)).color(TEXT_SUBTLE));
                }
            }
        }
    });
}

// ============================================================================
// QUICK ASK (MATH & CURRENCY) + TRANSLATE (NEO-BENTO)
// ============================================================================
fn draw_sparkle_glyph(p: &Painter, c: Pos2, col: Color32) {
    let r = 5.0_f32;
    let k = 1.45_f32;
    let pts = vec![
        Pos2::new(c.x, c.y - r),
        Pos2::new(c.x + k, c.y - k),
        Pos2::new(c.x + r, c.y),
        Pos2::new(c.x + k, c.y + k),
        Pos2::new(c.x, c.y + r),
        Pos2::new(c.x - k, c.y + k),
        Pos2::new(c.x - r, c.y),
        Pos2::new(c.x - k, c.y - k),
        Pos2::new(c.x, c.y - r),
    ];
    p.add(Shape::line(pts, Stroke::new(1.25_f32, col)));
}

fn render_ask_panel(ui: &mut Ui, state: &mut AppState) {
    if state.ocr_result_open && !state.ocr_last_text.is_empty() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            let c = ir.center();
            let st = Stroke::new(1.25_f32, ACCENT_CYAN);
            let d = 5.0_f32;
            let l = 2.2_f32;
            let p = ui.painter();
            p.line_segment([Pos2::new(c.x - d, c.y - d + l), Pos2::new(c.x - d, c.y - d)], st);
            p.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x - d + l, c.y - d)], st);
            p.line_segment([Pos2::new(c.x + d - l, c.y - d), Pos2::new(c.x + d, c.y - d)], st);
            p.line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x + d, c.y - d + l)], st);
            p.line_segment([Pos2::new(c.x - d, c.y + d - l), Pos2::new(c.x - d, c.y + d)], st);
            p.line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x - d + l, c.y + d)], st);
            p.line_segment([Pos2::new(c.x + d - l, c.y + d), Pos2::new(c.x + d, c.y + d)], st);
            p.line_segment([Pos2::new(c.x + d, c.y + d), Pos2::new(c.x + d, c.y + d - l)], st);
            ui.label(egui::RichText::new("Smart OCR · Extracted Text").font(font_semibold(fsz(12.0, state))).color(TEXT_PRIMARY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if vec_icon_btn(ui, VecIcon::CloseX, 18.0, TEXT_MUTED, None, "Close") {
                    state.ocr_result_open = false;
                    state.mode = NotchMode::Expanded;
                }
                if bento_small_btn(ui, "Ask AI", Some(ACCENT_CYAN)).clicked() {
                    state.open_ocr_in_ask();
                    state.ask_request_focus = true;
                }
                if bento_small_btn(ui, "Copy", None).clicked() {
                    let t = state.ocr_last_text.clone();
                    state.copy_to_clipboard(&t);
                }
                let gap_r = ui.available_rect_before_wrap().shrink2(Vec2::new(2.0, 0.0));
                if gap_r.width() >= 10.0 {
                    let dr = ui.interact(gap_r, ui.id().with("ocr_hdr_drag"), Sense::drag());
                    if dr.drag_started() {
                        state.want_drag = true;
                    }
                }
            });
        });
        ui.add_space(6.0);
        bento_card_frame(state, Some([74, 216, 255])).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let scroll_h = ui.available_height().clamp(80.0, 154.0);
            egui::ScrollArea::vertical().id_salt("ocr_text_scroll").max_height(scroll_h).show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&state.ocr_last_text)
                            .size(fsz(11.2, state))
                            .color(TEXT_PRIMARY),
                    )
                    .wrap(),
                );
            });
        });
        return;
    }

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        draw_sparkle_glyph(ui.painter(), ir.center(), ACCENT_CYAN);
        ui.label(egui::RichText::new("Quick Ask").font(font_semibold(fsz(12.2, state))).color(TEXT_PRIMARY));
        ui.label(egui::RichText::new("AI, Math & Currency").size(fsz(10.0, state)).color(TEXT_SUBTLE));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if vec_icon_btn(ui, VecIcon::CloseX, 18.0, TEXT_MUTED, None, "Close") {
                state.mode = NotchMode::Expanded;
            }
            let gap_r = ui.available_rect_before_wrap().shrink2(Vec2::new(2.0, 0.0));
            if gap_r.width() >= 10.0 {
                let dr = ui.interact(gap_r, ui.id().with("ask_hdr_drag"), Sense::drag());
                if dr.drag_started() {
                    state.want_drag = true;
                }
            }
        });
    });
    ui.add_space(5.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let resp = ui.add_sized(
            Vec2::new((ui.available_width() - 56.0).max(120.0), 25.0),
            egui::TextEdit::singleline(&mut state.ask_input)
                .font(FontId::proportional(scaled_sz(11.0)))
                .hint_text("Type math, currency (100 usd to idr), or ask anything..."),
        );
        if state.ask_request_focus {
            state.ask_request_focus = false;
            resp.request_focus();
        }
        if resp.changed() {
            state.update_ask();
        }
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ask_btn = egui::Button::new(
            egui::RichText::new(if state.ai_busy { "..." } else { "Ask" })
                .font(font_semibold(fsz(10.5, state)))
                .color(Color32::from_rgb(12, 16, 24)),
        )
        .fill(ACCENT_CYAN)
        .rounding(Rounding::same(7.0))
        .min_size(Vec2::new(48.0, 25.0));
        let btn_resp = ui.add(ask_btn);
        if btn_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if btn_resp.clicked() || enter {
            state.submit_ask_query();
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.5;
        for &chip in &["100 usd to idr =", "25 c to f =", "10 km to mi =", "2 gb to mb ="] {
            if bento_small_btn(ui, chip, None).clicked() {
                state.ask_input = chip.to_string();
                state.update_ask();
            }
        }
    });
    ui.add_space(5.0);
    if state.ai_busy {
        bento_card_frame(state, Some([74, 216, 255])).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (dr, _) = ui.allocate_exact_size(Vec2::new(36.0, 14.0), Sense::hover());
                for k in 0..3 {
                    let ph = state.anim_time * 5.2 - k as f32 * 0.7;
                    let lift = (ph.sin() * 0.5 + 0.5) * 3.5;
                    let a = (110.0 + 145.0 * (ph.sin() * 0.5 + 0.5)) as u8;
                    ui.painter().circle_filled(
                        Pos2::new(dr.left() + 6.0 + k as f32 * 10.0, dr.center().y - lift + 1.5),
                        2.8,
                        premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), a),
                    );
                }
                ui.label(egui::RichText::new("Asking Gemini AI...").size(fsz(10.8, state)).color(TEXT_MUTED));
            });
        });
    } else if let Some(res) = state.ask_result.clone() {
        let is_long = res.headline.len() > 54 || res.headline.contains('\n');
        bento_card_frame(state, None).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&res.detail).size(fsz(9.2, state)).color(ACCENT_CYAN));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if bento_small_btn(ui, "Copy", None).clicked() {
                        state.copy_to_clipboard(&res.headline);
                    }
                });
            });
            ui.add_space(3.0);
            if is_long {
                let scroll_h = ui.available_height().clamp(52.0, 102.0);
                egui::ScrollArea::vertical().id_salt("ask_res_scroll").max_height(scroll_h).show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&res.headline)
                                .size(fsz(11.4, state))
                                .color(TEXT_PRIMARY),
                        )
                        .wrap(),
                    );
                });
            } else {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&res.headline)
                            .font(font_semibold(fsz(13.2, state)))
                            .color(TEXT_PRIMARY),
                    )
                    .wrap(),
                );
            }
        });
    } else {
        bento_card_frame(state, None).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new("Offline currency rates · Add a free Gemini key in Settings for AI answers")
                    .size(fsz(9.4, state))
                    .color(TEXT_MUTED),
            );
        });
    }
}

// ============================================================================
// COMPACT HUD PILL (NEO-BENTO)
// ============================================================================
fn draw_hud_pill(
    painter: &Painter,
    rect: Rect,
    hud: &crate::state::HudOverlay,
    state: &AppState,
    draw_card_frame: bool,
) {
    let accent = Color32::from_rgb(hud.accent[0], hud.accent[1], hud.accent[2]);
    if draw_card_frame {
        painter.rect_filled(rect, Rounding::same(11.0), bento_card_fill(state));
        painter.rect_stroke(rect, Rounding::same(11.0), Stroke::new(1.0_f32, premul_rgba(148, 172, 208, 56)));
    }
    let cp = painter.with_clip_rect(rect.shrink(3.0));
    let dot_c = Pos2::new(rect.left() + 15.0, rect.center().y);
    cp.circle_filled(dot_c, 7.2, premul_rgba(accent.r(), accent.g(), accent.b(), 44));
    cp.circle_filled(dot_c, 4.2, accent);
    let scale = state.settings.text_scale_factor();
    let max_text_cols = (((rect.width() - 42.0) / (6.3 * scale)).max(14.0)) as usize;
    let compact = rect.height() < 44.0;
    if let Some(level) = hud.level {
        let t = truncate_visual(&hud.title, max_text_cols.saturating_sub(6).max(10));
        let title_y = if compact { rect.center().y - 6.5 } else { rect.center().y - 9.0 };
        let bar_top = if compact { rect.center().y + 5.5 } else { rect.center().y + 8.5 };
        cp.text(
            Pos2::new(rect.left() + 28.0, title_y),
            Align2::LEFT_CENTER,
            t,
            font_semibold(fsz(11.4, state)),
            TEXT_PRIMARY,
        );
        cp.text(
            Pos2::new(rect.right() - 13.0, title_y),
            Align2::RIGHT_CENTER,
            format!("{}%", (level * 100.0).round() as u32),
            FontId::monospace(fsz(10.8, state)),
            accent,
        );
        let bar_bg = Rect::from_min_max(
            Pos2::new(rect.left() + 28.0, bar_top),
            Pos2::new(rect.right() - 13.0, (bar_top + 4.5).min(rect.bottom() - 5.0)),
        );
        cp.rect_filled(bar_bg, 2.25, premul_rgba(148, 168, 206, 36));
        let fw = (bar_bg.width() * level.clamp(0.0, 1.0)).max(4.0);
        let fg = Rect::from_min_max(bar_bg.min, Pos2::new((bar_bg.left() + fw).min(bar_bg.right()), bar_bg.max.y));
        cp.rect_filled(fg.expand2(Vec2::new(0.0, 1.6)), 3.5, premul_rgba(accent.r(), accent.g(), accent.b(), 38));
        cp.rect_filled(fg, 2.25, accent);
    } else {
        let t = truncate_visual(&hud.title, max_text_cols);
        let sub = truncate_visual(&hud.subtitle, max_text_cols + 6);
        let dy = if compact { 6.0 } else { 7.5 };
        cp.text(
            Pos2::new(rect.left() + 28.0, rect.center().y - dy),
            Align2::LEFT_CENTER,
            t,
            font_semibold(fsz(11.2, state)),
            TEXT_PRIMARY,
        );
        cp.text(
            Pos2::new(rect.left() + 28.0, rect.center().y + dy),
            Align2::LEFT_CENTER,
            sub,
            FontId::proportional(fsz(9.6, state)),
            TEXT_MUTED,
        );
    }
}

// ============================================================================
// COMPACT INLINE SETTINGS PANEL (NEO-BENTO STUDIO THEME)
// ============================================================================
fn settings_heading(ui: &mut Ui, title: &str) {
    ui.label(egui::RichText::new(title).font(font_semibold(scaled_sz(15.5))).color(TEXT_PRIMARY));
    ui.add_space(2.0);
}

/// Sleek custom percentage/range slider matching Neo-Bento's glowing cyan progress seekbar.
fn sleek_u32_slider(ui: &mut Ui, val: &mut u32, min_v: u32, max_v: u32, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(90.0), 18.0), Sense::click_and_drag());
    let active = resp.hovered() || resp.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let span = (max_v.saturating_sub(min_v)).max(1) as f32;
    let frac = ((*val).saturating_sub(min_v) as f32 / span).clamp(0.0, 1.0);
    let cy = rect.center().y;
    let th = if active { 5.0 } else { 3.6 };
    let bg = Rect::from_min_max(Pos2::new(rect.left(), cy - th * 0.5), Pos2::new(rect.right(), cy + th * 0.5));
    let p = ui.painter();
    p.rect_filled(bg, th * 0.5, premul_rgba(148, 168, 206, 36));
    let fw = (bg.width() * frac).max(th);
    let fg = Rect::from_min_max(bg.min, Pos2::new((bg.left() + fw).min(bg.right()), bg.max.y));
    p.rect_filled(fg.expand2(Vec2::new(0.0, 1.8)), th, premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 38));
    p.rect_filled(fg, th * 0.5, ACCENT_CYAN);
    let kx = (bg.left() + bg.width() * frac).clamp(bg.left() + 5.0, bg.right() - 5.0);
    if active {
        p.circle_filled(Pos2::new(kx, cy), 7.5, premul_rgba(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 64));
    }
    p.circle_filled(Pos2::new(kx, cy), 4.6, Color32::WHITE);

    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let nf = ((pos.x - bg.left()) / bg.width().max(1.0)).clamp(0.0, 1.0);
            let next = min_v + (nf * span).round() as u32;
            if next != *val {
                *val = next.clamp(min_v, max_v);
                return true;
            }
        }
    }
    false
}

fn render_inline_settings(ui: &mut Ui, state: &mut AppState) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 9.0;
        let (back_r, back_resp) = ui.allocate_exact_size(Vec2::new(58.0, 23.0), Sense::click());
        if back_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect_filled(
            back_r,
            Rounding::same(7.5),
            if back_resp.hovered() { Color32::from_rgb(35, 43, 60) } else { CARD_ELEVATED },
        );
        ui.painter().rect_stroke(
            back_r,
            Rounding::same(7.5),
            Stroke::new(0.9_f32, premul_rgba(154, 176, 212, if back_resp.hovered() { 76 } else { 42 })),
        );
        let bc = Pos2::new(back_r.left() + 12.0, back_r.center().y);
        let bst = Stroke::new(1.35_f32, TEXT_PRIMARY);
        ui.painter().line_segment([Pos2::new(bc.x + 2.2, bc.y - 3.2), Pos2::new(bc.x - 1.2, bc.y)], bst);
        ui.painter().line_segment([Pos2::new(bc.x - 1.2, bc.y), Pos2::new(bc.x + 2.2, bc.y + 3.2)], bst);
        ui.painter().text(
            Pos2::new(back_r.left() + 21.0, back_r.center().y),
            Align2::LEFT_CENTER,
            "Back",
            font_semibold(fsz(10.0, state)),
            TEXT_PRIMARY,
        );
        if back_resp.clicked() {
            state.settings_open = false;
            sys::trim_memory();
        }
        ui.label(egui::RichText::new("SakuBar Settings").font(font_semibold(fsz(13.5, state))).color(TEXT_PRIMARY));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let tray_btn = egui::Button::new(egui::RichText::new("Hide to Tray").size(fsz(10.0, state)).color(TEXT_MUTED))
                .fill(CARD_ELEVATED)
                .stroke(Stroke::new(0.9_f32, premul_rgba(154, 176, 212, 38)))
                .rounding(Rounding::same(7.5))
                .min_size(Vec2::new(78.0, 23.0));
            if ui.add(tray_btn).clicked() {
                state.settings_open = false;
                state.hidden_to_tray = true;
                sys::trim_memory();
            }
        });
    });
    ui.add_space(7.0);

    let body_h = (ui.available_height() - 2.0).max(260.0);
    let nav_card_h = (body_h - 10.0).max(240.0);
    let right_w = (ui.available_width() - 160.0).max(360.0);
    let card_inner_w = (right_w - 28.0).max(332.0);

    ui.horizontal_top(|ui| {
        egui::Frame::none()
            .fill(bento_card_fill(state))
            .stroke(Stroke::new(1.0_f32, premul_rgba(154, 176, 212, 40)))
            .rounding(Rounding::same(10.5))
            .inner_margin(egui::Margin::same(6.0))
            .show(ui, |ui| {
                ui.set_min_width(136.0);
                ui.set_min_height(nav_card_h);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for &sec in &SettingsSection::ALL {
                        if settings_nav_item(ui, sec, state.settings_section == sec) {
                            state.settings_section = sec;
                        }
                    }
                });
            });

        ui.add_space(10.0);
        egui::ScrollArea::vertical().id_salt("settings_body").max_height(body_h).show(ui, |ui| {
            ui.vertical(|ui| {
            ui.set_min_width(right_w);
            ui.set_max_width(right_w);
            ui.spacing_mut().item_spacing.y = 5.0;
            let mut dirty = false;
            match state.settings_section {
                // ============================================================
                // TAB 1: WORKSPACE (Presets, Visible Pages, Welcome Setup)
                // ============================================================
                SettingsSection::Workspace => {
                    settings_heading(ui, "Workspace");
                    let rail_copy = if state.settings.dock_style() == DockStyle::RightEdge {
                        "Pick a preset or toggle individual pages in the right rail."
                    } else {
                        "Pick a preset or toggle individual pages in the icon rail."
                    };
                    ui.label(egui::RichText::new(rail_copy).size(fsz(10.0, state)).color(TEXT_MUTED));
                    ui.add_space(2.0);

                    let active_preset = state.active_workspace_preset();
                    let card_gap = 7.0_f32;
                    let card_w = ((right_w - card_gap * 2.0 - 4.0) / 3.0).clamp(118.0, 152.0);
                    let mut chosen_preset: Option<WorkspacePreset> = None;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = card_gap;
                        for preset in WorkspacePreset::ALL {
                            let selected = active_preset == Some(preset);
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, 62.0), Sense::click());
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let p = ui.painter();
                            let fill = if selected {
                                Color32::from_rgb(24, 36, 52)
                            } else if resp.hovered() {
                                CARD_ELEVATED
                            } else {
                                CARD_BG
                            };
                            let border = if selected {
                                Stroke::new(1.3_f32, ACCENT_CYAN)
                            } else if resp.hovered() {
                                Stroke::new(1.0_f32, premul_rgba(154, 176, 212, 82))
                            } else {
                                Stroke::new(1.0_f32, premul_rgba(154, 176, 212, 38))
                            };
                            p.rect_filled(rect, Rounding::same(9.5), fill);
                            p.rect_stroke(rect, Rounding::same(9.5), border);
                            p.text(
                                Pos2::new(rect.left() + 10.0, rect.top() + 17.5),
                                Align2::LEFT_CENTER,
                                preset.label(),
                                font_semibold(fsz(11.0, state)),
                                if selected { TEXT_PRIMARY } else { Color32::from_rgb(218, 226, 242) },
                            );
                            p.text(
                                Pos2::new(rect.left() + 10.0, rect.top() + 35.5),
                                Align2::LEFT_CENTER,
                                format!("{} pages", preset.pages().len()),
                                FontId::monospace(fsz(8.6, state)),
                                if selected { ACCENT_CYAN } else { TEXT_SUBTLE },
                            );
                            let short_sum = match preset {
                                WorkspacePreset::Essential => "Music · Shelf · Today",
                                WorkspacePreset::Productivity => "Music · Focus · Tasks +2",
                                WorkspacePreset::Complete => "All 8 daily tools",
                            };
                            p.text(
                                Pos2::new(rect.left() + 10.0, rect.bottom() - 11.0),
                                Align2::LEFT_CENTER,
                                short_sum,
                                FontId::proportional(fsz(8.3, state)),
                                TEXT_MUTED,
                            );
                            if selected {
                                p.circle_filled(Pos2::new(rect.right() - 10.0, rect.top() + 12.0), 3.2, ACCENT_CYAN);
                            }
                            if resp.clicked() {
                                chosen_preset = Some(preset);
                            }
                        }
                    });
                    if let Some(p) = chosen_preset {
                        state.apply_workspace_preset(p);
                    }

                    ui.add_space(5.0);
                    ui.label(egui::RichText::new("Visible pages").font(font_semibold(fsz(11.0, state))).color(TEXT_PRIMARY));
                    let mut order = state.settings.ordered_all_pages();
                    let mut swap_pair: Option<(usize, usize)> = None;
                    let col_w = ((right_w - 14.0) * 0.5).max(170.0);
                    egui::Grid::new("workspace_pages_grid")
                        .num_columns(2)
                        .spacing(Vec2::new(10.0, 5.0))
                        .show(ui, |ui| {
                            for (idx, &p) in order.iter().enumerate() {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(col_w, 26.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        egui::Frame::none()
                                            .fill(CARD_BG)
                                            .stroke(Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 32)))
                                            .rounding(Rounding::same(8.0))
                                            .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                                            .show(ui, |ui| {
                                                ui.set_min_width(col_w - 16.0);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    let mut visible = state.settings.is_page_visible(p);
                                                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                                    draw_page_rail_icon(
                                                        ui.painter(),
                                                        ir.center(),
                                                        p,
                                                        if visible { ACCENT_CYAN } else { TEXT_SUBTLE },
                                                    );
                                                    if pill_toggle(ui, &mut visible, p.label()) {
                                                        state.settings.set_page_visible(p, visible);
                                                        dirty = true;
                                                    }
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        ui.spacing_mut().item_spacing.x = 1.0;
                                                        if idx + 1 < order.len()
                                                            && vec_icon_btn(ui, VecIcon::ChevronDown, 15.0, TEXT_MUTED, None, "Move down")
                                                        {
                                                            swap_pair = Some((idx, idx + 1));
                                                        }
                                                        if idx > 0
                                                            && vec_icon_btn(ui, VecIcon::ChevronUp, 15.0, TEXT_MUTED, None, "Move up")
                                                        {
                                                            swap_pair = Some((idx, idx - 1));
                                                        }
                                                    });
                                                });
                                            });
                                    },
                                );
                                if idx % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                    if let Some((a, b)) = swap_pair {
                        order.swap(a, b);
                        state.settings.set_page_order(&order);
                        dirty = true;
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if bento_pill_btn(ui, "Run Welcome Setup", true, ACCENT_CYAN, 24.0).clicked() {
                            state.open_welcome_setup();
                        }
                        ui.label(egui::RichText::new("Reopen the quick companion & preset picker").size(fsz(9.4, state)).color(TEXT_SUBTLE));
                    });
                }

                // ============================================================
                // TAB 2: APPEARANCE (Companion Gallery, Theme, Dock Style, Glass)
                // ============================================================
                SettingsSection::Appearance => {
                    settings_heading(ui, "Appearance");
                    ui.label(egui::RichText::new("Companion Gallery — click any character to switch live").size(fsz(10.0, state)).color(TEXT_MUTED));
                    ui.add_space(2.0);
                    let mut mctx = state.mascot_context();
                    mctx.is_playing = false;
                    let cur_skin = state.mascot_skin();
                    let mut picked_skin: Option<MascotSkin> = None;
                    let card_w = ((right_w - 26.0) / 4.0).clamp(92.0, 108.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        for skin in MascotSkin::ALL {
                            let active = skin == cur_skin;
                            let sig = skin.signature_rgb();
                            let card_sz = Vec2::new(card_w, 82.0);
                            let (rect, resp) = ui.allocate_exact_size(card_sz, Sense::click());
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                if let Some(pos) = ui.ctx().pointer_hover_pos() {
                                    state.mascot.on_hover_move(pos);
                                }
                            }
                            let p = ui.painter();
                            let fill = if active {
                                Color32::from_rgb(24, 34, 48)
                            } else if resp.hovered() {
                                CARD_ELEVATED
                            } else {
                                CARD_BG
                            };
                            let border = if active {
                                Stroke::new(1.4_f32, Color32::from_rgb(sig[0], sig[1], sig[2]))
                            } else if resp.hovered() {
                                Stroke::new(1.0_f32, premul_rgba(sig[0], sig[1], sig[2], 110))
                            } else {
                                Stroke::new(1.0_f32, premul_rgba(154, 176, 212, 38))
                            };
                            p.rect_filled(rect, Rounding::same(10.5), fill);
                            if active {
                                draw_rounded_radial_glow(
                                    p,
                                    Pos2::new(rect.center().x, rect.top() + 31.0),
                                    36.0,
                                    sig,
                                    26,
                                    rect.shrink(1.0),
                                    Rounding::same(9.5),
                                );
                            }
                            p.rect_stroke(rect, Rounding::same(10.5), border);

                            let preview_c = Pos2::new(
                                rect.center().x,
                                rect.top() + if skin == MascotSkin::Kibo { 33.5 } else { 31.0 },
                            );
                            let mut card_mctx = mctx;
                            card_mctx.pod_center = preview_c;
                            if active {
                                state.last_mascot_center = preview_c;
                            }
                            let card_mascot = state.mascot.preview_gaze_from(
                                preview_c,
                                card_mctx.global_cursor.or_else(|| ui.ctx().pointer_hover_pos()),
                            );
                            mascot::render_mascot(p, preview_c, if skin == MascotSkin::Kibo { 14.8 } else { 15.8 }, skin, &card_mascot, &card_mctx, active);

                            p.text(
                                Pos2::new(rect.center().x, rect.bottom() - 20.0),
                                Align2::CENTER_CENTER,
                                skin.name(),
                                font_semibold(fsz(10.6, state)),
                                if active { TEXT_PRIMARY } else { Color32::from_rgb(212, 220, 236) },
                            );
                            p.text(
                                Pos2::new(rect.center().x, rect.bottom() - 8.5),
                                Align2::CENTER_CENTER,
                                skin.subtitle(),
                                FontId::proportional(fsz(8.2, state)),
                                if active { Color32::from_rgb(sig[0], sig[1], sig[2]) } else { TEXT_SUBTLE },
                            );

                            if active {
                                p.circle_filled(
                                    Pos2::new(rect.right() - 8.5, rect.top() + 8.5),
                                    3.0,
                                    Color32::from_rgb(sig[0], sig[1], sig[2]),
                                );
                            }
                            if resp.clicked() {
                                picked_skin = Some(skin);
                            }
                        }
                    });
                    if let Some(s) = picked_skin {
                        state.set_mascot_skin(s.as_u32());
                    }

                    ui.add_space(2.0);
                    ui.spacing_mut().item_spacing.y = 3.8;
                    dirty |= pill_toggle(ui, &mut state.settings.show_mascot, "Show companion inside dock");

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(egui::RichText::new("Dark theme:").size(fsz(10.0, state)).color(TEXT_MUTED));
                        let theme_opts = [
                            (0u32, THEME_LABELS[0]),
                            (1u32, THEME_LABELS[1]),
                            (2u32, THEME_LABELS[2]),
                        ];
                        dirty |= segmented_pills(ui, &mut state.settings.theme, &theme_opts);
                    });

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(egui::RichText::new("Dock style:").size(fsz(10.0, state)).color(TEXT_MUTED));
                        let style_opts = [
                            (0u32, "Top edge"),
                            (1u32, "Floating"),
                            (2u32, "Left edge"),
                            (3u32, "Right edge"),
                        ];
                        dirty |= segmented_pills(ui, &mut state.settings.notch_style, &style_opts);
                    });

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(egui::RichText::new("Text size:").size(fsz(10.0, state)).color(TEXT_MUTED));
                        let txt_opts = [(0u32, "Standard"), (1u32, "Comfortable"), (2u32, "Large")];
                        dirty |= segmented_pills(ui, &mut state.settings.text_scale, &txt_opts);
                    });

                    ui.label(egui::RichText::new("Dock size").size(fsz(9.8, state)).color(TEXT_MUTED));
                    let size_opts: Vec<(u32, &str)> = NOTCH_SIZES.iter().copied().collect();
                    dirty |= segmented_pills(ui, &mut state.settings.notch_size_pct, &size_opts);

                    dirty |= pill_toggle(ui, &mut state.settings.glass, "Glass surface & glow");
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Glass tint:").size(fsz(10.0, state)).color(TEXT_MUTED));
                        dirty |= sleek_u32_slider(ui, &mut state.settings.glass_tint, 0, 100, 164.0);
                        ui.label(
                            egui::RichText::new(format!("{}%", state.settings.glass_tint))
                                .font(FontId::monospace(fsz(10.0, state)))
                                .color(TEXT_PRIMARY),
                        );
                    });
                }

                // ============================================================
                // TAB 3: DAILY TOOLS (Sub-pill selector — zero scroll wall!)
                // ============================================================
                SettingsSection::DailyTools => {
                    settings_heading(ui, "Daily Tools");
                    let tool_opts: Vec<(DailyToolTab, &str)> =
                        DailyToolTab::ALL.iter().map(|&t| (t, t.label())).collect();
                    segmented_pills(ui, &mut state.daily_tool_tab, &tool_opts);
                    ui.add_space(4.0);

                    bento_card_frame(state, None).show(ui, |ui| {
                        ui.set_width(card_inner_w);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        match state.daily_tool_tab {
                            DailyToolTab::Music => {
                                ui.label(egui::RichText::new("MUSIC & LYRICS").size(8.5).color(TEXT_SUBTLE));
                                dirty |= pill_toggle(ui, &mut state.settings.lyrics, "Show synced lyrics");
                                ui.label(egui::RichText::new("Show lyrics earlier:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                let off_opts: Vec<(u32, &str)> =
                                    LYRICS_OFFSETS.iter().map(|&(id, lbl, _)| (id, lbl)).collect();
                                dirty |= segmented_pills(ui, &mut state.settings.lyrics_earlier, &off_opts);
                            }
                            DailyToolTab::Focus => {
                                ui.label(egui::RichText::new("FOCUS TIMER").size(8.5).color(TEXT_SUBTLE));
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Focus length:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                    if bento_pill_btn(ui, "-", false, ACCENT_CORAL, 18.0).clicked() {
                                        state.settings.focus = state.settings.focus.saturating_sub(1).max(1);
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::Focus {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    if sleek_u32_slider(ui, &mut state.settings.focus, 1, 180, 148.0) {
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::Focus {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    if bento_pill_btn(ui, "+", false, ACCENT_CORAL, 18.0).clicked() {
                                        state.settings.focus = (state.settings.focus + 1).min(180);
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::Focus {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    ui.label(egui::RichText::new(format!("{} min", state.settings.focus)).font(FontId::monospace(fsz(10.0, state))).color(TEXT_PRIMARY));
                                });
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Short break:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                    if bento_pill_btn(ui, "-", false, ACCENT_GREEN, 18.0).clicked() {
                                        state.settings.short_break = state.settings.short_break.saturating_sub(1).max(1);
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::ShortBreak {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    if sleek_u32_slider(ui, &mut state.settings.short_break, 1, 60, 148.0) {
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::ShortBreak {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    if bento_pill_btn(ui, "+", false, ACCENT_GREEN, 18.0).clicked() {
                                        state.settings.short_break = (state.settings.short_break + 1).min(60);
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::ShortBreak {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    ui.label(egui::RichText::new(format!("{} min", state.settings.short_break)).font(FontId::monospace(fsz(10.0, state))).color(TEXT_PRIMARY));
                                });
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Long break:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                    if bento_pill_btn(ui, "-", false, ACCENT_CYAN, 18.0).clicked() {
                                        state.settings.long_break = state.settings.long_break.saturating_sub(1).max(5);
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::LongBreak {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    if sleek_u32_slider(ui, &mut state.settings.long_break, 5, 90, 148.0) {
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::LongBreak {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    if bento_pill_btn(ui, "+", false, ACCENT_CYAN, 18.0).clicked() {
                                        state.settings.long_break = (state.settings.long_break + 1).min(90);
                                        if !state.pomo_running && state.pomo_phase == PomodoroPhase::LongBreak {
                                            state.reset_pomodoro_current();
                                        }
                                        dirty = true;
                                    }
                                    ui.label(egui::RichText::new(format!("{} min", state.settings.long_break)).font(FontId::monospace(fsz(10.0, state))).color(TEXT_PRIMARY));
                                });
                            }
                            DailyToolTab::Water => {
                                ui.label(egui::RichText::new("HYDRATION TRACKER").size(8.5).color(TEXT_SUBTLE));
                                let mut w_dirty = false;
                                w_dirty |= pill_toggle(ui, &mut state.water.reminders_enabled, "Gentle reminders during active hours");
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Daily goal:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                    w_dirty |= sleek_u32_slider(ui, &mut state.water.goal_ml, 1000, 4000, 164.0);
                                    ui.label(egui::RichText::new(format!("{} ml", state.water.goal_ml)).font(FontId::monospace(fsz(10.0, state))).color(TEXT_PRIMARY));
                                });
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Bottle size:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                    w_dirty |= sleek_u32_slider(ui, &mut state.water.bottle_ml, 250, 1500, 164.0);
                                    ui.label(egui::RichText::new(format!("{} ml", state.water.bottle_ml)).font(FontId::monospace(fsz(10.0, state))).color(TEXT_PRIMARY));
                                });
                                ui.horizontal(|ui| {
                                    let mut sh = state.water.start_min / 60;
                                    let mut eh = state.water.end_min / 60;
                                    ui.label(egui::RichText::new("Active:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                    if sleek_u32_slider(ui, &mut sh, 4, 12, 92.0) {
                                        state.water.start_min = sh * 60;
                                        w_dirty = true;
                                    }
                                    ui.label(egui::RichText::new(format!("{:02}:00", sh)).font(FontId::monospace(fsz(9.8, state))).color(TEXT_PRIMARY));
                                    ui.label(egui::RichText::new("to").size(fsz(10.0, state)).color(TEXT_SUBTLE));
                                    if sleek_u32_slider(ui, &mut eh, 13, 23, 92.0) {
                                        state.water.end_min = eh * 60;
                                        w_dirty = true;
                                    }
                                    ui.label(egui::RichText::new(format!("{:02}:00", eh)).font(FontId::monospace(fsz(9.8, state))).color(TEXT_PRIMARY));
                                });
                                if w_dirty {
                                    state.water.save();
                                }
                            }
                            DailyToolTab::Tasks => {
                                ui.label(egui::RichText::new("TASKS & SCHEDULE").size(8.5).color(TEXT_SUBTLE));
                                dirty |= pill_toggle(ui, &mut state.settings.todo_start, "Remind when a task starts");
                                dirty |= pill_toggle(ui, &mut state.settings.todo_end, "Remind when a task ends");
                                dirty |= pill_toggle(ui, &mut state.settings.week_monday, "Start week on Monday");
                                dirty |= pill_toggle(ui, &mut state.settings.calendar_week, "Show 7-day week strip");
                                dirty |= pill_toggle(ui, &mut state.settings.todo_ordered, "Numbered priority order");
                                ui.label(egui::RichText::new("Snooze time").size(fsz(10.2, state)).color(TEXT_MUTED));
                                dirty |= segmented_pills(ui, &mut state.settings.snooze, &[(5u32, "5 min"), (10u32, "10 min"), (15u32, "15 min")]);
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Calendar link (.ics):").size(fsz(10.0, state)).color(TEXT_MUTED));
                                    let r = ui.add_sized(
                                        Vec2::new(190.0, 21.0),
                                        egui::TextEdit::singleline(&mut state.calendar_ics_url).hint_text("https://.../basic.ics"),
                                    );
                                    if r.lost_focus() && !state.calendar_ics_url.trim().is_empty() {
                                        state.save_calendar_url();
                                    }
                                    if bento_small_btn(ui, "Sync", Some(ACCENT_CYAN)).clicked() {
                                        state.save_calendar_url();
                                    }
                                });
                                if !state.ics_events.is_empty() {
                                    ui.label(egui::RichText::new(format!("Synced {} events", state.ics_events.len())).size(fsz(9.4, state)).color(ACCENT_GREEN));
                                }
                            }
                            DailyToolTab::Prayer => {
                                ui.label(egui::RichText::new("PRAYER TIMES").size(8.5).color(TEXT_SUBTLE));
                                dirty |= pill_toggle(ui, &mut state.settings.prayer_reminder, "Remind at prayer time");
                                dirty |= pill_toggle(ui, &mut state.settings.prayer_early, "Remind 10 minutes before");
                                dirty |= pill_toggle(ui, &mut state.settings.prayer_sound, "Play reminder chime");
                                dirty |= pill_toggle(ui, &mut state.settings.prayer_pause_media, "Pause music at prayer time");
                                let loc_opts = [(0u32, "Indonesia (84 cities)"), (1u32, "Custom location")];
                                if segmented_pills(ui, &mut state.settings.prayer_location, &loc_opts) {
                                    state.refresh_prayer();
                                    dirty = true;
                                }
                                if state.settings.prayer_location == 0 {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("Find city:").size(fsz(10.0, state)).color(TEXT_MUTED));
                                        ui.add_sized(Vec2::new(180.0, 21.0), egui::TextEdit::singleline(&mut state.city_search).hint_text("City or province..."));
                                    });
                                    let q = state.city_search.trim().to_ascii_lowercase();
                                    egui::ScrollArea::vertical().id_salt("cities_scroll").max_height(64.0).show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                            for (i, c) in PRAYER_CITIES.iter().enumerate() {
                                                if !q.is_empty() && !c.name.to_ascii_lowercase().contains(&q) && !c.region.to_ascii_lowercase().contains(&q) {
                                                    continue;
                                                }
                                                let lbl = format!("{} ({})", c.name, c.region);
                                                if bento_pill_btn(ui, &lbl, state.settings.prayer_city == i as u32, ACCENT_GREEN, 18.0).clicked() {
                                                    state.settings.prayer_city = i as u32;
                                                    state.refresh_prayer();
                                                    dirty = true;
                                                }
                                            }
                                        });
                                    });
                                } else {
                                    let mut lat = state.settings.custom_lat_x100 as f32 / 100.0;
                                    let mut lon = state.settings.custom_lon_x100 as f32 / 100.0;
                                    let mut tz = state.settings.custom_tz_x10 as f32 / 10.0;
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("Lat:").size(fsz(10.0, state)).color(TEXT_MUTED));
                                        if ui.add(egui::DragValue::new(&mut lat).speed(0.1).range(-89.0..=89.0)).changed() {
                                            state.settings.custom_lat_x100 = (lat * 100.0).round() as i32;
                                            state.refresh_prayer();
                                            dirty = true;
                                        }
                                        ui.label(egui::RichText::new("Lon:").size(fsz(10.0, state)).color(TEXT_MUTED));
                                        if ui.add(egui::DragValue::new(&mut lon).speed(0.1).range(-180.0..=180.0)).changed() {
                                            state.settings.custom_lon_x100 = (lon * 100.0).round() as i32;
                                            state.refresh_prayer();
                                            dirty = true;
                                        }
                                        ui.label(egui::RichText::new("UTC:").size(fsz(10.0, state)).color(TEXT_MUTED));
                                        if ui.add(egui::DragValue::new(&mut tz).speed(0.5).range(-12.0..=14.0)).changed() {
                                            state.settings.custom_tz_x10 = (tz * 10.0).round() as i32;
                                            state.refresh_prayer();
                                            dirty = true;
                                        }
                                    });
                                }
                                ui.label(egui::RichText::new("Calculation method:").size(fsz(10.0, state)).color(TEXT_MUTED));
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                    for (i, m) in PRAYER_METHODS.iter().enumerate() {
                                        if bento_pill_btn(ui, m.name, state.settings.prayer_method == i as u32, ACCENT_GREEN, 18.0).clicked() {
                                            state.settings.prayer_method = i as u32;
                                            state.refresh_prayer();
                                            dirty = true;
                                        }
                                    }
                                });
                                ui.horizontal_wrapped(|ui| {
                                    for i in 0..5 {
                                        let mut off = state.settings.prayer_adj[i] as i32 - 10;
                                        ui.label(egui::RichText::new(PRAYER_NAMES[i]).size(fsz(9.4, state)).color(TEXT_MUTED));
                                        if ui.add(egui::DragValue::new(&mut off).range(-10..=10).suffix("m")).changed() {
                                            state.settings.prayer_adj[i] = (off + 10).clamp(0, 20) as u32;
                                            state.refresh_prayer();
                                            dirty = true;
                                        }
                                    }
                                });
                            }
                            DailyToolTab::Shelf => {
                                ui.label(egui::RichText::new("FILE DROP & CLIPBOARD").size(8.5).color(TEXT_SUBTLE));
                                dirty |= pill_toggle(ui, &mut state.settings.shelf_clear, "Start with empty File Drop");
                                dirty |= pill_toggle(ui, &mut state.settings.clipboard, "Save clipboard history (skips passwords)");
                                dirty |= pill_toggle(ui, &mut state.settings.clipboard_keep, "Keep clipboard history after restart");
                                ui.label(egui::RichText::new("History limit:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                dirty |= segmented_pills(ui, &mut state.settings.clipboard_max, &[(0u32, "5"), (1, "15"), (2, "30"), (3, "50")]);
                            }
                            DailyToolTab::Widgets => {
                                ui.label(egui::RichText::new("DUAL WIDGETS").size(8.5).color(TEXT_SUBTLE));
                                let w_opts: Vec<(u32, &str)> = WidgetKind::ALL.iter().map(|w| (*w as u32, w.label())).collect();
                                ui.label(egui::RichText::new("Left card:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                dirty |= segmented_pills(ui, &mut state.settings.widget_left, &w_opts);
                                ui.label(egui::RichText::new("Right card:").size(fsz(10.2, state)).color(TEXT_MUTED));
                                dirty |= segmented_pills(ui, &mut state.settings.widget_right, &w_opts);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(egui::RichText::new("Cities:").size(fsz(10.0, state)).color(TEXT_MUTED));
                                    if bento_small_btn(ui, WORLD_CITIES[state.settings.widget_city1 as usize % WORLD_CITIES.len()].name, Some(ACCENT_CYAN)).clicked() {
                                        state.settings.widget_city1 = (state.settings.widget_city1 + 1) % WORLD_CITIES.len() as u32;
                                        dirty = true;
                                    }
                                    if bento_small_btn(ui, WORLD_CITIES[state.settings.widget_city2 as usize % WORLD_CITIES.len()].name, Some(ACCENT_CYAN)).clicked() {
                                        state.settings.widget_city2 = (state.settings.widget_city2 + 1) % WORLD_CITIES.len() as u32;
                                        dirty = true;
                                    }
                                    ui.label(egui::RichText::new("Countdown:").size(fsz(10.0, state)).color(TEXT_MUTED));
                                    if bento_small_btn(ui, COUNTDOWN_EVENTS[state.settings.widget_event as usize % COUNTDOWN_EVENTS.len()], Some(ACCENT_GOLD)).clicked() {
                                        state.settings.widget_event = (state.settings.widget_event + 1) % COUNTDOWN_EVENTS.len() as u32;
                                        dirty = true;
                                    }
                                });
                            }
                        }
                    });
                }

                // ============================================================
                // TAB 4: AI & SHORTCUTS (Quick Ask, Screen Text Scan, Shortcuts Guide)
                // ============================================================
                SettingsSection::AiShortcuts => {
                    settings_heading(ui, "AI & Shortcuts");

                    // Clean Keyboard & Mouse Shortcuts Reference Card (uniform width with sibling card)
                    bento_card_frame(state, None).show(ui, |ui| {
                        ui.set_width(card_inner_w);
                        ui.spacing_mut().item_spacing.y = 3.2;
                        ui.label(egui::RichText::new("KEYBOARD & MOUSE SHORTCUTS").size(8.5).color(TEXT_SUBTLE));
                        let shortcuts = [
                            ("Ctrl + Alt + Space", "Open Quick Ask (AI, math & currency)"),
                            ("Ctrl + Alt + T", "Screen Text Scan (OCR) — copy text from screen"),
                            ("Hold Ctrl", "Click through the dock to reach tabs behind it"),
                            ("Right-click companion", "Switch between Kibo, Mochi, Lumi, and Kuro"),
                            ("Scroll closed pill", "Adjust system volume instantly"),
                        ];
                        for (keys, desc) in shortcuts {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                egui::Frame::none()
                                    .fill(Color32::from_rgb(26, 32, 46))
                                    .stroke(Stroke::new(0.8_f32, premul_rgba(154, 176, 212, 36)))
                                    .rounding(Rounding::same(5.5))
                                    .inner_margin(egui::Margin::symmetric(6.0, 1.5))
                                    .show(ui, |ui| {
                                        ui.label(egui::RichText::new(keys).font(FontId::monospace(fsz(8.6, state))).color(ACCENT_CYAN));
                                    });
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(desc).size(fsz(9.4, state)).color(TEXT_PRIMARY),
                                    )
                                    .wrap(),
                                );
                            });
                        }
                    });

                    ui.add_space(3.0);
                    bento_card_frame(state, None).show(ui, |ui| {
                        ui.set_width(card_inner_w);
                        ui.spacing_mut().item_spacing.y = 4.2;
                        let provider = state.settings.ai_provider();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("QUICK ASK, AI PROVIDER & SCREEN TEXT SCAN (OCR)").size(8.4).color(TEXT_SUBTLE));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if bento_small_btn(ui, provider.key_btn_label(), Some(ACCENT_CYAN))
                                    .on_hover_text(format!("Open {} in your browser", provider.key_url()))
                                    .clicked()
                                {
                                    sys::open_url(provider.key_url());
                                }
                            });
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                            ui.label(egui::RichText::new("Provider:").size(fsz(9.6, state)).color(TEXT_MUTED));
                            let prov_opts: Vec<(u32, &str)> = AiProvider::ALL
                                .iter()
                                .map(|&p| (p.as_u32(), p.label()))
                                .collect();
                            dirty |= segmented_pills(ui, &mut state.settings.ai_provider, &prov_opts);
                        });
                        let provider = state.settings.ai_provider();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(egui::RichText::new("API key:").size(fsz(9.5, state)).color(TEXT_MUTED));
                            let key_hint = if provider.requires_api_key() {
                                format!("Paste {} key...", provider.label())
                            } else {
                                "Optional (local Ollama)".to_string()
                            };
                            let r = ui.add_sized(
                                Vec2::new(165.0, 20.0),
                                egui::TextEdit::singleline(&mut state.ai_api_key)
                                    .password(true)
                                    .hint_text(key_hint),
                            );
                            if r.changed() {
                                state.save_api_key();
                            }
                            ui.label(egui::RichText::new("Model:").size(fsz(9.5, state)).color(TEXT_MUTED));
                            let mr = ui.add_sized(
                                Vec2::new(138.0, 20.0),
                                egui::TextEdit::singleline(&mut state.settings.ai_model)
                                    .hint_text(provider.default_model()),
                            );
                            if mr.changed() {
                                dirty = true;
                            }
                        });
                        if provider == AiProvider::Custom {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(egui::RichText::new("Endpoint:").size(fsz(9.5, state)).color(TEXT_MUTED));
                                let ur = ui.add_sized(
                                    Vec2::new(340.0, 20.0),
                                    egui::TextEdit::singleline(&mut state.settings.ai_base_url)
                                        .hint_text(provider.default_endpoint()),
                                );
                                if ur.changed() {
                                    dirty = true;
                                }
                            });
                        } else {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new("Math, unit conversion & offline currency work without any API key.")
                                        .size(fsz(9.0, state))
                                        .color(TEXT_MUTED),
                                )
                                .wrap(),
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            if bento_small_btn(ui, "Open Quick Ask", Some(ACCENT_CYAN)).clicked() {
                                state.settings_open = false;
                                state.mode = NotchMode::Ask;
                                state.ask_request_focus = true;
                            }
                            let ocr_lbl = if state.ocr_busy { "Scanning..." } else { "Scan Screen Text (OCR)" };
                            if bento_small_btn(ui, ocr_lbl, Some(ACCENT_GREEN)).clicked() {
                                state.settings_open = false;
                                state.trigger_smart_ocr();
                            }
                        });
                        if !state.ocr_last_text.is_empty() {
                            let preview: String = state.ocr_last_text.chars().take(120).collect();
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("Last scan: {}", preview))
                                        .size(fsz(9.0, state))
                                        .color(TEXT_MUTED),
                                )
                                .wrap(),
                            );
                        }
                    });
                }

                // ============================================================
                // TAB 5: SYSTEM (Clean 1-Screen Bento Layout — Unambiguous Controls)
                // ============================================================
                SettingsSection::System => {
                    settings_heading(ui, "System");
                    let half_w = ((card_inner_w - 10.0) * 0.5).max(160.0);

                    // Card 1: BEHAVIOR & DISPLAY (exact uniform width with Card 2)
                    bento_card_frame(state, None).show(ui, |ui| {
                        ui.set_width(card_inner_w);
                        ui.spacing_mut().item_spacing.y = 3.8;
                        ui.label(egui::RichText::new("BEHAVIOR & DISPLAY").size(8.5).color(TEXT_SUBTLE));

                        egui::Grid::new("sys_behavior_grid")
                            .num_columns(2)
                            .min_col_width(half_w)
                            .spacing(Vec2::new(10.0, 3.2))
                            .show(ui, |ui| {
                                if pill_toggle(ui, &mut state.startup_enabled, "Start with Windows") {
                                    sys::set_startup_enabled(state.startup_enabled);
                                }
                                dirty |= pill_toggle(ui, &mut state.settings.minimal_notch, "Compact pill when closed");
                                ui.end_row();

                                dirty |= pill_toggle(ui, &mut state.settings.fast_animation, "Fast animation");
                                dirty |= pill_toggle(ui, &mut state.settings.motion_blur, "Smooth open trail");
                                ui.end_row();

                                dirty |= pill_toggle(ui, &mut state.settings.show_clock, "Clock & date in strip");
                                dirty |= pill_toggle(ui, &mut state.settings.sound, "Reminder sounds");
                                ui.end_row();
                            });

                        ui.add_space(1.5);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(egui::RichText::new("Open:").size(fsz(9.6, state)).color(TEXT_MUTED));
                            let open_opts = [(false, "Open on hover"), (true, "Click to open")];
                            dirty |= segmented_pills(ui, &mut state.settings.open_click, &open_opts);
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(egui::RichText::new("In fullscreen:").size(fsz(9.6, state)).color(TEXT_MUTED));
                            let mut fs_mode = state.settings.fullscreen_mode();
                            let fs_opts = [
                                (0u32, "Stay normal"),
                                (1u32, "Slim bar"),
                                (2u32, "Hide"),
                                (3u32, "Auto (both)"),
                            ];
                            if segmented_pills(ui, &mut fs_mode, &fs_opts) {
                                state.settings.set_fullscreen_mode(fs_mode);
                                dirty = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let ring_lbl = if state.settings.dock_style().is_side() {
                                "Idle status ring:"
                            } else {
                                "Top-bar ring:"
                            };
                            ui.label(egui::RichText::new(ring_lbl).size(fsz(9.6, state)).color(TEXT_MUTED))
                                .on_hover_text("Automatic CPU or battery ring shown beside the clock");
                            let ring_opts = [
                                (0u32, "System"),
                                (1u32, "Water"),
                                (2u32, "Tasks"),
                                (3u32, "Off"),
                            ];
                            dirty |= segmented_pills(ui, &mut state.settings.status_ring, &ring_opts);
                        });
                        if !state.monitors.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                                ui.label(egui::RichText::new("Display:").size(fsz(9.6, state)).color(TEXT_MUTED));
                                for m in &state.monitors {
                                    let active = state.settings.monitor_index == m.index as u32;
                                    if bento_pill_btn(ui, &m.label, active, ACCENT_CYAN, 19.0).clicked() {
                                        state.settings.monitor_index = m.index as u32;
                                        dirty = true;
                                    }
                                }
                                if vec_icon_btn(ui, VecIcon::Refresh, 16.0, TEXT_MUTED, None, "Refresh screens") {
                                    state.monitors = sys::enumerate_monitors();
                                }
                            });
                        }
                    });

                    ui.add_space(3.0);
                    // Card 2: NOTIFICATIONS & POPUPS (exact uniform width with Card 1)
                    bento_card_frame(state, None).show(ui, |ui| {
                        ui.set_width(card_inner_w);
                        ui.spacing_mut().item_spacing.y = 3.5;
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("NOTIFICATIONS & POPUPS").size(8.5).color(TEXT_SUBTLE));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if bento_small_btn(ui, "Test Alert", None).clicked() {
                                    state.push_notification("SakuBar", "Sample Alert", "Notifications appear here cleanly", [74, 216, 255]);
                                }
                                if bento_small_btn(ui, "Test Volume", Some(ACCENT_CYAN)).clicked() {
                                    state.show_hud("Volume", "", Some(0.72), [74, 216, 255]);
                                }
                            });
                        });

                        egui::Grid::new("sys_popups_grid")
                            .num_columns(2)
                            .min_col_width(half_w)
                            .spacing(Vec2::new(10.0, 3.0))
                            .show(ui, |ui| {
                                dirty |= pill_toggle(ui, &mut state.settings.notifications, "Dock notifications");
                                dirty |= pill_toggle(ui, &mut state.settings.notification_preview, "Message previews");
                                ui.end_row();

                                dirty |= pill_toggle(ui, &mut state.settings.hud_volume, "Volume & mute HUD");
                                dirty |= pill_toggle(ui, &mut state.settings.hud_brightness, "Brightness HUD");
                                ui.end_row();

                                dirty |= pill_toggle(ui, &mut state.settings.hud_caps, "Caps Lock indicator");
                                dirty |= pill_toggle(ui, &mut state.settings.popup_wifi, "Wi-Fi & audio popups");
                                ui.end_row();
                            });
                    });

                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "SakuBar v{} · Lightweight native Rust desktop companion",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .size(fsz(9.0, state))
                        .color(TEXT_SUBTLE),
                    );
                }
            }
            if dirty { state.settings.save(); }
            });
        });
    });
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
