//! Native ultra-low-memory Win32 layered window + system tray host for egui.
//! - Zero OpenGL / Direct3D / WebGPU drivers (~2-4 MB Task Manager RAM)
//! - True per-pixel alpha transparent rounded corners via UpdateLayeredWindow (AC_SRC_ALPHA)
//! - Guaranteed top-center docking & HWND_TOPMOST enforcement above all regular windows
//! - Integrated native Windows System Tray icon on the same event loop (zero extra threads)
//! - Single-instance wake: relaunching brings an already-running notch right back on top
//! - Native `--screenshot <file.png>` capture unfocused & behind other windows (HWND_BOTTOM)

#![cfg(target_os = "windows")]

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::Instant;

use egui::{
    CursorIcon, DroppedFile, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput,
    Rect, Vec2, ViewportId,
};

use crate::raster::{FrameBuffer, TextureStore};
use crate::settings::DockStyle;
use crate::state::{AppState, LaunchOptions, NotchMode};
use crate::{sys, ui};

type HWND = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HGDIOBJ = *mut c_void;
type HINSTANCE = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HMENU = *mut c_void;
type HDROP = *mut c_void;
type HMONITOR = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const GWL_EXSTYLE: i32 = -20;

const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const SW_SHOW: i32 = 5;
const SW_SHOWNA: i32 = 8;

const HWND_BOTTOM: HWND = 1isize as HWND;
const HWND_TOPMOST: HWND = (-1isize) as HWND;
const HWND_NOTOPMOST: HWND = (-2isize) as HWND;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_SHOWWINDOW: u32 = 0x0040;
const ERROR_ALREADY_EXISTS: u32 = 183;

const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
const LOGPIXELSX: i32 = 88;

const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_QUIT: u32 = 0x0012;
const PM_REMOVE: u32 = 0x0001;
const WM_SETCURSOR: u32 = 0x0020;
const WM_DISPLAYCHANGE: u32 = 0x007E;
const WM_NCLBUTTONDOWN: u32 = 0x00A1;
const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_CHAR: u32 = 0x0102;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_SYSKEYUP: u32 = 0x0105;
const WM_TIMER: u32 = 0x0113;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_MBUTTONDOWN: u32 = 0x0207;
const WM_MBUTTONUP: u32 = 0x0208;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_DROPFILES: u32 = 0x0233;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_DPICHANGED: u32 = 0x02E0;
const WM_HOTKEY: u32 = 0x0312;
const WM_APP: u32 = 0x8000;
const WM_TRAYICON: u32 = WM_APP + 1;
const WM_WAKE_NOTCH: u32 = WM_APP + 2;
/// Foreground-change topmost sync message (WM_APP + 8).
const WM_FOREGROUND_SYNC: u32 = 0x8008;

/// Global hotkeys: Ctrl + Alt + Space (Ask) and Ctrl + Alt + T (Smart OCR).
const HOTKEY_ASK_ID: i32 = 0x4E41;
const HOTKEY_OCR_ID: i32 = 0x4E42;
const MOD_CTRL_ALT_NOREPEAT: u32 = 0x4003;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

const HTCAPTION: usize = 2;
const HTCLIENT: usize = 1;
const TME_LEAVE: u32 = 0x0000_0002;

const NIF_MESSAGE: u32 = 0x0000_0001;
const NIF_ICON: u32 = 0x0000_0002;
const NIF_TIP: u32 = 0x0000_0004;
const NIM_ADD: u32 = 0x0000_0000;
const NIM_MODIFY: u32 = 0x0000_0001;
const NIM_DELETE: u32 = 0x0000_0002;

const MF_STRING: u32 = 0x0000_0000;
const MF_SEPARATOR: u32 = 0x0000_0800;
const TPM_RETURNCMD: u32 = 0x0100;
const TPM_NONOTIFY: u32 = 0x0080;
const TPM_BOTTOMALIGN: u32 = 0x0020;

const ID_TOGGLE: usize = 1001;
const ID_EXPANDED: usize = 1002;
const ID_COLLAPSED: usize = 1003;
const ID_ASK: usize = 1006;
const ID_OCR: usize = 1007;
const ID_SETTINGS: usize = 1004;
const ID_EXIT: usize = 1005;

const TIMER_ID: usize = 1;

const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;
const ULW_ALPHA: u32 = 0x0000_0002;

const IDC_ARROW: *const u16 = 32512usize as *const u16;
const IDC_IBEAM: *const u16 = 32513usize as *const u16;
const IDC_HAND: *const u16 = 32649usize as *const u16;
const IDI_APPLICATION: *const u16 = 32512usize as *const u16;

const VK_BACK: u32 = 0x08;
const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;
const VK_ESCAPE: u32 = 0x1B;
const VK_SPACE: u32 = 0x20;
const VK_PRIOR: u32 = 0x21;
const VK_NEXT: u32 = 0x22;
const VK_END: u32 = 0x23;
const VK_HOME: u32 = 0x24;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_DELETE: u32 = 0x2E;

#[repr(C)]
#[derive(Clone, Copy)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MONITORINFO {
    cb_size: u32,
    rc_monitor: RECT,
    rc_work: RECT,
    dw_flags: u32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    w_param: WPARAM,
    l_param: LPARAM,
    time: u32,
    pt: POINT,
}

#[repr(C)]
struct WNDCLASSW {
    style: u32,
    lpfn_wnd_proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: HINSTANCE,
    h_icon: HICON,
    h_cursor: HCURSOR,
    hbr_background: HBRUSH,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
}

#[repr(C)]
struct TRACKMOUSEEVENT {
    cb_size: u32,
    dw_flags: u32,
    hwnd_track: HWND,
    dw_hover_time: u32,
}

