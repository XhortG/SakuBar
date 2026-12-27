<div align="center">

<img src="docs/screenshots/sakubar-icon.png" alt="SakuBar Icon" width="96" height="96" />

# SakuBar

**Ultra-low-memory Neo-Bento desktop companion & adaptive edge dock for Windows**  
*Built in pure Rust + native Win32 — zero Electron, zero WebView2, zero runtime bloat.*

<p>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D4?style=flat-square&logo=windows&logoColor=white" alt="Windows 10 / 11" />
  <img src="https://img.shields.io/badge/Built%20with-Pure%20Rust%20%2B%20Win32-DEA584?style=flat-square&logo=rust&logoColor=111" alt="Pure Rust + Win32" />
  <img src="https://img.shields.io/badge/Memory-~6%E2%80%9312%20MB%20RAM-22C55E?style=flat-square" alt="6-12 MB RAM" />
  <img src="https://img.shields.io/badge/Version-v1.0.0-38BDF8?style=flat-square" alt="v1.0.0" />
  <img src="https://img.shields.io/badge/License-MIT-A855F7?style=flat-square" alt="MIT License" />
</p>

<p>
  <a href="#first-time-setup--onboarding">First-Time Setup</a> •
  <a href="#workspace-presets">Workspaces</a> •
  <a href="#complete-workspace--all-8-daily-tools">All 8 Tools</a> •
  <a href="#living-companions--4-dock-styles">Companions &amp; Docks</a> •
  <a href="#quick-ask--ai-providers">AI Providers</a> •
  <a href="#real-footprint--benchmark">Benchmark</a> •
  <a href="#install-on-windows">Install</a>
</p>

<br />

<img src="docs/demos/02-today-expand.gif" alt="SakuBar Live Top Edge Hover & Expansion" width="720" />
<br />
<sub><b>Live Top Edge Dock</b> — Hover the top edge anytime to smoothly expand into your Neo-Bento workspace (~6–12 MB RAM)</sub>

</div>

---

## Why SakuBar?

| ⚡ Featherlight Performance | 🎨 Architectural Neo-Bento UI | 🔒 Local-First & Private |
| :--- | :--- | :--- |
| Runs at **~6–12 MB RAM** with a custom software rasterizer + Win32 `UpdateLayeredWindow` and 1 Hz deep-idle backoff. | Seamless concave edge docking (**Top / Left / Right**), feathered **Floating** mode, Per-Monitor V2 DPI, and 3 text sizes. | All notes, tasks, clipboard history, and **DPAPI-encrypted** API keys stay strictly on your machine in `%LOCALAPPDATA%\SakuBar`. |

---

## Real Footprint & Benchmark

Measured directly on **Windows x64** running **`sakubar.exe` v1.0.0** (Release build, Complete Workspace active):

| Metric | SakuBar (Pure Rust + Win32) | Typical Electron / WebView2 Companion |
| :--- | :---: | :---: |
| **Memory (Working Set)** | **`~10.0 MB`** *(6–12 MB idle)* | `150–400+ MB` |
| **Private Memory** | **`16.1 MB`** | `180–450+ MB` |
| **Idle CPU Usage** *(3s sample)* | **`0.0%`** *(1 Hz deep-idle backoff)* | `0.5%–2.5%` |
| **OS Processes** | **`1`** *(single native binary)* | `4–8+` *(main, GPU, renderer, helpers)* |
| **Binary / Installer Size** | **`3.03 MB`** exe · **`1.62 MB`** zip | `80–150+ MB` |
| **Threads / Handles** | **`11`** / **`291`** | `40–100+` / `1,000+` |

<details>
<summary><b>Verify on your own machine (PowerShell)</b></summary>

```powershell
$p = Get-Process sakubar
$c1 = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 3; $p.Refresh()
$cpu = [math]::Round((($p.TotalProcessorTime.TotalMilliseconds - $c1) / 3000 / [Environment]::ProcessorCount) * 100, 2)
[PSCustomObject]@{
  WorkingSet_MB = [math]::Round($p.WorkingSet64 / 1MB, 2)
  PrivateMem_MB = [math]::Round($p.PrivateMemorySize64 / 1MB, 2)
  IdleCPU_Pct   = "$cpu%"
  Threads       = $p.Threads.Count
  Handles       = $p.HandleCount
}
```

</details>

---

## First-Time Setup & Onboarding

When you install and launch **SakuBar** for the first time, a quick **Welcome Setup** glides down from the top edge of your screen — no cluttered multi-page wizards:

