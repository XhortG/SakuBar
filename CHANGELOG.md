# Changelog

All notable changes to **SakuBar** are documented in this file.

## [1.0.0] - 2026-12-27

### Added
- **4 Dock Styles**: Seamless macOS-style concave **Top Edge**, smooth feathered-shadow **Floating**, and vertical **Left Edge** / **Right Edge** docks with mirrored icon rail and slim vertical idle capsules.
- **Multi-Provider AI in Quick Ask**: Support for **Gemini** (Google AI Studio), **OpenAI**, **OpenRouter**, **Groq**, **DeepSeek**, and **Custom / Local Ollama** (OpenAI-compatible endpoints with optional API key).
- **Inline Custom Focus Time**: Quick `-` / `+` stepper directly inside the Focus Timer page (1–180 min Focus, 1–60 min Short Break, 5–90 min Long Break) synced with Settings.
- **4 Living Companions**: Interactive *Kibo*, *Mochi*, *Lumi*, and *Kuro* with live cursor eye-tracking, hover petting, and right-click skin switching.
- **8 Neo-Bento Pages & Workspace Presets**: Music & Synced Lyrics (GSMTC + LRCLIB), Pomodoro Focus Timer, Hydration Tracker, File Shelf & Clipboard History, To-do & Calendar (ICS), Prayer Times, Today Overview, and Widgets.
- **Native PE Packaging & Per-User Installer**: Embedded 4-size icon (`16/32/48/256px`), `VERSIONINFO`, Per-Monitor V2 `asInvoker` manifest, and zero-admin PowerShell installer/uninstaller with Windows Installed Apps integration.

### Fixed
- Unclamped wall-clock `real_dt` for Pomodoro, reminders, and polling during 1 Hz deep idle/tray/fullscreen modes.
- Safe clipboard bounds checks, password-manager `Ctrl+V` paste support, and `GetClipboardSequenceNumber()` polling optimization.
- Multi-monitor Per-Monitor DPI (`GetDpiForMonitor`), work-area clamping, fullscreen detection, and Smart OCR UI-thread visibility sync.
- Midnight rollover for Water & 7-day Focus history, high-latitude Prayer calculation fallback, World Clock DST rules, and algorithmic Hijri countdowns.