#[repr(C)]
struct BITMAPINFOHEADER {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BITMAPINFO {
    bmi_header: BITMAPINFOHEADER,
    bmi_colors: [u32; 1],
}

#[repr(C)]
struct BLENDFUNCTION {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
struct ICONINFO {
    f_icon: i32,
    x_hotspot: u32,
    y_hotspot: u32,
    hbm_mask: HBITMAP,
    hbm_color: HBITMAP,
}

#[repr(C)]
struct NOTIFYICONDATAW {
    cb_size: u32,
    hwnd: HWND,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: HICON,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_timeout_or_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: [u8; 16],
    h_balloon_icon: HICON,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> HINSTANCE;
    fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
    fn GetProcAddress(h_module: HINSTANCE, lp_proc_name: *const u8) -> *const c_void;
    fn CreateMutexW(
        lp_mutex_attributes: *const c_void,
        b_initial_owner: i32,
        lp_name: *const u16,
    ) -> *mut c_void;
    fn GetLastError() -> u32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn SetProcessDPIAware() -> i32;
    fn RegisterClassW(wc: *const WNDCLASSW) -> u16;
    fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> HWND;
    fn CreateWindowExW(
        dw_ex_style: u32,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: u32,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        hwnd_parent: HWND,
        h_menu: HMENU,
        h_instance: HINSTANCE,
        lp_param: *mut c_void,
    ) -> HWND;
    fn DestroyWindow(hwnd: HWND) -> i32;
    fn ShowWindow(hwnd: HWND, n_cmd_show: i32) -> i32;
    fn BringWindowToTop(hwnd: HWND) -> i32;
    fn SetWindowPos(
        hwnd: HWND,
        hwnd_insert_after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: u32,
    ) -> i32;
    fn GetWindowRect(hwnd: HWND, lp_rect: *mut RECT) -> i32;
    fn MonitorFromPoint(pt: POINT, dw_flags: u32) -> HMONITOR;
    fn GetMonitorInfoW(h_monitor: HMONITOR, lpmi: *mut MONITORINFO) -> i32;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    fn GetMessageW(lp_msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn PeekMessageW(lp_msg: *mut MSG, hwnd: HWND, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(lp_msg: *const MSG) -> i32;
    fn DispatchMessageW(lp_msg: *const MSG) -> LRESULT;
    fn PostQuitMessage(n_exit_code: i32);
    fn PostMessageW(hwnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> i32;
    fn SendMessageW(hwnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    fn SetTimer(hwnd: HWND, id: usize, elapse_ms: u32, func: *const c_void) -> usize;
    fn KillTimer(hwnd: HWND, id: usize) -> i32;
    fn GetDC(hwnd: HWND) -> HDC;
    fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
    fn UpdateLayeredWindow(
        hwnd: HWND,
        hdc_dst: HDC,
        ppt_dst: *const POINT,
        psize: *const SIZE,
        hdc_src: HDC,
        ppt_src: *const POINT,
        cr_key: u32,
        pblend: *const BLENDFUNCTION,
        dw_flags: u32,
    ) -> i32;
    fn LoadIconW(h_instance: HINSTANCE, lp_icon_name: *const u16) -> HICON;
    fn CreateIconIndirect(piconinfo: *const ICONINFO) -> HICON;
    fn DestroyIcon(h_icon: HICON) -> i32;
    fn GetWindowLongPtrW(hwnd: HWND, n_index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWND, n_index: i32, dw_new_long: isize) -> isize;
    fn LoadCursorW(h_instance: HINSTANCE, lp_cursor_name: *const u16) -> HCURSOR;
    fn SetCursor(h_cursor: HCURSOR) -> HCURSOR;
    fn SetCapture(hwnd: HWND) -> HWND;
    fn ReleaseCapture() -> i32;
    fn TrackMouseEvent(lp_event_track: *mut TRACKMOUSEEVENT) -> i32;
    fn GetKeyState(n_virt_key: i32) -> i16;
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(h_menu: HMENU, u_flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(
        h_menu: HMENU,
        u_flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const c_void,
    ) -> i32;
    fn DestroyMenu(h_menu: HMENU) -> i32;
    fn GetCursorPos(lp_point: *mut POINT) -> i32;
    fn SetForegroundWindow(hwnd: HWND) -> i32;
    fn RegisterWindowMessageW(lp_string: *const u16) -> u32;
    fn RegisterHotKey(hwnd: HWND, id: i32, fs_modifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
    fn SetWinEventHook(
        event_min: u32,
        event_max: u32,
        hmod_win_event_proc: HINSTANCE,
        pfn_win_event_proc: unsafe extern "system" fn(
            *mut c_void,
            u32,
            HWND,
            i32,
            i32,
            u32,
            u32,
        ),
        id_process: u32,
        id_thread: u32,
        dw_flags: u32,
    ) -> *mut c_void;
    fn UnhookWinEvent(h_win_event_hook: *mut c_void) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> i32;
    fn CreateDIBSection(
        hdc: HDC,
        pbmi: *const BITMAPINFO,
        usage: u32,
        ppv_bits: *mut *mut c_void,
        h_section: *mut c_void,
        offset: u32,
    ) -> HBITMAP;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(ho: HGDIOBJ) -> i32;
    fn CreateBitmap(
        n_width: i32,
        n_height: i32,
        n_planes: u32,
        n_bit_count: u32,
        lp_bits: *const c_void,
    ) -> HBITMAP;
    fn GdiFlush() -> i32;
    fn GetDeviceCaps(hdc: HDC, index: i32) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(dw_message: u32, lp_data: *const NOTIFYICONDATAW) -> i32;
    fn DragAcceptFiles(hwnd: HWND, f_accept: i32);
    fn DragQueryFileW(h_drop: HDROP, i_file: u32, lpsz_file: *mut u16, cch: u32) -> u32;
    fn DragFinish(h_drop: HDROP);
}

struct DibSurface {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u32,
    cap_w: i32,
    cap_h: i32,
}

impl DibSurface {
    fn empty() -> Self {
        Self {
            mem_dc: null_mut(),
            bitmap: null_mut(),
            old_obj: null_mut(),
            bits: null_mut(),
            cap_w: 0,
            cap_h: 0,
        }
    }

    /// Reuses existing GDI DIB backing surface across spring resize steps to avoid
    /// per-frame kernel bitmap allocations during expand/collapse animations.
    unsafe fn ensure(&mut self, w: i32, h: i32) {
        if w <= 0 || h <= 0 || w > 4096 || h > 2880 {
            return;
        }
        if !self.bitmap.is_null() && w <= self.cap_w && h <= self.cap_h {
            return;
        }
        let alloc_w = w.max(self.cap_w).min(4096);
        let alloc_h = h.max(self.cap_h).min(2880);
        self.destroy();
        let screen_dc = GetDC(null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmi_header: BITMAPINFOHEADER {
                bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                bi_width: alloc_w,
                bi_height: -alloc_h, // top-down DIB
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: BI_RGB,
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [0],
        };
        let mut bits: *mut c_void = null_mut();
        let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), screen_dc);
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            return;
        }
        let old_obj = SelectObject(mem_dc, bitmap);
        self.mem_dc = mem_dc;
        self.bitmap = bitmap;
        self.old_obj = old_obj;
        self.bits = bits as *mut u32;
        self.cap_w = alloc_w;
        self.cap_h = alloc_h;
    }

    unsafe fn destroy(&mut self) {
        if !self.mem_dc.is_null() {
            if !self.old_obj.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            DeleteDC(self.mem_dc);
        }
        self.mem_dc = null_mut();
        self.bitmap = null_mut();
        self.old_obj = null_mut();
        self.bits = null_mut();
        self.cap_w = 0;
        self.cap_h = 0;
    }

    unsafe fn present(
        &self,
        hwnd: HWND,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        pixels: &[u32],
        const_alpha: u8,
    ) {
        if self.mem_dc.is_null()
            || self.bits.is_null()
            || w <= 0
            || h <= 0
            || w > self.cap_w
            || h > self.cap_h
        {
            return;
        }
        let wu = w as usize;
        let hu = h as usize;
        let stride = self.cap_w as usize;
        let Some(expected) = wu.checked_mul(hu) else {
            return;
        };
        if pixels.len() < expected {
            return;
        }
        // SAFETY: `self.bits` points to a 32bpp DIB section of `cap_w * cap_h` u32 pixels.
        if wu == stride {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, expected);
        } else {
            for row in 0..hu {
                std::ptr::copy_nonoverlapping(
                    pixels.as_ptr().add(row * wu),
                    self.bits.add(row * stride),
                    wu,
                );
            }
        }
        GdiFlush();
        let screen_dc = GetDC(null_mut());
        let pt_dst = POINT { x, y };
        let pt_src = POINT { x: 0, y: 0 };
        let size = SIZE { cx: w, cy: h };
        let blend = BLENDFUNCTION {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: const_alpha,
            alpha_format: AC_SRC_ALPHA,
        };
        UpdateLayeredWindow(
            hwnd,
            screen_dc,
            &pt_dst,
            &size,
            self.mem_dc,
            &pt_src,
            0,
            &blend,
            ULW_ALPHA,
        );
        ReleaseDC(null_mut(), screen_dc);
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            self.destroy();
        }
    }
}

struct HostState {
    hwnd: HWND,
    ctx: egui::Context,
    app: AppState,
    textures: TextureStore,
    fb: FrameBuffer,
    dib: DibSurface,
    start_instant: Instant,
    last_frame_instant: Instant,
    last_paint_instant: Instant,
    last_activity_instant: Instant,
    last_topmost_enforce: Instant,
    last_max_check: Instant,
    events: Vec<Event>,
    dropped_files: Vec<DroppedFile>,
    mouse_tracked: bool,
    mouse_captured: bool,
    pressed_buttons: u8,
    cursor_icon: CursorIcon,
    ppp: f32,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    user_positioned: bool,
    in_modal_drag: bool,
    ocr_overlay_hidden: bool,
    last_dock_style: u32,
    last_monitor_index: u32,
    timer_ms: u32,
    tray_added: bool,
    custom_icon: HICON,
    last_tray_tip: String,
    last_ghost: bool,
    taskbar_created_msg: u32,
    fg_hook: *mut c_void,
    dirty: bool,
    last_hidden: bool,
    last_second: u32,
    last_global_cursor: POINT,
    pending_surrogate: Option<u16>,
}

#[derive(Default)]
struct StepAction {
    should_destroy: bool,
    start_drag: bool,
    pick_file: bool,
}

/// Panic-safe RefCell helper for `wnd_proc` so re-entrant Win32 callbacks never panic across FFI.
fn with_host_mut<R>(f: impl FnOnce(&mut HostState) -> R) -> Option<R> {
    HOST.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut guard| guard.as_mut().map(f))
    })
}

/// Enables Per-Monitor DPI Awareness v2 (Windows 10 1703+) with fallback to system DPI awareness.
unsafe fn enable_dpi_awareness() {
    let user32 = GetModuleHandleW(to_wide("user32.dll").as_ptr());
    if !user32.is_null() {
        let p = GetProcAddress(user32, b"SetProcessDpiAwarenessContext\0".as_ptr());
        if !p.is_null() {
            type FnSetDpiCtx = unsafe extern "system" fn(*mut c_void) -> i32;
            let f: FnSetDpiCtx = std::mem::transmute(p);
            const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: *mut c_void = (-4isize) as *mut c_void;
            if f(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 {
                return;
            }
        }
    }
    SetProcessDPIAware();
}

static HOOK_TARGET_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static TASKBAR_CREATED_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static VSYNC_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Posts WM_FOREGROUND_SYNC whenever another window takes focus so the notch can
/// immediately sync fullscreen visibility or re-assert HWND_TOPMOST above the new foreground app.
unsafe extern "system" fn win_event_fg_proc(
    _hook: *mut c_void,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    let target = HOOK_TARGET_HWND.load(std::sync::atomic::Ordering::Relaxed);
    if target != 0 {
        PostMessageW(target as HWND, WM_FOREGROUND_SYNC, 0, 0);
    }
}

thread_local! {
    static HOST: RefCell<Option<HostState>> = const { RefCell::new(None) };
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Resolves the configured monitor, falling back cleanly to the primary monitor
/// (never cursor-following) when `monitor_index` is out of range after unplugging a display.
fn target_monitor<'a>(
    monitors: &'a [sys::MonitorDesc],
    monitor_index: u32,
) -> Option<&'a sys::MonitorDesc> {
    monitors
        .get(monitor_index as usize)
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first())
}

/// Fallback primary monitor work rect when `monitors` is unexpectedly empty.
unsafe fn primary_work_rect_fallback() -> RECT {
    let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cb_size = std::mem::size_of::<MONITORINFO>() as u32;
    if !hmon.is_null() && GetMonitorInfoW(hmon, &mut mi) != 0 {
        return mi.rc_work;
    }
    RECT {
        left: 0,
        top: 0,
        right: sys::primary_screen_width() as i32,
        bottom: 1040,
    }
}

/// Computes exact docked position on the selected monitor using `rc_work` so Settings
/// and edge-docked modes never clip behind top/side/bottom taskbars or overflow adjacent screens.
unsafe fn dock_pos_for(
    monitors: &[sys::MonitorDesc],
    monitor_index: u32,
    win_w: i32,
    win_h: i32,
    dock_style: DockStyle,
    settings_open: bool,
    ppp: f32,
) -> (i32, i32) {
    let work = if let Some(m) = target_monitor(monitors, monitor_index) {
        RECT {
            left: m.work_left,
            top: m.work_top,
            right: m.work_right,
            bottom: m.work_bottom,
        }
    } else {
        primary_work_rect_fallback()
    };
    let work_w = (work.right - work.left).max(1);
    let work_h = (work.bottom - work.top).max(1);
    let min_x = work.left;
    let max_x = (work.right - win_w).max(work.left);
    let min_y = work.top;
    let max_y = (work.bottom - win_h).max(work.top);

    let inset_pad = (6.0 * ppp).round() as i32;
    let side_settings_pad = (10.0 * ppp).round() as i32;

    let (x, y) = if settings_open {
        match dock_style {
            DockStyle::TopEdge | DockStyle::Floating => {
                (work.left + (work_w - win_w) / 2, work.top + inset_pad)
            }
            DockStyle::LeftEdge => (
                work.left + side_settings_pad,
                work.top + (work_h - win_h) / 2,
            ),
            DockStyle::RightEdge => (
                work.right - win_w - side_settings_pad,
                work.top + (work_h - win_h) / 2,
            ),
        }
    } else {
        match dock_style {
            DockStyle::TopEdge => (work.left + (work_w - win_w) / 2, work.top),
            DockStyle::Floating => (work.left + (work_w - win_w) / 2, work.top + inset_pad),
            DockStyle::LeftEdge => (work.left, work.top + (work_h - win_h) / 2),
            DockStyle::RightEdge => (work.right - win_w, work.top + (work_h - win_h) / 2),
        }
    };

    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

unsafe fn system_dpi_scale() -> f32 {
    let dc = GetDC(null_mut());
    let dpi = if !dc.is_null() {
        let d = GetDeviceCaps(dc, LOGPIXELSX);
        ReleaseDC(null_mut(), dc);
        d
    } else {
        96
    };
    (dpi as f32 / 96.0).clamp(1.0, 4.0)
}

unsafe fn enforce_topmost(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, show: bool) {
    let mut flags = SWP_NOACTIVATE;
    if show {
        flags |= SWP_SHOWWINDOW;
    }
    SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, flags);
}