<div align="center">
  <img src="docs/demos/00-welcome-onboarding.gif" alt="SakuBar First-Time Welcome Onboarding" width="720" />
  <br />
  <sub><b>First-Launch Welcome Picker</b> — Choose your Workspace Preset, pick your Living Companion, and click <b>Start SakuBar</b></sub>
</div>

1. **Choose Workspace:** Pick between **Essential** (3 tools), **Productivity** (5 tools), or **Complete** (all 8 daily tools).
2. **Pick Your Companion:** Choose *Kibo*, *Mochi*, *Lumi*, or *Kuro* (you can switch anytime with a right-click).
3. **Start SakuBar:** The bar tucks itself cleanly into the top edge of your monitor — hover to expand anytime, or reopen this picker later via **Settings → Workspace → Run Welcome Setup**.

---

## Workspace Presets

Tailor how many tools appear in your icon rail with one click in **Settings → Workspace**, or toggle and reorder any individual page:

<div align="center">
  <img src="docs/demos/01-workspace-presets.gif" alt="SakuBar Workspace Presets" width="700" />
</div>

| Preset | Active Pages | Best For |
| :--- | :---: | :--- |
| **Essential** | `3 pages` *(Music · Shelf · Today)* | Minimalists who want media control, drag-and-drop file shelf, and daily overview |
| **Productivity** | `5 pages` *(Music · Pomodoro · To-do · Shelf · Today)* | Deep-work sessions with focus timer, quick checklist, and calendar |
| **Complete** | `All 8 pages` *(Music · Pomodoro · Water · Shelf · To-do · Prayer · Today · Widgets)* | Full all-in-one daily dashboard right at your screen edge |

---

## Complete Workspace — All 8 Daily Tools

Every tool in the **Complete Workspace** runs natively inside the Neo-Bento bar with zero external windows:

| 1. Music & Synced Lyrics | 2. Pomodoro & Inline Custom Focus |
| :---: | :---: |
| <img src="docs/demos/04-music-lyrics.gif" alt="Music and Synced Lyrics" width="420" /> | <img src="docs/demos/05-custom-focus.gif" alt="Inline Custom Focus Timer" width="420" /> |
| Live Windows SMTC media controls, album art accent extraction, and real-time **synced lyrics (LRCLIB)**. | Focus, Short & Long Break presets plus **inline Custom stepper (`1–180 min`)** and 7-day focus streak. |

| 3. Water & Hydration Tracker | 4. File Shelf & Clipboard History |
| :---: | :---: |
| <img src="docs/demos/06-water-tracker.gif" alt="Water Hydration Tracker" width="420" /> | <img src="docs/demos/07-shelf-clipboard.gif" alt="File Shelf and Clipboard History" width="420" /> |
| Daily hydration target (`1.5L–3L`), bottle refill tracking, `+250 ml` quick log, and hourly pace graph. | Drag-and-drop temporary **File Shelf** plus local **Clipboard History** (excludes password managers, 5s Undo). |

| 5. To-do & Calendar | 6. Prayer Times |
| :---: | :---: |
| <img src="docs/demos/08-todo-calendar.gif" alt="Todo and Calendar" width="420" /> | <img src="docs/demos/09-prayer-times.gif" alt="Prayer Times" width="420" /> |
| Fast daily checklist with time windows, task ordering, mini calendar, and 5-second Undo protection. | Automatic city & coordinate prayer times (with high-latitude fallback) and live next-prayer countdown. |

| 7. Today Overview & ICS Feed | 8. Bento Widgets |
| :---: | :---: |
| <img src="docs/demos/02-today-expand.gif" alt="Today Overview" width="420" /> | <img src="docs/demos/10-widgets.gif" alt="Bento Widgets" width="420" /> |
| At-a-glance Focus, Water, Tasks & Next Prayer summary alongside live `.ics` calendar events. | Switchable live cards: **PC Vitals**, **This Week**, **World Clock (DST)**, **Battery**, **Moon**, **Countdown**, & more. |

---

## Living Companions & 4 Dock Styles

| 4 Living Companions *(Right-click to switch)* | 4 Adaptive Dock Styles *(Top · Left · Right · Floating)* |
| :---: | :---: |
| <img src="docs/demos/03-living-companions.gif" alt="4 Living Companions" width="420" /> | <img src="docs/demos/12-dock-styles.gif" alt="4 Adaptive Dock Styles" width="420" /> |
| **Kibo**, **Mochi**, **Lumi**, & **Kuro** — live cursor eye-tracking, hover petting, and focus celebrations. | Seamless macOS-style concave **Top / Left / Right Edge** docks (with mirrored right rail) plus feathered **Floating** mode. |