fn current_modifiers() -> Modifiers {
    unsafe {
        let shift = (GetKeyState(VK_SHIFT) as u16 & 0x8000) != 0;
        let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
        let alt = (GetKeyState(VK_MENU) as u16 & 0x8000) != 0;
        Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd: false,
            // Guard AltGr (Ctrl+Alt on European layouts) from triggering Ctrl+A/C/X/V shortcuts
            command: ctrl && !alt,
        }
    }
}

fn vk_to_egui_key(vk: u32) -> Option<Key> {
    Some(match vk {
        VK_BACK => Key::Backspace,
        VK_TAB => Key::Tab,
        VK_RETURN => Key::Enter,
        VK_ESCAPE => Key::Escape,
        VK_SPACE => Key::Space,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_END => Key::End,
        VK_HOME => Key::Home,
        VK_LEFT => Key::ArrowLeft,
        VK_UP => Key::ArrowUp,
        VK_RIGHT => Key::ArrowRight,
        VK_DOWN => Key::ArrowDown,
        VK_DELETE => Key::Delete,
        0x30 => Key::Num0,
        0x31 => Key::Num1,
        0x32 => Key::Num2,
        0x33 => Key::Num3,
        0x34 => Key::Num4,
        0x35 => Key::Num5,
        0x36 => Key::Num6,
        0x37 => Key::Num7,
        0x38 => Key::Num8,
        0x39 => Key::Num9,
        0x41 => Key::A,
        0x42 => Key::B,
        0x43 => Key::C,
        0x44 => Key::D,
        0x45 => Key::E,
        0x46 => Key::F,
        0x47 => Key::G,
        0x48 => Key::H,
        0x49 => Key::I,
        0x4A => Key::J,
        0x4B => Key::K,
        0x4C => Key::L,
        0x4D => Key::M,
        0x4E => Key::N,
        0x4F => Key::O,
        0x50 => Key::P,
        0x51 => Key::Q,
        0x52 => Key::R,
        0x53 => Key::S,
        0x54 => Key::T,
        0x55 => Key::U,
        0x56 => Key::V,
        0x57 => Key::W,
        0x58 => Key::X,
        0x59 => Key::Y,
        0x5A => Key::Z,
        _ => return None,
    })
}

fn lparam_pos(l_param: LPARAM, ppp: f32) -> Pos2 {
    let x = (l_param & 0xFFFF) as i16 as f32 / ppp;
    let y = ((l_param >> 16) & 0xFFFF) as i16 as f32 / ppp;
    Pos2::new(x, y)
}

/// Procedurally generates a crisp 32x32 ARGB SakuBar Neo-Bento Squircle icon via `CreateIconIndirect`
/// (matching the PE application icon) so the live system tray icon is unmistakably SakuBar.
unsafe fn create_custom_app_icon() -> HICON {
    const W: i32 = 32;
    const H: i32 = 32;
    let screen_dc = GetDC(null_mut());
    let bmi = BITMAPINFO {
        bmi_header: BITMAPINFOHEADER {
            bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            bi_width: W,
            bi_height: -H,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [0],
    };
    let mut bits: *mut c_void = null_mut();
    let color_bmp = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    ReleaseDC(null_mut(), screen_dc);
    if color_bmp.is_null() || bits.is_null() {
        return null_mut();
    }
    let sd_rbox = |px: f32, py: f32, bx: f32, by: f32, r: f32| -> f32 {
        let dx = px.abs() - bx + r;
        let dy = py.abs() - by + r;
        (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r
    };
    let blend = |dst: &mut [f32; 3], r: f32, g: f32, b: f32, a: f32| {
        let a = a.clamp(0.0, 1.0);
        let inv = 1.0 - a;
        dst[0] = r * a + dst[0] * inv;
        dst[1] = g * a + dst[1] * inv;
        dst[2] = b * a + dst[2] * inv;
    };
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (W * H) as usize);
    let aa = 1.25 / (W as f32);
    for y in 0..H {
        for x in 0..W {
            let nx = ((x as f32 + 0.5) / W as f32) * 2.0 - 1.0;
            let ny = ((y as f32 + 0.5) / H as f32) * 2.0 - 1.0;
            let d_outer = sd_rbox(nx, ny, 0.92, 0.92, 0.44);
            let alpha = ((0.0 - d_outer) / aa + 0.5).clamp(0.0, 1.0);
            if alpha <= 0.001 {
                px[(y * W + x) as usize] = 0;
                continue;
            }
            let bg_t = ((ny + 0.92) / 1.84).clamp(0.0, 1.0);
            let mut c = [
                21.0 * (1.0 - bg_t) + 9.0 * bg_t,
                28.0 * (1.0 - bg_t) + 13.0 * bg_t,
                46.0 * (1.0 - bg_t) + 22.0 * bg_t,
            ];
            let rim = ((d_outer + 0.08) / aa + 0.5).clamp(0.0, 1.0);
            blend(&mut c, 138.0, 178.0, 232.0, rim * 0.42);
            // Left hero pocket tile (Aurora Cyan -> Indigo)
            let d_hero = sd_rbox(nx + 0.31, ny, 0.29, 0.59, 0.17);
            let hcov = ((0.0 - d_hero) / aa + 0.5).clamp(0.0, 1.0);
            if hcov > 0.001 {
                let ht = (((nx + 0.60) * 0.45 + (ny + 0.59) * 0.65) / 1.15).clamp(0.0, 1.0);
                blend(&mut c, 56.0 * (1.0 - ht) + 99.0 * ht, 232.0 * (1.0 - ht) + 102.0 * ht, 255.0 * (1.0 - ht) + 241.0 * ht, hcov);
                let sx = (nx + 0.31).abs();
                let sy = (ny + 0.02).abs();
                let d_sp = (sx.powf(0.62) + sy.powf(0.62)).powf(1.0 / 0.62) - 0.16;
                blend(&mut c, 248.0, 253.0, 255.0, ((0.0 - d_sp) / (aa * 1.2) + 0.5).clamp(0.0, 1.0) * hcov);
            }
            // Top-right tile + cyan bar
            let d_tr = sd_rbox(nx - 0.34, ny + 0.31, 0.27, 0.28, 0.14);
            let trcov = ((0.0 - d_tr) / aa + 0.5).clamp(0.0, 1.0);
            if trcov > 0.001 {
                blend(&mut c, 30.0, 40.0, 62.0, trcov);
                let d_bar = sd_rbox(nx - 0.34, ny + 0.31, 0.15, 0.055, 0.045);
                blend(&mut c, 96.0, 224.0, 255.0, ((0.0 - d_bar) / aa + 0.5).clamp(0.0, 1.0) * trcov);
            }
            // Bottom-right tile + twin status dots
            let d_br = sd_rbox(nx - 0.34, ny - 0.31, 0.27, 0.28, 0.14);
            let brcov = ((0.0 - d_br) / aa + 0.5).clamp(0.0, 1.0);
            if brcov > 0.001 {
                blend(&mut c, 26.0, 35.0, 54.0, brcov);
                let d1 = ((nx - 0.255).powi(2) + (ny - 0.31).powi(2)).sqrt() - 0.072;
                blend(&mut c, 52.0, 211.0, 153.0, ((0.0 - d1) / aa + 0.5).clamp(0.0, 1.0) * brcov);
                let d2 = ((nx - 0.425).powi(2) + (ny - 0.31).powi(2)).sqrt() - 0.072;
                blend(&mut c, 251.0, 191.0, 36.0, ((0.0 - d2) / aa + 0.5).clamp(0.0, 1.0) * brcov);
            }
            let a_u8 = (alpha * 255.0).round().clamp(0.0, 255.0) as u32;
            let r_u8 = (c[0] * alpha).round().clamp(0.0, a_u8 as f32) as u32;
            let g_u8 = (c[1] * alpha).round().clamp(0.0, a_u8 as f32) as u32;
            let b_u8 = (c[2] * alpha).round().clamp(0.0, a_u8 as f32) as u32;
            px[(y * W + x) as usize] = (a_u8 << 24) | (r_u8 << 16) | (g_u8 << 8) | b_u8;
        }
    }
    let mask_bytes = [0u8; 128];
    let mask_bmp = CreateBitmap(W, H, 1, 1, mask_bytes.as_ptr() as *const c_void);
    let ii = ICONINFO {
        f_icon: 1,
        x_hotspot: 0,
        y_hotspot: 0,
        hbm_mask: mask_bmp,
        hbm_color: color_bmp,
    };
    let hicon = CreateIconIndirect(&ii);
    DeleteObject(color_bmp);
    if !mask_bmp.is_null() {
        DeleteObject(mask_bmp);
    }
    // Return null_mut() on failure so DestroyIcon is never called on shared IDI_APPLICATION
    hicon
}

unsafe fn add_tray_icon(hwnd: HWND, h_icon: HICON, tip_text: &str) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = 1;
    nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.u_callback_message = WM_TRAYICON;
    nid.h_icon = if h_icon.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        h_icon
    };
    let tip = to_wide(tip_text);
    let n = tip.len().min(nid.sz_tip.len() - 1);
    nid.sz_tip[..n].copy_from_slice(&tip[..n]);
    nid.sz_tip[n] = 0;
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn update_tray_tooltip(hwnd: HWND, tip_text: &str) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = 1;
    nid.u_flags = NIF_TIP;
    let tip = to_wide(tip_text);
    let n = tip.len().min(nid.sz_tip.len() - 1);
    nid.sz_tip[..n].copy_from_slice(&tip[..n]);
    nid.sz_tip[n] = 0;
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

static HIGH_RES_TIMER_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

struct WinmmApi {
    begin: usize,
    end: usize,
}

static WINMM_API: std::sync::OnceLock<Option<WinmmApi>> = std::sync::OnceLock::new();

/// Dynamically toggles 1 ms Windows multimedia timer resolution via cached `winmm.dll`
/// ONLY while animations are running so 60 FPS timers don't quantize to 31.25 ms (32 FPS),
/// and releases immediately when idle for zero battery overhead.
unsafe fn set_high_res_timer(enable: bool) {
    let was = HIGH_RES_TIMER_ACTIVE.swap(enable, std::sync::atomic::Ordering::Relaxed);
    if was == enable {
        return;
    }
    let Some(api) = WINMM_API
        .get_or_init(|| {
            let hmod = LoadLibraryW(to_wide("winmm.dll").as_ptr());
            if hmod.is_null() {
                return None;
            }
            let begin = GetProcAddress(hmod, b"timeBeginPeriod\0".as_ptr()) as usize;
            let end = GetProcAddress(hmod, b"timeEndPeriod\0".as_ptr()) as usize;
            if begin == 0 || end == 0 {
                return None;
            }
            Some(WinmmApi { begin, end })
        })
        .as_ref()
    else {
        return;
    };
    type FnTimePeriod = unsafe extern "system" fn(u32) -> u32;
    let sym = if enable { api.begin } else { api.end };
    let f: FnTimePeriod = std::mem::transmute(sym);
    let _ = f(1);
}

/// Synchronizes active spring animations directly to the Windows DWM monitor VSync
/// (60 / 120 / 144 Hz) with zero busy-spin and zero WM_TIMER jitter.
unsafe fn dwm_flush() -> bool {
    use std::sync::OnceLock;
    static DWM_FLUSH_FN: OnceLock<usize> = OnceLock::new();
    let ptr = *DWM_FLUSH_FN.get_or_init(|| {
        let hmod = LoadLibraryW(to_wide("dwmapi.dll").as_ptr());
        if hmod.is_null() {
            return 0;
        }
        GetProcAddress(hmod, b"DwmFlush\0".as_ptr()) as usize
    });
    if ptr != 0 {
        type FnDwmFlush = unsafe extern "system" fn() -> i32;
        let f: FnDwmFlush = std::mem::transmute(ptr);
        return f() >= 0;
    }
    false
}

impl HostState {
    /// Effective pixels-per-point combining target monitor DPI and user Notch Size preset
    /// (`dpi_scale * notch_scale`), clamped to fit within the target monitor's work area.
    fn effective_ppp(&self) -> f32 {
        if self.app.screenshot_path.is_some() {
            return 1.0;
        }
        let mon = target_monitor(&self.app.monitors, self.app.settings.monitor_index);
        if self.app.settings_open {
            let base = self.ppp.clamp(1.0, 4.0);
            if let Some(m) = mon {
                let (lw, lh) = self.app.live_canvas_size();
                let work_w = (m.work_right - m.work_left).max(320) as f32;
                let work_h = (m.work_bottom - m.work_top).max(240) as f32;
                let max_fit = ((work_w - 16.0) / lw.max(1.0)).min((work_h - 16.0) / lh.max(1.0));
                return base.min(max_fit).clamp(0.75, 4.0);
            }
            return base;
        }
        let notch_scale = if self.app.settings.notch_size_pct == 0 {
            let mon_w = mon
                .map(|m| (m.right - m.left) as f32)
                .unwrap_or_else(sys::primary_screen_width);
            if mon_w >= 3000.0 {
                1.30
            } else if mon_w >= 2400.0 {
                1.15
            } else {
                1.0
            }
        } else {
            self.app.settings.scale_factor()
        };
        let raw = (self.ppp * notch_scale).clamp(0.8, 4.0);
        if let Some(m) = mon {
            let (lw, lh) = self.app.live_canvas_size();
            let work_w = (m.work_right - m.work_left).max(320) as f32;
            let work_h = (m.work_bottom - m.work_top).max(240) as f32;
            let max_fit = (work_w / lw.max(1.0)).min(work_h / lh.max(1.0));
            raw.min(max_fit).clamp(0.75, 4.0)
        } else {
            raw
        }
    }

    /// Recomputes `win_w`/`win_h` and docked `(win_x, win_y)` for the current mode/settings
    /// BEFORE showing or positioning the window on wake/tray commands.
    fn sync_geometry_for_current_mode(&mut self) {
        let is_screenshot = self.app.screenshot_path.is_some();
        if !is_screenshot {
            if let Some(mon) = target_monitor(&self.app.monitors, self.app.settings.monitor_index) {
                self.ppp = mon.dpi_scale.clamp(1.0, 4.0);
            }
        }
        let eff_ppp = self.effective_ppp();
        let (logical_w, logical_h) = if is_screenshot {
            (
                self.app.spring_w.value.round().max(48.0),
                self.app.spring_h.value.round().max(10.0),
            )
        } else {
            self.app.live_canvas_size()
        };
        self.win_w = (logical_w * eff_ppp).round().max(16.0) as i32;
        self.win_h = (logical_h * eff_ppp).round().max(10.0) as i32;
        if !self.user_positioned || self.app.settings_open {
            unsafe {
                let (x, y) = dock_pos_for(
                    &self.app.monitors,
                    self.app.settings.monitor_index,
                    self.win_w,
                    self.win_h,
                    self.app.settings.dock_style(),
                    self.app.settings_open,
                    self.ppp,
                );
                self.win_x = x;
                self.win_y = y;
            }
        }
    }

    fn set_timer_cadence(&mut self, ms: u32) {
        if self.timer_ms != ms {
            self.timer_ms = ms;
            unsafe {
                set_high_res_timer(ms <= 20);
                SetTimer(self.hwnd, TIMER_ID, ms, null());
            }
        }
    }

    fn apply_visibility(&mut self) {
        let bg_hidden = self.app.hidden_to_tray || self.app.fullscreen_hidden;
        if self.app.screenshot_path.is_none() {
            sys::set_wasapi_hidden(bg_hidden);
        }
        let should_hide = bg_hidden || self.ocr_overlay_hidden;
        if should_hide == self.last_hidden {
            return;
        }
        self.last_hidden = should_hide;
        unsafe {
            if should_hide {
                ShowWindow(self.hwnd, SW_HIDE);
                // Free pixel buffers when silently hidden to tray or fullscreen (keep fast buffers during brief OCR snip)
                if bg_hidden {
                    self.fb.release_memory();
                    self.dib.destroy();
                    sys::trim_memory();
                }
            } else {
                if !self.user_positioned || self.app.settings_open {
                    let (x, y) = dock_pos_for(
                        &self.app.monitors,
                        self.app.settings.monitor_index,
                        self.win_w,
                        self.win_h,
                        self.app.settings.dock_style(),
                        self.app.settings_open,
                        self.ppp,
                    );
                    self.win_x = x;
                    self.win_y = y;
                }
                ShowWindow(self.hwnd, SW_SHOWNA);
                enforce_topmost(self.hwnd, self.win_x, self.win_y, self.win_w, self.win_h, true);
                BringWindowToTop(self.hwnd);
                self.dirty = true;
            }
        }
    }

    /// Runs one tick + render pass. Returns deferred host actions to execute outside `HOST` borrow.
    fn step_and_render(&mut self) -> StepAction {
        let mut action = StepAction::default();
        let now = Instant::now();
        let dt = (now - self.last_frame_instant).as_secs_f32();
        self.last_frame_instant = now;

        let is_screenshot = self.app.screenshot_path.is_some();

        // Feed global screen cursor position relative to notch canvas for live 2D eye-tracking & ghost hit-test
        let mut cursor_moved = false;
        let mut cursor_over_notch = false;
        if !is_screenshot
            && !self.app.hidden_to_tray
            && !self.app.fullscreen_hidden
            && !self.ocr_overlay_hidden
        {
            let mut gpt = POINT { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut gpt) } != 0 {
                let dx = (gpt.x - self.last_global_cursor.x).abs();
                let dy = (gpt.y - self.last_global_cursor.y).abs();
                if dx >= 2 || dy >= 2 {
                    self.last_global_cursor = gpt;
                    cursor_moved = true;
                }
                let eff_ppp = self.effective_ppp().max(0.5);
                let cursor_logical = Pos2::new(
                    (gpt.x - self.win_x) as f32 / eff_ppp,
                    (gpt.y - self.win_y) as f32 / eff_ppp,
                );
                self.app.global_cursor_logical = Some(cursor_logical);

                let lx = gpt.x - self.win_x;
                let ly = gpt.y - self.win_y;
                let in_win = lx >= 0 && ly >= 0 && lx < self.win_w && ly < self.win_h;
                cursor_over_notch = if self.app.last_notch_rect.is_positive() {
                    self.app.last_notch_rect.expand(4.0).contains(cursor_logical)
                } else {
                    in_win
                };

                // Guard against dropped WM_MOUSELEAVE when cursor exits the visible notch bounds
                if self.app.mouse_inside && !self.mouse_captured && !self.last_ghost {
                    let outside_notch = !in_win
                        || (self.app.last_notch_rect.is_positive()
                            && !self.app.last_notch_rect.expand(6.0).contains(cursor_logical));
                    if outside_notch {
                        self.app.mouse_inside = false;
                        self.mouse_tracked = false;
                        self.events.push(Event::PointerGone);
                        self.dirty = true;
                    }
                }
            }
        }

        self.app.tick(dt);

        // Trim startup working-set pages once fonts & layout settle
        if !self.app.did_startup_trim && self.app.frame_count > 10 {
            self.app.did_startup_trim = true;
            sys::trim_memory();
        }