---

## Quick Ask & AI Providers

Press **`Ctrl + Alt + Space`** anywhere to open **Quick Ask** (instant offline math, unit & currency conversions, plus optional AI) or **`Ctrl + Alt + T`** for **Smart OCR** screen text capture.

<div align="center">
  <img src="docs/demos/11-quick-ask-ai.gif" alt="Quick Ask and 6 AI Providers" width="660" />
  <br />
  <sub><b>Instant Quick Ask &amp; Multi-Provider AI</b> — Live offline conversion (<code>250 USD to IDR</code>) plus 6 configurable AI providers</sub>
</div>

<br />

| Provider | Default Model | API Key Required? |
| :--- | :--- | :---: |
| **Google Gemini** | `gemini-2.0-flash` | Yes *(free tier via Google AI Studio)* |
| **OpenAI** | `gpt-4o-mini` | Yes |
| **OpenRouter** | `google/gemini-2.0-flash-001` | Yes *(free & paid models)* |
| **Groq** | `llama-3.3-70b-versatile` | Yes *(fast free tier)* |
| **DeepSeek** | `deepseek-chat` | Yes |
| **Custom / Local** | `llama3.2` *(Ollama / LM Studio)* | **Optional** *(100% local & offline!)* |

> **Tip:** End math, unit, or currency queries with `=` (e.g. `250 usd to idr`, `25 c to f =`, `12 in to cm =`) for instant offline answers with zero API calls.

---

## Keyboard Shortcuts & Gestures

| Shortcut / Gesture | Action |
| :--- | :--- |
| `Ctrl + Alt + Space` | Open **Quick Ask** (AI, math, units & currency) from anywhere |
| `Ctrl + Alt + T` | Launch **Smart OCR** screen text capture |
| `Hold Ctrl` | **Ghost Click-Through** — fade the dock and click tabs behind it |
| `Left` / `Right` Arrow | Switch between active Bento pages while expanded |
| `Esc` | Close active panel or collapse the dock |
| `Scroll wheel` *(idle pill)* | Adjust Windows master volume instantly |
| `Right-click` *(companion)* | Cycle companion skin (*Kibo*, *Mochi*, *Lumi*, *Kuro*) |
| `Drag & drop` *(onto dock)* | Pin files directly to the **Shelf** |

---

## Install on Windows

Per-user installation into `%LOCALAPPDATA%\Programs\SakuBar` — **no Administrator / UAC prompt required**, with Start Menu & Desktop shortcuts, optional Windows sign-in startup, and standard Windows **Installed Apps** uninstall support.

1. Download or build `sakubar.exe` alongside the `installer\` folder.
2. Double-click **`installer\Install-SakuBar.cmd`**, or run in PowerShell:

```powershell
# Default install (Start Menu + Desktop shortcut + Start with Windows)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\installer\install.ps1

# Optional flags
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\installer\install.ps1 -NoStartup -NoDesktopShortcut
```

<details>
<summary><b>Uninstall Options</b></summary>

Use Windows **Settings → Apps → Installed apps → SakuBar → Uninstall**, or run:

```powershell
# Interactive uninstall (asks whether to keep or remove %LOCALAPPDATA%\SakuBar data)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\SakuBar\uninstall.ps1"

# Silent uninstall (keeps saved user data unless -RemoveData is passed)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\SakuBar\uninstall.ps1" -Quiet
```

</details>

---

## Build from Source

<details open>
<summary><b>Prerequisites & Commands (Windows 10/11 x64)</b></summary>

Requires the [Rust toolchain](https://rustup.rs/) (edition 2021 — works with both `x86_64-pc-windows-msvc` and `x86_64-pc-windows-gnu`).

```powershell
# Run all 56 unit tests
cargo test

# Build optimized standalone executable (with embedded 4-size icon, VERSIONINFO & PerMonitorV2 manifest)
cargo build --release
```

Output binary: `target\release\sakubar.exe` (single self-contained executable, zero external DLLs).

</details>

---

## Data & Privacy

All settings, tasks, hydration logs, focus history, shelf links, and optional **DPAPI-encrypted** API keys remain strictly local under `%LOCALAPPDATA%\SakuBar`. Network requests are only made when you explicitly use online features (synced lyrics, `.ics` calendar feeds, or cloud AI Quick Ask).

## License

Released under the [MIT License](LICENSE).