        // Compute Ghost Click-Through from global_cursor_logical vs last_notch_rect (NOT WM_MOUSEMOVE
        // mouse_inside) so WS_EX_TRANSPARENT never oscillates at 60 FPS on WM_MOUSELEAVE.
        if !is_screenshot {
            let want_ghost = sys::is_ctrl_only_held()
                && !self.app.text_input_focused
                && !self.app.settings_open
                && (matches!(
                    self.app.mode,
                    NotchMode::Collapsed | NotchMode::Minimal | NotchMode::Peek
                ) || cursor_over_notch);
            self.app.ghost_mode = want_ghost;
            if want_ghost && cursor_over_notch {
                self.app.hover_leave_timer = 0.0;
            }
            if want_ghost != self.last_ghost {
                self.last_ghost = want_ghost;
                unsafe {
                    let cur = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
                    let next = if want_ghost {
                        cur | (WS_EX_TRANSPARENT as isize)
                    } else {
                        cur & !(WS_EX_TRANSPARENT as isize)
                    };
                    if next != cur {
                        SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
                        SetWindowPos(
                            self.hwnd,
                            null_mut(),
                            0,
                            0,
                            0,
                            0,
                            SWP_FRAMECHANGED
                                | SWP_NOMOVE
                                | SWP_NOSIZE
                                | SWP_NOZORDER
                                | SWP_NOACTIVATE,
                        );
                    }
                }
                self.dirty = true;
            }
        }

        // Check maximized foreground window for Smart Auto-Peek every ~600ms (preserving fg_maximized when notch has focus)
        if !is_screenshot
            && !self.app.hidden_to_tray
            && !self.ocr_overlay_hidden
            && now.duration_since(self.last_max_check).as_millis() >= 600
        {
            self.last_max_check = now;
            if let Some(mon) = target_monitor(&self.app.monitors, self.app.settings.monitor_index) {
                if let Some(maxed) =
                    sys::query_foreground_maximized_on_monitor(self.hwnd as usize, mon)
                {
                    self.app.fg_maximized = maxed;
                }
            }
        }

        // Hide automatically during fullscreen games/videos/slides on the notch's target monitor
        if !is_screenshot
            && !self.app.hidden_to_tray
            && !self.ocr_overlay_hidden
            && now.duration_since(self.last_topmost_enforce).as_millis() >= 1200
        {
            self.last_topmost_enforce = now;
            let fs = self.app.settings.hide_fullscreen
                && target_monitor(&self.app.monitors, self.app.settings.monitor_index)
                    .map(|mon| sys::is_fullscreen_app_active_on_monitor(self.hwnd as usize, mon))
                    .unwrap_or_else(|| sys::is_fullscreen_app_active(self.hwnd as usize));
            self.app.fullscreen_hidden = fs;
            if !fs {
                unsafe {
                    SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            // Refresh live system tray tooltip when playing song / Pomodoro / CPU changes
            if self.tray_added {
                let tip = self.app.current_tray_tooltip();
                if tip != self.last_tray_tip {
                    self.last_tray_tip = tip.clone();
                    unsafe {
                        update_tray_tooltip(self.hwnd, &tip);
                    }
                }
            }
        }

        self.apply_visibility();
        if self.app.hidden_to_tray || self.app.fullscreen_hidden || self.ocr_overlay_hidden {
            self.events.clear();
            self.dropped_files.clear();
            self.set_timer_cadence(if self.ocr_overlay_hidden { 200 } else { 1000 });
            return action;
        }

        let has_input = !self.events.is_empty() || !self.dropped_files.is_empty();
        let second_changed = self.app.now.second != self.last_second;
        if second_changed {
            self.last_second = self.app.now.second;
        }

        let mascot_tracks_cursor = self.app.settings.show_mascot
            && !self.app.settings_open
            && self.app.mode != NotchMode::Peek;
        let cursor_needs_paint = cursor_moved && mascot_tracks_cursor;

        let needs_paint = is_screenshot
            || self.dirty
            || has_input
            || cursor_needs_paint
            || second_changed
            || self.app.is_actively_animating();

        if needs_paint {
            self.dirty = false;
            self.last_paint_instant = now;

            let cur_style = self.app.settings.notch_style;
            if cur_style != self.last_dock_style {
                self.last_dock_style = cur_style;
                self.user_positioned = false;
            }
            let cur_mon = self.app.settings.monitor_index;
            if cur_mon != self.last_monitor_index {
                self.last_monitor_index = cur_mon;
                self.user_positioned = false;
                if !is_screenshot {
                    if let Some(mon) = target_monitor(&self.app.monitors, cur_mon) {
                        self.ppp = mon.dpi_scale.clamp(1.0, 4.0);
                    }
                }
            }

            let eff_ppp = self.effective_ppp();
            let (logical_w, logical_h) = if is_screenshot {
                (
                    self.app.spring_w.value.round().max(48.0),
                    self.app.spring_h.value.round().max(10.0),
                )
            } else {
                // Fixed transparent live canvas prevents DWM per-frame window resize stutter & 1px centering jitter
                self.app.live_canvas_size()
            };
            let target_w = (logical_w * eff_ppp).round().max(16.0) as i32;
            let target_h = (logical_h * eff_ppp).round().max(10.0) as i32;
            let dock_style = self.app.settings.dock_style();
            let auto_dock = !self.user_positioned || self.app.settings_open;

            if target_w != self.win_w || target_h != self.win_h {
                self.win_w = target_w;
                self.win_h = target_h;
                if auto_dock {
                    unsafe {
                        let (x, y) = dock_pos_for(
                            &self.app.monitors,
                            self.app.settings.monitor_index,
                            self.win_w,
                            self.win_h,
                            dock_style,
                            self.app.settings_open,
                            self.ppp,
                        );
                        self.win_x = x;
                        self.win_y = y;
                    }
                }
            } else if auto_dock && !is_screenshot {
                // Keep position aligned cleanly when user switches display, dock style, or opens Settings
                unsafe {
                    let (x, y) = dock_pos_for(
                        &self.app.monitors,
                        self.app.settings.monitor_index,
                        self.win_w,
                        self.win_h,
                        dock_style,
                        self.app.settings_open,
                        self.ppp,
                    );
                    self.win_x = x;
                    self.win_y = y;
                }
            }

            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(logical_w, logical_h),
                )),
                time: Some(self.start_instant.elapsed().as_secs_f64()),
                predicted_dt: 1.0 / 60.0,
                modifiers: current_modifiers(),
                events: std::mem::take(&mut self.events),
                dropped_files: std::mem::take(&mut self.dropped_files),
                focused: !is_screenshot,
                ..Default::default()
            };
            raw.viewports
                .entry(ViewportId::ROOT)
                .or_default()
                .native_pixels_per_point = Some(eff_ppp);

            let output = self.ctx.run(raw, |ctx| {
                ui::render_app(ctx, &mut self.app);
            });
            self.app.text_input_focused = self.ctx.wants_keyboard_input();

            self.cursor_icon = output.platform_output.cursor_icon;
            if !output.platform_output.copied_text.is_empty() {
                sys::clipboard_set_text(&output.platform_output.copied_text);
            }

            // Check if UI hid itself to tray during this frame
            if self.app.hidden_to_tray {
                self.apply_visibility();
                self.set_timer_cadence(1000);
                return action;
            }

            self.textures.apply_delta(&output.textures_delta);
            let clipped = self.ctx.tessellate(output.shapes, eff_ppp);
            self.fb.resize(self.win_w as usize, self.win_h as usize);
            let use_hd_ssaa = is_screenshot || !self.app.spring_moving();
            if use_hd_ssaa {
                self.fb.paint_primitives_ssaa2x(&clipped, &self.textures, eff_ppp);
            } else {
                self.fb.paint_primitives(&clipped, &self.textures, eff_ppp);
                // Ensure one crisp 2x2 SSAA settle frame paints immediately when the spring finishes
                self.dirty = true;
            }

            unsafe {
                let const_alpha = (255.0 * self.app.ghost_alpha).round().clamp(40.0, 255.0) as u8;
                self.dib.ensure(self.win_w, self.win_h);
                self.dib.present(
                    self.hwnd,
                    self.win_x,
                    self.win_y,
                    self.win_w,
                    self.win_h,
                    &self.fb.pixels,
                    const_alpha,
                );
            }

            if self.app.want_drag {
                self.app.want_drag = false;
                action.start_drag = true;
            }
            if self.app.want_pick_file {
                self.app.want_pick_file = false;
                action.pick_file = true;
            }
        }

        // Screenshot automation: draw 36 settled frames cleanly unfocused, save PNG, exit
        if let Some(target_path) = self.app.screenshot_path.clone() {
            self.app.frame_count += 1;
            if self.app.frame_count >= 36 {
                let _ = self.fb.save_png(&target_path);
                self.app.screenshot_saved = true;
                self.app.want_exit = true;
                unsafe {
                    KillTimer(self.hwnd, TIMER_ID);
                }
                action.should_destroy = true;
                return action;
            }
            self.set_timer_cadence(10);
        } else {
            self.app.frame_count = self.app.frame_count.saturating_add(1);
            let active_anim = self.app.spring_moving()
                || self.app.hud.is_some()
                || has_input
                || self.app.ocr_busy
                || self.app.ai_busy
                || self.app.is_actively_animating();
            if active_anim || cursor_needs_paint || self.app.mouse_inside {
                self.last_activity_instant = now;
            }
            let cadence = if active_anim {
                15 // Silky 60 FPS (paired with 1 ms WinMM timer resolution)
            } else if cursor_needs_paint || self.app.hover_leave_timer > 0.0 {
                33 // Smooth 30 FPS eye-tracking only when companion mascot is visible
            } else {
                // Deep idle sleep backoff: lets Windows CPU enter deep C-states when untouched
                let idle_secs = now.duration_since(self.last_activity_instant).as_secs_f32();
                if idle_secs < 2.0 {
                    250 // Gentle settle
                } else if idle_secs < 8.0 {
                    500 // 2 Hz calm idle
                } else {
                    1000 // 1 Hz deep sleep (matches clock-second tick)
                }
            };
            self.set_timer_cadence(cadence);
        }
        action
    }
}

/// Idempotent cleanup for timers, hotkeys, hooks, tray icon, owned icon, and background threads.
/// Invoked both on normal `WM_DESTROY` and when recovering from an unwind inside `run_step`.
unsafe fn cleanup_window_resources(hwnd: HWND) {
    KillTimer(hwnd, TIMER_ID);
    set_high_res_timer(false);
    UnregisterHotKey(hwnd, HOTKEY_ASK_ID);
    UnregisterHotKey(hwnd, HOTKEY_OCR_ID);
    HOOK_TARGET_HWND.store(0, std::sync::atomic::Ordering::Relaxed);
    VSYNC_ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
    with_host_mut(|host| {
        if !host.fg_hook.is_null() {
            UnhookWinEvent(host.fg_hook);
            host.fg_hook = null_mut();
        }
        if host.tray_added {
            remove_tray_icon(hwnd);
            host.tray_added = false;
        }
        if !host.custom_icon.is_null() {
            DestroyIcon(host.custom_icon);
            host.custom_icon = null_mut();
        }
    });
    sys::shutdown_wasapi_bridge();
}

unsafe fn run_step(hwnd: HWND) {
    let step_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.step_and_render()
                } else {
                    StepAction::default()
                }
            } else {
                StepAction::default()
            }
        })
    }));
    let action = match step_res {
        Ok(act) => act,
        Err(_) => {
            crate::logger::error("Recovered panic inside run_step; cleaning up host resources");
            cleanup_window_resources(hwnd);
            DestroyWindow(hwnd);
            return;
        }
    };
    if action.should_destroy {
        DestroyWindow(hwnd);
        return;
    }
    if action.start_drag {
        with_host_mut(|host| {
            host.in_modal_drag = true;
        });
        ReleaseCapture();
        SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let got_rect = GetWindowRect(hwnd, &mut r) != 0;
        let mut gpt = POINT { x: 0, y: 0 };
        let got_cur = GetCursorPos(&mut gpt) != 0;
        with_host_mut(|host| {
            host.in_modal_drag = false;
            host.pressed_buttons = 0;
            host.mouse_captured = false;
            if got_rect {
                host.win_x = r.left;
                host.win_y = r.top;
                host.user_positioned = true;
            }
            let eff_ppp = host.effective_ppp().max(0.5);
            let rel_pos = if got_cur {
                Pos2::new(
                    (gpt.x - host.win_x) as f32 / eff_ppp,
                    (gpt.y - host.win_y) as f32 / eff_ppp,
                )
            } else {
                Pos2::ZERO
            };
            // Synthesize Primary button-up + PointerGone since WM_NCLBUTTONDOWN consumes WM_LBUTTONUP
            host.events.push(Event::PointerButton {
                pos: rel_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: current_modifiers(),
            });
            host.events.push(Event::PointerGone);
            host.dirty = true;
        });
        run_step(hwnd);
        return;
    }
    if action.pick_file {
        with_host_mut(|host| {
            host.in_modal_drag = true;
        });
        SetWindowPos(
            hwnd,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let chosen = sys::pick_file_dialog_owned(hwnd as usize);
        let restore_topmost = with_host_mut(|host| {
            host.in_modal_drag = false;
            host.pressed_buttons = 0;
            host.mouse_captured = false;
            host.last_activity_instant = Instant::now();
            if let Some(path) = chosen {
                host.app.add_shelf_file_path(path);
            }
            host.events.push(Event::PointerGone);
            host.dirty = true;
            !host.app.hidden_to_tray && !host.app.fullscreen_hidden && !host.ocr_overlay_hidden
        })
        .unwrap_or(false);
        if restore_topmost {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        run_step(hwnd);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if !VSYNC_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
                run_step(hwnd);
            }
            return 0;
        }
        WM_WAKE_NOTCH => {
            let want_settings = w_param == 1;
            with_host_mut(|host| {
                host.last_activity_instant = Instant::now();
                host.app.hidden_to_tray = false;
                host.app.fullscreen_hidden = false;
                host.ocr_overlay_hidden = false;
                if want_settings {
                    host.app.settings_open = true;
                } else {
                    host.app.settings_open = false;
                    host.app.mode = NotchMode::Expanded;
                }
                host.app.hover_leave_timer = 0.0;
                host.user_positioned = false;
                host.sync_geometry_for_current_mode();
                host.apply_visibility();
                ShowWindow(hwnd, SW_SHOWNA);
                enforce_topmost(hwnd, host.win_x, host.win_y, host.win_w, host.win_h, true);
                BringWindowToTop(hwnd);
                if want_settings {
                    SetForegroundWindow(hwnd);
                }
                host.dirty = true;
            });
            run_step(hwnd);
            return 0;
        }
        sys::WM_OCR_VISIBILITY => {
            let hide = w_param != 0;
            let seq = l_param as u32;
            let should_render = with_host_mut(|host| {
                host.ocr_overlay_hidden = hide;
                if !hide {
                    host.sync_geometry_for_current_mode();
                    host.last_activity_instant = Instant::now();
                    host.dirty = true;
                }
                host.apply_visibility();
                !hide && !host.app.hidden_to_tray && !host.app.fullscreen_hidden
            })
            .unwrap_or(false);
            if hide {
                sys::ack_ocr_hide(seq);
            } else if should_render {
                run_step(hwnd);
            }
            return 0;
        }
        WM_DPICHANGED => {
            let new_dpi = (w_param & 0xFFFF) as f32;
            if new_dpi >= 72.0 {
                let should_step = with_host_mut(|host| {
                    if host.app.screenshot_path.is_none() {
                        host.ppp = (new_dpi / 96.0).clamp(1.0, 4.0);
                        host.app.monitors = sys::enumerate_monitors();
                        host.dirty = true;
                        !host.in_modal_drag
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
                if should_step {
                    run_step(hwnd);
                }
            }
            return 0;
        }
        WM_DISPLAYCHANGE => {
            with_host_mut(|host| {
                if host.app.screenshot_path.is_none() {
                    host.app.monitors = sys::enumerate_monitors();
                    if let Some(mon) =
                        target_monitor(&host.app.monitors, host.app.settings.monitor_index)
                    {
                        host.ppp = mon.dpi_scale.clamp(1.0, 4.0);
                    }
                    host.user_positioned = false;
                    host.dirty = true;
                }
            });
            run_step(hwnd);
            return 0;
        }
        WM_HOTKEY => {
            let id = w_param as i32;
            let should_step = with_host_mut(|host| {
                host.last_activity_instant = Instant::now();
                if id == HOTKEY_ASK_ID {
                    host.app.hidden_to_tray = false;
                    host.app.fullscreen_hidden = false;
                    host.ocr_overlay_hidden = false;
                    host.app.hover_leave_timer = 0.0;
                    host.app.settings_open = false;
                    host.app.mode = NotchMode::Ask;
                    host.app.ask_request_focus = true;
                    host.app.trigger_bounce();
                    host.sync_geometry_for_current_mode();
                    host.apply_visibility();
                    SetForegroundWindow(hwnd);
                    enforce_topmost(hwnd, host.win_x, host.win_y, host.win_w, host.win_h, true);
                    host.dirty = true;
                    true
                } else if id == HOTKEY_OCR_ID {
                    if !host.app.ocr_busy {
                        host.app.hidden_to_tray = false;
                        host.app.fullscreen_hidden = false;
                        host.app.hover_leave_timer = 0.0;
                        host.ocr_overlay_hidden = true;
                        host.apply_visibility();
                        host.app.trigger_smart_ocr();
                        host.dirty = true;
                    }
                    false
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if should_step {
                run_step(hwnd);
            }
            return 0;
        }
        WM_FOREGROUND_SYNC => {
            // Immediately sync fullscreen state and re-assert HWND_TOPMOST when foreground app changes
            let (should_raise, should_render) = with_host_mut(|host| {
                if host.app.hidden_to_tray
                    || host.ocr_overlay_hidden
                    || host.app.screenshot_path.is_some()
                {
                    return (false, false);
                }
                let was_fs = host.app.fullscreen_hidden;
                let fs = host.app.settings.hide_fullscreen
                    && target_monitor(&host.app.monitors, host.app.settings.monitor_index)
                        .map(|mon| sys::is_fullscreen_app_active_on_monitor(hwnd as usize, mon))
                        .unwrap_or_else(|| sys::is_fullscreen_app_active(hwnd as usize));
                host.app.fullscreen_hidden = fs;
                if fs != was_fs {
                    host.apply_visibility();
                    if !fs {
                        host.dirty = true;
                        return (true, true);
                    }
                    return (false, false);
                }
                (!fs, false)
            })
            .unwrap_or((false, false));
            if should_raise {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            if should_render {
                run_step(hwnd);
            }
            return 0;
        }
        WM_MOUSEMOVE => {
            let should_render_now = with_host_mut(|host| {
                let now = Instant::now();
                host.last_activity_instant = now;
                if !host.mouse_tracked {
                    let mut tme = TRACKMOUSEEVENT {
                        cb_size: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dw_flags: TME_LEAVE,
                        hwnd_track: hwnd,
                        dw_hover_time: 0,
                    };
                    TrackMouseEvent(&mut tme);
                    host.mouse_tracked = true;
                }
                host.app.mouse_inside = true;
                host.app.hover_leave_timer = 0.0;
                let pos = lparam_pos(l_param, host.effective_ppp());
                // Coalesce rapid mouse-move events to avoid redundant rasterization
                if let Some(Event::PointerMoved(prev)) = host.events.last_mut() {
                    *prev = pos;
                } else {
                    host.events.push(Event::PointerMoved(pos));
                }
                host.dirty = true;
                let vsync = VSYNC_ACTIVE.load(std::sync::atomic::Ordering::Relaxed);
                let ready = !vsync && now.duration_since(host.last_paint_instant).as_millis() >= 14;
                if !ready && !vsync {
                    host.set_timer_cadence(15);
                }
                ready
            })
            .unwrap_or(false);
            if should_render_now {
                run_step(hwnd);
            }
            return 0;
        }
        WM_MOUSELEAVE => {
            with_host_mut(|host| {
                host.mouse_tracked = false;
                host.app.mouse_inside = false;
                host.events.push(Event::PointerGone);
                host.dirty = true;
            });
            run_step(hwnd);
            return 0;
        }
        WM_CAPTURECHANGED => {
            with_host_mut(|host| {
                host.mouse_captured = false;
                host.pressed_buttons = 0;
            });
            return 0;
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP => {
            let (button, bit, pressed) = match msg {
                WM_LBUTTONDOWN => (PointerButton::Primary, 1u8, true),
                WM_LBUTTONUP => (PointerButton::Primary, 1u8, false),
                WM_RBUTTONDOWN => (PointerButton::Secondary, 2u8, true),
                WM_RBUTTONUP => (PointerButton::Secondary, 2u8, false),
                WM_MBUTTONDOWN => (PointerButton::Middle, 4u8, true),
                _ => (PointerButton::Middle, 4u8, false),
            };
            let capture_action = with_host_mut(|host| {
                host.last_activity_instant = Instant::now();
                let prev_mask = host.pressed_buttons;
                if pressed {
                    host.pressed_buttons |= bit;
                } else {
                    host.pressed_buttons &= !bit;
                }
                host.mouse_captured = host.pressed_buttons != 0;
                host.app.user_idle_sec = 0;
                let pos = lparam_pos(l_param, host.effective_ppp());
                host.events.push(Event::PointerMoved(pos));
                host.events.push(Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: current_modifiers(),
                });
                host.dirty = true;
                if pressed && prev_mask == 0 {
                    1i8 // set capture
                } else if !pressed && host.pressed_buttons == 0 {
                    -1i8 // release capture
                } else {
                    0i8
                }
            })
            .unwrap_or(0);
            if pressed {
                SetForegroundWindow(hwnd);
            }
            if capture_action > 0 {
                SetCapture(hwnd);
            } else if capture_action < 0 {
                ReleaseCapture();
            }
            run_step(hwnd);
            return 0;
        }
        WM_MOUSEWHEEL => {
            let delta = ((w_param >> 16) as i16) as f32 / 120.0 * 32.0;
            with_host_mut(|host| {
                host.last_activity_instant = Instant::now();
                host.events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, delta),
                    modifiers: current_modifiers(),
                });
                host.dirty = true;
            });
            run_step(hwnd);
            return 0;
        }
        WM_KEYDOWN | WM_KEYUP => {
            let pressed = msg == WM_KEYDOWN;
            let vk = w_param as u32;
            let mods = current_modifiers();
            with_host_mut(|host| {
                host.last_activity_instant = Instant::now();
                // Guard Ctrl shortcuts with !mods.alt so AltGr (Ctrl+Alt) never misfires
                if pressed && mods.ctrl && !mods.alt {
                    match vk {
                        0x43 => host.events.push(Event::Copy),
                        0x58 => host.events.push(Event::Cut),
                        0x56 => {
                            if let Some(text) = sys::clipboard_get_text_direct() {
                                host.events.push(Event::Paste(text));
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(key) = vk_to_egui_key(vk) {
                    host.events.push(Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: mods,
                    });
                }
                host.dirty = true;
            });
            run_step(hwnd);
            return 0;
        }
        WM_SYSKEYDOWN | WM_SYSKEYUP => {
            // Forward system keys (Alt+F4, Alt+Space, etc.) directly to DefWindowProcW
            return DefWindowProcW(hwnd, msg, w_param, l_param);
        }
        WM_CHAR => {
            let unit = (w_param & 0xFFFF) as u16;
            if (0xD800..=0xDBFF).contains(&unit) {
                with_host_mut(|host| host.pending_surrogate = Some(unit));
                return 0;
            }
            let ch_opt = if (0xDC00..=0xDFFF).contains(&unit) {
                let high = with_host_mut(|host| host.pending_surrogate.take()).flatten();
                high.and_then(|hi| {
                    let cp = 0x10000
                        + (((hi as u32 - 0xD800) << 10) | (unit as u32 - 0xDC00));
                    char::from_u32(cp)
                })
            } else {
                with_host_mut(|host| host.pending_surrogate = None);
                if unit >= 0x20 && unit != 0x7F {
                    char::from_u32(unit as u32)
                } else {
                    None
                }
            };
            if let Some(ch) = ch_opt {
                with_host_mut(|host| {
                    host.last_activity_instant = Instant::now();
                    host.events.push(Event::Text(ch.to_string()));
                    host.dirty = true;
                });
                run_step(hwnd);
            }
            return 0;
        }
        WM_DROPFILES => {
            use std::os::windows::ffi::OsStringExt;
            let hdrop = w_param as HDROP;
            let count = DragQueryFileW(hdrop, u32::MAX, null_mut(), 0);
            let mut dropped = Vec::new();
            for i in 0..count {
                let needed = DragQueryFileW(hdrop, i, null_mut(), 0) as usize;
                if needed > 0 && needed < 32_768 {
                    let mut buf = vec![0u16; needed + 1];
                    let len = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32) as usize;
                    if len > 0 {
                        let os = std::ffi::OsString::from_wide(&buf[..len]);
                        let pb = PathBuf::from(os);
                        let name = pb
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("File")
                            .to_string();
                        dropped.push(DroppedFile {
                            path: Some(pb),
                            name,
                            ..Default::default()
                        });
                    }
                }
            }
            DragFinish(hdrop);
            with_host_mut(|host| {
                host.last_activity_instant = Instant::now();
                host.dropped_files.extend(dropped);
                host.dirty = true;
            });
            run_step(hwnd);
            return 0;
        }
        WM_SETCURSOR => {
            if (l_param & 0xFFFF) as usize == HTCLIENT {
                let icon = HOST.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|b| b.as_ref().map(|h| h.cursor_icon))
                        .unwrap_or(CursorIcon::Default)
                });
                let idc = match icon {
                    CursorIcon::PointingHand => IDC_HAND,
                    CursorIcon::Text => IDC_IBEAM,
                    _ => IDC_ARROW,
                };
                SetCursor(LoadCursorW(null_mut(), idc));
                return 1;
            }
        }
        WM_TRAYICON => {
            let ev = (l_param as u32) & 0xFFFF;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                let should_render = with_host_mut(|host| {
                    host.last_activity_instant = Instant::now();
                    host.app.hidden_to_tray = !host.app.hidden_to_tray;
                    host.user_positioned = false;
                    if !host.app.hidden_to_tray {
                        host.sync_geometry_for_current_mode();
                    }
                    host.dirty = true;
                    host.apply_visibility();
                    !host.app.hidden_to_tray
                })
                .unwrap_or(false);
                if should_render {
                    run_step(hwnd);
                }
                return 0;
            } else if ev == WM_RBUTTONUP {
                let menu = CreatePopupMenu();
                if !menu.is_null() {
                    let s_toggle = to_wide("Show / Hide Notch");
                    let s_exp = to_wide("Expanded Notch");
                    let s_col = to_wide("Collapsed Pill");
                    let s_ask = to_wide("Quick Ask (Ctrl+Alt+Space)");
                    let s_ocr = to_wide("Smart OCR (Ctrl+Alt+T)");
                    let s_set = to_wide("Settings...");
                    let s_exit = to_wide("Exit SakuBar");

                    AppendMenuW(menu, MF_STRING, ID_TOGGLE, s_toggle.as_ptr());
                    AppendMenuW(menu, MF_STRING, ID_EXPANDED, s_exp.as_ptr());
                    AppendMenuW(menu, MF_STRING, ID_COLLAPSED, s_col.as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    AppendMenuW(menu, MF_STRING, ID_ASK, s_ask.as_ptr());
                    AppendMenuW(menu, MF_STRING, ID_OCR, s_ocr.as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    AppendMenuW(menu, MF_STRING, ID_SETTINGS, s_set.as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    AppendMenuW(menu, MF_STRING, ID_EXIT, s_exit.as_ptr());

                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        null(),
                    ) as usize;
                    DestroyMenu(menu);
                    // Per Win32 KB135788, post WM_NULL so tray context menu task-switch settles cleanly
                    PostMessageW(hwnd, 0, 0, 0);

                    let mut should_destroy = false;
                    let mut should_render = false;
                    let mut should_trim = false;
                    with_host_mut(|host| {
                        if cmd != 0 {
                            host.last_activity_instant = Instant::now();
                        }
                        match cmd {
                            ID_TOGGLE => {
                                host.app.hidden_to_tray = !host.app.hidden_to_tray;
                                host.user_positioned = false;
                                if !host.app.hidden_to_tray {
                                    host.sync_geometry_for_current_mode();
                                }
                                host.apply_visibility();
                                should_render = !host.app.hidden_to_tray;
                            }
                            ID_EXPANDED => {
                                host.app.hidden_to_tray = false;
                                host.app.settings_open = false;
                                host.app.mode = NotchMode::Expanded;
                                host.user_positioned = false;
                                host.sync_geometry_for_current_mode();
                                host.apply_visibility();
                                host.dirty = true;
                                should_render = true;
                            }
                            ID_COLLAPSED => {
                                host.app.hidden_to_tray = false;
                                host.app.settings_open = false;
                                host.app.mode = NotchMode::Collapsed;
                                host.user_positioned = false;
                                host.sync_geometry_for_current_mode();
                                host.apply_visibility();
                                host.dirty = true;
                                should_render = true;
                                should_trim = true;
                            }
                            ID_ASK => {
                                host.app.hidden_to_tray = false;
                                host.app.fullscreen_hidden = false;
                                host.ocr_overlay_hidden = false;
                                host.app.settings_open = false;
                                host.app.mode = NotchMode::Ask;
                                host.app.ask_request_focus = true;
                                host.user_positioned = false;
                                host.sync_geometry_for_current_mode();
                                host.apply_visibility();
                                SetForegroundWindow(hwnd);
                                host.dirty = true;
                                should_render = true;
                            }
                            ID_OCR => {
                                if !host.app.ocr_busy {
                                    host.app.hidden_to_tray = false;
                                    host.app.fullscreen_hidden = false;
                                    host.ocr_overlay_hidden = true;
                                    host.apply_visibility();
                                    host.app.trigger_smart_ocr();
                                    host.dirty = true;
                                }
                            }
                            ID_SETTINGS => {
                                host.app.hidden_to_tray = false;
                                host.app.settings_open = true;
                                host.user_positioned = false;
                                host.sync_geometry_for_current_mode();
                                host.apply_visibility();
                                host.dirty = true;
                                should_render = true;
                            }
                            ID_EXIT => {
                                host.app.want_exit = true;
                                should_destroy = true;
                            }
                            _ => {}
                        }
                    });
                    if should_destroy {
                        DestroyWindow(hwnd);
                    } else if should_render {
                        run_step(hwnd);
                        if should_trim {
                            sys::trim_memory();
                        }
                    }
                }
                return 0;
            }
        }
        WM_CLOSE => {
            // Fall back to `false` on re-entrant borrow so we never call DestroyWindow mid-frame
            let allow_close = with_host_mut(|host| {
                if host.app.want_exit || host.app.screenshot_path.is_some() {
                    true
                } else {
                    host.app.hidden_to_tray = true;
                    host.apply_visibility();
                    false
                }
            })
            .unwrap_or(false);
            if allow_close {
                DestroyWindow(hwnd);
            }
            return 0;
        }
        WM_DESTROY => {
            cleanup_window_resources(hwnd);
            PostQuitMessage(0);
            return 0;
        }
        _ => {
            // Re-register system tray icon if Explorer restarts (TaskbarCreated broadcast)
            let tb_msg = TASKBAR_CREATED_MSG.load(std::sync::atomic::Ordering::Relaxed);
            if tb_msg != 0 && msg == tb_msg {
                with_host_mut(|host| {
                    let tip = host.app.current_tray_tooltip();
                    add_tray_icon(hwnd, host.custom_icon, &tip);
                    host.tray_added = true;
                    host.last_tray_tip = tip;
                });
                return 0;
            }
        }
    }
    DefWindowProcW(hwnd, msg, w_param, l_param)
}

pub fn run(opts: LaunchOptions) {
    unsafe {
        enable_dpi_awareness();

        let is_screenshot = opts.screenshot_path.is_some();
        let cls_name = if is_screenshot {
            to_wide("SakuBarScreenshotWnd")
        } else {
            to_wide("SakuBarLayeredWnd")
        };

        // Single-instance named mutex for live launches (race-free; forwards --settings intent)
        let mut instance_mutex: *mut c_void = null_mut();
        if !is_screenshot {
            let mutex_name = to_wide("Local\\SakuBarSingleInstanceMutex");
            instance_mutex = CreateMutexW(null(), 1, mutex_name.as_ptr());
            if !instance_mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
                let wake_param: WPARAM = if opts.open_settings { 1 } else { 0 };
                for _ in 0..20 {
                    let existing = FindWindowW(cls_name.as_ptr(), null());
                    if !existing.is_null() {
                        PostMessageW(existing, WM_WAKE_NOTCH, wake_param, 0);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                CloseHandle(instance_mutex);
                return;
            }
        }

        let mut app = AppState::new_with_options(opts);
        let init_mon = target_monitor(&app.monitors, app.settings.monitor_index);
        let ppp = if is_screenshot {
            1.0
        } else {
            init_mon
                .map(|m| m.dpi_scale.clamp(1.0, 4.0))
                .unwrap_or_else(|| system_dpi_scale())
        };
        let (logical_w, logical_h) = if is_screenshot {
            app.target_notch_size()
        } else {
            app.live_canvas_size()
        };
        let init_eff_ppp = if is_screenshot {
            1.0
        } else if app.settings_open {
            if let Some(m) = init_mon {
                let work_w = (m.work_right - m.work_left).max(320) as f32;
                let work_h = (m.work_bottom - m.work_top).max(240) as f32;
                let max_fit =
                    ((work_w - 16.0) / logical_w.max(1.0)).min((work_h - 16.0) / logical_h.max(1.0));
                ppp.min(max_fit).clamp(0.75, 4.0)
            } else {
                ppp
            }
        } else {
            let notch_scale = if app.settings.notch_size_pct == 0 {
                let mon_w = init_mon
                    .map(|m| (m.right - m.left) as f32)
                    .unwrap_or_else(sys::primary_screen_width);
                if mon_w >= 3000.0 {
                    1.30
                } else if mon_w >= 2400.0 {
                    1.15
                } else {
                    1.0
                }
            } else {
                app.settings.scale_factor()
            };
            let raw = (ppp * notch_scale).clamp(0.8, 4.0);
            if let Some(m) = init_mon {
                let work_w = (m.work_right - m.work_left).max(320) as f32;
                let work_h = (m.work_bottom - m.work_top).max(240) as f32;
                let max_fit = (work_w / logical_w.max(1.0)).min(work_h / logical_h.max(1.0));
                raw.min(max_fit).clamp(0.75, 4.0)
            } else {
                raw
            }
        };
        let init_w = (logical_w * init_eff_ppp).round().max(16.0) as i32;
        let init_h = (logical_h * init_eff_ppp).round().max(10.0) as i32;
        let init_style = app.settings.notch_style;
        let init_mon_idx = app.settings.monitor_index;
        let (init_x, init_y) = dock_pos_for(
            &app.monitors,
            app.settings.monitor_index,
            init_w,
            init_h,
            app.settings.dock_style(),
            app.settings_open,
            ppp,
        );

        let custom_icon = if is_screenshot {
            null_mut()
        } else {
            create_custom_app_icon()
        };
        let hinst = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            style: 0,
            lpfn_wnd_proc: wnd_proc,
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: hinst,
            h_icon: if custom_icon.is_null() {
                LoadIconW(null_mut(), IDI_APPLICATION)
            } else {
                custom_icon
            },
            h_cursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbr_background: null_mut(),
            lpsz_menu_name: null(),
            lpsz_class_name: cls_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let ex_style = if is_screenshot {
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
        } else {
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST
        };

        let title = to_wide("SakuBar");
        let hwnd = CreateWindowExW(
            ex_style,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            init_x,
            init_y,
            init_w,
            init_h,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        if hwnd.is_null() {
            if !custom_icon.is_null() {
                DestroyIcon(custom_icon);
            }
            if !instance_mutex.is_null() {
                CloseHandle(instance_mutex);
            }
            return;
        }
        app.notch_hwnd_raw = hwnd as usize;

        let init_tip = app.current_tray_tooltip();
        let (taskbar_created_msg, fg_hook) = if !is_screenshot {
            DragAcceptFiles(hwnd, 1);
            add_tray_icon(hwnd, custom_icon, &init_tip);
            // Register global shortcuts: Ctrl+Alt+Space (Ask) and Ctrl+Alt+T (Smart OCR)
            RegisterHotKey(hwnd, HOTKEY_ASK_ID, MOD_CTRL_ALT_NOREPEAT, VK_SPACE);
            RegisterHotKey(hwnd, HOTKEY_OCR_ID, MOD_CTRL_ALT_NOREPEAT, 0x54);
            HOOK_TARGET_HWND.store(hwnd as usize, std::sync::atomic::Ordering::Relaxed);
            let tb_msg = RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr());
            TASKBAR_CREATED_MSG.store(tb_msg, std::sync::atomic::Ordering::Relaxed);
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                win_event_fg_proc,
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            (tb_msg, hook)
        } else {
            (0, null_mut())
        };

        let ctx = egui::Context::default();
        let mut visuals = egui::Visuals::dark();
        visuals.window_rounding = egui::Rounding::same(14.0);
        visuals.window_fill = egui::Color32::from_rgb(12, 14, 21);
        visuals.panel_fill = egui::Color32::TRANSPARENT;
        visuals.widgets.inactive.rounding = egui::Rounding::same(7.0);
        visuals.widgets.hovered.rounding = egui::Rounding::same(7.0);
        visuals.widgets.active.rounding = egui::Rounding::same(7.0);
        ctx.set_visuals(visuals);

        let now = Instant::now();
        let init_sec = app.now.second;
        let host = HostState {
            hwnd,
            ctx,
            app,
            textures: TextureStore::default(),
            fb: FrameBuffer::new(init_w as usize, init_h as usize),
            dib: DibSurface::empty(),
            start_instant: now,
            last_frame_instant: now,
            last_paint_instant: now,
            last_activity_instant: now,
            last_topmost_enforce: now,
            last_max_check: now,
            events: Vec::new(),
            dropped_files: Vec::new(),
            mouse_tracked: false,
            mouse_captured: false,
            pressed_buttons: 0,
            cursor_icon: CursorIcon::Default,
            ppp,
            win_x: init_x,
            win_y: init_y,
            win_w: init_w,
            win_h: init_h,
            user_positioned: false,
            in_modal_drag: false,
            ocr_overlay_hidden: false,
            last_dock_style: init_style,
            last_monitor_index: init_mon_idx,
            timer_ms: 0,
            tray_added: !is_screenshot,
            custom_icon,
            last_tray_tip: init_tip,
            last_ghost: false,
            taskbar_created_msg,
            fg_hook,
            dirty: true,
            last_hidden: false,
            last_second: init_sec,
            last_global_cursor: POINT { x: 0, y: 0 },
            pending_surrogate: None,
        };

        HOST.with(|cell| {
            *cell.borrow_mut() = Some(host);
        });

        // Reveal window cleanly (calling ShowWindow twice bypasses any launcher STARTUPINFO SW_HIDE)
        if is_screenshot {
            run_step(hwnd);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                init_x,
                init_y,
                init_w,
                init_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else {
            run_step(hwnd);
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_SHOWNA);
            enforce_topmost(hwnd, init_x, init_y, init_w, init_h, true);
            BringWindowToTop(hwnd);
            // Present once more after reveal so DWM immediately composites the layered surface on top
            HOST.with(|cell| {
                if let Some(h) = cell.borrow_mut().as_mut() {
                    h.dirty = true;
                }
            });
            run_step(hwnd);
        }

        let mut msg: MSG = std::mem::zeroed();
        loop {
            let need_vsync = !is_screenshot
                && HOST.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|b| {
                            b.as_ref().map(|h| {
                                !h.app.hidden_to_tray
                                    && !h.app.fullscreen_hidden
                                    && !h.ocr_overlay_hidden
                                    && (h.app.spring_moving()
                                        || h.app.page_anim < 0.995
                                        || (h.app.ghost_alpha
                                            - if h.app.ghost_mode { 0.28 } else { 1.0 })
                                        .abs()
                                            > 0.01)
                            })
                        })
                        .unwrap_or(false)
                });
            VSYNC_ACTIVE.store(need_vsync, std::sync::atomic::Ordering::Relaxed);

            if need_vsync {
                let mut quit = false;
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        quit = true;
                        break;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if quit {
                    break;
                }
                if !dwm_flush() {
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
                run_step(hwnd);
            } else {
                let r = GetMessageW(&mut msg, null_mut(), 0, 0);
                if r <= 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        VSYNC_ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
        HOST.with(|cell| {
            *cell.borrow_mut() = None;
        });
        if !instance_mutex.is_null() {
            CloseHandle(instance_mutex);
        }
    }
}
